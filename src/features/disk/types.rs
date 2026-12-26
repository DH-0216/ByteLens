//! Adds up the file types on a drive, then follows the changes Windows reports, so the drive is
//! not read again. Only reads names and sizes.

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::model::{FileInfo, kind};
use super::scanner::{Progress, Report, folder_key, size_on_disk, walk};
use super::watch::{Change, Changes, News, stays};

/// The file types that are added up, as `model::kind` names them.
pub const TYPES: [&str; 4] = ["Video", "Image", "Document", "Audio"];
/// How many files of a type, or in one of the user's own folders, are listed.
pub const LISTED: usize = 10;
/// The least time between two updates.
const UPDATE_EVERY: Duration = Duration::from_secs(2);

pub enum Message {
    Progress(Progress),
    Done {
        /// One for each of `TYPES`. None if the drive cannot be read.
        reports: Option<Vec<Report>>,
        /// More will follow when files change.
        live: bool,
    },
}

/// The files on a drive that are of one of `TYPES`.
struct Files<'a> {
    /// Place in `TYPES`, size, and when it was changed. Sorted, so the files in a folder are
    /// next to each other.
    found: BTreeMap<PathBuf, (usize, u64, u64)>,
    ignored: &'a [String],
    skipped: u64,
    cancelled: bool,
    /// Changed since the last report.
    changed: bool,
}

/// The place of its type in `TYPES`.
pub fn type_of(path: &Path) -> Option<usize> {
    let kind = kind(path);
    TYPES.iter().position(|t| *t == kind)
}

impl<'a> Files<'a> {
    /// Fails only if `root` itself cannot be listed.
    fn count(
        root: &Path,
        ignored: &'a [String],
        cancel: &AtomicBool,
        on_progress: &dyn Fn(&Progress),
    ) -> io::Result<Self> {
        let mut found = BTreeMap::new();
        let (progress, cancelled) = walk(
            root,
            ignored,
            cancel,
            on_progress,
            &mut |entry, size, modified| {
                if let Some(i) = type_of(Path::new(&entry.file_name())) {
                    found.insert(entry.path(), (i, size, modified));
                }
            },
        )?;
        Ok(Self {
            found,
            ignored,
            skipped: progress.skipped,
            cancelled,
            changed: true,
        })
    }

    fn apply(&mut self, change: Change, path: PathBuf, cancel: &AtomicBool) {
        // What was changed inside a folder is reported by itself.
        if change == Change::Edited && type_of(&path).is_none() {
            return;
        }
        if change != Change::Edited {
            // It may have been a folder: Windows does not name the files that went with it.
            let inside = self.found.range(path.clone()..);
            let inside = inside.take_while(|(p, _)| p.starts_with(&path));
            let gone: Vec<PathBuf> = inside.map(|(p, _)| p.clone()).collect();
            self.changed |= !gone.is_empty();
            for file in gone {
                self.found.remove(&file);
            }
        }
        let ignored = |p: &Path| {
            let key = folder_key(&p.to_string_lossy());
            self.ignored.iter().any(|i| folder_key(i) == key)
        };
        if change == Change::Gone || (!self.ignored.is_empty() && path.ancestors().any(ignored)) {
            return;
        }
        // Gone again already: that is reported too.
        let Ok(data) = std::fs::symlink_metadata(&path) else {
            return;
        };
        if data.is_symlink() {
            return;
        }
        if data.is_dir() {
            if change == Change::New {
                let new = Self::count(&path, self.ignored, cancel, &|_| {});
                self.found.extend(new.into_iter().flat_map(|n| n.found));
                self.changed = true;
            }
        } else if let Some(i) = type_of(&path) {
            let (size, modified) = size_on_disk(&data);
            let file = (i, size, modified);
            self.changed |= self.found.insert(path, file) != Some(file);
        }
    }

    /// `progress` counts all files of a type, `files` has only the largest.
    fn reports(&self) -> Vec<Report> {
        let mut types = TYPES.map(|_| (Progress::default(), Vec::new()));
        for (path, &(i, size, modified)) in &self.found {
            let (progress, files) = &mut types[i];
            progress.files += 1;
            progress.bytes += size;
            files.push((size, modified, path));
        }
        let reports = types.into_iter().map(|(mut progress, mut files)| {
            files.sort_by_key(|f| Reverse(f.0));
            files.truncate(LISTED);
            progress.skipped = self.skipped;
            let files = files.into_iter().map(|(size, modified, path)| FileInfo {
                path: path.clone(),
                size,
                modified,
            });
            let files: Vec<_> = files.collect();
            Report {
                large: files.iter().map(|f| f.size).sum(),
                files,
                progress,
                elapsed: Duration::ZERO,
                cancelled: false,
            }
        });
        reports.collect()
    }
}

/// When work that took this long may be done again: it fills a tenth of the time at most.
fn pause(started: Instant) -> Instant {
    Instant::now() + UPDATE_EVERY.max(started.elapsed() * 9)
}

/// Counts the drive, then keeps the numbers up to date until cancelled. `asked` is set when the
/// last message was read, so they do not pile up while the page is closed.
pub fn follow(
    root: &Path,
    ignored: &[String],
    cancel: &AtomicBool,
    asked: &AtomicBool,
    send: &dyn Fn(Message),
) {
    // Before the count, or a change during it would be missed. Not on a drive that can be
    // unplugged: Windows would say that it is in use.
    let changes = stays(root).then(|| Changes::new(root)).flatten();
    let changes = RefCell::new(changes);
    let mut files: Option<Files> = None;
    // Too much changed at once for Windows to list it. Then only a new count helps.
    let mut missed = true;
    let (mut count_at, mut send_at) = (Instant::now(), Instant::now());
    while !cancel.load(Ordering::Relaxed) {
        if missed && Instant::now() >= count_at {
            let started = Instant::now();
            let (early, lost) = (RefCell::new(Vec::new()), Cell::new(false));
            let first = files.is_none();
            let counted = Files::count(root, ignored, cancel, &|progress| {
                if first {
                    send(Message::Progress(progress.clone()));
                }
                match changes.borrow_mut().as_mut().map(Changes::next) {
                    Some(News::Changed(list)) => early.borrow_mut().extend(list),
                    Some(News::Missed) => lost.set(true),
                    _ => {}
                }
            });
            let Ok(mut counted) = counted else {
                let (reports, live) = (None, false);
                return send(Message::Done { reports, live });
            };
            if counted.cancelled {
                return;
            }
            for (change, path) in early.into_inner() {
                counted.apply(change, path, cancel);
            }
            files = Some(counted);
            missed = lost.get();
            count_at = pause(started);
        }
        let Some(files) = &mut files else { return };
        match changes.borrow_mut().as_mut().map(Changes::next) {
            Some(News::Changed(list)) => {
                for (change, path) in list {
                    files.apply(change, path, cancel);
                }
            }
            Some(News::Missed) => missed = true,
            Some(News::Quiet) => std::thread::sleep(Duration::from_millis(100)),
            Some(News::Ended) | None => {
                let (reports, live) = (Some(files.reports()), false);
                return send(Message::Done { reports, live });
            }
        }
        if files.changed && Instant::now() >= send_at && asked.swap(false, Ordering::Relaxed) {
            let started = Instant::now();
            files.changed = false;
            let (reports, live) = (Some(files.reports()), true);
            send(Message::Done { reports, live });
            send_at = pause(started);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(files: &Files) -> Vec<(u64, u64)> {
        let reports = files.reports();
        let totals = reports.iter().map(|t| (t.progress.files, t.progress.bytes));
        totals.collect()
    }

    #[test]
    fn types_are_added_up_and_only_the_largest_listed() {
        let root = std::env::temp_dir().join(format!("bytelens-types-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        for i in 0..LISTED {
            std::fs::write(root.join(format!("{i}.png")), [0; 1]).unwrap();
        }
        std::fs::write(root.join("sub/big.JPG"), [0; 90]).unwrap();
        std::fs::write(root.join("sub/film.mkv"), [0; 70]).unwrap();
        std::fs::write(root.join("code.rs"), [0; 50]).unwrap();

        let files = Files::count(&root, &[], &AtomicBool::new(false), &|_| {}).unwrap();
        let images = LISTED as u64 + 1;
        assert_eq!(
            totals(&files),
            [(1, 70), (images, images + 89), (0, 0), (0, 0)]
        );
        let images = &files.reports()[1].files;
        assert_eq!((images.len(), images[0].size), (LISTED, 90));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn changes_are_followed() {
        let root = std::env::temp_dir().join(format!("bytelens-follow-{}", std::process::id()));
        std::fs::create_dir_all(root.join("old")).unwrap();
        std::fs::create_dir_all(root.join("skip")).unwrap();
        std::fs::write(root.join("old/a.mp4"), [0; 30]).unwrap();
        // Not in the folder "old", though its name starts the same.
        std::fs::write(root.join("old.mp4"), [0; 5]).unwrap();
        let ignored = [root.join("SKIP").to_string_lossy().into_owned() + "\\"];
        let cancel = AtomicBool::new(false);
        let mut changes = Changes::new(&root).unwrap();
        let mut files = Files::count(&root, &ignored, &cancel, &|_| {}).unwrap();
        let mut wait_for = |videos| {
            let started = Instant::now();
            while totals(&files)[0] != videos {
                assert!(
                    started.elapsed() < Duration::from_secs(20),
                    "{:?}",
                    totals(&files)
                );
                match changes.next() {
                    News::Changed(list) => {
                        for (change, path) in list {
                            files.apply(change, path, &cancel);
                        }
                    }
                    News::Quiet => std::thread::sleep(Duration::from_millis(5)),
                    _ => panic!("changes were missed"),
                }
            }
        };
        wait_for((2, 35));
        std::fs::write(root.join("skip/no.mp4"), [0; 9]).unwrap();
        std::fs::write(root.join("b.mp4"), [0; 100]).unwrap();
        wait_for((3, 135));
        std::fs::write(root.join("b.mp4"), [0; 200]).unwrap();
        wait_for((3, 235));
        // A download gets its real name at the end.
        std::fs::write(root.join("c.part"), [0; 50]).unwrap();
        std::fs::rename(root.join("c.part"), root.join("c.mp4")).unwrap();
        wait_for((4, 285));
        std::fs::remove_file(root.join("b.mp4")).unwrap();
        wait_for((3, 85));
        // A folder takes its files along, out of the drive and back.
        let away = root.with_extension("away");
        std::fs::rename(root.join("old"), &away).unwrap();
        wait_for((2, 55));
        std::fs::rename(&away, root.join("new")).unwrap();
        wait_for((3, 85));
        std::fs::rename(root.join("new"), root.join("skip/new")).unwrap();
        wait_for((2, 55));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
