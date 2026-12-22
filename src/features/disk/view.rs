//! egui drawing for the disk page.

use eframe::egui::{
    self, Align, Button, Layout, RichText, ScrollArea, TextEdit, Ui, ViewportCommand,
};

use super::scanner::{self, Progress, Report};
use super::state::{DiskState, Sort, Status};
use crate::core::admin;
use crate::core::format::{format_bytes, format_count, format_file_time};
use crate::ui::theme;
use crate::ui::widgets::banner::banner;
use crate::ui::widgets::data_table::cell;
use crate::ui::widgets::search::search;
use crate::ui::widgets::size_bar::size_bar;
use crate::ui::widgets::stat_card::{card, stat_card};
use crate::ui::widgets::unit_picker::unit_picker;

/// Files this large are highlighted in the warning color.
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
    let is_admin = admin::is_admin();

    if let Status::Done(report) = &state.status
        && report.progress.skipped > 0
    {
        let mut text = format!(
            "{} folders or files could not be read, so totals are incomplete.",
            format_count(report.progress.skipped)
        );
        if !is_admin {
            text.push_str(" Run as administrator to scan more.");
        }
        if banner(ui, &text, (!is_admin).then_some("Restart as admin")) {
            restart(ui, &state.scanned);
        }
        ui.add_space(8.0);
    }

    toolbar(state, ui);
    ui.add_space(8.0);

    match &state.status {
        Status::Empty => message(
            ui,
            "Choose a folder to start",
            "Pick a drive above or type a folder path to see where your disk space goes. \
             ByteLens is read-only and never modifies or deletes files.",
        ),
        Status::Scanning { progress, .. } => scanning(state, progress, ui),
        Status::Done(_) => results(state, ui),
        Status::Denied if !is_admin => {
            message(
                ui,
                "Administrator permission needed",
                "Windows does not let a standard account read this folder. Restart ByteLens \
                 as administrator to inspect it. Every scan stays read-only.",
            );
            ui.vertical_centered(|ui| {
                if ui.button("Restart as admin").clicked() {
                    restart(ui, &state.scanned);
                }
            });
        }
        Status::Denied => message(ui, "Access denied", "Windows refused to list this folder."),
        Status::Failed(error) => message(ui, "Could not scan that folder", error),
    }
}

fn restart(ui: &Ui, folder: &std::path::Path) {
    if admin::restart_as_admin(folder) {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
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
    let mut export = false;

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
                ui.add(egui::DragValue::new(&mut state.min_size).range(0..=1_000_000))
                    .labelled_by(label.id);
                unit_picker(ui, "unit", &mut state.unit);
            });

            let p = theme::palette(ui.visuals().dark_mode);
            if scanning {
                ui.add(egui::Spinner::new());
                cancel = ui.button("Cancel").clicked();
            } else {
                let text = RichText::new("Scan").color(p.background);
                start |= ui.add(Button::new(text).fill(p.primary)).clicked();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_export = matches!(state.status, Status::Done(_)) && !state.rows.is_empty();
                export = ui
                    .add_enabled(can_export, Button::new("Export to CSV"))
                    .clicked();
            });
        });
    });

    if cancel && let Status::Scanning { worker, .. } = &state.status {
        worker.cancel();
    }
    if start {
        state.start(ui.ctx());
    }
    if export {
        state.export();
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
            ui.add(egui::ProgressBar::new(fraction).show_percentage());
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
    let line = state.notice.clone().unwrap_or_else(|| {
        format!(
            "{outcome}: {} files checked in {}",
            format_count(report.progress.files),
            state.scanned.display()
        )
    });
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
            Some(p.tertiary),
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
    const OPEN: f32 = 56.0;

    let p = theme::palette(ui.visuals().dark_mode);
    let largest = report.files.first().map_or(1, |f| f.size.max(1));
    card(ui).inner_margin(12).show(ui, |ui| {
        // 6 gaps between 7 columns, plus room for the scroll bar.
        let gap = ui.spacing().item_spacing.x;
        let fixed = SIZE + BAR + MODIFIED + KIND + OPEN + 6.0 * gap + 16.0;
        let flexible = (ui.available_width() - fixed).max(240.0);
        let (name_width, path_width) = (flexible * 0.4, flexible * 0.6);

        ui.horizontal(|ui| {
            let mut header = |ui: &mut Ui, width, text: &str, sort: Option<Sort>| {
                cell(ui, width, ROW, |ui| {
                    let Some(sort) = sort else {
                        ui.label(RichText::new(text).small().color(p.on_surface_variant));
                        return;
                    };
                    let (mut text, mut color) = (text.to_owned(), p.on_surface_variant);
                    if state.sort == sort {
                        text.push_str(if state.descending { " ↓" } else { " ↑" });
                        color = p.primary;
                    }
                    let button = Button::new(RichText::new(text).small().color(color));
                    if ui.add(button.frame(false)).clicked() {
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
                        p.tertiary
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
    // Full path: a bare name would run an explorer.exe placed next to ByteLens first.
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let _ = std::process::Command::new(std::path::Path::new(&windows).join("explorer.exe"))
        .raw_arg(argument)
        .spawn();
}
