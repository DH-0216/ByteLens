//! Main window: sidebar and the active page.

use eframe::egui;

#[derive(Default)]
pub struct MyApp {
    name: String,
    counter: i32,
}

impl eframe::App for MyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("My First Rust Desktop Application");

            ui.separator();

            ui.label("Enter your name:");

            ui.text_edit_singleline(&mut self.name);

            if ui.button("Say Hello").clicked() {
                println!("Hello, {}!", self.name);
            }

            ui.separator();

            ui.heading("Counter");

            ui.horizontal(|ui| {
                if ui.button("-").clicked() {
                    self.counter -= 1;
                }

                ui.label(self.counter.to_string());

                if ui.button("+").clicked() {
                    self.counter += 1;
                }
            });
        });
    }
}
