mod app;
mod core;
mod feature;
mod features;
mod ui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions::default();

    eframe::run_native(
        "My First Desktop App",
        options,
        Box::new(|_cc| Ok(Box::new(app::MyApp::default()))),
    )
}
