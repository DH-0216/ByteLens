//! egui drawing for the disk page.

use eframe::egui::{
    self, Align, Atoms, Button, Layout, RichText, ScrollArea, TextEdit, Ui, WidgetInfo,
};

use super::health::{self, Health};
use super::scanner::{self, Progress, Report};
use super::speed::{Speeds, TESTS};
use super::state::{DiskState, Sort, Status};
use crate::core::format::{format_bytes, format_count, format_file_time};
use crate::core::shell;
use crate::ui::theme;
use crate::ui::widgets::banner::banner;
use crate::ui::widgets::data_table::cell;
use crate::ui::widgets::icon::{self, Icon};
use crate::ui::widgets::search::search;
use crate::ui::widgets::size_bar::size_bar;
use crate::ui::widgets::stat_card::{card, stat_card};
use crate::ui::widgets::unit_picker::{size_input, unit_picker};

/// Files this large are highlighted in amber.
const HUGE: u64 = 10 << 30;

/// The filter box in the page header.
pub fn filter(state: &mut DiskState, ui: &mut Ui) {
    if search(ui, &mut state.filter, "Filter files or paths...") {
        state.refresh_rows();
    }
}

pub fn page(state: &mut DiskState, ui: &mut Ui) {
    state.sync_defaults();
    state.poll();

    if state.show_drives {
        drives(state, ui);
        return;
    }

    if let Status::Done(report) = &state.status
        && report.progress.skipped > 0
    {
        let text = format!(
            "{} folders or files could not be read, so totals are incomplete.",
            format_count(report.progress.skipped)
        );
        banner(ui, &text);
        ui.add_space(8.0);
    }

    toolbar(state, ui);
    ui.add_space(8.0);

    match &state.status {
        Status::Empty => message(
            ui,
            "Find your largest files",
            "Choose a drive or folder and a minimum size, then press Scan.",
        ),
        Status::Scanning { progress, .. } => scanning(state, progress, ui),
        Status::Done(_) => results(state, ui),
        Status::Denied => message(ui, "Access denied", "Windows refused to list this folder."),
        Status::Failed(error) => message(ui, "Could not scan that folder", error),
    }
}

/// Every drive with its space, health and speed. The first view of the page.
fn drives(state: &mut DiskState, ui: &mut Ui) {
    state.poll_drives(ui.ctx());
    let p = theme::palette(ui.visuals().dark_mode);
    let (mut scan, mut test, mut cancel) = (None, None, false);
    ScrollArea::vertical().show(ui, |ui| {
        card(ui).show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 32.0;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let title = RichText::new("Scan large files").size(18.0);
                    ui.label(title.variation("wght", 600.0).color(p.on_surface));
                    ui.label("Find the largest files on a drive or in a folder.");
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let text = RichText::new("Open").color(p.background);
                    if ui.add(Button::new(text).fill(p.primary)).clicked() {
                        state.show_drives = false;
                    }
                });
            });
        });
        ui.add_space(16.0);
        let title = RichText::new("Your drives").size(18.0);
        ui.label(title.variation("wght", 600.0).color(p.on_surface));
        ui.label("Check drive health, test speed, or scan a whole drive.");
        ui.add_space(8.0);
        for drive in &state.drives {
            let health = state.health.as_ref();
            let disk = health.and_then(|h| h.get(&drive.root.chars().next()?));
            card(ui).show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 32.0;
                ui.horizontal(|ui| {
                    ui.label(&drive.root);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(format!("Scan {}", drive.root)).clicked() {
                            scan = Some(drive.root.clone());
                        }
                        match &state.testing {
                            Some((root, _)) if *root == drive.root => {
                                cancel = ui.button("Cancel test").clicked();
                                ui.add(egui::Spinner::new().size(18.0));
                            }
                            other => {
                                let button = Button::new("Test speed");
                                let response = ui.add_enabled(other.is_none(), button);
                                let note = "Takes up to a minute. Writes up to 9 GB in total to \
                                            a temporary 1 GB file, then deletes it.";
                                if response.on_hover_text(note).clicked() {
                                    test = Some(drive.root.clone());
                                }
                            }
                        }
                        if let Some(disk) = disk {
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(&disk.model).truncate());
                            });
                        }
                    });
                });
                ui.add_space(4.0);
                let fraction = drive.used as f32 / drive.total.max(1) as f32;
                size_bar(ui, ui.available_width(), fraction, p.primary);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (used, total) = (format_bytes(drive.used), format_bytes(drive.total));
                    ui.label(format!("{used} used of {total}"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(format!("{} free", format_bytes(drive.total - drive.used)));
                    });
                });
                ui.add_space(8.0);
                if health.is_none() {
                    ui.small("Reading disk health...");
                }
                if let Some(disk) = disk {
                    disk_facts(ui, disk);
                }
                match state.speeds.get(&drive.root) {
                    Some(Ok(speeds)) => speed_table(ui, &drive.root, speeds),
                    Some(Err(error)) => {
                        ui.colored_label(p.error, format!("Speed test failed: {error}"));
                    }
                    None => {}
                }
            });
            ui.add_space(8.0);
        }
    });
    if cancel && let Some((root, _)) = state.testing.take() {
        state.speeds.remove(&root);
    }
    if let Some(root) = test {
        state.test_speed(root, ui.ctx());
    }
    if let Some(root) = scan {
        state.target = root;
        state.start(ui.ctx());
    }
}

fn disk_facts(ui: &mut Ui, disk: &Health) {
    let p = theme::palette(ui.visuals().dark_mode);
    let (status, color) = match disk.status {
        health::Status::Healthy => ("Healthy", p.on_surface),
        health::Status::Warning => ("Warning", p.tertiary),
        health::Status::Failing => ("Failing, back up now", p.error),
        health::Status::Unknown => ("Not reported", p.on_surface_variant),
    };
    let status = match disk.life {
        Some(life) if disk.status == health::Status::Healthy => format!("{life}%"),
        Some(life) => format!("{status} ({life}%)"),
        None => status.to_owned(),
    };
    let gap = 32.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        fact(ui, "Health", &status, color);
        if let Some(degrees) = disk.temperature {
            fact(ui, "Temperature", &format!("{degrees} °C"), p.on_surface);
        }
        if let Some(hours) = disk.hours {
            let hours = format!("{} hours", format_count(hours));
            fact(ui, "Powered on", &hours, p.on_surface);
        }
        if !disk.kind.is_empty() {
            fact(ui, "Type", &disk.kind, p.on_surface);
        }
    });
    // A row of its own, so everything fits in the smallest window.
    if let Some(details) = &disk.details {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let mut show = |label, value: Option<String>| {
                if let Some(value) = value {
                    fact(ui, label, &value, p.on_surface);
                }
            };
            show("Total read", details.read.map(format_bytes));
            show("Total written", details.written.map(format_bytes));
            show("Power cycles", details.power_cycles.map(format_count));
            show(
                "Unsafe shutdowns",
                details.unsafe_shutdowns.map(format_count),
            );
            show("Spare blocks", details.spare.map(|s| format!("{s}%")));
            show("Data errors", details.errors.map(format_count));
        });
    }
}

/// In MB of 1,000,000 bytes, like CrystalDiskMark and the box of an SSD.
fn speed_table(ui: &mut Ui, root: &str, speeds: &Speeds) {
    let p = theme::palette(ui.visuals().dark_mode);
    let small = |text: &str| RichText::new(text).small().color(p.on_surface_variant);
    ui.add_space(8.0);
    egui::Grid::new(("speeds", root))
        .spacing([32.0, 4.0])
        .min_row_height(20.0)
        .show(ui, |ui| {
            for heading in [
                "Speed test",
                "Read MB/s",
                "Write MB/s",
                "CrystalDiskMark name",
            ] {
                ui.label(small(heading));
            }
            ui.end_row();
            for (test, speed) in TESTS.iter().zip(speeds) {
                ui.label(test.name);
                for rate in speed {
                    let rate = rate.map_or("-".to_owned(), |r| format!("{:.1}", r as f64 / 1e6));
                    ui.monospace(format!("{rate:>8}"));
                }
                ui.label(small(test.code));
                ui.end_row();
            }
        });
}

/// A small label with its value below.
fn fact(ui: &mut Ui, label: &str, value: &str, color: egui::Color32) {
    let p = theme::palette(ui.visuals().dark_mode);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(label).small().color(p.on_surface_variant));
        ui.label(RichText::new(value).color(color));
    });
}

fn message(ui: &mut Ui, title: &str, body: &str) {
    ui.add_space(64.0);
    ui.vertical_centered(|ui| {
        card(ui).inner_margin(32).show(ui, |ui| {
            ui.set_width(440.0);
            ui.vertical_centered(|ui| {
                let title = RichText::new(title).size(18.0);
                ui.label(title.variation("wght", 600.0));
                ui.label(body);
            });
        });
    });
    ui.add_space(8.0);
}

fn toolbar(state: &mut DiskState, ui: &mut Ui) {
    let scanning = matches!(state.status, Status::Scanning { .. });
    let mut start = false;
    let mut cancel = false;

    card(ui).inner_margin(12).show(ui, |ui| {
        ui.spacing_mut().interact_size.y = 32.0;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!scanning, |ui| {
                let label = ui.label("Target");
                let edit = TextEdit::singleline(&mut state.target)
                    .desired_width(220.0)
                    .font(egui::TextStyle::Monospace);
                let response = ui.add(edit).labelled_by(label.id);
                start |= response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let menu = ui.menu_button("Drives", |ui| {
                    for drive in &state.drives {
                        let text = format!("{}  {} used", drive.root, format_bytes(drive.used));
                        if ui.button(text).clicked() {
                            state.target = drive.root.clone();
                        }
                    }
                });
                // Re-read on opening, so a drive plugged in later shows up.
                if menu.response.clicked() {
                    state.drives = scanner::drives();
                }

                ui.add_space(8.0);
                let label = ui.label("Minimum size");
                size_input(ui, &mut state.min_size, Some(label.id));
                unit_picker(ui, "unit", &mut state.unit);
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let p = theme::palette(ui.visuals().dark_mode);
                if scanning {
                    cancel = ui.button("Cancel").clicked();
                    ui.add(egui::Spinner::new().size(18.0));
                } else {
                    let text = RichText::new("Scan").color(p.background);
                    start |= ui.add(Button::new(text).fill(p.primary)).clicked();
                    if ui.button("Back to drives").clicked() {
                        state.show_drives = true;
                        state.read_health(ui.ctx());
                    }
                }
            });
        });
    });

    if cancel && let Status::Scanning { worker, .. } = &state.status {
        worker.cancel();
    }
    if start {
        state.start(ui.ctx());
    }
}

fn scanning(state: &DiskState, progress: &Progress, ui: &mut Ui) {
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(format!(
            "Scanning... {} files checked ({})",
            format_count(progress.files),
            format_bytes(progress.bytes)
        ));
        // A percentage is only honest when the total is known: a whole drive.
        if let Some(used) = state.drive_used(&state.scanned).filter(|&u| u > 0) {
            let fraction = (progress.bytes as f32 / used as f32).min(0.99);
            // The default fill is the selection tint, too faint to see in dark mode.
            let fill = theme::palette(ui.visuals().dark_mode).amber;
            ui.add(egui::ProgressBar::new(fraction).fill(fill));
            ui.small(format!("{:.0}%", fraction * 100.0));
        }
        let current = format!("Inspecting: {}", progress.current.display());
        ui.add(egui::Label::new(RichText::new(current).monospace().small()).truncate());
    });
}

fn results(state: &mut DiskState, ui: &mut Ui) {
    let Status::Done(report) = &state.status else {
        return;
    };
    cards(state, report, ui);
    ui.add_space(8.0);

    let outcome = if report.cancelled {
        "Scan cancelled, results are partial"
    } else {
        "Scan complete"
    };
    let line = format!(
        "{outcome}: {} files checked in {}",
        format_count(report.progress.files),
        state.scanned.display()
    );
    ui.add(egui::Label::new(RichText::new(line).monospace().small()).truncate());
    if !state.settings.borrow().ignored.is_empty() {
        ui.small("Folders listed in Settings are left out of scans.");
    }
    ui.add_space(8.0);

    let mut sort_by = None;
    table(state, report, &mut sort_by, ui);
    if let Some(sort) = sort_by {
        state.descending = if state.sort == sort {
            !state.descending
        } else {
            sort != Sort::Name
        };
        state.sort = sort;
        state.refresh_rows();
    }
}

fn cards(state: &DiskState, report: &Report, ui: &mut Ui) {
    let p = theme::palette(ui.visuals().dark_mode);
    let large = report.large;
    let share = 100.0 * large as f64 / report.progress.bytes.max(1) as f64;
    ui.columns(4, |columns| {
        stat_card(
            &mut columns[0],
            "Total scanned",
            &format_bytes(report.progress.bytes),
            &format!("{} files checked", format_count(report.progress.files)),
            None,
        );
        stat_card(
            &mut columns[1],
            "Large files found",
            &format_count(report.files.len() as u64),
            &format!("{} and above", format_bytes(state.scanned_min)),
            None,
        );
        stat_card(
            &mut columns[2],
            "Space used by large files",
            &format_bytes(large),
            &format!("{share:.1}% of scanned"),
            Some(p.secondary),
        );
        stat_card(
            &mut columns[3],
            "Scan time",
            &format!("{:.1} s", report.elapsed.as_secs_f32()),
            "Read-only",
            None,
        );
    });
}

fn table(state: &DiskState, report: &Report, sort_by: &mut Option<Sort>, ui: &mut Ui) {
    const ROW: f32 = 32.0;
    const SIZE: f32 = 80.0;
    const BAR: f32 = 80.0;
    const MODIFIED: f32 = 124.0;
    const KIND: f32 = 96.0;
    const OPEN: f32 = 72.0;

    let p = theme::palette(ui.visuals().dark_mode);
    let largest = report.files.first().map_or(1, |f| f.size.max(1));
    card(ui).inner_margin(12).show(ui, |ui| {
        // 6 gaps between 7 columns, plus room for the scroll bar.
        let gap = ui.spacing().item_spacing.x;
        let fixed = SIZE + BAR + MODIFIED + KIND + OPEN + 6.0 * gap + 16.0;
        let flexible = (ui.available_width() - fixed).max(160.0);
        let (name_width, path_width) = (flexible * 0.4, flexible * 0.6);

        ui.horizontal(|ui| {
            let mut header = |ui: &mut Ui, width, text: &str, sort: Option<Sort>| {
                cell(ui, width, ROW, |ui| {
                    let Some(sort) = sort else {
                        ui.label(RichText::new(text).small().color(p.on_surface_variant));
                        return;
                    };
                    let sorted = state.sort == sort;
                    let color = if sorted {
                        p.secondary
                    } else {
                        p.on_surface_variant
                    };
                    let mut atoms = Atoms::new(RichText::new(text).small().color(color));
                    if sorted {
                        let arrow = if state.descending {
                            Icon::ArrowDown
                        } else {
                            Icon::ArrowUp
                        };
                        let arrow = RichText::new(arrow.unicode()).font(icon::font(12.0));
                        atoms.push_right(arrow.color(color));
                    }
                    let response = ui.add(Button::new(atoms).frame(false));
                    if sorted {
                        // The arrow is a font character a screen reader cannot name.
                        let order = if state.descending {
                            "descending"
                        } else {
                            "ascending"
                        };
                        let label = format!("{text}, sorted {order}");
                        response.widget_info(|| {
                            WidgetInfo::labeled(egui::Role::Button, true, label.clone())
                        });
                    }
                    if response.clicked() {
                        *sort_by = Some(sort);
                    }
                });
            };
            header(ui, name_width, "File name", Some(Sort::Name));
            header(ui, path_width, "Full path", None);
            header(ui, SIZE, "Size", Some(Sort::Size));
            header(ui, BAR, "", None);
            header(ui, MODIFIED, "Last modified", Some(Sort::Modified));
            header(ui, KIND, "Type", None);
            header(ui, OPEN, "Folder", None);
        });
        ui.separator();

        if state.rows.is_empty() {
            ui.label("No files match. Lower the minimum size or clear the filter.");
            return;
        }
        ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            ROW,
            state.rows.len(),
            |ui, visible| {
                for &index in &state.rows[visible] {
                    let file = &report.files[index];
                    let color = if file.size >= HUGE {
                        p.amber
                    } else {
                        p.primary
                    };
                    ui.push_id(index, |ui| {
                        ui.horizontal(|ui| {
                            cell(ui, name_width, ROW, |ui| {
                                ui.add(egui::Label::new(file.name()).truncate());
                            });
                            cell(ui, path_width, ROW, |ui| {
                                let path = RichText::new(file.path.to_string_lossy())
                                    .monospace()
                                    .small()
                                    .color(p.on_surface_variant);
                                ui.add(egui::Label::new(path).truncate());
                            });
                            cell(ui, SIZE, ROW, |ui| {
                                ui.monospace(format_bytes(file.size));
                            });
                            cell(ui, BAR, ROW, |ui| {
                                size_bar(ui, BAR, file.size as f32 / largest as f32, color);
                            });
                            cell(ui, MODIFIED, ROW, |ui| {
                                let date = format_file_time(file.modified);
                                ui.label(RichText::new(date).monospace().small());
                            });
                            cell(ui, KIND, ROW, |ui| {
                                ui.small(file.kind());
                            });
                            cell(ui, OPEN, ROW, |ui| {
                                if ui
                                    .small_button("Show")
                                    .on_hover_text("Show in folder")
                                    .clicked()
                                {
                                    show_in_folder(&file.path);
                                }
                            });
                        });
                    });
                }
            },
        );
    });
}

fn show_in_folder(path: &std::path::Path) {
    use std::os::windows::process::CommandExt;

    // Explorer parses its own command line, so the quotes must be passed through untouched.
    // Windows file names cannot contain quotes.
    let argument = format!("/select,\"{}\"", path.display());
    let _ = shell::explorer().raw_arg(argument).spawn();
}
