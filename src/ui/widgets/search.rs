//! The page header's filter box. Ctrl+K focuses it.

use eframe::egui::{self, TextEdit, Ui};

/// Returns true when the text changed.
pub fn search(ui: &mut Ui, text: &mut String, hint: &str) -> bool {
    let edit = TextEdit::singleline(text)
        .hint_text(format!("{hint}  Ctrl+K"))
        .desired_width(260.0);
    let response = ui.add(edit);
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
        response.request_focus();
    }
    response.changed()
}
