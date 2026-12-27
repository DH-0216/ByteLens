//! The History tab: data used in a chosen period, with a bar per day and totals per app.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, ComboBox, Layout, RichText, Sense, Ui, WidgetInfo, pos2, vec2};

use super::history::{self, DAYS, Day, Part};
use super::view::{header, mono, rows, text, waiting_rows};
use crate::core::format::format_bytes;
use crate::core::worker::Worker;
use crate::ui::theme;
use crate::ui::widgets::icon;
use crate::ui::widgets::skeleton::skeleton;

enum Message {
    Part(Part),
    /// True if some network could not be read.
    Done(Result<bool, String>),
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Range {
    Today,
    Last24Hours,
    Week,
    #[default]
    Month,
}

impl Range {
    fn label(self) -> &'static str {
        match self {
            Range::Today => "Today",
            Range::Last24Hours => "Last 24 hours",
            Range::Week => "Last 7 days",
            Range::Month => "Last 30 days",
        }
    }

    /// How many [`Day`]s it holds once read.
    fn len(self) -> usize {
        match self {
            Range::Today | Range::Last24Hours => 1,
            Range::Week => 7,
            Range::Month => DAYS,
        }
    }
}

#[derive(Default)]
pub struct History {
    worker: Option<Worker<Message>>,
    /// Newest first, filling up while loading.
    days: Vec<Day>,
    last_24_hours: Option<Day>,
    /// (received, sent) from power-on until ByteLens started. Live counting takes over from there.
    pub before_start: Option<(u64, u64)>,
    /// When that was. Kept on a refresh, or data counted live since would be added twice.
    started: Option<i64>,
    range: Range,
    pub done: bool,
    /// When today's records were last asked for.
    read_at: Option<Instant>,
    /// When to read them again. None while reading, and after an error.
    due: Option<Instant>,
    error: Option<String>,
    incomplete: bool,
    /// The network shown; all of them when None.
    network: Option<String>,
    /// The app the bars show; all of them when None.
    app: Option<String>,
}

/// How long today's figures stay on screen before they are read again.
const TODAY_EVERY: Duration = Duration::from_secs(60);

impl History {
    /// Reads all days again.
    pub fn load(&mut self, ctx: &egui::Context) {
        self.days.clear();
        self.last_24_hours = None;
        self.done = false;
        self.error = None;
        self.incomplete = false;
        self.read(true, ctx);
    }

    /// Keeps today up to date while the page is open. The other days are over.
    fn keep_fresh(&mut self, ctx: &egui::Context) {
        let Some(due) = self.due else { return };
        let wait = due.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
        } else if self.days.first().is_some_and(Day::is_today) {
            self.read(false, ctx);
        } else {
            // Past midnight every day moves one place, and yesterday needs its last hours.
            self.load(ctx);
        }
    }

    fn read(&mut self, all: bool, ctx: &egui::Context) {
        self.due = None;
        self.read_at = Some(Instant::now());
        let started = *self.started.get_or_insert_with(history::now);
        let ctx = ctx.clone();
        self.worker = Some(Worker::spawn(
            move || ctx.request_repaint(),
            move |cancel, send| {
                let result = history::load(started, all, cancel, &|part| send(Message::Part(part)));
                send(Message::Done(result.map_err(|e| e.to_string())));
            },
        ));
    }

    pub fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        for message in worker.messages.try_iter() {
            match message {
                Message::Part(Part::Day(day)) if self.done => {
                    // Read again. If midnight has just passed, the next round reads all days.
                    if let Some(today) = self.days.first_mut()
                        && (today.month, today.day) == (day.month, day.day)
                    {
                        *today = day;
                    }
                }
                Message::Part(Part::Day(day)) => self.days.push(day),
                Message::Part(Part::BeforeStart(day)) => {
                    self.before_start = Some(of_day(&day, None, None));
                }
                Message::Part(Part::Last24Hours(day)) => self.last_24_hours = Some(day),
                Message::Done(result) => {
                    match result {
                        Ok(incomplete) => {
                            self.incomplete |= incomplete;
                            self.due = Some(Instant::now() + TODAY_EVERY);
                        }
                        // What is on screen still holds if only a later reading fails.
                        Err(_) if self.done => self.due = Some(Instant::now() + TODAY_EVERY),
                        Err(error) => self.error = Some(error),
                    }
                    self.done = true;
                }
            }
        }
    }
}

/// What has been read of the period so far, newest first.
fn in_range<'a>(days: &'a [Day], last_24_hours: &'a Option<Day>, range: Range) -> &'a [Day] {
    match range {
        Range::Last24Hours => last_24_hours.as_slice(),
        _ => &days[..days.len().min(range.len())],
    }
}

fn age(minutes: u64) -> String {
    match minutes {
        0 => "Read just now".to_owned(),
        1..60 => format!("Read {minutes} min ago"),
        _ => format!("Read {} h ago", minutes / 60),
    }
}

/// (network, bytes) over all days, the biggest first. Networks without any use are left out.
fn network_totals(days: &[Day]) -> Vec<(&str, u64)> {
    let mut networks: HashMap<&str, u64> = HashMap::new();
    for (name, apps) in days.iter().flat_map(|d| &d.networks) {
        *networks.entry(name).or_default() += apps.values().map(|a| a.0 + a.1).sum::<u64>();
    }
    let mut networks: Vec<_> = networks.into_iter().filter(|n| n.1 > 0).collect();
    networks.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    networks
}

/// (app, (received, sent)) over all days on one network or on all, the biggest user first.
fn totals<'a>(days: &'a [Day], network: Option<&str>) -> Vec<(&'a str, (u64, u64))> {
    let mut apps: HashMap<&str, (u64, u64)> = HashMap::new();
    for (name, (received, sent)) in days.iter().flat_map(|d| d.apps(network)) {
        let total = apps.entry(name).or_default();
        total.0 += received;
        total.1 += sent;
    }
    let mut apps: Vec<_> = apps.into_iter().collect();
    apps.sort_by(|a, b| (b.1.0 + b.1.1).cmp(&(a.1.0 + a.1.1)).then(a.0.cmp(b.0)));
    apps
}

/// One day's (received, sent), for one network and app or for all.
fn of_day(day: &Day, network: Option<&str>, app: Option<&str>) -> (u64, u64) {
    day.apps(network)
        .filter(|(name, _)| app.is_none_or(|a| a == *name))
        .fold((0, 0), |sum, (_, a)| (sum.0 + a.0, sum.1 + a.1))
}

/// A dropdown of one choice from `items`, or all of them, each with its data used.
fn picker(
    ui: &mut Ui,
    label: &str,
    all: &str,
    width: f32,
    choice: &mut Option<String>,
    items: &[(&str, u64)],
) {
    let total = items.iter().map(|i| i.1).sum();
    let everything = format!("{all} ({})", format_bytes(total));
    let selected = choice.clone().unwrap_or_else(|| everything.clone());
    // The space given is what a long name is cut to; `width` alone is only a minimum.
    let combo = ui.allocate_ui(vec2(width, 32.0), |ui| {
        ComboBox::from_id_salt(label)
            .selected_text(selected)
            .width(width)
            .truncate()
            .icon(icon::dropdown)
            .show_ui(ui, |ui| {
                ui.selectable_value(choice, None, everything);
                for (name, bytes) in items {
                    let label = format!("{name} ({})", format_bytes(*bytes));
                    ui.selectable_value(choice, Some((*name).to_owned()), label);
                }
            })
    });
    let response = combo
        .inner
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::ComboBox, true, label));
}

pub fn page(history: &mut History, needle: &str, ui: &mut Ui) {
    history.keep_fresh(ui.ctx());
    let range = history.range;
    let days = in_range(&history.days, &history.last_24_hours, range);
    // A copy, so the choice can change while the totals are in use.
    let network = history.network.clone();
    let networks = network_totals(days);
    let apps = totals(days, network.as_deref());
    let all: u64 = apps.iter().map(|a| a.1.0 + a.1.1).sum();

    let mut reload = false;
    // As tall as the controls from the start, or the title is centered on a shorter row.
    let row = vec2(ui.available_width(), 32.0);
    ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
        // Below this the title and the note beside Refresh leave their room to the dropdowns.
        let narrow = row.x < 920.0;
        if !narrow {
            ui.label(RichText::new("Data usage").variation("wght", 600.0));
        }
        let combo = ComboBox::from_id_salt("history-range")
            .selected_text(range.label())
            // Fits the longest choice, so the row holds still when it changes.
            .width(136.0)
            .icon(icon::dropdown)
            .show_ui(ui, |ui| {
                for choice in [Range::Today, Range::Last24Hours, Range::Week, Range::Month] {
                    ui.selectable_value(&mut history.range, choice, choice.label());
                }
            });
        let response = combo
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| {
            let label = format!("Period, {}", range.label());
            WidgetInfo::labeled(egui::Role::ComboBox, true, label)
        });
        // Half of what the other controls leave, so the row fits the smallest window.
        let width = ((row.x - 250.0) / 2.0).min(240.0);
        picker(
            ui,
            "Network shown",
            "All networks",
            width,
            &mut history.network,
            &networks,
        );
        let used: Vec<_> = apps.iter().map(|a| (a.0, a.1.0 + a.1.1)).collect();
        picker(
            ui,
            "Application shown",
            "All applications",
            width,
            &mut history.app,
            &used,
        );
        if history.network != network {
            // The app may not have used the other network.
            history.app = None;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if history.done {
                let button = ui.button("Refresh");
                reload = button.clicked();
                if let Some(read_at) = history.read_at {
                    let note = age(read_at.elapsed().as_secs() / 60);
                    if narrow {
                        button.on_hover_text(note);
                    } else {
                        ui.small(note);
                    }
                }
            } else {
                let note = format!("Read {} of {DAYS} days", history.days.len());
                if narrow {
                    ui.spinner().on_hover_text(note);
                } else {
                    ui.small(note);
                    ui.spinner();
                }
            }
        });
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
    } else if days.is_empty() {
        if range.len() == 1 {
            skeleton(ui, "Download 888.8 MB  Upload 888.8 MB");
        } else {
            bars(days, range.len(), None, None, ui);
        }
        waiting_rows(&table_header(ui), ui);
    } else if days.len() == range.len() && all == 0 {
        ui.label(if network.is_some() {
            "No data was used on this network in this period."
        } else {
            "Windows has no usage records for this period."
        });
    } else {
        let app = history.app.as_deref();
        // One bar has nothing to compare with, so a single day shows its numbers instead.
        if range.len() == 1 {
            let p = theme::palette(ui.visuals().dark_mode);
            let (received, sent) = of_day(&days[0], network.as_deref(), app);
            ui.horizontal(|ui| {
                ui.colored_label(p.primary, format!("Download {}", format_bytes(received)));
                ui.colored_label(p.secondary, format!("Upload {}", format_bytes(sent)));
            });
        } else {
            bars(days, range.len(), network.as_deref(), app, ui);
        }
        table(&apps, needle, ui);
    }
    drop(apps);
    if reload {
        history.load(ui.ctx());
    }
}

/// Oldest on the left, with room for `slots` days. Days not read yet are a stub.
fn bars(days: &[Day], slots: usize, network: Option<&str>, app: Option<&str>, ui: &mut Ui) {
    let p = theme::palette(ui.visuals().dark_mode);
    let values: Vec<_> = days.iter().map(|d| of_day(d, network, app)).collect();
    let top = values.iter().map(|v| v.0 + v.1).max().unwrap_or(0).max(1);
    ui.horizontal(|ui| {
        if days.is_empty() {
            skeleton(ui, RichText::new("Tallest day 888.8 MB").small());
        } else {
            ui.small(format!("Tallest day {}", format_bytes(top)));
        }
        // The bar colors, named.
        ui.colored_label(p.primary, "Download");
        ui.colored_label(p.secondary, "Upload");
    });

    let size = vec2(ui.available_width(), 90.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let step = rect.width() / slots as f32;
    for (back, (day, &(received, sent))) in days.iter().zip(&values).enumerate() {
        let left = rect.left() + step * (slots - 1 - back) as f32;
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
    for back in days.len()..slots {
        let left = rect.left() + step * (slots - 1 - back) as f32;
        let stub = egui::Rect::from_min_max(
            pos2(left + 2.0, rect.bottom() - 16.0),
            pos2(left + step - 2.0, rect.bottom()),
        );
        ui.painter().rect_filled(stub, 2.0, p.container_high);
    }
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        egui::Stroke::new(1.0, p.outline_variant),
    );
}

fn table_header(ui: &mut Ui) -> [f32; 3] {
    header(
        ui,
        [("Application", 0.6), ("Download", 0.2), ("Upload", 0.2)],
    )
}

fn table(apps: &[(&str, (u64, u64))], needle: &str, ui: &mut Ui) {
    let found: Vec<_> = apps
        .iter()
        .filter(|a| a.0.to_lowercase().contains(needle))
        .collect();
    let [app, down, up] = table_header(ui);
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
    fn a_refresh_keeps_the_time_live_counting_started() {
        let mut history = History {
            started: Some(5),
            ..History::default()
        };
        history.load(&egui::Context::default());
        assert_eq!(history.started, Some(5));
    }

    #[test]
    fn a_later_reading_replaces_today_only() {
        let day = |day, bytes| Day {
            month: 7,
            day,
            networks: HashMap::from([(
                "Home".to_owned(),
                HashMap::from([("a.exe".to_owned(), (bytes, 0))]),
            )]),
        };
        let mut history = History {
            days: vec![day(2, 5), day(1, 9)],
            done: true,
            ..History::default()
        };
        let mut receive = |messages: Vec<Message>| {
            history.worker = Some(Worker::spawn(
                || {},
                move |_, send| messages.into_iter().for_each(send),
            ));
            let started = Instant::now();
            history.due = None;
            while history.due.is_none() {
                assert!(started.elapsed() < Duration::from_secs(20));
                history.poll();
            }
            let used = history.days.iter().map(|d| of_day(d, None, None).0);
            (used.collect::<Vec<_>>(), history.error.is_some())
        };
        let done = || Message::Done(Ok(false));
        let read = receive(vec![Message::Part(Part::Day(day(2, 7))), done()]);
        assert_eq!(read, (vec![7, 9], false));
        // Midnight has passed: not today's place.
        let read = receive(vec![Message::Part(Part::Day(day(3, 1))), done()]);
        assert_eq!(read, (vec![7, 9], false));
        let read = receive(vec![Message::Done(Err("busy".to_owned()))]);
        assert_eq!(read, (vec![7, 9], false));
    }

    #[test]
    fn age_reads_in_minutes_then_hours() {
        assert_eq!(age(0), "Read just now");
        assert_eq!(age(59), "Read 59 min ago");
        assert_eq!(age(60), "Read 1 h ago");
    }

    #[test]
    fn days_add_up_per_app_and_network_biggest_first() {
        let day = |used: &[(&str, &str, (u64, u64))]| {
            let mut networks: HashMap<String, HashMap<_, _>> = HashMap::new();
            for &(network, app, bytes) in used {
                let apps = networks.entry(network.to_owned()).or_default();
                apps.insert(app.to_owned(), bytes);
            }
            Day {
                month: 1,
                day: 1,
                networks,
            }
        };
        let days = [
            day(&[
                ("Home", "a", (1, 1)),
                ("Phone", "a", (2, 0)),
                ("Phone", "b", (5, 0)),
            ]),
            day(&[("Home", "a", (10, 2)), ("Cafe", "a", (0, 0))]),
        ];
        assert_eq!(network_totals(&days), [("Home", 14), ("Phone", 7)]);
        assert_eq!(totals(&days, None), [("a", (13, 3)), ("b", (5, 0))]);
        assert_eq!(totals(&days, Some("Phone")), [("b", (5, 0)), ("a", (2, 0))]);
        assert_eq!(of_day(&days[0], None, None), (8, 1));
        assert_eq!(of_day(&days[0], None, Some("a")), (3, 1));
        assert_eq!(of_day(&days[0], Some("Home"), Some("a")), (1, 1));
        assert_eq!(of_day(&days[1], Some("Phone"), None), (0, 0));
    }

    #[test]
    fn a_range_holds_its_own_days_even_while_loading() {
        let day = |day| Day {
            month: 1,
            day,
            networks: HashMap::new(),
        };
        let dates = |read: u16, recent: &Option<Day>, range| -> Vec<u16> {
            let days: Vec<Day> = (0..read).map(|back| day(30 - back)).collect();
            in_range(&days, recent, range)
                .iter()
                .map(|d| d.day)
                .collect()
        };
        assert_eq!(dates(30, &None, Range::Today), [30]);
        assert_eq!(dates(30, &Some(day(99)), Range::Last24Hours), [99]);
        assert_eq!(dates(30, &None, Range::Week), [30, 29, 28, 27, 26, 25, 24]);
        assert_eq!(dates(30, &None, Range::Month).len(), 30);
        assert_eq!(dates(2, &None, Range::Week), [30, 29]);
        assert!(dates(0, &None, Range::Today).is_empty());
        assert!(dates(30, &None, Range::Last24Hours).is_empty());
    }
}
