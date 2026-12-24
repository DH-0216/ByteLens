//! Colors, fonts, spacing (dark and light).

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    Theme,
    epaint::text::{FontTweak, VariationCoords},
};

use crate::core::settings::ThemeChoice;
use crate::ui::widgets::icon;

pub struct Palette {
    pub primary: Color32,
    /// Amber for bars and lines, less yellow in light mode.
    pub amber: Color32,
    /// Amber for text and borders, darker in light mode so it stays readable.
    pub secondary: Color32,
    /// Fill of a selected item, and the text on it.
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub background: Color32,
    pub container_lowest: Color32,
    pub container_low: Color32,
    pub container: Color32,
    pub container_high: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline_variant: Color32,
    pub tertiary: Color32,
    pub error: Color32,
    /// The ring of a drive with enough free space, and of one that is almost full.
    pub roomy: Color32,
    pub full: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const DARK: Palette = Palette {
    primary: hex(0x4CD7F6),
    amber: hex(0xFFC814),
    secondary: hex(0xFFC814),
    secondary_container: hex(0x433608),
    on_secondary_container: hex(0xFFC814),
    background: hex(0x0B1326),
    container_lowest: hex(0x060E20),
    container_low: hex(0x131B2E),
    container: hex(0x171F33),
    container_high: hex(0x222A3D),
    on_surface: hex(0xDAE2FD),
    on_surface_variant: hex(0xBCC9CD),
    outline_variant: hex(0x3D494C),
    tertiary: hex(0xFFB873),
    error: hex(0xFFB4AB),
    roomy: hex(0x4ADE80),
    full: hex(0xFF6B6B),
};

pub const LIGHT: Palette = Palette {
    primary: hex(0x00687A),
    amber: hex(0xFFCC66),
    secondary: hex(0x855B00),
    secondary_container: hex(0xFFCC66),
    on_secondary_container: hex(0x3D2F00),
    background: hex(0xFAF8FF),
    container_lowest: hex(0xFFFFFF),
    container_low: hex(0xF2F3FF),
    container: hex(0xEAEDFF),
    container_high: hex(0xE2E7FF),
    on_surface: hex(0x07090F),
    on_surface_variant: hex(0x1F2628),
    outline_variant: hex(0xBCC9CD),
    tertiary: hex(0x8C5000),
    error: hex(0xBA1A1A),
    roomy: hex(0x15803D),
    full: hex(0xBA1A1A),
};

pub fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

pub fn choose(ctx: &egui::Context, choice: ThemeChoice) {
    ctx.set_theme(match choice {
        ThemeChoice::Dark => egui::ThemePreference::Dark,
        ThemeChoice::Light => egui::ThemePreference::Light,
        ThemeChoice::System => egui::ThemePreference::System,
    });
}

/// Selected look of the sidebar and tabs: no borders. Dark mode has a neutral fill and amber
/// text, light mode keeps the amber fill.
pub fn quiet_selection(ui: &mut egui::Ui) {
    let p = palette(ui.visuals().dark_mode);
    let visuals = ui.visuals_mut();
    if visuals.dark_mode {
        visuals.selection.bg_fill = p.container_high;
    }
    let widgets = &mut visuals.widgets;
    for state in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        state.bg_stroke = Stroke::NONE;
    }
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    for (name, family, bytes) in [
        (
            "Inter",
            FontFamily::Proportional,
            &include_bytes!("../../assets/fonts/Inter.ttf")[..],
        ),
        (
            "Source Code Pro",
            FontFamily::Monospace,
            &include_bytes!("../../assets/fonts/SourceCodePro.ttf")[..],
        ),
    ] {
        // Both files are variable fonts; Source Code Pro would otherwise render extra light.
        let tweak = FontTweak {
            coords: VariationCoords::new([("wght", 400.0)]),
            ..Default::default()
        };
        let data = FontData::from_static(bytes).tweak(tweak);
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
        // First in the family; egui's own fonts stay as fallbacks for missing glyphs.
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, name.to_owned());
    }
    fonts.font_data.insert(
        icon::FONT.to_owned(),
        Arc::new(FontData::from_static(lucide_icons::LUCIDE_FONT_BYTES)),
    );
    // A family of its own: its private code points would clash with egui's emoji icons.
    fonts.families.insert(
        FontFamily::Name(icon::FONT.into()),
        vec![icon::FONT.to_owned()],
    );
    fonts
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    for theme in [Theme::Dark, Theme::Light] {
        let p = palette(theme == Theme::Dark);
        ctx.style_mut_of(theme, |style| {
            let v = &mut style.visuals;
            v.panel_fill = p.container_lowest;
            v.window_fill = p.container;
            v.extreme_bg_color = p.container_lowest;
            v.faint_bg_color = p.container_low;
            v.hyperlink_color = p.primary;
            v.warn_fg_color = p.tertiary;
            v.error_fg_color = p.error;
            v.selection.bg_fill = p.secondary_container;
            v.selection.stroke = Stroke::new(1.0, p.on_secondary_container);
            v.window_stroke = Stroke::new(1.0, p.outline_variant);
            v.interact_cursor = Some(egui::CursorIcon::PointingHand);

            let w = &mut v.widgets;
            w.noninteractive.bg_stroke = Stroke::new(1.0, p.outline_variant);
            w.noninteractive.fg_stroke.color = p.on_surface;
            w.inactive.fg_stroke.color = p.on_surface_variant;
            w.inactive.bg_stroke = Stroke::new(1.0, p.outline_variant);
            w.inactive.weak_bg_fill = p.container;
            w.inactive.bg_fill = p.container;
            w.hovered.weak_bg_fill = p.container_high;
            w.hovered.bg_fill = p.container_high;
            w.hovered.bg_stroke = Stroke::new(1.0, p.secondary.gamma_multiply(0.6));
            w.active.bg_stroke = Stroke::new(1.0, p.secondary);
            w.active.weak_bg_fill = p.container_high;
            w.active.bg_fill = p.container_high;
            for state in [
                &mut w.noninteractive,
                &mut w.inactive,
                &mut w.hovered,
                &mut w.active,
                &mut w.open,
            ] {
                state.corner_radius = CornerRadius::same(8);
            }

            for (text_style, size, family) in [
                (TextStyle::Heading, 22.0, FontFamily::Proportional),
                (TextStyle::Body, 14.0, FontFamily::Proportional),
                (TextStyle::Button, 13.0, FontFamily::Proportional),
                (TextStyle::Small, 12.0, FontFamily::Proportional),
                (TextStyle::Monospace, 13.0, FontFamily::Monospace),
            ] {
                style
                    .text_styles
                    .insert(text_style, FontId::new(size, family));
            }

            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 8.0);
            style.animation_time = 0.12;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amber_text_is_readable() {
        let luminance = |c: Color32| {
            let [r, g, b, _] = egui::Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        for p in [&DARK, &LIGHT] {
            for (text, back) in [
                (p.on_secondary_container, p.secondary_container),
                (p.secondary, p.background),
                (p.secondary, p.container_low),
                (p.secondary, p.container_high),
                (p.secondary, p.container_lowest),
            ] {
                let (a, b) = (luminance(text), luminance(back));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "{ratio:.2} for {text:?} on {back:?}");
            }
        }
    }

    #[test]
    fn emoji_in_names_can_be_drawn() {
        let ctx = egui::Context::default();
        apply(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for family in [FontFamily::Monospace, FontFamily::Proportional] {
                let id = FontId::new(14.0, family);
                assert!(ui.fonts_mut(|f| f.has_glyph(&id, '\u{1F425}')));
            }
        });
        output.textures_delta.clear();
    }
}
