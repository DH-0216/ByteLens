//! egui drawing for the disk page.

use eframe::egui::{
    self, Align, Atoms, Button, Color32, Layout, RichText, ScrollArea, Stroke, TextEdit, Ui,
    WidgetInfo, collapsing_header::CollapsingState,
};

use super::health::{self, Health};
use super::model;
use super::scanner::{self, Drive, Progress, Report};
use super::speed::{Speeds, TESTS};
use super::state::{DiskState, Sort, Status};
use super::types;
use crate::core::format::{format_bytes, format_count, format_file_time};
use crate::core::shell;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::banner::banner;
use crate::ui::widgets::data_table::cell;
use crate::ui::widgets::icon::{self, Icon};
use crate::ui::widgets::ring::ring;
use crate::ui::widgets::scan_button::{GLOW, scan_button};
use crate::ui::widgets::search::search;
use crate::ui::widgets::size_bar::size_bar;
use crate::ui::widgets::skeleton::skeleton;
use crate::ui::widgets::stat_card::{card, stat_card};
use crate::ui::widgets::unit_picker::{size_input, unit_picker};

/// Files this large are highlighted in amber.
const HUGE: u64 = 10 << 30;

/// Least width of a drive card. A little less in the smallest window, so two still fit.
const DRIVE_CARD: f32 = 460.0;
/// Size of the ring on a drive card.
const RING: f32 = 110.0;
/// Space between the edge of a drive card and what is on it.
const PADDING: f32 = 14.0;
/// Height of the title and the line under it.
const TITLE: f32 = 44.0;
/// Size of the round Scan button with its glow. The ring is as tall as the text beside it.
const SCAN: f32 = TITLE + 2.0 * GLOW;
/// Height of the top row of a drive card, and size of its icon.
const DRIVE_ICON: f32 = 36.0;

/// The filter box in the page header. The drives page has no files to filter.
pub fn filter(state: &mut DiskState, ui: &mut Ui) {
    if !state.show_drives && search(ui, &mut state.filter, "Filter files or paths...") {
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

    title_bar(state, ui);
    if state.title.is_none() || state.custom {
        toolbar(state, ui);
        ui.add_space(8.0);
    }

    match &state.status {
        Status::Empty => message(
            ui,
            "Find your largest files",
            "Choose a drive or folder, a file type and a minimum size, then press Scan.",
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
    let mut action = None;
    // Free space at both sides, except in a small window, where the cards need it.
    let side = ((ui.available_width() - 760.0) / 2.0).clamp(0.0, 16.0);
    let sides = egui::Margin::symmetric(side as i8, 0);
    ScrollArea::vertical().show(ui, |ui| {
        egui::Frame::NONE.inner_margin(sides).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                // A small window has room for the title only.
                let wide = ui.available_width() > 860.0;
                let text = if wide { 180.0 } else { 124.0 };
                let left = egui::vec2(ui.available_width() - text - SCAN - 32.0, 88.0);
                ui.allocate_ui_with_layout(left, Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left.x);
                    let about = "See what takes up space. Click a card for its largest files.";
                    section(ui, "Your files", about);
                    tiles_switch(state, ui);
                });
                let right = egui::vec2(ui.available_width(), left.y);
                ui.allocate_ui_with_layout(right, Layout::right_to_left(Align::Center), |ui| {
                    custom_scan(state, text, wide, ui);
                });
            });
            ui.add_space(4.0);
            if state.types_of.is_some() {
                type_tiles(state, ui);
            } else {
                folder_tiles(state, ui);
            }
            ui.add_space(28.0);
            let about = "Check drive health, test speed, or scan a drive or folder.";
            section(ui, "Your drives", about);
            let width = ui.available_width();
            let per_row = ((width + 12.0) / (DRIVE_CARD + 12.0)).max(2.0) as usize;
            // The gap gets the free space first, then the cards, up to the edge of the tiles above.
            let gaps = (per_row - 1) as f32;
            let gap = (width - DRIVE_CARD * per_row as f32) / gaps;
            let gap = gap.clamp(12.0, 32.0);
            let card = (width - gap * gaps) / per_row as f32;
            ui.spacing_mut().item_spacing.x = gap;
            for row in state.drives.chunks(per_row) {
                ui.horizontal_top(|ui| {
                    for drive in row {
                        let size = egui::vec2(card, 0.0);
                        let top_down = Layout::top_down(Align::Min);
                        ui.allocate_ui_with_layout(size, top_down, |ui| {
                            if let Some(clicked) = drive_card(state, drive, ui) {
                                action = Some((clicked, drive.root.clone()));
                            }
                        });
                    }
                });
                ui.add_space(4.0);
            }
        });
    });
    match action {
        Some((Action::Scan, root)) => {
            state.target = root;
            state.kind = None;
            state.start(ui.ctx());
        }
        Some((Action::Test, root)) => state.test_speed(root, ui.ctx()),
        Some((Action::Cancel, _)) => state.stop_test(),
        None => {}
    }
}

/// Title and round button that open a custom scan, from right to left.
fn custom_scan(state: &mut DiskState, width: f32, wide: bool, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(SCAN), egui::Sense::hover());
    // Lines the ring up with the cards. A small window has no room for the glow beyond them.
    let rect = rect.translate(egui::vec2(if wide { GLOW } else { 0.0 }, 0.0));
    if scan_button(ui, rect).clicked() {
        state.open_scan();
        // Draws the inputs at once.
        ui.ctx().request_discard("open scan");
    }
    let size = egui::vec2(width, if wide { TITLE } else { TITLE / 2.0 });
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        heading(ui, "Custom scan");
        if wide {
            ui.label("Pick a drive, type and size.");
        }
    });
}

/// The title of a part of the drives page, and what it is for.
fn section(ui: &mut Ui, title: &str, about: &str) {
    heading(ui, title);
    ui.label(about);
    ui.add_space(8.0);
}

fn heading(ui: &mut Ui, title: &str) {
    let p = theme::palette(ui.visuals().dark_mode);
    let title = RichText::new(title).size(18.0).variation("wght", 600.0);
    ui.label(title.color(p.on_surface));
}

/// Which files a custom scan looks for.
fn type_picker(ui: &mut Ui, kind: &mut Option<usize>) {
    let name = |kind: Option<usize>| kind.map_or("All types", |i| TYPE_TILES[i].0);
    egui::ComboBox::from_id_salt("type")
        .width(92.0)
        .icon(icon::dropdown)
        .selected_text(name(*kind))
        .show_ui(ui, |ui| {
            for choice in std::iter::once(None).chain((0..TYPE_TILES.len()).map(Some)) {
                ui.selectable_value(kind, choice, name(choice));
            }
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// Chooses what the tiles show: the user's own folders, or the file types on a drive.
fn tiles_switch(state: &mut DiskState, ui: &mut Ui) {
    let mut count = None;
    ui.horizontal(|ui| {
        theme::quiet_selection(ui);
        ui.selectable_value(&mut state.types_of, None, "Folders");
        let first = state.drives.first().map(|d| d.root.clone());
        if ui
            .selectable_label(state.types_of.is_some(), "File types")
            .clicked()
            && state.types_of.is_none()
        {
            state.types_of = first;
        }
        if state.types_of.is_none() {
            return;
        }
        ui.separator();
        for drive in &state.drives {
            let root = Some(drive.root.clone());
            ui.selectable_value(&mut state.types_of, root, &drive.root);
        }
        let Some(root) = &state.types_of else { return };
        let Some(types) = state.types.get(root) else {
            return;
        };
        if types.counting {
            let used = state.drive_used(root.as_ref()).unwrap_or(0).max(1);
            let percent = (100.0 * types.progress.bytes as f64 / used as f64).min(99.0);
            ui.add_space(8.0);
            ui.add(egui::Spinner::new().size(16.0));
            ui.label(format!("Counting files, {percent:.0}%"));
        } else if !types.live {
            ui.add_enabled_ui(state.testing.is_none(), |ui| {
                if icon::button(ui, Icon::RefreshCw, 16.0, 32.0, "Count again").clicked() {
                    count = Some(root.clone());
                }
            });
        }
    });
    if let Some(root) = count {
        state.read_types(root, ui.ctx());
    }
}

/// The user's own folders: click one to list its largest files.
fn folder_tiles(state: &mut DiskState, ui: &mut Ui) {
    let folders = state.folders.iter().enumerate();
    let folders = folders.map(|(i, (name, icon, path))| {
        (
            *name,
            *icon,
            state.folder_sizes.get(&i).copied(),
            path.clone(),
        )
    });
    if let Some(i) = tiles(ui, folders.collect()) {
        state.show_folder(i, ui.ctx());
    }
}

/// Name and icon of each of `types::TYPES`.
const TYPE_TILES: [(&str, Icon); types::TYPES.len()] = [
    ("Videos", Icon::Film),
    ("Pictures", Icon::Image),
    ("Documents", Icon::FileText),
    ("Audio", Icon::Music),
];

/// All files of a type on the chosen drive: click one to list the largest.
fn type_tiles(state: &mut DiskState, ui: &mut Ui) {
    let Some(root) = &state.types_of else { return };
    let types = state.types.get(root).and_then(|t| t.reports.as_ref());
    let items = TYPE_TILES.iter().enumerate().map(|(i, (name, icon))| {
        let size = types.map(|types| types.as_ref().map(|t| t[i].progress.bytes));
        let hint = format!("Largest {} on {root}", name.to_lowercase());
        (*name, *icon, size, hint)
    });
    if let Some(i) = tiles(ui, items.collect()) {
        state.show_type(i, TYPE_TILES[i].0);
    }
}

/// Name, icon, size and hint. The size is None while it is read, and Some(None) if it cannot be.
type Tile = (&'static str, Icon, Option<Option<u64>>, String);

/// A row of tiles. Returns the place of the one that was clicked.
fn tiles(ui: &mut Ui, items: Vec<Tile>) -> Option<usize> {
    let mut clicked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.columns(items.len().max(1), |columns| {
            for (i, (ui, (name, icon, size, hint))) in columns.iter_mut().zip(items).enumerate() {
                let size = size.map(|s| s.map_or("\u{2014}".to_owned(), format_bytes));
                if folder_tile(ui, name, size.as_deref(), icon)
                    .on_hover_text(hint)
                    .clicked()
                {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

/// A large button: the icon, the name, and `detail` in large text, None while it is read.
fn folder_tile(ui: &mut Ui, name: &str, detail: Option<&str>, icon: Icon) -> egui::Response {
    let p = theme::palette(ui.visuals().dark_mode);
    let size = egui::vec2(ui.available_width(), 124.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        let label = format!("{name}, {}", detail.unwrap_or("reading size"));
        WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    // At rest it looks like the drive cards.
    let card = ui.visuals().faint_bg_color;
    let (fill, stroke) = if response.hovered() || response.has_focus() {
        let stroke = ui.style().interact(&response).bg_stroke;
        (card.blend(theme::raised(p)), stroke)
    } else {
        (card, Stroke::NONE)
    };
    let painter = ui.painter();
    painter.rect(rect, 12, fill, stroke, egui::StrokeKind::Inside);

    let at = |y: f32| egui::pos2(rect.center().x, rect.top() + y);
    icon::paint(painter, at(35.0), 28.0, icon, p.on_surface_variant);
    let font = egui::TextStyle::Small.resolve(ui.style());
    painter.text(
        at(69.0),
        egui::Align2::CENTER_CENTER,
        name,
        font,
        p.on_surface_variant,
    );
    let large = |text: &str| RichText::new(text).size(18.0).variation("wght", 600.0);
    let place = egui::Rect::from_center_size(at(92.0), egui::vec2(rect.width(), 22.0));
    let middle = Layout::top_down(Align::Center);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(middle));
    if let Some(detail) = detail {
        // Not selectable, or the text would take the click.
        let text = large(detail).color(p.on_surface);
        ui.add(egui::Label::new(text).selectable(false).extend());
    } else {
        skeleton(&mut ui, large("88.8 GB"));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn icon_tile(ui: &mut Ui, icon: Icon) {
    let p = theme::palette(ui.visuals().dark_mode);
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(DRIVE_ICON), egui::Sense::hover());
    ui.painter().rect_filled(rect, 8, theme::raised(p));
    icon::paint(ui.painter(), rect.center(), 18.0, icon, p.on_surface);
}

/// What the menu of a drive card can do.
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Scan,
    Test,
    Cancel,
}

/// One line of the menu of a drive card.
struct MenuItem {
    icon: Icon,
    label: &'static str,
    /// Shown on hover, if not empty.
    tip: &'static str,
    enabled: bool,
    action: Action,
}

/// The menu of a drive card, top to bottom. Add or remove an option here; [`drives`] runs it.
fn menu_items(state: &DiskState, root: &str) -> Vec<MenuItem> {
    let test = match &state.testing {
        Some((testing, _)) if testing == root => MenuItem {
            icon: Icon::X,
            label: "Cancel test",
            tip: "",
            enabled: true,
            action: Action::Cancel,
        },
        testing => MenuItem {
            icon: Icon::Gauge,
            label: "Test speed",
            tip: if testing.is_some() {
                "Another drive is being tested."
            } else {
                "Takes up to a minute. Writes up to 9 GB in total to a temporary 1 GB file, then \
                 deletes it."
            },
            enabled: testing.is_none(),
            action: Action::Test,
        },
    };
    vec![
        MenuItem {
            icon: Icon::FileSearch,
            label: "Scan drive",
            tip: "Find the large files on this drive.",
            enabled: true,
            action: Action::Scan,
        },
        test,
    ]
}

/// The three dots that open `items`. Returns the action of the one clicked.
fn drive_menu(ui: &mut Ui, root: &str, items: &[MenuItem]) -> Option<Action> {
    let label = format!("Options for {root}");
    let dots = icon::button(ui, Icon::EllipsisVertical, 14.0, 24.0, &label);
    // Right of the dots and just below them, so it covers little of the card. Where the window
    // ends too soon, straight below or above them.
    let beside = egui::RectAlign {
        parent: egui::Align2::RIGHT_BOTTOM,
        child: egui::Align2::LEFT_TOP,
    };
    let menu = egui::Popup::menu(&dots)
        .align(beside)
        .align_alternatives(&[egui::RectAlign::BOTTOM_END, egui::RectAlign::TOP_END])
        .gap(4.0);
    let clicked = menu.show(|ui| {
        theme::menu_rows(ui);
        ui.set_min_width(110.0);
        ui.spacing_mut().button_padding = egui::vec2(6.0, 4.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut clicked = None;
        for item in items {
            let icon = RichText::new(item.icon.unicode()).font(icon::font(14.0));
            let label = RichText::new(item.label).small();
            let button = ui.add_enabled(item.enabled, Button::new((icon, label)));
            if button.clicked() {
                clicked = Some(item.action);
            }
            if !item.tip.is_empty() {
                button
                    .on_hover_text(item.tip)
                    .on_disabled_hover_text(item.tip);
            }
        }
        clicked
    });
    clicked?.inner
}

/// One drive: its space on the left, what the disk reports on the right.
fn drive_card(state: &DiskState, drive: &Drive, ui: &mut Ui) -> Option<Action> {
    let p = theme::palette(ui.visuals().dark_mode);
    let health = state.health.as_ref();
    let disk = health.and_then(|h| h.get(&drive.root.chars().next()?));
    let mut action = None;
    let frame = card(ui).stroke(Stroke::NONE).inner_margin(PADDING);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.x = 8.0;
        let speeds = state.speeds.get(&drive.root);
        let testing = state.testing.as_ref().is_some_and(|t| t.0 == drive.root);
        // Not tied to the place on the page, which changes when a resize moves the card.
        let id = egui::Id::unique(("speed results", &drive.root));
        let mut results = CollapsingState::load_with_default_open(ui.ctx(), id, false);

        // As tall as the icon from the start, or the controls are centered on a shorter row.
        let row = egui::vec2(ui.available_width(), DRIVE_ICON);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            action = drive_menu(ui, &drive.root, &menu_items(state, &drive.root));
            if action == Some(Action::Test) {
                results.set_open(true);
                results.store(ui.ctx());
            }
            if let Some(Ok(_)) = speeds {
                results_arrow(ui, &mut results);
            }
            if testing {
                ui.add(egui::Spinner::new().size(16.0));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                drive_heading(ui, drive, disk, health.is_none());
            });
        });

        ui.add_space(10.0);
        let width = ui.available_width();
        // Five rows of details, the most a disk has. Fixed, so nothing moves when they arrive.
        let (body, _) = ui.allocate_exact_size(egui::vec2(width, 170.0), egui::Sense::hover());
        // What the labels need. The space left over is split evenly: from the edge of the card to
        // the ring, from there to the details, and from those to the other edge.
        let details = 204.0;
        let gap = (width + 2.0 * PADDING - RING - details) / 3.0;

        let ring = body.left() + gap - PADDING + RING / 2.0;
        // Wider than the ring, for the text below it.
        let half = RING / 2.0 + gap - 4.0;
        let builder = egui::UiBuilder::new()
            .id_salt("space")
            .max_rect(body.with_min_x(ring - half).with_max_x(ring + half))
            .layout(Layout::top_down(Align::Center));
        drive_space(&mut ui.new_child(builder), drive, disk);

        let builder = egui::UiBuilder::new()
            .id_salt("details")
            .max_rect(body.with_min_x(ring + RING / 2.0 + gap));
        let right = &mut ui.new_child(builder);
        if let Some(disk) = disk {
            drive_facts(right, &drive.root, &facts(disk, p));
        } else if health.is_none() {
            let waiting = FACTS.map(|label| (label, None, p.on_surface));
            drive_facts(right, &drive.root, &waiting);
        } else {
            right.small("Windows has no health details for this drive.");
        }

        match speeds {
            Some(Ok(speeds)) => {
                results.show_body_unindented(ui, |ui| {
                    speed_table(ui, &drive.root, speeds, testing);
                });
            }
            Some(Err(error)) => {
                ui.colored_label(p.error, format!("Speed test failed: {error}"));
            }
            None => {}
        }
    });
    action
}

fn drive_heading(ui: &mut Ui, drive: &Drive, disk: Option<&Health>, waiting: bool) {
    let p = theme::palette(ui.visuals().dark_mode);
    icon_tile(ui, Icon::HardDrive);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let root = RichText::new(&drive.root).size(16.0);
        ui.label(root.variation("wght", 700.0).color(p.on_surface));
        if let Some(disk) = disk {
            // Windows puts the type in front of some models, where it is shown already.
            let model = disk.model.strip_prefix("NVMe ").unwrap_or(&disk.model);
            let text = [&disk.kind, model].into_iter().filter(|t| !t.is_empty());
            let text = text.collect::<Vec<_>>().join(", ");
            let text = RichText::new(text).size(13.0).color(p.on_surface_variant);
            ui.add(egui::Label::new(text).truncate());
        } else if waiting {
            skeleton(ui, RichText::new("NVMe SSD, Model 512GB").size(13.0));
        }
    });
}

/// The ring with the free space, the numbers behind it, and a warning if there is one.
fn drive_space(ui: &mut Ui, drive: &Drive, disk: Option<&Health>) {
    let p = theme::palette(ui.visuals().dark_mode);
    let free = drive.total - drive.used;
    // Windows Explorer turns its bar red at the same point.
    let full = free < drive.total / 10;
    let fraction = drive.used as f32 / drive.total.max(1) as f32;
    let failing = disk.is_some_and(|d| d.status == health::Status::Failing);
    let color = if full || failing { p.full } else { p.roomy };
    ui.spacing_mut().item_spacing.y = 4.0;
    ring(ui, RING, fraction, color, &format_bytes(free), "free");
    let (used, total) = (format_bytes(drive.used), format_bytes(drive.total));
    let text = RichText::new(format!("{used} used\nof {total}")).size(13.0);
    ui.label(text.color(p.on_surface_variant));
    // One line at most, which is all the card has room for.
    let (warning, color) = match (failing, full) {
        (true, true) => ("Back up, almost full", p.error),
        (true, false) => ("Back up now", p.error),
        (false, true) => ("Almost full", p.full),
        (false, false) => return,
    };
    let warning = RichText::new(warning).small().variation("wght", 600.0);
    ui.label(warning.color(color));
}

/// Two columns of labels, each with its value below.
fn drive_facts(ui: &mut Ui, root: &str, facts: &[Fact]) {
    let p = theme::palette(ui.visuals().dark_mode);
    let bold = |text: &str| RichText::new(text).size(13.0).variation("wght", 600.0);
    egui::Grid::new(("facts", root))
        .spacing([24.0, 4.0])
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
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let label = RichText::new(*label).size(12.0).color(p.on_surface_variant);
                        let label = ui.add(egui::Label::new(label).extend());
                        let Some(value) = value else {
                            skeleton(ui, bold("888.8 GB"));
                            return;
                        };
                        let value = bold(value).color(*color);
                        let value = ui.add(egui::Label::new(value).extend());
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

/// Shows or hides the speed test results. Starting a test opens them.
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

/// Label, value and color. No value while the disk is still being read.
type Fact = (&'static str, Option<String>, Color32);

/// The labels of [`facts`], shown until the disk is read.
const FACTS: [&str; 9] = [
    "Health",
    "Temperature",
    "Powered on",
    "Total read",
    "Total written",
    "Power cycles",
    "Unsafe shutdowns",
    "Spare blocks",
    "Data errors",
];

/// Everything the disk reports.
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
    let mut facts = vec![("Health", Some(status), color)];
    let mut add = |label, value: Option<String>| {
        if value.is_some() {
            facts.push((label, value, p.on_surface));
        }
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
fn speed_table(ui: &mut Ui, root: &str, speeds: &Speeds, testing: bool) {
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
                    if rate.is_none() && testing {
                        skeleton(ui, RichText::new("  8888.8").monospace());
                        continue;
                    }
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

/// The way back and what the results are of. Above the largest files of a card also the switch
/// that opens the inputs of a custom scan.
fn title_bar(state: &mut DiskState, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if icon::button(ui, Icon::ArrowLeft, 20.0, 32.0, "Back to drives").clicked() {
            // Also stops a scan. Nothing leads back to the results.
            state.status = Status::Empty;
            state.show_drives = true;
            // Draws the drives at once, without a flash of the empty page.
            ui.ctx().request_discard("back to drives");
            state.read_health(ui.ctx());
        }
        let title = state.title.as_deref().unwrap_or("Custom scan");
        ui.label(RichText::new(title).size(18.0).variation("wght", 600.0));
        if state.title.is_none() {
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Status::Scanning { worker, .. } = &state.status {
                if ui.button("Cancel").clicked() {
                    worker.cancel();
                }
                ui.add(egui::Spinner::new().size(18.0));
                return;
            }
            let button = Button::new("Custom scan").selected(state.custom);
            if ui.add(button).clicked() {
                state.custom = !state.custom;
            }
        });
    });
    ui.add_space(4.0);
}

fn toolbar(state: &mut DiskState, ui: &mut Ui) {
    let scanning = matches!(state.status, Status::Scanning { .. });
    let mut start = false;
    let mut cancel = false;

    card(ui).inner_margin(12).show(ui, |ui| {
        ui.spacing_mut().interact_size.y = 32.0;
        ui.horizontal(|ui| {
            // What the other inputs leave in a small window.
            let target = (ui.available_width() - 590.0).clamp(110.0, 220.0);
            ui.add_enabled_ui(!scanning, |ui| {
                let label = ui.label("Target");
                let edit = TextEdit::singleline(&mut state.target)
                    .desired_width(target)
                    .font(egui::TextStyle::Monospace);
                let response = ui.add(edit).labelled_by(label.id);
                start |= response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let menu = ui.menu_button("Drives", |ui| {
                    theme::menu_rows(ui);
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

                type_picker(ui, &mut state.kind);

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
    if state.title.is_some() {
        let (all, listed) = (report.progress.files, report.files.len() as u64);
        let mut line = format!(
            "{} in {} files.",
            format_bytes(report.progress.bytes),
            format_count(all)
        );
        if listed < all {
            line += &format!(" The {} largest are listed.", format_count(listed));
        }
        if report.cancelled {
            line += " Scan cancelled, results are partial.";
        }
        ui.label(line);
    } else {
        scan_summary(state, report, ui);
    }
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

fn scan_summary(state: &DiskState, report: &Report, ui: &mut Ui) {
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
}

fn cards(state: &DiskState, report: &Report, ui: &mut Ui) {
    let p = theme::palette(ui.visuals().dark_mode);
    let limit = format_bytes(state.scanned_min);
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
            &match state.scanned_kind {
                Some(i) => format!("{} from {limit}", TYPE_TILES[i].0),
                None => format!("{limit} and above"),
            },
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
            ui.label(match state.title {
                Some(_) if report.files.is_empty() => "No files found.",
                Some(_) => "None of the files listed match the filter.",
                None => {
                    "No files match. Lower the minimum size, choose all types or clear the filter."
                }
            });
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
                                ui.small(model::kind(&file.path));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_labels_match_the_facts_of_a_disk() {
        let disk = Health {
            disk: 0,
            model: String::new(),
            kind: String::new(),
            status: health::Status::Healthy,
            temperature: Some(1),
            life: Some(1),
            hours: Some(1),
            details: Some(health::Details {
                spare: Some(1),
                read: Some(1),
                written: Some(1),
                power_cycles: Some(1),
                unsafe_shutdowns: Some(1),
                errors: Some(1),
            }),
        };
        let labels: Vec<_> = facts(&disk, theme::palette(true))
            .iter()
            .map(|f| f.0)
            .collect();
        assert_eq!(labels, FACTS);
    }
}
