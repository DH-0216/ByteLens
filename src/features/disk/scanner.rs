//! Scanning logic (no UI code). Only reads directory listings; never opens or changes files.

use std::collections::HashSet;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::model::FileInfo;

#[derive(Default, Clone)]
pub struct Progress {
    pub files: u64,
    pub bytes: u64,
    /// Folders and files Windows would not let us read.
    pub skipped: u64,
    pub current: PathBuf,
}

pub struct Report {
    pub files: Vec<FileInfo>,
    /// Sum of `files`, so the UI does not add them up every frame.
    pub large: u64,
    pub progress: Progress,
    pub elapsed: Duration,
    pub cancelled: bool,
}

/// Online-only cloud files (offline, or downloaded on open) take almost no disk space.
const NOT_ON_DISK: u32 = 0x1000 | 0x40_0000;

/// Fails only if `root` itself cannot be listed.
// shortcut: one thread; split top-level folders across threads if whole-drive scans feel slow.
pub fn scan(
    root: &Path,
    min_size: u64,
    ignored: &[String],
    cancel: &AtomicBool,
    on_progress: &dyn Fn(&Progress),
) -> io::Result<Report> {
    let started = Instant::now();
    // Windows paths ignore case, and a trailing slash means nothing.
    let key = |path: &str| path.trim_end_matches('\\').to_lowercase();
    let ignored: HashSet<String> = ignored.iter().map(|folder| key(folder)).collect();
    let mut last_report = started;
    let mut progress = Progress::default();
    let mut files = Vec::new();
    std::fs::read_dir(root)?;
    // Paths only: an open listing per waiting folder would pile up handles.
    let mut pending = vec![root.to_path_buf()];
    let mut cancelled = false;

    'folders: while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            progress.skipped += 1;
            continue;
        };
        progress.current = folder;
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break 'folders;
            }
            let Ok(entry) = entry else {
                progress.skipped += 1;
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                progress.skipped += 1;
                continue;
            };
            // Links and junctions would count files twice or loop forever.
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                let path = entry.path();
                if ignored.contains(&key(&path.to_string_lossy())) {
                    continue;
                }
                pending.push(path);
            } else if let Ok(data) = entry.metadata() {
                let size = if data.file_attributes() & NOT_ON_DISK == 0 {
                    data.len()
                } else {
                    0
                };
                progress.files += 1;
                progress.bytes += size;
                if size >= min_size {
                    files.push(FileInfo {
                        path: entry.path(),
                        size,
                        modified: data.last_write_time(),
                    });
                }
            } else {
                progress.skipped += 1;
            }
            if last_report.elapsed() >= Duration::from_millis(100) {
                last_report = Instant::now();
                on_progress(&progress);
            }
        }
    }

    files.sort_by_key(|f| std::cmp::Reverse(f.size));
    Ok(Report {
        large: files.iter().map(|f| f.size).sum(),
        files,
        progress,
        elapsed: started.elapsed(),
        cancelled,
    })
}

pub struct Drive {
    pub root: String,
    pub used: u64,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDiskFreeSpaceExW(
        path: *const u16,
        free_to_caller: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
}

/// Drives that are ready (an empty card reader is left out).
pub fn drives() -> Vec<Drive> {
    // SAFETY: takes no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|bit| mask & (1 << bit) != 0)
        .filter_map(|bit| {
            let root = format!("{}:\\", (b'A' + bit) as char);
            let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
            let (mut available, mut total, mut free) = (0, 0, 0);
            // SAFETY: `wide` is NUL-terminated and the out pointers are valid.
            let ok = unsafe {
                GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, &mut total, &mut free)
            };
            (ok != 0).then(|| Drive {
                root,
                // A quota can make `total` smaller than `free`.
                used: total.saturating_sub(free),
            })
        })
        .collect()
}

/// The user's Downloads folder, wherever they moved it.
pub fn downloads() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};

    let mut wide: *mut u16 = std::ptr::null_mut();
    // SAFETY: on success `wide` is a NUL-terminated string; it is freed in every case, as required.
    unsafe {
        let status = SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut wide);
        let folder = (status == 0).then(|| {
            let length = (0..).take_while(|&i| *wide.add(i) != 0).count();
            let text = std::slice::from_raw_parts(wide, length);
            PathBuf::from(std::ffi::OsString::from_wide(text))
        });
        CoTaskMemFree(wide.cast());
        folder
    }
}

/// Writes a new CSV file; refuses to replace an existing one.
pub fn export_csv(path: &Path, files: &[&FileInfo]) -> io::Result<()> {
    use std::io::Write;

    let mut out = io::BufWriter::new(std::fs::File::create_new(path)?);
    // The BOM makes Excel read the file as UTF-8.
    write!(out, "\u{feff}path,size_bytes,modified\r\n")?;
    for file in files {
        let path = file.path.to_string_lossy().replace('"', "\"\"");
        let modified = crate::core::format::format_file_time(file.modified);
        write!(out, "\"{path}\",{},{modified}\r\n", file.size)?;
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_downloads_folder() {
        assert!(downloads().is_some_and(|folder| folder.is_dir()));
    }

    #[test]
    fn online_only_files_take_no_space() {
        use std::io::Write;
        use std::os::windows::fs::OpenOptionsExt;

        let root = std::env::temp_dir().join(format!("bytelens-cloud-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut file = std::fs::File::options()
            .write(true)
            .create(true)
            .truncate(true)
            .attributes(0x1000)
            .open(root.join("cloud.bin"))
            .unwrap();
        file.write_all(&[0; 500]).unwrap();
        drop(file);

        let report = scan(&root, 100, &[], &AtomicBool::new(false), &|_| {}).unwrap();
        assert_eq!((report.progress.files, report.progress.bytes), (1, 0));
        assert!(report.files.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_large_files_biggest_first_and_exports_them() {
        let root = std::env::temp_dir().join(format!("bytelens-test-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("small.bin"), [0; 10]).unwrap();
        std::fs::write(root.join("big, \u{e9}.bin"), [0; 200]).unwrap();
        std::fs::write(root.join("sub/bigger.bin"), [0; 300]).unwrap();

        let report = scan(&root, 100, &[], &AtomicBool::new(false), &|_| {}).unwrap();
        let sizes: Vec<u64> = report.files.iter().map(|f| f.size).collect();
        assert_eq!(sizes, [300, 200]);
        assert_eq!(report.large, 500);
        assert_eq!((report.progress.files, report.progress.bytes), (3, 510));

        let skip = [root.join("SUB").to_string_lossy().into_owned() + "\\"];
        let without = scan(&root, 100, &skip, &AtomicBool::new(false), &|_| {}).unwrap();
        assert_eq!(without.progress.files, 2);

        let csv = root.join("out.csv");
        let rows: Vec<&FileInfo> = report.files.iter().collect();
        export_csv(&csv, &rows).unwrap();
        let text = std::fs::read_to_string(&csv).unwrap();
        assert!(text.contains("big, \u{e9}.bin\",200,"));
        assert!(export_csv(&csv, &rows).is_err(), "must not overwrite");

        assert!(
            scan(
                &root.join("missing"),
                0,
                &[],
                &AtomicBool::new(false),
                &|_| {}
            )
            .is_err()
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
