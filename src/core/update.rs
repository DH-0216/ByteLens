//! Finding, downloading and installing a new version from GitHub.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use eframe::egui::Context;
use windows::Data::Json::JsonObject;
use windows::core::{HSTRING, h};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

use super::http;
use super::worker::Worker;

const LATEST: &str = "https://api.github.com/repos/DH-0216/ByteLens/releases/latest";

pub type Shared = Rc<RefCell<Updater>>;

#[derive(Clone)]
pub struct Release {
    pub version: String,
    pub notes: Vec<Note>,
    pub size: u64,
    url: String,
    /// "sha256:" and the hash in lowercase hex.
    digest: String,
}

/// One line of the release notes.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Heading(String),
    Bullet(String),
    Text(String),
}

#[derive(Default)]
pub enum Status {
    /// Also the start: the app checks as soon as it opens.
    #[default]
    Checking,
    UpToDate,
    Available,
    /// Bytes so far.
    Downloading(u64),
    /// The checked installer. Holding it open stops other programs from replacing it.
    Ready(#[expect(dead_code, reason = "kept only to hold the file open")] File),
    Failed(String),
}

enum Message {
    Checked(Result<Option<Release>, String>),
    Progress(u64),
    Downloaded(Result<File, String>),
}

#[derive(Default)]
pub struct Updater {
    pub status: Status,
    /// The newer version, once one is found.
    pub release: Option<Release>,
    /// Whether the update window is showing.
    pub open: bool,
    worker: Option<Worker<Message>>,
}

impl Updater {
    pub fn version(&self) -> &str {
        self.release.as_ref().map_or("", |r| &r.version)
    }

    pub fn check(&mut self, ctx: &Context) {
        self.status = Status::Checking;
        let ctx = ctx.clone();
        self.worker = Some(Worker::spawn(
            move || ctx.request_repaint(),
            |_, send| send(Message::Checked(latest())),
        ));
    }

    pub fn download(&mut self, ctx: &Context) {
        let Some(release) = self.release.clone() else {
            return;
        };
        self.status = Status::Downloading(0);
        let ctx = ctx.clone();
        self.worker = Some(Worker::spawn(
            move || ctx.request_repaint(),
            move |cancel, send| {
                let file = download(&release, |bytes| {
                    send(Message::Progress(bytes));
                    !cancel.load(Ordering::Relaxed)
                });
                send(Message::Downloaded(file));
            },
        ));
    }

    pub fn cancel(&mut self) {
        self.worker = None;
        self.status = Status::Available;
    }

    /// Takes in what the background work has sent.
    pub fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        for message in worker.messages.try_iter() {
            self.status = match message {
                Message::Checked(Ok(Some(release))) => {
                    self.release = Some(release);
                    self.open = true;
                    Status::Available
                }
                Message::Checked(Ok(None)) => Status::UpToDate,
                Message::Progress(bytes) => Status::Downloading(bytes),
                Message::Downloaded(Ok(file)) => {
                    self.open = true;
                    Status::Ready(file)
                }
                Message::Checked(Err(error)) | Message::Downloaded(Err(error)) => {
                    Status::Failed(error)
                }
            };
        }
    }

    /// Starts the installer, which replaces ByteLens and opens it again. Returns true when
    /// ByteLens must close to let it work.
    pub fn install(&mut self) -> bool {
        match installer().and_then(|mut command| command.spawn()) {
            Ok(_) => true,
            Err(e) => {
                self.status = Status::Failed(format!("Could not start the installer: {e}"));
                false
            }
        }
    }
}

fn setup_path() -> PathBuf {
    std::env::temp_dir().join("ByteLens-update-setup.exe")
}

fn installer() -> io::Result<Command> {
    let mut command = Command::new(setup_path());
    // Progress bar only, no questions; no new shortcuts; open ByteLens when done.
    command.args(["/P", "/NS", "/R"]);
    let exe = std::env::current_exe()?;
    // Update this copy, even if another account's administrator rights are in use. A copy that
    // was not installed is left alone, and the normal folder is used.
    if let Some(folder) = exe.parent()
        && folder.join("uninstall.exe").exists()
    {
        // The installer wants this last and without quotes.
        command.raw_arg(format!("/D={}", folder.display()));
    }
    Ok(command)
}

/// The latest release if it is newer than this version.
fn latest() -> Result<Option<Release>, String> {
    let body = http::get(LATEST, |_| true)?;
    let release = parse(&String::from_utf8_lossy(&body))
        .map_err(|e| format!("Could not read the latest release: {}", e.message()))?;
    if number(&release.version) > number(env!("CARGO_PKG_VERSION")) {
        return Ok(Some(release));
    }
    // Left over from the last update.
    let _ = std::fs::remove_file(setup_path());
    Ok(None)
}

/// "0.10.2" as numbers, so that it sorts after "0.9.0". None if it is anything else.
fn number(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

fn parse(json: &str) -> windows::core::Result<Release> {
    let release = JsonObject::Parse(&HSTRING::from(json))?;
    for asset in release.GetNamedArray(h!("assets"))? {
        let asset = asset.GetObject()?;
        let text = |name| asset.GetNamedString(name).map(|s| s.to_string());
        if text(h!("name"))?.ends_with("-setup.exe") {
            let tag = release.GetNamedString(h!("tag_name"))?.to_string();
            return Ok(Release {
                version: tag.trim_start_matches('v').to_owned(),
                notes: notes(&release.GetNamedString(h!("body"))?.to_string()),
                size: asset.GetNamedNumber(h!("size"))? as u64,
                url: text(h!("browser_download_url"))?,
                digest: text(h!("digest"))?,
            });
        }
    }
    Err(windows::core::Error::new(
        windows::Win32::Foundation::E_FAIL,
        "it has no installer",
    ))
}

/// The Markdown that scripts/generate-release-notes.ps1 writes, without the install steps.
fn notes(markdown: &str) -> Vec<Note> {
    markdown
        .lines()
        .map(str::trim)
        .take_while(|line| *line != "## Install")
        .filter(|line| !line.is_empty())
        .map(|line| {
            let line = line.replace("**", "").replace('`', "");
            if line.starts_with('#') {
                // Also drops the emoji in front of the title.
                let title = line.trim_start_matches(|c: char| !c.is_alphanumeric());
                Note::Heading(title.to_owned())
            } else if let Some(item) = line.strip_prefix("- ").or(line.strip_prefix("* ")) {
                // Written as commit subjects, which start in lowercase.
                let mut letters = item.chars();
                let first = letters.next().into_iter().flat_map(char::to_uppercase);
                Note::Bullet(first.chain(letters).collect())
            } else {
                Note::Text(line)
            }
        })
        .collect()
}

fn download(release: &Release, progress: impl Fn(u64) -> bool) -> Result<File, String> {
    let path = setup_path();
    // Already here when the user chose to restart later.
    if let Ok(file) = open_checked(&path, &release.digest) {
        return Ok(file);
    }
    let body = http::get(&release.url, progress)?;
    std::fs::write(&path, body)
        .and_then(|()| open_checked(&path, &release.digest))
        .map_err(|e| format!("Could not save the update: {e}"))
}

/// Opens the installer so that nobody can change it, then compares its hash.
fn open_checked(path: &Path, digest: &str) -> io::Result<File> {
    let mut file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if sha256(&bytes)? != digest {
        return Err(io::Error::other("the download is damaged. Try again."));
    }
    Ok(file)
}

fn sha256(bytes: &[u8]) -> io::Result<String> {
    let mut hash = [0u8; 32];
    // SAFETY: the pointers and lengths describe `bytes` and `hash`; SHA-256 needs no secret.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            bytes.as_ptr(),
            bytes.len() as u32,
            hash.as_mut_ptr(),
            hash.len() as u32,
        )
    };
    if status != 0 {
        return Err(io::Error::other("Windows could not check it"));
    }
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("sha256:{hex}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_sort_by_number() {
        assert!(number("0.10.0") > number("0.9.9"));
        assert!(number("1.0.0") > number("0.9.9"));
        assert!(number("0.2.0") <= number("0.2.0"));
        assert!(number("nightly") < number("0.1.0"));
    }

    #[test]
    fn reads_a_release() {
        let json = r###"{"tag_name": "v9.1.0", "body": "## 🚀 What's New\r\n\r\n- add `x`\r\n\r\nPlain **text**\r\n\r\n## Install\r\n\r\nRun it.",
            "assets": [{"name": "notes.txt"}, {"name": "bytelens_9.1.0_x64-setup.exe", "size": 5,
            "browser_download_url": "https://example.com/a", "digest": "sha256:00"}]}"###;
        let release = parse(json).unwrap();
        assert_eq!((release.version.as_str(), release.size), ("9.1.0", 5));
        assert_eq!(
            release.notes,
            [
                Note::Heading("What's New".into()),
                Note::Bullet("Add x".into()),
                Note::Text("Plain text".into()),
            ]
        );
        assert!(parse(r#"{"tag_name": "v9.1.0", "body": "", "assets": []}"#).is_err());
        assert!(parse("<html>").is_err());
    }

    #[test]
    fn only_an_intact_download_is_accepted_and_it_cannot_be_changed() {
        let name = format!("bytelens-update-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, "abc").unwrap();
        // The published SHA-256 test value for "abc".
        let digest = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(open_checked(&path, "sha256:00").is_err());
        let file = open_checked(&path, digest).unwrap();
        assert!(std::fs::write(&path, "abd").is_err());
        drop(file);
        std::fs::remove_file(&path).unwrap();
    }

    /// Run with: cargo test real_release -- --ignored
    #[test]
    #[ignore = "needs internet access and downloads the installer"]
    fn downloads_the_real_release() {
        let body = http::get(LATEST, |_| true).unwrap();
        let release = parse(&String::from_utf8_lossy(&body)).unwrap();
        println!("{} {:?}", release.version, release.notes);
        let _ = std::fs::remove_file(setup_path());
        assert!(download(&release, |_| false).is_err());
        let file = download(&release, |_| true).unwrap();
        assert_eq!(file.metadata().unwrap().len(), release.size);
        drop(file);
        std::fs::remove_file(setup_path()).unwrap();
    }
}
