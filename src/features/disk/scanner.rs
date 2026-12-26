//! Scanning logic (no UI code). Only reads directory listings; never opens or changes files.

use std::collections::HashSet;
use std::fs::{DirEntry, Metadata};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives};

use super::model::FileInfo;
use super::watch::stays;

#[derive(Default, Clone)]
pub struct Progress {
    pub files: u64,
    pub bytes: u64,
    /// Folders and files Windows would not let us read.
    pub skipped: u64,
    pub current: PathBuf,
}

#[derive(Clone)]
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

/// Windows paths ignore case, and a trailing slash means nothing.
pub fn folder_key(path: &str) -> String {
    path.trim_end_matches('\\').to_lowercase()
}

/// The space a file takes, and when it was changed.
pub fn size_on_disk(data: &Metadata) -> (u64, u64) {
    let online_only = data.file_attributes() & NOT_ON_DISK != 0;
    let size = if online_only { 0 } else { data.len() };
    (size, data.last_write_time())
}

/// Lists the files of at least `min_size`. Fails only if `root` itself cannot be listed.
pub fn scan(
    root: &Path,
    min_size: u64,
    ignored: &[String],
    cancel: &AtomicBool,
    on_progress: &dyn Fn(&Progress),
) -> io::Result<Report> {
    let started = Instant::now();
    let mut files = Vec::new();
    let (progress, cancelled) = walk(
        root,
        ignored,
        cancel,
        on_progress,
        &mut |entry, size, modified| {
            if size >= min_size {
                files.push(FileInfo {
                    path: entry.path(),
                    size,
                    modified,
                });
            }
        },
    )?;
    files.sort_by_key(|f| std::cmp::Reverse(f.size));
    Ok(Report {
        large: files.iter().map(|f| f.size).sum(),
        files,
        progress,
        elapsed: started.elapsed(),
        cancelled,
    })
}

/// Calls `on_file` with each file, its size on disk and when it was changed. Returns the totals,
/// and whether it was cancelled.
// shortcut: one thread; split top-level folders across threads if whole-drive scans feel slow.
pub fn walk(
    root: &Path,
    ignored: &[String],
    cancel: &AtomicBool,
    on_progress: &dyn Fn(&Progress),
    on_file: &mut dyn FnMut(&DirEntry, u64, u64),
) -> io::Result<(Progress, bool)> {
    let ignored: HashSet<String> = ignored.iter().map(|f| folder_key(f)).collect();
    let mut last_report = Instant::now();
    let mut progress = Progress::default();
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
                if ignored.contains(&folder_key(&path.to_string_lossy())) {
                    continue;
                }
                pending.push(path);
            } else if let Ok(data) = entry.metadata() {
                let (size, modified) = size_on_disk(&data);
                progress.files += 1;
                progress.bytes += size;
                on_file(&entry, size, modified);
            } else {
                progress.skipped += 1;
            }
            if last_report.elapsed() >= Duration::from_millis(100) {
                last_report = Instant::now();
                on_progress(&progress);
            }
        }
    }
    Ok((progress, cancelled))
}

pub struct Drive {
    pub root: String,
    pub used: u64,
    pub total: u64,
    /// Not a drive that can be unplugged.
    pub built_in: bool,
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
                built_in: stays(Path::new(&root)),
                root,
                // A quota can make `total` smaller than `free`.
                used: total.saturating_sub(free),
                total,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn finds_large_files_biggest_first() {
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
