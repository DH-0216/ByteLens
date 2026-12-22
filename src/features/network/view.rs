//! egui drawing for the network page.

use std::collections::{BTreeSet, HashMap};

use eframe::egui::{self, Color32, Label, RichText, ScrollArea, Sense, Shape, Stroke, Ui, pos2};

use super::model::{Adapter, Connection};
use super::state::{Data, HISTORY, NetworkState, Tab};
use crate::core::format::{format_bytes, format_count};
use crate::ui::theme;
use crate::ui::widgets::data_table::cell;
use crate::ui::widgets::stat_card::{card, stat_card};

const ROW: f32 = 32.0;

/// Bytes per second, in the same units as file sizes.
fn format_speed(bytes_per_second: f64) -> String {
    format!("{}/s", format_bytes(bytes_per_second as u64))
}

pub fn page(state: &mut NetworkState, ui: &mut Ui) {
    state.start(ui.ctx());
    let data = state.data.clone();
    let data = data.lock().unwrap_or_else(|e| e.into_inner());
    if !data.ready {
        ui.label("Reading network adapters...");
        return;
    }
    if let Some(error) = &data.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }

    cards(&data, ui);
    ui.add_space(8.0);
    chart(&data, ui);
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.tab, Tab::Connections, "Connections");
        ui.selectable_value(&mut state.tab, Tab::ByApp, "By app");
        ui.selectable_value(&mut state.tab, Tab::Adapters, "Adapters");
        ui.add_enabled(false, egui::Button::new("History").frame(false))
            .on_disabled_hover_text("Data used per app over time is not built yet");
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
        Tab::Connections => connections(&matching, ui),
        Tab::ByApp => by_app(&matching, ui),
        Tab::Adapters => adapters(&data.adapters, ui),
    });
}

fn cards(data: &Data, ui: &mut Ui) {
    let p = theme::palette(ui.visuals().dark_mode);
    let received: u64 = data.adapters.iter().map(|a| a.received).sum();
    let sent: u64 = data.adapters.iter().map(|a| a.sent).sum();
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
        stat_card(
            &mut columns[0],
            "Download speed",
            &format_speed(down),
            &format!("{} total since startup", format_bytes(received)),
            Some(p.primary),
        );
        stat_card(
            &mut columns[1],
            "Upload speed",
            &format_speed(up),
            &format!("{} total since startup", format_bytes(sent)),
            Some(p.primary),
        );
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
    let upload = p.on_surface_variant;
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
            ui.colored_label(upload, format!("Upload {}", format_speed(up)));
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
        series(|s| s.1, upload);
        series(|s| s.0, p.primary);
    });
}

/// Column widths as fractions of the table, and the header row.
fn header<const N: usize>(ui: &mut Ui, columns: [(&str, f32); N]) -> [f32; N] {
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

fn text(ui: &mut Ui, width: f32, content: impl Into<egui::WidgetText>) {
    cell(ui, width, ROW, |ui| {
        ui.add(Label::new(content).truncate());
    });
}

fn mono(content: impl ToString) -> RichText {
    RichText::new(content.to_string()).monospace().small()
}

fn rows(ui: &mut Ui, count: usize, mut row: impl FnMut(&mut Ui, usize)) {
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

fn connections(found: &[&Connection], ui: &mut Ui) {
    let [app, remote, local, status] = header(
        ui,
        [
            ("Application", 0.26),
            ("Connected to", 0.34),
            ("Local address", 0.24),
            ("State", 0.16),
        ],
    );
    rows(ui, found.len(), |ui, i| {
        let c = found[i];
        cell(ui, app, ROW, |ui| {
            ui.add(Label::new(&c.app).truncate())
                .on_hover_text(format!("Process id {}", c.pid));
        });
        text(ui, remote, mono(c.remote));
        text(ui, local, mono(c.local));
        text(ui, status, RichText::new(c.state).small());
    });
}

fn by_app(found: &[&Connection], ui: &mut Ui) {
    let mut apps: HashMap<&str, (usize, BTreeSet<std::net::IpAddr>)> = HashMap::new();
    for c in found {
        let entry = apps.entry(&c.app).or_default();
        entry.0 += 1;
        entry.1.insert(c.remote.ip());
    }
    let mut apps: Vec<_> = apps.into_iter().collect();
    apps.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));

    let [app, count, hosts] = header(
        ui,
        [
            ("Application", 0.4),
            ("Connections", 0.2),
            ("Different addresses", 0.4),
        ],
    );
    rows(ui, apps.len(), |ui, i| {
        let (name, (connections, addresses)) = &apps[i];
        text(ui, app, *name);
        text(ui, count, mono(connections));
        text(ui, hosts, mono(addresses.len()));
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
}
