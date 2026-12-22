//! The History tab: a bar per day and totals per app.

use std::collections::HashMap;
use std::time::Instant;

use eframe::egui::{self, ComboBox, RichText, Sense, Ui, WidgetInfo, pos2, vec2};

use super::history::{self, DAYS, Day};
use super::view::{header, mono, rows, text};
use crate::core::format::format_bytes;
use crate::core::worker::Worker;
use crate::ui::theme;
use crate::ui::widgets::icon;

enum Message {
    Day(Day),
    /// True if some network could not be read.
    Done(Result<bool, String>),
}

#[derive(Default)]
pub struct History {
    worker: Option<Worker<Message>>,
    /// Newest first, filling up while loading.
    days: Vec<Day>,
    done: bool,
    /// When the records on screen were asked for; they do not update by themselves.
    read_at: Option<Instant>,
    error: Option<String>,
    incomplete: bool,
    /// The app the bars show; all of them when None.
    app: Option<String>,
}

impl History {
    pub fn load(&mut self, ctx: &egui::Context) {
        self.days.clear();
        self.done = false;
        self.read_at = Some(Instant::now());
        self.error = None;
        self.incomplete = false;
        let ctx = ctx.clone();
        self.worker = Some(Worker::spawn(
            move || ctx.request_repaint(),
            |cancel, send| {
                let result = history::load(cancel, &|day| send(Message::Day(day)));
                send(Message::Done(result.map_err(|e| e.to_string())));
            },
        ));
    }

    fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        for message in worker.messages.try_iter() {
            match message {
                Message::Day(day) => self.days.push(day),
                Message::Done(result) => {
                    self.done = true;
                    match result {
                        Ok(incomplete) => self.incomplete = incomplete,
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        }
    }
}

fn age(minutes: u64) -> String {
    match minutes {
        0 => "Read just now".to_owned(),
        1..60 => format!("Read {minutes} min ago"),
        _ => format!("Read {} h ago", minutes / 60),
    }
}

/// (app, (received, sent)) over all days, the biggest user first.
fn totals(days: &[Day]) -> Vec<(&str, (u64, u64))> {
    let mut apps: HashMap<&str, (u64, u64)> = HashMap::new();
    for (name, (received, sent)) in days.iter().flat_map(|d| &d.apps) {
        let total = apps.entry(name).or_default();
        total.0 += received;
        total.1 += sent;
    }
    let mut apps: Vec<_> = apps.into_iter().collect();
    apps.sort_by(|a, b| (b.1.0 + b.1.1).cmp(&(a.1.0 + a.1.1)).then(a.0.cmp(b.0)));
    apps
}

/// One day's (received, sent), for one app or for all.
fn of_day(day: &Day, app: Option<&str>) -> (u64, u64) {
    match app {
        Some(app) => day.apps.get(app).copied().unwrap_or_default(),
        None => day
            .apps
            .values()
            .fold((0, 0), |sum, a| (sum.0 + a.0, sum.1 + a.1)),
    }
}

pub fn page(history: &mut History, needle: &str, ui: &mut Ui) {
    history.poll();
    let apps = totals(&history.days);
    let all: u64 = apps.iter().map(|a| a.1.0 + a.1.1).sum();

    let mut reload = false;
    ui.horizontal(|ui| {
        let title = RichText::new("Daily data usage (last 30 days)");
        ui.label(title.variation("wght", 600.0));
        let everything = format!("All applications ({})", format_bytes(all));
        let selected = history.app.clone().unwrap_or_else(|| everything.clone());
        let combo = ComboBox::from_id_salt("history-app")
            .selected_text(selected)
            .width(280.0)
            .icon(icon::dropdown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut history.app, None, everything);
                for (name, (received, sent)) in &apps {
                    let label = format!("{name} ({})", format_bytes(received + sent));
                    ui.selectable_value(&mut history.app, Some((*name).to_owned()), label);
                }
            });
        let response = combo
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| {
            WidgetInfo::labeled(egui::Role::ComboBox, true, "Application shown in the chart")
        });
        if history.done {
            reload = ui.button("Refresh").clicked();
            if let Some(read_at) = history.read_at {
                ui.small(age(read_at.elapsed().as_secs() / 60));
            }
        } else {
            ui.spinner();
            ui.small(format!("Read {} of {DAYS} days", history.days.len()));
        }
    });

    if history.incomplete {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Some networks could not be read, so these totals may be low.",
        );
    }
    if let Some(error) = &history.error {
        let message = format!("Windows would not give its usage records: {error}");
        ui.colored_label(ui.visuals().error_fg_color, message);
    } else if history.days.is_empty() {
        ui.label("Reading Windows' usage records...");
    } else if history.done && all == 0 {
        ui.label("Windows has no usage records for the last 30 days.");
    } else {
        bars(&history.days, history.app.as_deref(), ui);
        table(&apps, needle, ui);
    }
    drop(apps);
    if reload {
        history.load(ui.ctx());
    }
}

/// Oldest on the left. Days not read yet leave their place empty.
fn bars(days: &[Day], app: Option<&str>, ui: &mut Ui) {
    let p = theme::palette(ui.visuals().dark_mode);
    let values: Vec<_> = days.iter().map(|d| of_day(d, app)).collect();
    let top = values.iter().map(|v| v.0 + v.1).max().unwrap_or(0).max(1);
    ui.horizontal(|ui| {
        ui.small(format!("Tallest day {}", format_bytes(top)));
        // The bar colors, named.
        ui.colored_label(p.primary, "Download");
        ui.colored_label(p.secondary, "Upload");
    });

    let size = vec2(ui.available_width(), 90.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let step = rect.width() / DAYS as f32;
    for (back, (day, &(received, sent))) in days.iter().zip(&values).enumerate() {
        let left = rect.left() + step * (DAYS - 1 - back) as f32;
        let slot = egui::Rect::from_min_size(pos2(left, rect.top()), vec2(step, rect.height()));
        // A day with any use keeps a visible sliver.
        let height = if received + sent == 0 {
            0.0
        } else {
            (rect.height() * ((received + sent) as f32 / top as f32)).max(2.0)
        };
        let bar = egui::Rect::from_min_max(
            pos2(slot.left() + 2.0, slot.bottom() - height),
            pos2(slot.right() - 2.0, slot.bottom()),
        );
        // Upload on top: the whole bar in its color, then the download share over the bottom.
        ui.painter().rect_filled(bar, 2.0, p.amber);
        let mut down = bar;
        down.set_top(bar.bottom() - height * received as f32 / (received + sent).max(1) as f32);
        ui.painter().rect_filled(down, 2.0, p.primary);

        let label = format!(
            "{}/{}: {} downloaded, {} uploaded",
            day.day,
            day.month,
            format_bytes(received),
            format_bytes(sent)
        );
        let response = ui.interact(slot, ui.scope_id().with(("day", back)), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &label));
        response.on_hover_text(label);
    }
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        egui::Stroke::new(1.0, p.outline_variant),
    );
}

fn table(apps: &[(&str, (u64, u64))], needle: &str, ui: &mut Ui) {
    let found: Vec<_> = apps
        .iter()
        .filter(|a| a.0.to_lowercase().contains(needle))
        .collect();
    let [app, down, up] = header(
        ui,
        [("Application", 0.6), ("Download", 0.2), ("Upload", 0.2)],
    );
    rows(ui, found.len(), |ui, i| {
        let &(name, (received, sent)) = found[i];
        text(ui, app, name);
        text(ui, down, mono(format_bytes(received)));
        text(ui, up, mono(format_bytes(sent)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_reads_in_minutes_then_hours() {
        assert_eq!(age(0), "Read just now");
        assert_eq!(age(59), "Read 59 min ago");
        assert_eq!(age(60), "Read 1 h ago");
    }

    #[test]
    fn days_add_up_per_app_biggest_first() {
        let day = |apps: &[(&str, (u64, u64))]| Day {
            month: 1,
            day: 1,
            apps: apps.iter().map(|&(n, b)| (n.to_owned(), b)).collect(),
        };
        let days = [day(&[("a", (1, 1)), ("b", (5, 0))]), day(&[("a", (10, 2))])];
        assert_eq!(totals(&days), [("a", (11, 3)), ("b", (5, 0))]);
        assert_eq!(of_day(&days[0], None), (6, 1));
        assert_eq!(of_day(&days[1], Some("b")), (0, 0));
    }
}
