//! Small hand-painted widgets: toggle switch, palette strip, tile, heart, menu dots, sun, info icon.

use super::theme::*;
use crate::color::Rgb;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, pos2, vec2};

pub fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(54.0, 30.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let p = ui.painter();
    let track = egui::lerp(egui::Rgba::from(Color32::from_rgb(0x55, 0x56, 0x5A))..=egui::Rgba::from(TOGGLE_ON), t);
    p.rect_filled(rect, CornerRadius::same(15), Color32::from(track));
    let x = egui::lerp(rect.left() + 15.0..=rect.right() - 15.0, t);
    p.circle_filled(pos2(x, rect.center().y), 11.5, Color32::WHITE);
    resp.on_hover_text(if *on { "Turn the lights off" } else { "Turn the lights on" })
}

/// A rounded strip split into equal segments, one per colour.
pub fn palette_strip(ui: &Ui, rect: Rect, colors: &[Rgb]) {
    let p = ui.painter();
    if colors.is_empty() {
        p.rect_filled(rect, CornerRadius::same(4), BUTTON);
        return;
    }
    let r = (rect.height() / 2.0) as u8;
    let w = rect.width() / colors.len() as f32;
    for (i, &c) in colors.iter().enumerate() {
        let seg = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top()), vec2(w + 0.5, rect.height()));
        let first = i == 0;
        let last = i + 1 == colors.len();
        let cr = CornerRadius {
            nw: if first { r } else { 0 },
            sw: if first { r } else { 0 },
            ne: if last { r } else { 0 },
            se: if last { r } else { 0 },
        };
        p.rect_filled(seg, cr, c32(c));
    }
}

/// The header tile: a little pegboard whose holes glow with the current colours.
pub fn dock_tile(ui: &mut Ui, size: f32, colors: &[Rgb], lit: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(16), Color32::from_rgb(0x1A, 0x1B, 0x1D));
    let cell = size / 4.0;
    for row in 0..3 {
        for col in 0..3 {
            let i = row * 3 + col;
            let c = if !lit || colors.is_empty() {
                Color32::from_rgb(0x3A, 0x3B, 0x3E)
            } else {
                c32(colors[i * colors.len() / 9])
            };
            let center = rect.min + vec2(cell * (col as f32 + 1.0), cell * (row as f32 + 1.0));
            if lit {
                p.circle_filled(center, cell * 0.42, c.gamma_multiply(0.25));
            }
            p.circle_filled(center, cell * 0.24, c);
        }
    }
}

fn heart_shape(center: Pos2, r: f32, color: Color32) -> Vec<Shape> {
    let lobe = r * 0.52;
    let l = pos2(center.x - r * 0.48, center.y - r * 0.25);
    let rr = pos2(center.x + r * 0.48, center.y - r * 0.25);
    let tri = vec![
        pos2(center.x - r * 0.97, center.y - r * 0.08),
        pos2(center.x, center.y + r * 0.9),
        pos2(center.x + r * 0.97, center.y - r * 0.08),
    ];
    vec![
        Shape::circle_filled(l, lobe, color),
        Shape::circle_filled(rr, lobe, color),
        Shape::convex_polygon(tri, color, Stroke::NONE),
    ]
}

pub fn heart_button(ui: &mut Ui, rect: Rect, id: egui::Id, filled: bool) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    let color = if filled {
        HEART
    } else if resp.hovered() {
        Color32::from_rgb(0xC8, 0xC9, 0xCC)
    } else {
        Color32::from_rgb(0x6A, 0x6B, 0x70)
    };
    ui.painter().extend(heart_shape(rect.center(), 9.0, color));
    resp.on_hover_text(if filled { "Remove from favourites" } else { "Add to favourites" })
}

/// The same heart as on the scene cards, as a non-interactive icon inside text.
pub fn heart_icon(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size * 2.0, size * 2.0), Sense::hover());
    ui.painter().extend(heart_shape(rect.center(), size, Color32::from_rgb(0x6A, 0x6B, 0x70)));
}

pub fn dots_button(ui: &mut Ui, rect: Rect, id: egui::Id) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), BUTTON_HOVER);
    }
    for dy in [-6.0, 0.0, 6.0] {
        p.circle_filled(rect.center() + vec2(0.0, dy), 2.0, TEXT);
    }
    resp
}

pub fn sun(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let stroke = Stroke::new(1.6, Color32::from_rgb(0xD8, 0xD9, 0xDC));
    p.circle_stroke(c, 5.0, stroke);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let d = vec2(a.cos(), a.sin());
        p.line_segment([c + d * 8.0, c + d * 11.0], stroke);
    }
}

pub fn gear_button(ui: &mut Ui) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), if resp.hovered() { BUTTON_HOVER } else { BUTTON });
    let c = rect.center();
    let stroke = Stroke::new(2.0, TEXT);
    // eight teeth
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let d = vec2(a.cos(), a.sin());
        p.line_segment([c + d * 8.0, c + d * 11.5], Stroke::new(4.0, TEXT));
    }
    p.circle_filled(c, 8.5, TEXT);
    p.circle_filled(c, 4.5, if resp.hovered() { BUTTON_HOVER } else { BUTTON });
    let _ = stroke;
    resp.on_hover_text("Settings")
}

/// A wide flat button like "Add scene  +".
pub fn bar_button(ui: &mut Ui, label: &str, right: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), if resp.hovered() { BUTTON_HOVER } else { BUTTON });
    p.text(
        pos2(rect.left() + 22.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(15.0),
        TEXT,
    );
    p.text(
        pos2(rect.right() - 24.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        right,
        egui::FontId::proportional(24.0),
        TEXT,
    );
    resp
}

pub fn swatch(ui: &mut Ui, color: Rgb, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.circle_stroke(rect.center(), 18.0, Stroke::new(2.0, TEXT));
    } else if resp.hovered() {
        p.circle_stroke(rect.center(), 18.0, Stroke::new(1.5, MUTED));
    }
    p.circle_filled(rect.center(), 14.0, c32(color));
    resp
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> Rgb {
    let h6 = (h.rem_euclid(1.0)) * 6.0;
    let c = v * s;
    let x = c * (1.0 - ((h6 % 2.0) - 1.0).abs());
    let (r, g, b) = match h6 as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r, g, b].map(|u| ((u + m) * 255.0).round() as u8)
}

/// Hue and saturation of a colour (value is ignored: the dock's brightness slider covers it).
pub fn rgb_to_hs(c: Rgb) -> (f32, f32) {
    let [r, g, b] = c.map(|u| u as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    if max == 0.0 || d == 0.0 {
        return (0.0, 0.0);
    }
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, d / max)
}

/// A field with hue left to right and saturation top (full colour) to bottom (white).
pub fn hue_sat_field(ui: &mut Ui, hs: &mut (f32, f32), height: f32) -> Response {
    let w = ui.available_width();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, height), Sense::click_and_drag());
    if resp.is_pointer_button_down_on() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let h = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 0.999);
            let s = 1.0 - ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
            if (h, s) != *hs {
                *hs = (h, s);
                resp.mark_changed();
            }
        }
    }
    let (nx, ny) = (48u32, 6u32);
    let mut mesh = egui::Mesh::default();
    for j in 0..=ny {
        for i in 0..=nx {
            let (fx, fy) = (i as f32 / nx as f32, j as f32 / ny as f32);
            let c = hsv_to_rgb(fx.min(0.999), 1.0 - fy, 1.0);
            mesh.colored_vertex(pos2(rect.left() + rect.width() * fx, rect.top() + rect.height() * fy), c32(c));
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let a = j * (nx + 1) + i;
            mesh.add_triangle(a, a + 1, a + nx + 2);
            mesh.add_triangle(a, a + nx + 2, a + nx + 1);
        }
    }
    let p = ui.painter();
    p.add(mesh);
    p.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.0, BORDER), egui::StrokeKind::Outside);
    let marker = pos2(rect.left() + hs.0 * rect.width(), rect.top() + (1.0 - hs.1) * rect.height());
    p.circle_filled(marker, 11.0, c32(hsv_to_rgb(hs.0, hs.1, 1.0)));
    p.circle_stroke(marker, 11.0, Stroke::new(3.0, Color32::WHITE));
    p.circle_stroke(marker, 13.0, Stroke::new(1.0, Color32::from_black_alpha(120)));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trip() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), [255, 0, 0]);
        assert_eq!(hsv_to_rgb(1.0 / 3.0, 1.0, 1.0), [0, 255, 0]);
        assert_eq!(hsv_to_rgb(0.5, 0.0, 1.0), [255, 255, 255]);
        let (h, s) = rgb_to_hs([0x3F, 0xFF, 0xB5]);
        let back = hsv_to_rgb(h, s, 1.0);
        assert!(back.iter().zip([0x3F, 0xFF, 0xB5]).all(|(a, b)| (*a as i32 - b as i32).abs() <= 1), "{back:?}");
    }
}

/// A small "i" in a circle. Hover shows `text` as a tooltip; a click (or tap) pins it
/// open, for people who don't hover.
pub fn info_icon(ui: &mut Ui, text: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let hot = resp.hovered() || resp.has_focus();
    let color = if hot { TEXT } else { MUTED };
    let p = ui.painter();
    let c = rect.center();
    p.circle_stroke(c, 7.5, Stroke::new(1.3, color));
    p.circle_filled(c + vec2(0.0, -3.4), 1.1, color);
    p.line_segment([c + vec2(0.0, -0.8), c + vec2(0.0, 3.8)], Stroke::new(1.6, color));
    let resp = resp.on_hover_cursor(egui::CursorIcon::Help);
    let pinned = egui::Popup::from_toggle_button_response(&resp)
        .show(|ui| {
            ui.set_max_width(280.0);
            ui.label(text);
        })
        .is_some();
    if pinned { resp } else { resp.on_hover_text(text) }
}
