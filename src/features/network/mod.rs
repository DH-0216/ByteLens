//! Network feature.

mod adapters;
mod connections;
mod history;
mod history_view;
mod model;
mod names;
mod state;
mod traffic;
mod view;

use eframe::egui;

use crate::feature::Feature;
use crate::ui::widgets::icon::Icon;
use crate::ui::widgets::search::search;

#[derive(Default)]
pub struct Network {
    state: state::NetworkState,
}

impl Feature for Network {
    fn name(&self) -> &'static str {
        "Network"
    }

    fn icon(&self) -> Icon {
        Icon::ChartNoAxesCombined
    }

    fn title(&self) -> &'static str {
        "Network usage"
    }

    fn start(&mut self, ctx: &egui::Context) {
        self.state.start(ctx);
        self.state.history.load(ctx);
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        search(ui, &mut self.state.filter, "Filter apps or addresses...");
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        view::page(&mut self.state, ui);
    }
}
