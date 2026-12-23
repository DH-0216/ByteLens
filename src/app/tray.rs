//! The icon in the system tray, there while "Keep running in the tray" is on.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{Context, ViewportCommand};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const OPEN: &str = "open";
const QUIT: &str = "quit";

/// Set by `quit`. Closing the window then ends the app instead of hiding it.
static QUITTING: AtomicBool = AtomicBool::new(false);

pub fn quitting() -> bool {
    QUITTING.load(Ordering::Relaxed)
}

/// Ends the app, even while closing the window would only hide it.
pub fn quit(ctx: &Context) {
    QUITTING.store(true, Ordering::Relaxed);
    ctx.send_viewport_cmd(ViewportCommand::Close);
}

pub fn show_window(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}

/// Dropping the icon removes it from the tray.
pub fn icon(ctx: &Context) -> Result<TrayIcon, Box<dyn std::error::Error>> {
    // Before the icon exists: a mouse event that finds no handler switches handlers off for good.
    let handler = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            show_window(&handler);
        }
    }));
    let handler = ctx.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if event.id() == QUIT {
            quit(&handler);
        } else {
            show_window(&handler);
        }
    })));

    let menu = Menu::with_items(&[
        &MenuItem::with_id(OPEN, "Open ByteLens", true, None),
        &MenuItem::with_id(QUIT, "Quit ByteLens", true, None),
    ])?;
    Ok(TrayIconBuilder::new()
        // The .exe icon, number 1 in assets/icon.rc.
        .with_icon(Icon::from_resource(1, None)?)
        .with_tooltip("ByteLens")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?)
}
