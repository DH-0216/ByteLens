//! Main window: sidebar, header and the active page.

use eframe::egui::{self, Align, Button, Frame, Layout, Margin, RichText, Sense, WidgetInfo};

use super::registry;
use crate::core::admin::NETWORK_ARGUMENT;
use crate::core::settings::{Settings, Shared, ThemeChoice};
use crate::feature::Feature;
use crate::ui::theme;
use crate::ui::widgets::icon::{self, Icon};

pub struct MyApp {
    features: Vec<Box<dyn Feature>>,
    active: usize,
    settings: Shared,
}

impl MyApp {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        let settings = Shared::new(Settings::load().into());
        theme::choose(ctx, settings.borrow().theme);
        let features = registry::features(&settings);
        let network = std::env::args().any(|a| a == NETWORK_ARGUMENT);
        let active = features
            .iter()
            .position(|f| network && f.name() == "Network")
            .unwrap_or(0);
        Self {
            features,
            active,
            settings,
        }
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, index: usize) {
        let selected = self.active == index;
        let button = Button::selectable(selected, self.features[index].name());
        // Left padding leaves room for the icon painted over the button.
        let response = ui
            .scope(|ui| {
                ui.spacing_mut().button_padding.x = 34.0;
                // The design has no border on sidebar rows.
                ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let p = theme::palette(ui.visuals().dark_mode);
        let last = self.features.len() - 1;

        egui::Panel::left("sidebar")
            .exact_size(220.0)
            .resizable(false)
            .frame(Frame::new().fill(p.container_lowest).inner_margin(16))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(24.0), Sense::hover());
                    icon::paint(ui.painter(), rect.center(), 22.0, Icon::Logo, p.primary);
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
                    ui.add_enabled(false, Button::new("More coming soon").frame(false));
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
                    .fill(p.background)
                    .inner_margin(Margin::symmetric(24, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let title = RichText::new(self.features[self.active].title()).heading();
                    ui.label(title.variation("wght", 600.0).color(p.on_surface));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (label, next, glyph) = if ui.visuals().dark_mode {
                            ("Switch to light mode", ThemeChoice::Light, Icon::Sun)
                        } else {
                            ("Switch to dark mode", ThemeChoice::Dark, Icon::Moon)
                        };
                        let response = ui.add(Button::new("").min_size(egui::Vec2::splat(36.0)));
                        let color = ui.style().interact(&response).text_color();
                        icon::paint(ui.painter(), response.rect.center(), 16.0, glyph, color);
                        // Icon-only, so screen readers need the label.
                        response
                            .widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, label));
                        if response.on_hover_text(label).clicked() {
                            theme::choose(ui.ctx(), next);
                            let mut settings = self.settings.borrow_mut();
                            settings.theme = next;
                            settings.save();
                        }
                        self.features[self.active].header(ui);
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.background).inner_margin(24))
            .show(ui, |ui| self.features[self.active].ui(ui));
    }
}
