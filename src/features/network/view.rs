//! egui drawing for the network page.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use eframe::egui::{
    self, Align, Button, Color32, ComboBox, Label, Layout, RichText, ScrollArea, Sense, Shape,
    Stroke, Ui, WidgetInfo, pos2,
};

use super::history_view::{self, History};
use super::model::{Adapter, Connection};
use super::state::{Data, HISTORY, NetworkState, Since, Tab};
use super::traffic;
use crate::core::format::{format_bytes, format_count};
use crate::ui::theme;
use crate::ui::widgets::data_table::cell;
use crate::ui::widgets::icon::{self, Icon};
use crate::ui::widgets::skeleton::skeleton;
use crate::ui::widgets::stat_card::{card, stat_card};

pub(super) const ROW: f32 = 32.0;
/// Height of the total card's title, which is also a dropdown.
const TITLE: f32 = 14.0;

/// Bytes per second, in the same units as file sizes.
fn format_speed(bytes_per_second: f64) -> String {
    format!("{}/s", format_bytes(bytes_per_second as u64))
}

pub fn page(state: &mut NetworkState, ui: &mut Ui) {
    state.history.poll();
    let data = state.data.clone();
    let data = data.lock().unwrap_or_else(|e| e.into_inner());
    if !data.ready {
        waiting(ui);
        return;
    }
    if let Some(error) = &data.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }

    cards(&data, &mut state.since, &state.history, ui);
    ui.add_space(8.0);
    // The live chart gives its room to the history, which has its own.
    if state.tab != Tab::History {
        chart(&data, ui);
        ui.add_space(8.0);
    }

    ui.horizontal(|ui| {
        theme::quiet_selection(ui);

        ui.selectable_value(&mut state.tab, Tab::ByApp, "Apps");
        ui.selectable_value(&mut state.tab, Tab::Connections, "Connections");
        ui.selectable_value(&mut state.tab, Tab::Adapters, "Adapters");

        // Right to left, so the first item added is the rightmost.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            history_tab(ui, &mut state.tab);
            // Only these two tabs show data used, so only they report why it is missing.
            if matches!(state.tab, Tab::Connections | Tab::ByApp)
                && let Some(error) = state.counting_problem()
            {
                let error = RichText::new(error).color(ui.visuals().error_fg_color);
                ui.add(Label::new(error).truncate());
            }
        });
    });

    let needle = state.filter.to_lowercase();
    let matching: Vec<&Connection> = data
        .connections
        .iter()
        .filter(|c| {
            needle.is_empty()
                || c.app.to_lowercase().contains(&needle)
                || c.remote.to_string().contains(&needle)
        })
        .collect();
    card(ui).inner_margin(12).show(ui, |ui| match state.tab {
        Tab::Connections => connections(&data, &matching, &mut state.expanded, ui),
        Tab::ByApp => by_app(&data, &matching, &needle, ui),
        Tab::Adapters => adapters(&data.adapters, ui),
        Tab::History => history_view::page(&mut state.history, &needle, ui),
    });
    // Sits in the strip beside the GitHub icon, so the table loses no height.
    if data.counting && matches!(state.tab, Tab::Connections | Tab::ByApp) {
        let p = theme::palette(ui.visuals().dark_mode);
        let note = RichText::new("App data counted since ByteLens started").small();
        ui.label(note.color(p.on_surface_variant));
    }
}

/// The outline of the page until the first reading.
fn waiting(ui: &mut Ui) {
    ui.columns(4, |columns| {
        for ui in columns {
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                skeleton(ui, RichText::new("Since PC start").small());
                skeleton(ui, RichText::new("888.8 GB").monospace().size(22.0));
                skeleton(ui, RichText::new("Across 88 apps").small());
            });
        }
    });
    ui.add_space(8.0);
    card(ui).show(ui, |ui| {
        skeleton(ui, "Throughput over the last 60 seconds");
        ui.allocate_space(egui::vec2(ui.available_width(), 96.0));
    });
    ui.add_space(8.0);
    skeleton(ui, "Apps  Connections  Adapters");
    card(ui).inner_margin(12).show(ui, |ui| {
        let width = ui.available_width();
        ui.set_width(width);
        waiting_rows(&[width * 0.6, width * 0.15, width * 0.15], ui);
    });
}

/// Fills the rest of a table that is still being read.
pub(super) fn waiting_rows(widths: &[f32], ui: &mut Ui) {
    let row = ROW + ui.spacing().item_spacing.y;
    for _ in 0..(ui.available_height() / row) as usize {
        ui.horizontal(|ui| {
            for &width in widths {
                cell(ui, width, ROW, |ui| skeleton(ui, "888.8 MB"));
            }
        });
    }
}

/// The History tab, shown as a clock icon.
fn history_tab(ui: &mut Ui, tab: &mut Tab) {
    let selected = *tab == Tab::History;
    let button = Button::selectable(selected, "").min_size(egui::vec2(40.0, 32.0));
    let response = ui.add(button);
    let color = if selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.style().interact(&response).text_color()
    };
    icon::paint(
        ui.painter(),
        response.rect.center(),
        16.0,
        Icon::History,
        color,
    );
    // Icon-only, so screen readers need the label.
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, "History"));
    if response.on_hover_text("History").clicked() {
        *tab = Tab::History;
    }
}

/// A card of one download and one upload figure under a title. As tall as a [`stat_card`].
/// `title` returns None while the figures are still being read.
fn pair_card(ui: &mut Ui, title: impl FnOnce(&mut Ui) -> Option<(String, String)>) {
    let p = theme::palette(ui.visuals().dark_mode);
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let (down, up) = title(ui).unzip();
        for (name, value, color) in [("Download", down, p.primary), ("Upload", up, p.secondary)] {
            let row = egui::vec2(ui.available_width(), 21.4);
            ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
                ui.label(RichText::new(name).small().color(p.on_surface_variant));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let Some(value) = value else {
                        skeleton(ui, RichText::new("888.8 MB").monospace().size(15.0));
                        return;
                    };
                    let value = RichText::new(value).monospace().size(15.0);
                    ui.label(value.variation("wght", 600.0).color(color));
                });
            });
        }
    });
}

/// The card's title as a dropdown, drawn like the plain titles of the cards beside it.
fn since_picker(since: &mut Since, ui: &mut Ui) {
    let row = egui::vec2(ui.available_width(), TITLE);
    ui.allocate_ui(row, |ui| {
        ui.spacing_mut().interact_size.y = TITLE;
        ui.spacing_mut().button_padding = egui::Vec2::ZERO;
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.inactive.bg_stroke = Stroke::NONE;
        // Hover and keyboard focus still show, drawn past the text without taking up space.
        for state in [&mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
            state.expansion = 5.0;
        }
        let response = ComboBox::from_id_salt("used-since")
            .selected_text(RichText::new(since.label()).small())
            .width(row.x)
            .icon(icon::dropdown)
            .show_ui(ui, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(8.0, 6.0);
                for choice in [Since::PcStart, Since::AppStart, Since::Connection] {
                    ui.selectable_value(since, choice, choice.label());
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| {
            let label = format!("Data used, {}", since.label());
            WidgetInfo::labeled(egui::Role::ComboBox, true, label)
        });
    });
}

fn cards(data: &Data, since: &mut Since, history: &History, ui: &mut Ui) {
    let p = theme::palette(ui.visuals().dark_mode);
    let established: Vec<&Connection> = data
        .connections
        .iter()
        .filter(|c| c.state == "Established" && !c.remote.ip().is_loopback())
        .collect();
    let apps: BTreeSet<&str> = established.iter().map(|c| c.app.as_str()).collect();
    // A named network first, then the adapter with the most traffic, as a guess at the one in use.
    let link = data
        .adapters
        .iter()
        .filter(|a| a.connected)
        .max_by_key(|a| (a.network.is_some(), a.received + a.sent));
    let (down, up) = data.speeds.back().copied().unwrap_or_default();

    ui.columns(4, |columns| {
        pair_card(&mut columns[0], |ui| {
            since_picker(since, ui);
            match data.used(*since, history.before_start) {
                Some((down, up)) => Some((format_bytes(down), format_bytes(up))),
                None if history.done => Some(("\u{2014}".to_owned(), "\u{2014}".to_owned())),
                None => None,
            }
        });
        pair_card(&mut columns[1], |ui| {
            ui.label(
                RichText::new("Speed now")
                    .small()
                    .color(p.on_surface_variant),
            );
            Some((format_speed(down), format_speed(up)))
        });
        stat_card(
            &mut columns[2],
            "Active connections",
            &format_count(established.len() as u64),
            &format!("Across {} apps", apps.len()),
            None,
        );
        stat_card(
            &mut columns[3],
            "Network",
            link.map_or("Offline", |a| a.network.as_deref().unwrap_or(&a.name)),
            &link.map_or_else(
                || "No adapter connected".to_owned(),
                |a| format!("Adapter: {}", a.name),
            ),
            None,
        );
    });
}

fn chart(data: &Data, ui: &mut Ui) {
    let p = theme::palette(ui.visuals().dark_mode);
    let (down, up) = data.speeds.back().copied().unwrap_or_default();
    // A floor of about 12 KB/s, so an idle line does not fill the chart with noise.
    let top = data
        .speeds
        .iter()
        .fold(12_500.0_f64, |top, &(d, u)| top.max(d).max(u));

    card(ui).show(ui, |ui| {
        ui.horizontal(|ui| {
            let title = RichText::new("Throughput over the last 60 seconds");
            ui.label(title.variation("wght", 600.0));
            ui.small(format!("Peak scale {}", format_speed(top)));
            ui.colored_label(p.primary, format!("Download {}", format_speed(down)));
            ui.colored_label(p.secondary, format!("Upload {}", format_speed(up)));
        });

        let size = egui::vec2(ui.available_width(), 96.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        for step in 0..3 {
            let y = rect.top() + rect.height() * step as f32 / 2.0;
            let line = [pos2(rect.left(), y), pos2(rect.right(), y)];
            ui.painter()
                .line_segment(line, Stroke::new(1.0, p.outline_variant));
        }
        let series = |pick: fn(&(f64, f64)) -> f64, color: Color32| {
            // Newest sample at the right edge.
            let missing = HISTORY - data.speeds.len();
            let points = data
                .speeds
                .iter()
                .enumerate()
                .map(|(i, sample)| {
                    let x =
                        rect.left() + rect.width() * (missing + i) as f32 / (HISTORY - 1) as f32;
                    let y = rect.bottom() - rect.height() * (pick(sample) / top) as f32;
                    pos2(x, y)
                })
                .collect();
            ui.painter()
                .add(Shape::line(points, Stroke::new(2.0, color)));
        };
        series(|s| s.1, p.amber);
        series(|s| s.0, p.primary);
    });
}

/// Column widths as fractions of the table, and the header row.
pub(super) fn header<const N: usize>(ui: &mut Ui, columns: [(&str, f32); N]) -> [f32; N] {
    let p = theme::palette(ui.visuals().dark_mode);
    let gaps = ui.spacing().item_spacing.x * N as f32 + 12.0;
    let width = (ui.available_width() - gaps).max(400.0);
    let widths = columns.map(|(_, share)| width * share);
    ui.horizontal(|ui| {
        for ((text, _), width) in columns.iter().zip(widths) {
            cell(ui, width, ROW, |ui| {
                ui.label(RichText::new(*text).small().color(p.on_surface_variant));
            });
        }
    });
    ui.separator();
    widths
}

pub(super) fn text(ui: &mut Ui, width: f32, content: impl Into<egui::WidgetText>) {
    cell(ui, width, ROW, |ui| {
        ui.add(Label::new(content).truncate());
    });
}

pub(super) fn mono(content: impl ToString) -> RichText {
    RichText::new(content.to_string()).monospace().small()
}

pub(super) fn rows(ui: &mut Ui, count: usize, mut row: impl FnMut(&mut Ui, usize)) {
    if count == 0 {
        ui.label("Nothing to show. Clear the filter to see everything.");
        return;
    }
    ScrollArea::vertical()
        .auto_shrink(false)
        .show_rows(ui, ROW, count, |ui, visible| {
            for index in visible {
                ui.horizontal(|ui| row(ui, index));
            }
        });
}

/// The Download and Upload cells. A dash when bytes are not counted.
fn usage(ui: &mut Ui, widths: [f32; 2], counting: bool, bytes: Option<&(u64, u64)>) {
    let (received, sent) = bytes.copied().unwrap_or_default();
    for (width, bytes) in widths.into_iter().zip([received, sent]) {
        let value = if counting {
            format_bytes(bytes)
        } else {
            "\u{2014}".to_owned()
        };
        text(ui, width, mono(value));
    }
}

/// One line of the Connections table.
enum Row<'a> {
    App {
        name: &'a str,
        processes: usize,
        connections: usize,
        established: usize,
        open: bool,
    },
    Connection(&'a Connection),
}

/// One row per app, by name so rows hold still, each followed by its connections if expanded.
fn grouped<'a>(found: &[&'a Connection], expanded: &BTreeSet<String>) -> Vec<Row<'a>> {
    let mut apps: BTreeMap<(String, &str), Vec<&Connection>> = BTreeMap::new();
    for &c in found {
        let key = (c.app.to_lowercase(), c.app.as_str());
        apps.entry(key).or_default().push(c);
    }
    let mut rows = Vec::new();
    for ((_, app), connections) in apps {
        let open = expanded.contains(app);
        let processes: BTreeSet<u32> = connections.iter().map(|c| c.pid).collect();
        rows.push(Row::App {
            name: app,
            processes: processes.len(),
            connections: connections.len(),
            established: connections
                .iter()
                .filter(|c| c.state == "Established")
                .count(),
            open,
        });
        if open {
            rows.extend(connections.into_iter().map(Row::Connection));
        }
    }
    rows
}

/// The app name with its arrow. The whole of it opens and closes the group.
fn toggle(ui: &mut Ui, app: &str, open: bool) -> bool {
    // Left padding leaves room for the arrow painted over the button.
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding.x = 22.0;
            ui.add(Button::new(app).frame_when_inactive(false).truncate())
        })
        .inner;
    let color = ui.style().interact(&response).text_color();
    let arrow = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let center = pos2(response.rect.left() + 8.0, response.rect.center().y);
    icon::paint(ui.painter(), center, 12.0, arrow, color);
    let state = if open { "expanded" } else { "collapsed" };
    response
        .widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("{app}, {state}")));
    response.clicked()
}

fn connections(data: &Data, found: &[&Connection], expanded: &mut BTreeSet<String>, ui: &mut Ui) {
    let lines = grouped(found, expanded);
    // The addresses say nothing until an app is open, so their column is not drawn.
    let open = lines.iter().any(|line| matches!(line, Row::Connection(_)));
    let [app, pid, remote, local, status, down, up] = if open {
        header(
            ui,
            [
                ("Application", 0.19),
                ("Process ID", 0.135),
                ("Connected to", 0.135),
                ("Local address", 0.135),
                ("State", 0.135),
                ("Download", 0.135),
                ("Upload", 0.135),
            ],
        )
    } else {
        let [app, processes, count, established, down, up] = header(
            ui,
            [
                ("Application", 0.25),
                ("Processes", 0.15),
                ("Connections", 0.15),
                ("Established", 0.15),
                ("Download", 0.15),
                ("Upload", 0.15),
            ],
        );
        [app, processes, count, 0.0, established, down, up]
    };
    // With an app open, the headers describe its connections, so an app's counts name themselves.
    let counted = |count: usize, one: &str, many: &str| {
        let noun = if count == 1 { one } else { many };
        RichText::new(if open {
            format!("{count} {noun}")
        } else {
            count.to_string()
        })
        .small()
    };
    rows(ui, lines.len(), |ui, i| match lines[i] {
        Row::App {
            name,
            processes,
            connections,
            established,
            open: expanded_now,
        } => {
            cell(ui, app, ROW, |ui| {
                if toggle(ui, name, expanded_now) && !expanded.remove(name) {
                    expanded.insert(name.to_owned());
                }
            });
            text(ui, pid, counted(processes, "process", "processes"));
            text(
                ui,
                remote,
                counted(connections, "connection", "connections"),
            );
            // Keeps the later columns in place beside open apps.
            if open {
                text(ui, local, "");
            }
            text(
                ui,
                status,
                counted(established, "established", "established"),
            );
            usage(ui, [down, up], data.counting, data.app_bytes.get(name));
        }
        Row::Connection(c) => {
            cell(ui, app, ROW, |ui| {
                ui.add_space(22.0);
                ui.add(Label::new(RichText::new(&c.app).small()).truncate());
            });
            text(ui, pid, mono(c.pid));
            text(ui, remote, mono(c.remote));
            text(ui, local, mono(c.local));
            text(ui, status, RichText::new(c.state).small());
            let key = traffic::key(c.pid, c.local, c.remote);
            usage(
                ui,
                [down, up],
                data.counting,
                data.connection_bytes.get(&key),
            );
        }
    });
}

fn by_app(data: &Data, found: &[&Connection], needle: &str, ui: &mut Ui) {
    let mut apps: HashMap<&str, (usize, BTreeSet<std::net::IpAddr>)> = HashMap::new();
    for c in found {
        let entry = apps.entry(&c.app).or_default();
        entry.0 += 1;
        entry.1.insert(c.remote.ip());
    }
    // Apps that used data but have no connection open now.
    for name in data.app_bytes.keys() {
        if name.to_lowercase().contains(needle) {
            apps.entry(name).or_default();
        }
    }
    let total = |name: &str| data.app_bytes.get(name).map_or(0, |&(d, u)| d + u);
    let mut apps: Vec<_> = apps.into_iter().collect();
    apps.sort_by(|a, b| {
        total(b.0)
            .cmp(&total(a.0))
            .then(b.1.0.cmp(&a.1.0))
            .then(a.0.cmp(b.0))
    });

    let [app, count, hosts, down, up] = header(
        ui,
        [
            ("Application", 0.34),
            ("Connections", 0.14),
            ("Different addresses", 0.22),
            ("Download", 0.15),
            ("Upload", 0.15),
        ],
    );
    rows(ui, apps.len(), |ui, i| {
        let (name, (connections, addresses)) = &apps[i];
        text(ui, app, *name);
        text(ui, count, mono(connections));
        text(ui, hosts, mono(addresses.len()));
        usage(ui, [down, up], data.counting, data.app_bytes.get(*name));
    });
}

fn adapters(found: &[Adapter], ui: &mut Ui) {
    let [name, device, status, down, up] = header(
        ui,
        [
            ("Adapter", 0.18),
            ("Device", 0.38),
            ("Status", 0.14),
            ("Downloaded", 0.15),
            ("Uploaded", 0.15),
        ],
    );
    rows(ui, found.len(), |ui, i| {
        let a = &found[i];
        text(ui, name, &a.name);
        text(ui, device, RichText::new(&a.description).small());
        let status_text = if a.connected {
            "Connected"
        } else {
            "Not connected"
        };
        text(ui, status, RichText::new(status_text).small());
        text(ui, down, mono(format_bytes(a.received)));
        text(ui, up, mono(format_bytes(a.sent)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_is_shown_in_bytes_per_second() {
        assert_eq!(format_speed(1_572_864.0), "1.5 MB/s");
        assert_eq!(format_speed(0.0), "0 B/s");
    }

    #[test]
    fn connections_group_under_one_row_per_app() {
        let connection = |pid, app: &str, state| Connection {
            pid,
            app: app.to_owned(),
            local: ([10, 0, 0, 1], 1).into(),
            remote: ([1, 1, 1, 1], 443).into(),
            state,
        };
        let all = [
            connection(1, "b.exe", "Established"),
            connection(2, "A.exe", "Established"),
            connection(3, "b.exe", "Closing"),
        ];
        let found: Vec<&Connection> = all.iter().collect();
        let shape = |expanded: &BTreeSet<String>| -> Vec<String> {
            grouped(&found, expanded)
                .iter()
                .map(|row| match row {
                    Row::App {
                        name,
                        processes,
                        connections,
                        established,
                        ..
                    } => format!("{name} {processes} {connections} {established}"),
                    Row::Connection(c) => format!("- {}", c.app),
                })
                .collect()
        };
        assert_eq!(shape(&BTreeSet::new()), ["A.exe 1 1 1", "b.exe 2 2 1"]);
        let open = BTreeSet::from(["b.exe".to_owned()]);
        assert_eq!(
            shape(&open),
            ["A.exe 1 1 1", "b.exe 2 2 1", "- b.exe", "- b.exe"]
        );
    }
}
