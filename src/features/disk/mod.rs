//! Disk feature: implements `Feature` (name, icon, ui).

mod health;
mod model;
mod scanner;
mod speed;
mod state;
mod types;
mod view;
mod watch;

use eframe::egui;

use crate::core::settings::Shared;
use crate::feature::Feature;
use crate::ui::widgets::icon::Icon;

pub struct Disk {
    state: state::DiskState,
}

impl Disk {
    pub fn new(settings: Shared) -> Self {
        Self {
            state: state::DiskState::new(settings),
        }
    }
}

impl Feature for Disk {
    fn name(&self) -> &'static str {
        "Disk"
    }

    fn icon(&self) -> Icon {
        Icon::HardDrive
    }

    fn title(&self) -> &'static str {
        "Disk usage"
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        view::filter(&mut self.state, ui);
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        view::page(&mut self.state, ui);
    }
}
