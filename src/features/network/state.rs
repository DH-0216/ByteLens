//! Network page state. A background thread reads Windows once a second.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use super::adapters;
use super::connections;
use super::model::{Adapter, Connection};
use crate::core::worker::Worker;

/// Speed samples kept for the chart.
pub const HISTORY: usize = 60;

#[derive(Default)]
pub struct Data {
    pub adapters: Vec<Adapter>,
    pub connections: Vec<Connection>,
    /// (down, up) in bytes per second, oldest first.
    pub speeds: VecDeque<(f64, f64)>,
    pub error: Option<String>,
    pub ready: bool,
}

#[derive(Default, Clone, Copy, PartialEq)]
pub enum Tab {
    #[default]
    Connections,
    ByApp,
    Adapters,
}

#[derive(Default)]
pub struct NetworkState {
    pub data: Arc<Mutex<Data>>,
    pub tab: Tab,
    pub filter: String,
    sampler: Option<Worker<()>>,
}

impl NetworkState {
    /// Starts sampling on the first visit. It runs on so the chart has no gaps.
    pub fn start(&mut self, ctx: &egui::Context) {
        if self.sampler.is_some() {
            return;
        }
        let data = self.data.clone();
        let ctx = ctx.clone();
        self.sampler = Some(Worker::spawn(
            || {},
            move |cancel, _| sample(&data, cancel, &ctx),
        ));
    }
}

/// Publishes into `data` instead of sending messages, which would pile up while unread.
fn sample(data: &Mutex<Data>, cancel: &AtomicBool, ctx: &egui::Context) {
    let mut previous: Option<(Instant, Vec<Adapter>)> = None;
    while !cancel.load(Ordering::Relaxed) {
        let now = Instant::now();
        let adapters = adapters::adapters();
        let connections = connections::connections();
        {
            let mut data = data.lock().unwrap_or_else(|e| e.into_inner());
            data.error = None;
            match adapters {
                Ok(found) => {
                    if let Some((then, before)) = &previous {
                        let seconds = now.duration_since(*then).as_secs_f64();
                        data.speeds
                            .push_back(adapters::speed(before, &found, seconds));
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
            data.ready = true;
        }
        ctx.request_repaint();
        std::thread::sleep(Duration::from_secs(1));
    }
}
