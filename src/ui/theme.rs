//! Dark theme in the style of Nanoleaf Desktop.

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, TextStyle, vec2};

pub const BG: Color32 = Color32::from_rgb(0x24, 0x25, 0x27);
pub const PANEL: Color32 = Color32::from_rgb(0x2B, 0x2C, 0x2E);
pub const CARD: Color32 = Color32::from_rgb(0x2B, 0x2C, 0x2F);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x34, 0x35, 0x38);
pub const BUTTON: Color32 = Color32::from_rgb(0x3A, 0x3B, 0x3E);
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(0x45, 0x46, 0x4A);
pub const BORDER: Color32 = Color32::from_rgb(0x3A, 0x3B, 0x3E);
pub const TEXT: Color32 = Color32::from_rgb(0xF2, 0xF2, 0xF2);
pub const MUTED: Color32 = Color32::from_rgb(0x9C, 0x9E, 0xA3);
pub const ACCENT: Color32 = Color32::from_rgb(0x2C, 0xE5, 0x9A);
pub const TOGGLE_ON: Color32 = Color32::from_rgb(0x3D, 0xBE, 0x3D);
pub const HEART: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x7A);
pub const DANGER: Color32 = Color32::from_rgb(0xE5, 0x48, 0x4D);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(0x1C, 0x1D, 0x1F);
    v.override_text_color = Some(TEXT);
    v.slider_trailing_fill = true;
    v.selection.bg_fill = Color32::from_rgb(0x1F, 0x8F, 0x63);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    let r = CornerRadius::same(8);
    for (w, fill) in [
        (&mut v.widgets.inactive, BUTTON),
        (&mut v.widgets.hovered, BUTTON_HOVER),
        (&mut v.widgets.active, BUTTON_HOVER),
        (&mut v.widgets.open, BUTTON_HOVER),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = r;
        w.bg_stroke = Stroke::NONE;
    }
    v.widgets.inactive.fg_stroke = Stroke::new(1.5, TEXT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, TEXT);
    v.widgets.active.fg_stroke = Stroke::new(1.5, TEXT);
    v.widgets.noninteractive.corner_radius = r;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    ctx.set_visuals(v);

    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.button_padding = vec2(14.0, 7.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_rail_height = 6.0;
        s.text_styles.insert(TextStyle::Body, FontId::proportional(15.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(15.0));
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.5));
    });
}
