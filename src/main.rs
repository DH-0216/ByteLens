// No console window behind the app. Tests keep theirs for their output.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod core;
mod feature;
mod features;
mod ui;

fn main() -> eframe::Result<()> {
    // Counting data and reading protected folders need admin rights, so ask on every launch.
    // If the Windows prompt is declined, carry on without them.
    if !core::admin::is_admin() {
        // The elevated copy starts in another folder, so a relative path must be made whole.
        let folder = std::env::args_os()
            .nth(1)
            .map(|a| std::path::absolute(&a).map_or(a, Into::into));
        if core::admin::restart_as_admin(folder.as_deref()) {
            return Ok(());
        }
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([1000.0, 640.0])
            // Title bar and taskbar; the .exe file icon comes from build.rs.
            .with_icon(icon()),
        ..Default::default()
    };

    eframe::run_native(
        "ByteLens",
        options,
        Box::new(|cc| Ok(Box::new(app::MyApp::new(&cc.egui_ctx)))),
    )
}

fn icon() -> eframe::egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("assets/icon.png is a valid PNG")
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_decodes() {
        assert_eq!(super::icon().width, 256);
    }
}
