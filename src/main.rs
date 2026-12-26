// No console window behind the app. Tests keep theirs for their output.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod core;
mod feature;
mod features;
mod ui;

fn main() -> eframe::Result<()> {
    // The elevated copy starts in another folder, so a relative path must be made whole.
    let argument = std::env::args_os().nth(1).map(|a| {
        if a == core::startup::FLAG {
            return a;
        }
        std::path::absolute(&a).map_or(a, Into::into)
    });
    // A folder to scan gets a window of its own.
    let shared = argument.is_none() || core::startup::requested();
    // Before asking for rights: the copy that is already running needs none to show its window.
    if shared && core::instance::show_running() {
        return Ok(());
    }
    // Counting data and reading protected folders need admin rights, so ask on every launch.
    // If the Windows prompt is declined, carry on without them.
    if !core::admin::is_admin() && core::admin::restart_as_admin(argument.as_deref()) {
        return Ok(());
    }
    // Another copy may have started while Windows was asking.
    if shared && !core::instance::claim() {
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([1000.0, 640.0])
            // For the glass themes. The other colors cover it completely.
            .with_transparent(true)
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
