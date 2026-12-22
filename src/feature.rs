//! The `Feature` trait every feature follows.

use eframe::egui;

use crate::ui::widgets::icon::Icon;

pub trait Feature {
    fn name(&self) -> &'static str;
    fn icon(&self) -> Icon;
    fn title(&self) -> &'static str;
    /// Controls shown at the right of the page header.
    fn header(&mut self, _ui: &mut egui::Ui) {}
    fn ui(&mut self, ui: &mut egui::Ui);
}
