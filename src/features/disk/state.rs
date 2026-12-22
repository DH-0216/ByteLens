//! Scan status, results, sort order.

use std::path::{Path, PathBuf};

use eframe::egui;

use super::model::FileInfo;
use super::scanner::{self, Drive, Progress, Report};
use crate::core::format::format_count;
use crate::core::settings::{Shared, Unit};
use crate::core::worker::Worker;

pub enum Message {
    Progress(Progress),
    Done(std::io::Result<Report>),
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
    pub notice: Option<String>,
    pub settings: Shared,
    /// The saved default last copied into the inputs.
    default_min: (u64, Unit),
}

impl DiskState {
    pub fn new(settings: Shared) -> Self {
        let drives = scanner::drives();
        let default_min = {
            let saved = settings.borrow();
            (saved.min_size, saved.unit)
        };
        Self {
            target: drives.first().map(|d| d.root.clone()).unwrap_or_default(),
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
            notice: None,
            settings,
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
        let mut target = self.target.trim().trim_matches('"').to_owned();
        if target.is_empty() {
            return;
        }
        // "C:" alone means the current folder on C:, not the drive.
        if target.ends_with(':') {
            target.push('\\');
        }
        let root = PathBuf::from(target);
        let min = self.min_size.saturating_mul(self.unit.bytes());
        self.scanned = root.clone();
        self.scanned_min = min;
        self.notice = None;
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

    /// Writes the visible rows to a new file in Downloads and reports where.
    pub fn export(&mut self) {
        let Status::Done(report) = &self.status else {
            return;
        };
        let rows: Vec<&FileInfo> = self.rows.iter().map(|&i| &report.files[i]).collect();
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let folder = std::env::var_os("USERPROFILE").map(|home| Path::new(&home).join("Downloads"));
        let Some(folder) = folder else {
            self.notice = Some("Export failed: no Downloads folder found".to_owned());
            return;
        };
        let path = folder.join(format!("bytelens-scan-{seconds}.csv"));
        self.notice = Some(match scanner::export_csv(&path, &rows) {
            Ok(()) => format!(
                "Exported {} files to {}",
                format_count(rows.len() as u64),
                path.display()
            ),
            Err(e) => format!("Export failed: {e}"),
        });
    }
}
