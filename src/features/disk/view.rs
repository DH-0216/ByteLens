//! egui drawing for the disk page.

use eframe::egui::{
    self, Align, Atoms, Button, Color32, Layout, RichText, ScrollArea, Stroke, TextEdit, Ui,
    WidgetInfo, collapsing_header::CollapsingState,
};

use super::health::{self, Health};
use super::scanner::{self, Drive, Progress, Report};
use super::speed::{Speeds, TESTS};
use super::state::{DiskState, Sort, Status};
use crate::core::format::{format_bytes, format_count, format_file_time};
use crate::core::shell;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::banner::banner;
use crate::ui::widgets::data_table::cell;
use crate::ui::widgets::icon::{self, Icon};
use crate::ui::widgets::ring::ring;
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
    let mut action = None;
    ScrollArea::vertical().show(ui, |ui| {
        let title = RichText::new("Your drives").size(18.0);
        ui.label(title.variation("wght", 600.0).color(p.on_surface));
        ui.label("Check drive health, test speed, or scan a whole drive.");
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.x = 16.0;
        for pair in state.drives.chunks(2) {
            ui.columns(2, |columns| {
                for (ui, drive) in columns.iter_mut().zip(pair) {
                    if let Some(clicked) = drive_card(state, drive, ui) {
                        action = Some(clicked);
                    }
                }
            });
            ui.add_space(8.0);
        }
        if scan_card(ui) {
            state.show_drives = false;
        }
    });
    match action {
        Some(Action::Scan(root)) => {
            state.target = root;
            state.start(ui.ctx());
        }
        Some(Action::Test(root)) => state.test_speed(root, ui.ctx()),
        Some(Action::Cancel) => {
            if let Some((root, _)) = state.testing.take() {
                state.speeds.remove(&root);
            }
        }
        None => {}
    }
}

/// The way to the large file scan. Returns true when it is opened.
fn scan_card(ui: &mut Ui) -> bool {
    let p = theme::palette(ui.visuals().dark_mode);
    let row = card(ui).stroke(Stroke::NONE).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.horizontal(|ui| {
            icon_tile(ui, Icon::FileSearch);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let title = RichText::new("Custom scan").size(16.0);
                ui.label(title.variation("wght", 600.0).color(p.on_surface));
                let text = RichText::new("Choose a folder and a minimum file size.");
                ui.label(text.small().color(p.on_surface_variant));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = RichText::new("Open").variation("wght", 600.0);
                let button = Button::new(text.color(p.on_surface)).fill(p.container_high);
                ui.add(button.min_size(egui::vec2(0.0, 38.0))).clicked()
            })
            .inner
        })
        .inner
    });
    row.inner
}

fn icon_tile(ui: &mut Ui, icon: Icon) {
    let p = theme::palette(ui.visuals().dark_mode);
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(40.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 8, p.container_high);
    icon::paint(ui.painter(), rect.center(), 20.0, icon, p.on_surface);
}

/// What was clicked on a drive card, with the root of its drive.
enum Action {
    Scan(String),
    Test(String),
    Cancel,
}

/// One drive: its space on the left, what the disk reports on the right.
fn drive_card(state: &DiskState, drive: &Drive, ui: &mut Ui) -> Option<Action> {
    let p = theme::palette(ui.visuals().dark_mode);
    let health = state.health.as_ref();
    let disk = health.and_then(|h| h.get(&drive.root.chars().next()?));
    let mut action = None;
    card(ui).stroke(Stroke::NONE).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.x = 12.0;
        drive_heading(ui, drive, disk);
        ui.separator();
        ui.add_space(4.0);

        let width = ui.available_width();
        // Five rows of details, the most a disk has. Fixed, so nothing moves when they arrive.
        let size = egui::vec2(width, 220.0);
        let (body, _) = ui.allocate_exact_size(size, egui::Sense::hover());

        // As wide as the button below, so the ring is centered over it.
        let half = (width - ui.spacing().item_spacing.x) / 2.0;
        let builder = egui::UiBuilder::new()
            .id_salt("space")
            .max_rect(body.with_max_x(body.left() + half))
            .layout(Layout::top_down(Align::Center));
        // A smaller ring in the smallest window leaves room for the details.
        let circle = if width >= 440.0 { 140.0 } else { 88.0 };
        drive_space(&mut ui.new_child(builder), drive, disk, circle);

        // On the right, never narrower than their text.
        let details = (width * 0.47).max(191.0);
        let builder = egui::UiBuilder::new()
            .id_salt("details")
            .max_rect(body.with_min_x(body.right() - details));
        let right = &mut ui.new_child(builder);
        if let Some(disk) = disk {
            drive_facts(right, &drive.root, &facts(disk, p));
        } else if health.is_none() {
            right.small("Reading disk health...");
        } else {
            right.small("Windows has no health details for this drive.");
        }

        let speeds = state.speeds.get(&drive.root);
        let id = ui.make_persistent_id(("speed results", &drive.root));
        let mut results = CollapsingState::load_with_default_open(ui.ctx(), id, false);

        ui.add_space(8.0);
        ui.columns(2, |columns| {
            let ui = &mut columns[0];
            let size = egui::vec2(ui.available_width(), 38.0);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if let Some(Ok(_)) = speeds {
                    results_arrow(ui, &mut results);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    action = test_button(state, &drive.root, ui);
                });
            });
            let label = RichText::new(format!("Scan {}", drive.root)).color(p.background);
            if wide_button(&mut columns[1], label, p.primary, true).clicked() {
                action = Some(Action::Scan(drive.root.clone()));
            }
        });

        // Below the buttons, so "Cancel" stays where "Test speed" was clicked.
        match speeds {
            Some(Ok(speeds)) => {
                results.show_body_unindented(ui, |ui| speed_table(ui, &drive.root, speeds));
            }
            Some(Err(error)) => {
                ui.colored_label(p.error, format!("Speed test failed: {error}"));
            }
            None => {}
        }
    });
    action
}

fn drive_heading(ui: &mut Ui, drive: &Drive, disk: Option<&Health>) {
    let p = theme::palette(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        icon_tile(ui, Icon::HardDrive);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let root = RichText::new(&drive.root).size(18.0);
            ui.label(root.variation("wght", 700.0).color(p.on_surface));
            if let Some(disk) = disk {
                // Windows puts the type in front of some models, where it is shown already.
                let model = disk.model.strip_prefix("NVMe ").unwrap_or(&disk.model);
                let text = [&disk.kind, model].into_iter().filter(|t| !t.is_empty());
                let text = text.collect::<Vec<_>>().join(", ");
                let text = RichText::new(text).small().color(p.on_surface_variant);
                ui.add(egui::Label::new(text).truncate());
            }
        });
    });
}

/// The ring with the free space, the numbers behind it, and a warning if there is one.
fn drive_space(ui: &mut Ui, drive: &Drive, disk: Option<&Health>, circle: f32) {
    let p = theme::palette(ui.visuals().dark_mode);
    let free = drive.total - drive.used;
    // Windows Explorer turns its bar red at the same point.
    let full = free < drive.total / 10;
    let fraction = drive.used as f32 / drive.total.max(1) as f32;
    let failing = disk.is_some_and(|d| d.status == health::Status::Failing);
    let color = if full || failing { p.full } else { p.roomy };
    ui.spacing_mut().item_spacing.y = 4.0;
    ring(ui, circle, fraction, color, &format_bytes(free), "free");
    let (used, total) = (format_bytes(drive.used), format_bytes(drive.total));
    let text = RichText::new(format!("{used} used\nof {total}")).small();
    ui.label(text.color(p.on_surface_variant));
    let mut warn = |text, color| {
        let text = RichText::new(text).small().variation("wght", 600.0);
        ui.label(text.color(color));
    };
    if failing {
        warn("Back up now", p.error);
    }
    if full {
        warn("Almost full", p.full);
    }
}

/// Two columns of labels, each with its value below.
fn drive_facts(ui: &mut Ui, root: &str, facts: &[Fact]) {
    let p = theme::palette(ui.visuals().dark_mode);
    const GAP: f32 = 10.0;
    // The first column needs 108 for "Unsafe shutdowns"; the second gets the rest.
    let width = ui.available_width();
    let column = (width / 2.0).min(width - 108.0) - GAP;
    egui::Grid::new(("facts", root))
        .spacing([GAP, GAP])
        .min_col_width(column)
        .show(ui, |ui| {
            for row in facts.chunks(2) {
                for (label, value, color) in row {
                    let tip = match *label {
                        "Unsafe shutdowns" => {
                            Some("Times the drive lost power without a proper shutdown.")
                        }
                        "Spare blocks" => {
                            Some("Reserve left to replace worn-out blocks. 100% is best.")
                        }
                        _ => None,
                    };
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let label = RichText::new(*label).small().color(p.on_surface_variant);
                        let label = ui.add(egui::Label::new(label).extend());
                        let value = RichText::new(value).variation("wght", 600.0);
                        let value = ui.add(egui::Label::new(value.color(*color)).extend());
                        if let Some(tip) = tip {
                            label.on_hover_text(tip);
                            value.on_hover_text(tip);
                        }
                    });
                }
                ui.end_row();
            }
        });
}

fn wide_button(ui: &mut Ui, text: RichText, fill: Color32, enabled: bool) -> egui::Response {
    let size = egui::vec2(ui.available_width(), 38.0);
    let button = Button::new(text.variation("wght", 600.0)).fill(fill);
    let centered = Layout::top_down(Align::Center);
    ui.with_layout(centered, |ui| {
        ui.add_enabled(enabled, button.min_size(size))
    })
    .inner
}

/// Shows or hides the speed test results, which are hidden at first to keep the card short.
fn results_arrow(ui: &mut Ui, results: &mut CollapsingState) {
    let (arrow, label) = if results.is_open() {
        (Icon::ChevronUp, "Hide speed test results")
    } else {
        (Icon::ChevronDown, "Show speed test results")
    };
    if icon::button(ui, arrow, 16.0, 28.0, label).clicked() {
        results.toggle(ui);
    }
}

fn test_button(state: &DiskState, root: &str, ui: &mut Ui) -> Option<Action> {
    let p = theme::palette(ui.visuals().dark_mode);
    let label = |text| RichText::new(text).color(p.on_surface);
    if let Some((testing, _)) = &state.testing
        && testing == root
    {
        // As high as the button, which centers the spinner next to it.
        ui.spacing_mut().interact_size.y = 38.0;
        let button = ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(18.0));
            wide_button(ui, label("Cancel"), p.container_high, true)
        });
        return button.inner.clicked().then_some(Action::Cancel);
    }
    let note = "Takes up to a minute. Writes up to 9 GB in total to a temporary 1 GB file, then \
                deletes it.";
    let enabled = state.testing.is_none();
    wide_button(ui, label("Test speed"), p.container_high, enabled)
        .on_hover_text(note)
        .on_disabled_hover_text("Another drive is being tested.")
        .clicked()
        .then(|| Action::Test(root.to_owned()))
}

type Fact = (&'static str, String, Color32);

/// Label, value and color of everything the disk reports.
fn facts(disk: &Health, p: &Palette) -> Vec<Fact> {
    let (status, color) = match disk.status {
        health::Status::Healthy => ("Healthy", p.on_surface),
        health::Status::Warning => ("Warning", p.tertiary),
        health::Status::Failing => ("Failing", p.error),
        health::Status::Unknown => ("Not reported", p.on_surface_variant),
    };
    let status = match disk.life {
        Some(life) if disk.status == health::Status::Healthy => format!("{life}%"),
        Some(life) => format!("{status} ({life}%)"),
        None => status.to_owned(),
    };
    let mut facts = vec![("Health", status, color)];
    let mut add = |label, value: Option<String>| {
        facts.extend(value.map(|value| (label, value, p.on_surface)));
    };
    add("Temperature", disk.temperature.map(|t| format!("{t} °C")));
    let hours = disk.hours.map(|h| format!("{} hours", format_count(h)));
    add("Powered on", hours);
    if let Some(d) = &disk.details {
        add("Total read", d.read.map(format_bytes));
        add("Total written", d.written.map(format_bytes));
        add("Power cycles", d.power_cycles.map(format_count));
        add("Unsafe shutdowns", d.unsafe_shutdowns.map(format_count));
        add("Spare blocks", d.spare.map(|s| format!("{s}%")));
        add("Data errors", d.errors.map(format_count));
    }
    facts
}

/// In MB of 1,000,000 bytes, like CrystalDiskMark and the box of an SSD.
fn speed_table(ui: &mut Ui, root: &str, speeds: &Speeds) {
    let p = theme::palette(ui.visuals().dark_mode);
    let small = |text: &str| RichText::new(text).small().color(p.on_surface_variant);
    ui.add_space(8.0);
    egui::Grid::new(("speeds", root))
        .spacing([16.0, 4.0])
        .min_row_height(20.0)
        .show(ui, |ui| {
            for heading in ["Speed test", "Read MB/s", "Write MB/s"] {
                ui.label(small(heading));
            }
            ui.end_row();
            for (test, speed) in TESTS.iter().zip(speeds) {
                ui.label(test.name)
                    .on_hover_text(format!("{} in CrystalDiskMark", test.code));
                for rate in speed {
                    let rate = rate.map_or("-".to_owned(), |r| format!("{:.1}", r as f64 / 1e6));
                    ui.monospace(format!("{rate:>8}"));
                }
                ui.end_row();
            }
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
