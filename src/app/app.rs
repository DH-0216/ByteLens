//! Main window: sidebar, header and the active page.

use eframe::egui::{self, Align, Button, Frame, Layout, Margin, RichText, Sense};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::{registry, tray, update_window};
use crate::core::settings::{Backdrop, Settings, Shared};
use crate::core::{glass, instance, shell, startup, update};
use crate::feature::Feature;
use crate::ui::theme;
use crate::ui::widgets::icon::{self, Icon};

pub struct MyApp {
    features: Vec<Box<dyn Feature>>,
    active: usize,
    settings: Shared,
    updater: update::Shared,
    tray: Option<tray_icon::TrayIcon>,
    /// Hide the window once it has opened: Windows started ByteLens, not the user.
    start_hidden: bool,
    backdrop: Backdrop,
    /// What the glass was last set for: the backdrop and dark mode.
    glass_for: Option<(Backdrop, bool)>,
}

impl MyApp {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        let settings = Shared::new(Settings::load().into());
        theme::choose(ctx, settings.borrow().theme);
        let updater = update::Shared::default();
        updater.borrow_mut().check(ctx);
        let mut features = registry::features(&settings, &updater);
        for feature in &mut features {
            feature.start(ctx);
        }
        let shown = ctx.clone();
        instance::listen(move || tray::show_window(&shown));
        let start_hidden = startup::requested() && settings.borrow().tray;
        Self {
            features,
            active: 0,
            settings,
            updater,
            tray: None,
            start_hidden,
            backdrop: Backdrop::Solid,
            glass_for: None,
        }
    }

    /// Matches the window to the chosen theme when that changes.
    fn sync_glass(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let dark = ctx.theme() == egui::Theme::Dark;
        let chosen = self.settings.borrow().backdrop;
        let wanted = Some((chosen, dark));
        let window = match frame.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(window)) => Some(window.hwnd.get() as _),
            _ => None,
        };
        // winit goes back to the Windows theme whenever any Windows setting changes.
        let reset = window.and_then(glass::is_dark).is_some_and(|is| is != dark);
        if self.glass_for == wanted && !reset {
            return;
        }
        self.glass_for = wanted;
        self.backdrop = if glass::supported() {
            chosen
        } else {
            Backdrop::Solid
        };
        theme::set_backdrop(ctx, self.backdrop);
        if let Some(window) = window {
            glass::apply(window, self.backdrop, dark);
        }
    }

    /// Adds or removes the tray icon when the setting changes.
    fn sync_tray(&mut self, ctx: &egui::Context) {
        let mut settings = self.settings.borrow_mut();
        if settings.tray == self.tray.is_some() {
            return;
        }
        self.tray = None;
        if settings.tray {
            match tray::icon(ctx) {
                Ok(icon) => self.tray = Some(icon),
                Err(e) => {
                    settings.tray = false;
                    settings.error = Some(format!("Could not add the tray icon: {e}"));
                }
            }
        }
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, index: usize) {
        let selected = self.active == index;
        let button = Button::selectable(selected, self.features[index].name());
        // Left padding leaves room for the icon painted over the button.
        let response = ui
            .scope(|ui| {
                ui.spacing_mut().button_padding.x = 34.0;
                theme::quiet_selection(ui);
                ui.add(button.min_size(egui::vec2(0.0, 34.0)))
            })
            .inner;
        let color = if selected {
            ui.visuals().selection.stroke.color
        } else {
            ui.style().interact(&response).text_color()
        };
        let center = icon::leading(response.rect);
        icon::paint(
            ui.painter(),
            center,
            16.0,
            self.features[index].icon(),
            color,
        );
        if response.clicked() {
            self.active = index;
        }
    }
}

impl eframe::App for MyApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.sync_tray(ctx);
        self.sync_glass(ctx, frame);
        self.updater.borrow_mut().poll();
        let closing = ctx.input(|i| i.viewport().close_requested()) && !tray::quitting();
        // Without the icon there would be no way back to a hidden window.
        if self.tray.is_some() && (closing || self.start_hidden) {
            if closing {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        self.start_hidden = false;
    }

    /// Clear, so the Windows glass shows through the panels.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let p = theme::palette(ui.visuals().dark_mode);
        let fills = theme::fills(ui.visuals().dark_mode, self.backdrop);
        let last = self.features.len() - 1;

        egui::Panel::left("sidebar")
            .exact_size(220.0)
            .resizable(false)
            .frame(Frame::new().fill(fills.sidebar).inner_margin(16))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(24.0), Sense::hover());
                    icon::logo(ui.painter(), rect.center(), 22.0, p.primary);
                    let name = RichText::new("ByteLens")
                        .size(16.0)
                        .variation("wght", 600.0);
                    ui.label(name.color(p.on_surface));
                });
                ui.add_space(16.0);
                ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                    for index in 0..last {
                        self.nav_item(ui, index);
                    }
                });
                ui.with_layout(
                    Layout::bottom_up(Align::LEFT).with_cross_justify(true),
                    |ui| {
                        self.nav_item(ui, last);
                        ui.separator();
                    },
                );
            });

        egui::Panel::top("header")
            .exact_size(64.0)
            .frame(
                Frame::new()
                    .fill(fills.page)
                    // Right matches the sidebar's padding on the far left.
                    .inner_margin(Margin {
                        left: 24,
                        right: 20,
                        top: 0,
                        bottom: 0,
                    }),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let title = RichText::new(self.features[self.active].title()).heading();
                    ui.label(title.variation("wght", 600.0).color(p.on_surface));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        about_button(ui);
                        self.features[self.active].header(ui);
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(fills.page)
                    // The deeper bottom margin is the strip the GitHub icon sits in.
                    .inner_margin(Margin {
                        left: 24,
                        right: 24,
                        top: 24,
                        bottom: 52,
                    }),
            )
            .show(ui, |ui| self.features[self.active].ui(ui));

        github_button(ui);
        update_window::show(ui.ctx(), &mut self.updater.borrow_mut());
    }
}

/// The info button in the header and the small window it opens.
fn about_button(ui: &mut egui::Ui) {
    let response = icon::button(ui, Icon::Info, 16.0, 28.0, "About ByteLens");

    egui::Popup::from_toggle_button_response(&response).show(|ui| {
        ui.set_width(260.0);
        ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
            ui.label(
                RichText::new("ByteLens")
                    .size(16.0)
                    .variation("wght", 600.0),
            );
            ui.small(concat!("Version ", env!("CARGO_PKG_VERSION")));
            ui.label(env!("CARGO_PKG_DESCRIPTION"));
            ui.label("It never deletes, moves or changes your files.");
            ui.separator();
            ui.small("Developed by DH-0216");
            if ui.link(RichText::new("View on GitHub").small()).clicked() {
                shell::open_url(env!("CARGO_PKG_REPOSITORY"));
            }
        });
    });
}

/// The link to the source code, in the bottom right corner of the window.
fn github_button(ui: &egui::Ui) {
    egui::Area::new(egui::Id::unique("github"))
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-22.0, -8.0))
        .show(ui.ctx(), |ui| {
            let label = "Open ByteLens on GitHub";
            if icon::button(ui, Icon::Github, 16.0, 24.0, label).clicked() {
                shell::open_url(env!("CARGO_PKG_REPOSITORY"));
            }
        });
}
