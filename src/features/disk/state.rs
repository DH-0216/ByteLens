//! Scan status, results, sort order.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use eframe::egui;
use windows_sys::Win32::UI::Shell;

use super::health::{self, Health};
use super::scanner::{self, Drive, Progress, Report};
use super::speed::{self, Speeds};
use super::watch::Watch;
use crate::core::format::format_bytes;
use crate::core::settings::{Shared, Unit};
use crate::core::worker::Worker;
use crate::core::{shell, startup};
use crate::ui::widgets::icon::Icon;

/// How often the drives page reads the free space again, which drives there are, and the logs of
/// NVMe disks.
const DRIVES_EVERY: Duration = Duration::from_secs(2);
/// The full reading takes a second or two of work. Other disks have only this one.
const HEALTH_EVERY: Duration = Duration::from_secs(60);
/// The least time between two readings of the size of a folder.
const FOLDER_EVERY: Duration = Duration::from_secs(2);

/// The drives, and the logs of the NVMe disks by drive letter.
type Drives = (Vec<Drive>, Vec<(char, health::Log)>);
/// The place of a folder, its size if it can be read, how long that took, and what tells if it
/// changes. Without a watch it is read again and again.
type FolderSize = (usize, Option<u64>, Duration, Option<Watch>);

pub enum Message {
    Progress(Progress),
    Done(std::io::Result<Report>),
}

pub enum TypesMessage {
    Progress(Progress),
    /// None if the drive cannot be read.
    Done(Option<Vec<Report>>),
}

pub enum SpeedMessage {
    Progress(Speeds),
    Done(std::io::Result<()>),
}

pub enum Status {
    Empty,
    Scanning {
        worker: Worker<Message>,
        progress: Progress,
    },
    Done(Report),
    Denied,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Name,
    Size,
    Modified,
}

pub struct DiskState {
    pub target: String,
    pub min_size: u64,
    pub unit: Unit,
    pub drives: Vec<Drive>,
    pub status: Status,
    pub filter: String,
    pub sort: Sort,
    pub descending: bool,
    /// Indices into the report, filtered and sorted. Rebuilt only when one of those changes.
    pub rows: Vec<usize>,
    /// The folder and limit of the results on screen; the inputs may have changed since.
    pub scanned: PathBuf,
    pub scanned_min: u64,
    /// The place in `scanner::TYPES` if the results are the largest files of one type.
    pub scanned_type: Option<usize>,
    pub settings: Shared,
    /// Show the drives in place of the large file scan.
    pub show_drives: bool,
    /// Name, icon and path of the user's own folders.
    pub folders: Vec<(&'static str, Icon, String)>,
    /// By drive letter. None until first read.
    pub health: Option<HashMap<char, Health>>,
    health_reader: Option<Worker<HashMap<char, Health>>>,
    /// When the last reading was started. None asks for a new one.
    health_asked: Option<Instant>,
    drives_reader: Option<Worker<Drives>>,
    drives_asked: Option<Instant>,
    /// By place in `folders`. No entry until first read; None if the folder cannot be read.
    pub folder_sizes: HashMap<usize, Option<u64>>,
    folder_reader: Option<Worker<FolderSize>>,
    /// When each one may be read again, if it has changed. No entry means read it now.
    folder_watches: HashMap<usize, (Instant, Option<Watch>)>,
    /// The drive whose file types are shown in place of the user's own folders.
    pub types_of: Option<String>,
    /// By drive: when its file types were added up, and the result. None if it cannot be read.
    pub types: HashMap<String, (Instant, Option<Vec<Report>>)>,
    /// The drive being read, and how far that is.
    pub types_reader: Option<(String, Worker<TypesMessage>, Progress)>,
    /// The drive being speed tested. Dropping the worker stops the test.
    pub testing: Option<(String, Worker<SpeedMessage>)>,
    /// Last speed test of each drive, or why it failed.
    pub speeds: HashMap<String, Result<Speeds, String>>,
    /// The saved default last copied into the inputs.
    default_min: (u64, Unit),
}

fn folders() -> Vec<(&'static str, Icon, String)> {
    [
        ("Downloads", Icon::Download, Shell::FOLDERID_Downloads),
        ("Desktop", Icon::Monitor, Shell::FOLDERID_Desktop),
        ("Documents", Icon::FileText, Shell::FOLDERID_Documents),
        ("Videos", Icon::Film, Shell::FOLDERID_Videos),
        ("Pictures", Icon::Image, Shell::FOLDERID_Pictures),
    ]
    .into_iter()
    .filter_map(|(name, icon, id)| {
        let path = shell::known_folder(&id)?;
        Some((name, icon, path.to_string_lossy().into_owned()))
    })
    .collect()
}

impl DiskState {
    pub fn new(settings: Shared) -> Self {
        let drives = scanner::drives();
        let default_min = {
            let saved = settings.borrow();
            (saved.min_size, saved.unit)
        };
        // A folder given on the command line.
        let target = std::env::args().nth(1).filter(|a| a != startup::FLAG);
        Self {
            show_drives: target.is_none(),
            target: target
                .or_else(|| drives.first().map(|d| d.root.clone()))
                .unwrap_or_default(),
            min_size: default_min.0,
            unit: default_min.1,
            drives,
            status: Status::Empty,
            filter: String::new(),
            sort: Sort::Size,
            descending: true,
            rows: Vec::new(),
            scanned: PathBuf::new(),
            scanned_min: 0,
            scanned_type: None,
            settings,
            folders: folders(),
            health: None,
            health_reader: None,
            health_asked: None,
            drives_reader: None,
            drives_asked: None,
            folder_sizes: HashMap::new(),
            folder_reader: None,
            folder_watches: HashMap::new(),
            types_of: None,
            types: HashMap::new(),
            types_reader: None,
            testing: None,
            speeds: HashMap::new(),
            default_min,
        }
    }

    /// Picks up a default changed on the Settings page, without undoing edits made here.
    pub fn sync_defaults(&mut self) {
        let settings = self.settings.borrow();
        let saved = (settings.min_size, settings.unit);
        if saved != self.default_min {
            (self.min_size, self.unit) = saved;
            self.default_min = saved;
        }
    }

    pub fn start(&mut self, ctx: &egui::Context) {
        let mut target = self.target.trim().trim_matches('"').replace('/', "\\");
        if target.is_empty() {
            return;
        }
        // "C:" alone means the current folder on C:, not the drive.
        if target.ends_with(':') {
            target.push('\\');
        }
        let root = PathBuf::from(target);
        let min = self.min_size.saturating_mul(self.unit.bytes());
        self.drives = scanner::drives();
        self.show_drives = false;
        // A scan and a speed test would slow each other down.
        self.stop_test();
        self.folder_reader = None;
        self.types_reader = None;
        self.scanned = root.clone();
        self.scanned_min = min;
        self.scanned_type = None;
        self.rows.clear();
        let ignored = self.settings.borrow().ignored.clone();
        let ctx = ctx.clone();
        let worker = Worker::spawn(
            move || ctx.request_repaint(),
            move |cancel, send| {
                let result = scanner::scan(&root, min, &ignored, cancel, &|p| {
                    send(Message::Progress(p.clone()))
                });
                send(Message::Done(result));
            },
        );
        self.status = Status::Scanning {
            worker,
            progress: Progress::default(),
        };
    }

    /// Reads the disks again, keeping the old values on screen until the new ones arrive.
    pub fn read_health(&mut self, ctx: &egui::Context) {
        self.health_asked = Some(Instant::now());
        let ctx = ctx.clone();
        self.health_reader = Some(Worker::spawn(
            move || ctx.request_repaint(),
            |_, send| send(health::read()),
        ));
    }

    /// Off the UI thread, as a sleeping or disconnected drive can take seconds to answer.
    fn refresh_drives(&mut self, ctx: &egui::Context) {
        if let Some(reader) = &self.drives_reader {
            let Ok((drives, logs)) = reader.messages.try_recv() else {
                return;
            };
            for (letter, log) in logs {
                if let Some(disk) = self.health.as_mut().and_then(|h| h.get_mut(&letter)) {
                    disk.use_nvme_log(&log);
                }
            }
            self.drives_reader = None;
            if !drives
                .iter()
                .map(|d| &d.root)
                .eq(self.drives.iter().map(|d| &d.root))
            {
                self.health_asked = None;
            }
            self.drives = drives;
        }
        if self
            .drives_asked
            .is_none_or(|t| t.elapsed() >= DRIVES_EVERY)
        {
            self.drives_asked = Some(Instant::now());
            let disks = self.health.iter().flatten();
            let disks: Vec<_> = disks.map(|(letter, h)| (*letter, h.disk)).collect();
            let wake = ctx.clone();
            self.drives_reader = Some(Worker::spawn(
                move || wake.request_repaint(),
                move |_, send| {
                    let logs = disks.into_iter();
                    let logs =
                        logs.filter_map(|(letter, disk)| Some((letter, health::nvme_log(disk)?)));
                    send((scanner::drives(), logs.collect()));
                },
            ));
        }
        ctx.request_repaint_after(DRIVES_EVERY);
    }

    /// Adds up the user's own folders, and again when they change, while the drives page is open.
    fn refresh_folders(&mut self, ctx: &egui::Context) {
        // It would slow a speed test down.
        if self.testing.is_some() {
            return;
        }
        if let Some(reader) = &self.folder_reader {
            loop {
                match reader.messages.try_recv() {
                    Ok((folder, size, took, watch)) => {
                        self.folder_sizes.insert(folder, size);
                        // A large folder waits longer, to be read a tenth of the time at most.
                        let due = Instant::now() + FOLDER_EVERY.max(took * 9);
                        self.folder_watches.insert(folder, (due, watch));
                    }
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            self.folder_reader = None;
        }
        let now = Instant::now();
        let mut folders = Vec::new();
        for (i, (_, _, path)) in self.folders.iter().enumerate() {
            let due = self.folder_watches.get(&i).is_none_or(|(due, watch)| {
                *due <= now && watch.as_ref().is_none_or(Watch::changed)
            });
            if due {
                // Taken out, so a reading that is stopped halfway starts again.
                let watch = self.folder_watches.remove(&i).and_then(|(_, watch)| watch);
                folders.push((i, PathBuf::from(path), watch));
            }
        }
        if folders.is_empty() {
            return;
        }
        let ctx = ctx.clone();
        self.folder_reader = Some(Worker::spawn(
            move || ctx.request_repaint(),
            move |cancel, send| {
                for (i, folder, watch) in folders {
                    let started = Instant::now();
                    // Before the reading, or a change during it would be missed.
                    let watch = watch.or_else(|| Watch::new(&folder));
                    // No file is this large, so none are listed.
                    let report = scanner::scan(&folder, u64::MAX, &[], cancel, &|_| {});
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let size = report.ok().map(|r| r.progress.bytes);
                    // The watch of a folder that is gone would not see a new one at its place.
                    let watch = watch.filter(|_| size.is_some());
                    send((i, size, started.elapsed(), watch));
                }
            },
        ));
    }

    /// Collects the file types of a drive, and starts reading the chosen drive the first time.
    fn refresh_types(&mut self, ctx: &egui::Context) {
        let mut done = false;
        if let Some((root, worker, progress)) = &mut self.types_reader {
            for message in worker.messages.try_iter() {
                match message {
                    TypesMessage::Progress(p) => *progress = p,
                    TypesMessage::Done(types) => {
                        self.types.insert(root.clone(), (Instant::now(), types));
                        done = true;
                    }
                }
            }
        }
        if done {
            self.types_reader = None;
        }
        let Some(root) = &self.types_of else { return };
        // Unplugged.
        if !self.drives.iter().any(|d| d.root == *root) {
            self.types_of = self.drives.first().map(|d| d.root.clone());
            return;
        }
        let reading = self.types_reader.as_ref().is_some_and(|r| r.0 == *root);
        // It would slow a speed test down.
        if !reading && !self.types.contains_key(root) && self.testing.is_none() {
            self.read_types(root.clone(), ctx);
        }
    }

    /// Adds up the file types of a drive, keeping the old values until the new ones arrive.
    // shortcut: read once and then on request; following the change journal of the drive would
    // keep it up to date.
    pub fn read_types(&mut self, root: String, ctx: &egui::Context) {
        let ignored = self.settings.borrow().ignored.clone();
        let (ctx, path) = (ctx.clone(), PathBuf::from(&root));
        let worker = Worker::spawn(
            move || ctx.request_repaint(),
            move |cancel, send| {
                let types = scanner::scan_types(&path, &ignored, cancel, &|p| {
                    send(TypesMessage::Progress(p.clone()))
                });
                send(TypesMessage::Done(types.ok()));
            },
        );
        self.types_reader = Some((root, worker, Progress::default()));
    }

    /// Lists the largest files of one type, already found when they were added up.
    pub fn show_type(&mut self, index: usize) {
        let Some(root) = &self.types_of else { return };
        let Some((_, Some(types))) = self.types.get(root) else {
            return;
        };
        self.status = Status::Done(types[index].clone());
        self.scanned = PathBuf::from(root);
        self.scanned_type = Some(index);
        self.show_drives = false;
        self.refresh_rows();
    }

    /// Stops a running speed test. Half a result would look like a finished one, so it goes too.
    pub fn stop_test(&mut self) {
        if let Some((root, _)) = self.testing.take() {
            self.speeds.remove(&root);
        }
    }

    pub fn test_speed(&mut self, root: String, ctx: &egui::Context) {
        self.drives = scanner::drives();
        let free = self.drives.iter().find(|d| d.root == root);
        let free = free.map_or(0, |d| d.total - d.used);
        // Never fill the disk up.
        if free < 2 * speed::FILE_SIZE {
            let needed = format_bytes(2 * speed::FILE_SIZE);
            let error = format!("needs {needed} of free space");
            self.speeds.insert(root, Err(error));
            return;
        }
        let ctx = ctx.clone();
        // Without admin rights the top of the system drive cannot be written to.
        let temp = std::env::temp_dir();
        let folder = if temp.starts_with(&root) {
            temp
        } else {
            PathBuf::from(&root)
        };
        let worker = Worker::spawn(
            move || ctx.request_repaint(),
            move |cancel, send| {
                let result = speed::run(&folder, cancel, &|s| send(SpeedMessage::Progress(s)));
                send(SpeedMessage::Done(result));
            },
        );
        self.speeds.insert(root.clone(), Ok(Speeds::default()));
        self.folder_reader = None;
        self.types_reader = None;
        self.testing = Some((root, worker));
    }

    /// Keeps the drives page up to date, and collects finished speed tests.
    pub fn poll_drives(&mut self, ctx: &egui::Context) {
        // A test reads the health when it is done.
        if self.testing.is_none()
            && self
                .health_asked
                .is_none_or(|t| t.elapsed() >= HEALTH_EVERY)
        {
            self.read_health(ctx);
        }
        self.refresh_drives(ctx);
        self.refresh_folders(ctx);
        self.refresh_types(ctx);
        if let Some(reader) = &self.health_reader
            && let Ok(health) = reader.messages.try_recv()
        {
            self.health = Some(health);
        }
        let Some((root, worker)) = &self.testing else {
            return;
        };
        let mut done = false;
        for message in worker.messages.try_iter() {
            match message {
                SpeedMessage::Progress(speeds) => {
                    self.speeds.insert(root.clone(), Ok(speeds));
                }
                SpeedMessage::Done(result) => {
                    done = true;
                    if let Err(e) = result {
                        self.speeds.insert(root.clone(), Err(e.to_string()));
                    }
                }
            }
        }
        if done {
            self.testing = None;
            // The test warms the disk up.
            self.read_health(ctx);
        }
    }

    pub fn poll(&mut self) {
        let Status::Scanning { worker, progress } = &mut self.status else {
            return;
        };
        let mut done = None;
        for message in worker.messages.try_iter() {
            match message {
                Message::Progress(p) => *progress = p,
                Message::Done(result) => done = Some(result),
            }
        }
        let Some(result) = done else { return };
        self.status = match result {
            Ok(report) => Status::Done(report),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Status::Denied,
            Err(e) => Status::Failed(e.to_string()),
        };
        self.refresh_rows();
    }

    pub fn refresh_rows(&mut self) {
        let Status::Done(report) = &self.status else {
            return;
        };
        let files = &report.files;
        let needle = self.filter.to_lowercase();
        self.rows = (0..files.len())
            .filter(|&i| {
                needle.is_empty()
                    || files[i]
                        .path
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&needle)
            })
            .collect();
        match self.sort {
            Sort::Name => self
                .rows
                .sort_by_cached_key(|&i| files[i].name().to_lowercase()),
            Sort::Size => self.rows.sort_by_key(|&i| files[i].size),
            Sort::Modified => self.rows.sort_by_key(|&i| files[i].modified),
        }
        if self.descending {
            self.rows.reverse();
        }
    }

    /// Used bytes of the drive, only when a whole drive is the target.
    pub fn drive_used(&self, root: &Path) -> Option<u64> {
        let drive = self.drives.iter().find(|d| Path::new(&d.root) == root)?;
        Some(drive.used)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use super::super::model::FileInfo;
    use super::*;
    use crate::core::settings::Settings;

    #[test]
    fn a_drive_plugged_in_later_shows_up_and_its_health_is_read() {
        let mut state = DiskState::new(Rc::new(RefCell::new(Settings::default())));
        state.drives.clear();
        state.health_asked = Some(Instant::now());
        let ctx = egui::Context::default();
        let started = Instant::now();
        while state.drives.is_empty() {
            assert!(started.elapsed() < Duration::from_secs(20));
            state.poll_drives(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(state.health_asked.is_none());
    }

    #[test]
    fn folder_sizes_follow_the_files() {
        let root = std::env::temp_dir().join(format!("bytelens-sizes-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/a.bin"), [0; 300]).unwrap();
        let mut state = DiskState::new(Rc::new(RefCell::new(Settings::default())));
        let path = |p: &Path| p.to_string_lossy().into_owned();
        state.folders = vec![
            ("Test", Icon::Download, path(&root)),
            ("Missing", Icon::Download, path(&root.join("missing"))),
        ];
        let ctx = egui::Context::default();
        // One round, without the pause between two readings.
        let refresh = |state: &mut DiskState| {
            for (due, _) in state.folder_watches.values_mut() {
                *due = Instant::now();
            }
            state.refresh_folders(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        };
        let wait_for = |state: &mut DiskState, size| {
            let started = Instant::now();
            while state.folder_sizes != HashMap::from([(0, size), (1, None)]) {
                assert!(started.elapsed() < Duration::from_secs(20));
                refresh(state);
            }
        };
        wait_for(&mut state, Some(300));

        // Left alone, it is not read again. Windows may still report the files written above.
        let started = Instant::now();
        let mut quiet = 0;
        while quiet < 40 {
            assert!(started.elapsed() < Duration::from_secs(20));
            refresh(&mut state);
            let waiting = state.folder_watches.contains_key(&0);
            quiet = if waiting { quiet + 1 } else { 0 };
        }

        std::fs::write(root.join("b.bin"), [0; 50]).unwrap();
        wait_for(&mut state, Some(350));
        std::fs::write(root.join("sub/a.bin"), [0; 700]).unwrap();
        wait_for(&mut state, Some(750));
        std::fs::remove_dir_all(&root).unwrap();
        wait_for(&mut state, None);
        std::fs::create_dir_all(&root).unwrap();
        wait_for(&mut state, Some(0));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn file_types_of_a_drive_are_read_and_listed() {
        let root = std::env::temp_dir().join(format!("bytelens-drive-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.mp4"), [0; 30]).unwrap();
        std::fs::write(root.join("b.mp4"), [0; 40]).unwrap();
        std::fs::write(root.join("c.txt"), [0; 50]).unwrap();
        let name = root.to_string_lossy().into_owned();
        let mut state = DiskState::new(Rc::new(RefCell::new(Settings::default())));
        state.drives = vec![Drive {
            root: name.clone(),
            used: 0,
            total: 0,
        }];
        let ctx = egui::Context::default();
        // A drive that is gone gives way to the first one.
        state.types_of = Some("?:\\".into());
        let started = Instant::now();
        while !state.types.contains_key(&name) || state.types_reader.is_some() {
            assert!(started.elapsed() < Duration::from_secs(20));
            state.refresh_types(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        state.show_type(0);
        let Status::Done(report) = &state.status else {
            panic!("no results");
        };
        let sizes: Vec<_> = report.files.iter().map(|f| f.size).collect();
        assert_eq!((sizes, report.progress.bytes), (vec![40, 30], 70));
        assert_eq!((state.rows.len(), state.show_drives), (2, false));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_scan_stops_a_speed_test_and_drops_its_half_result() {
        let mut state = DiskState::new(Rc::new(RefCell::new(Settings::default())));
        let half = || Ok(Speeds::default());
        state.speeds = HashMap::from([("C:\\".into(), half()), ("D:\\".into(), half())]);
        state.testing = Some(("C:\\".into(), Worker::spawn(|| {}, |_, _| {})));
        let missing = std::env::temp_dir().join("bytelens-no-such-folder");
        state.target = missing.to_string_lossy().into_owned();
        state.start(&egui::Context::default());
        assert!(state.testing.is_none());
        // The finished result of the other drive stays.
        assert_eq!(state.speeds.keys().collect::<Vec<_>>(), ["D:\\"]);
    }

    #[test]
    fn rows_are_filtered_and_sorted() {
        let file = |path: &str, size, modified| FileInfo {
            path: path.into(),
            size,
            modified,
        };
        let mut state = DiskState::new(Rc::new(RefCell::new(Settings::default())));
        state.status = Status::Done(Report {
            files: vec![
                file(r"C:\x\b.iso", 30, 1),
                file(r"C:\x\A.iso", 20, 3),
                file(r"C:\y\c.zip", 10, 2),
            ],
            large: 60,
            progress: Progress::default(),
            elapsed: Duration::ZERO,
            cancelled: false,
        });
        let mut rows = |sort, descending, filter: &str| {
            (state.sort, state.descending, state.filter) = (sort, descending, filter.to_owned());
            state.refresh_rows();
            state.rows.clone()
        };
        assert_eq!(rows(Sort::Size, true, ""), [0, 1, 2]);
        assert_eq!(rows(Sort::Name, false, ""), [1, 0, 2]);
        assert_eq!(rows(Sort::Modified, true, "X\\"), [1, 0]);
    }
}
