//! Network page state. A background thread reads Windows once a second.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use super::adapters;
use super::connections;
use super::history_view::History;
use super::model::{Adapter, Connection};
use super::traffic::{self, Key, Totals, Trace};
use crate::core::admin;
use crate::core::worker::Worker;

/// Speed samples kept for the chart.
pub const HISTORY: usize = 60;

#[derive(Default)]
pub struct Data {
    pub adapters: Vec<Adapter>,
    pub connections: Vec<Connection>,
    /// (down, up) in bytes per second, oldest first.
    pub speeds: VecDeque<(f64, f64)>,
    /// (received, sent) through all adapters since ByteLens started.
    pub moved: (u64, u64),
    pub error: Option<String>,
    pub ready: bool,
    /// (received, sent) since the trace started. Empty without admin rights.
    pub app_bytes: HashMap<String, (u64, u64)>,
    pub connection_bytes: HashMap<Key, (u64, u64)>,
    /// Whether bytes are being counted.
    pub counting: bool,
}

/// Where the total data card starts counting.
#[derive(Default, Clone, Copy, PartialEq)]
pub enum Since {
    #[default]
    PcStart,
    AppStart,
    Connection,
}

impl Since {
    pub fn label(self) -> &'static str {
        match self {
            Since::PcStart => "Since PC start",
            Since::AppStart => "Since ByteLens start",
            Since::Connection => "This connection",
        }
    }
}

impl Data {
    /// (received, sent) since the chosen start. `before_start` is what the PC had already used
    /// when ByteLens started, or what to show while that is unknown.
    pub fn used<'a>(
        &self,
        since: Since,
        before_start: Result<(u64, u64), &'a str>,
    ) -> Result<(u64, u64), &'a str> {
        match since {
            Since::PcStart => before_start.map(|b| (b.0 + self.moved.0, b.1 + self.moved.1)),
            Since::AppStart => Ok(self.moved),
            Since::Connection => Ok(self
                .adapters
                .iter()
                .fold((0, 0), |sum, a| (sum.0 + a.received, sum.1 + a.sent))),
        }
    }

    /// Moves one tick of traffic into the totals.
    fn count(&mut self, new: Totals, names: &HashMap<u32, String>) {
        // Closed connections keep counting toward their app, but their own entry goes.
        let open: HashSet<Key> = self
            .connections
            .iter()
            .map(|c| traffic::key(c.pid, c.local, c.remote))
            .collect();
        self.connection_bytes
            .retain(|key, _| open.contains(key) || new.contains_key(key));
        for (key, (received, sent)) in new {
            let app = names
                .get(&key.0)
                .cloned()
                .unwrap_or_else(|| format!("Process {}", key.0));
            for total in [
                self.app_bytes.entry(app).or_default(),
                self.connection_bytes.entry(key).or_default(),
            ] {
                total.0 += received;
                total.1 += sent;
            }
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
pub enum Tab {
    #[default]
    ByApp,
    Connections,
    Adapters,
    History,
}

#[derive(Default)]
pub struct NetworkState {
    pub data: Arc<Mutex<Data>>,
    pub tab: Tab,
    pub since: Since,
    pub filter: String,
    pub history: History,
    /// Apps whose connections are shown.
    pub expanded: BTreeSet<String>,
    /// Why bytes are not being counted, despite admin rights.
    pub trace_error: Option<String>,
    sampler: Option<Worker<()>>,
    /// Held here so that closing the window stops the trace session.
    trace: Option<Trace>,
}

impl NetworkState {
    /// Why the data used figures are missing or have stopped.
    pub fn counting_problem(&self) -> Option<&str> {
        if self.trace.as_ref().is_some_and(Trace::lost) {
            Some("Counting stopped. Another ByteLens window may have taken over.")
        } else {
            self.trace_error.as_deref()
        }
    }

    /// Starts sampling when the app opens, so the chart and the byte counts miss nothing.
    pub fn start(&mut self, ctx: &egui::Context) {
        if self.sampler.is_some() {
            return;
        }
        if admin::is_admin() {
            match Trace::start() {
                Ok(trace) => self.trace = Some(trace),
                Err(e) => self.trace_error = Some(format!("Could not count data used: {e}")),
            }
        }
        let totals = self.trace.as_ref().map(Trace::totals);
        let data = self.data.clone();
        let ctx = ctx.clone();
        self.sampler = Some(Worker::spawn(
            || {},
            move |cancel, _| sample(&data, totals.as_deref(), cancel, &ctx),
        ));
    }
}

/// Publishes into `data` instead of sending messages, which would pile up while unread.
fn sample(
    data: &Mutex<Data>,
    totals: Option<&Mutex<Totals>>,
    cancel: &AtomicBool,
    ctx: &egui::Context,
) {
    // Kept from the last tick, to name a process that has just exited.
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut previous: Option<(Instant, Vec<Adapter>)> = None;
    while !cancel.load(Ordering::Relaxed) {
        let now = Instant::now();
        let adapters = adapters::adapters();
        let connections = connections::connections();
        let traffic = totals.map(|totals| {
            names.extend(connections::process_names());
            std::mem::take(&mut *totals.lock().unwrap_or_else(|e| e.into_inner()))
        });
        {
            let mut data = data.lock().unwrap_or_else(|e| e.into_inner());
            data.error = None;
            match adapters {
                Ok(found) => {
                    if let Some((then, before)) = &previous {
                        let seconds = now.duration_since(*then).as_secs_f64();
                        let (down, up) = adapters::speed(before, &found, seconds);
                        data.moved.0 += (down * seconds) as u64;
                        data.moved.1 += (up * seconds) as u64;
                        data.speeds.push_back((down, up));
                        if data.speeds.len() > HISTORY {
                            data.speeds.pop_front();
                        }
                    }
                    previous = Some((now, found.clone()));
                    data.adapters = found;
                }
                Err(e) => data.error = Some(format!("Could not read adapters: {e}")),
            }
            match connections {
                Ok(found) => data.connections = found,
                Err(e) => data.error = Some(format!("Could not read connections: {e}")),
            }
            if let Some(traffic) = traffic {
                data.count(traffic, &names);
                data.counting = true;
            }
            data.ready = true;
        }
        ctx.request_repaint();
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_used_depends_on_where_counting_starts() {
        let data = Data {
            moved: (5, 2),
            adapters: vec![Adapter {
                received: 3,
                sent: 1,
                ..Adapter::default()
            }],
            ..Data::default()
        };
        assert_eq!(data.used(Since::PcStart, Ok((100, 10))), Ok((105, 12)));
        assert_eq!(data.used(Since::PcStart, Err("...")), Err("..."));
        assert_eq!(data.used(Since::AppStart, Err("...")), Ok((5, 2)));
        assert_eq!(data.used(Since::Connection, Err("...")), Ok((3, 1)));
    }

    #[test]
    fn traffic_adds_up_per_app_and_closed_connections_are_dropped() {
        let at = |port| std::net::SocketAddr::from(([10, 0, 0, 1], port));
        let (first, second) = (traffic::key(1, at(1), at(2)), traffic::key(1, at(3), at(4)));
        let names = HashMap::from([(1, "a.exe".to_owned())]);
        let mut data = Data::default();
        data.count(Totals::from([(first, (10, 1))]), &names);
        // Neither connection is listed as open, so the first one's own entry goes.
        data.count(Totals::from([(second, (5, 2))]), &names);
        assert_eq!(data.app_bytes["a.exe"], (15, 3));
        assert_eq!(data.connection_bytes, HashMap::from([(second, (5, 2))]));
    }
}
