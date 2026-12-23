//! Application window and local editing state.
//!
//! The service owns the configuration and returns the full state with each successful reply. The window caches the latest snapshot.

mod theme;
mod widgets;

use crate::color::{ColorOrder, Rgb, parse_hex, to_hex};
use crate::config::{MAX_COLORS, MAX_PERIOD, MIN_PERIOD, Mode, Scene, Settings};
use crate::desktop::{self, APP_ID};
use crate::effects::{Animator, Effect};
use crate::ipc::{Client, Request, Response, State};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Layout, Margin, RichText, Sense, Stroke, StrokeKind,
    pos2, vec2,
};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use theme::*;
use widgets::c32;

const SWATCHES: [Rgb; 14] = [
    [255, 255, 255],
    [255, 214, 170],
    [255, 147, 41],
    [255, 0, 0],
    [255, 90, 0],
    [255, 200, 0],
    [0, 255, 0],
    [14, 122, 13],
    [0, 255, 200],
    [0, 160, 255],
    [0, 0, 255],
    [128, 0, 255],
    [255, 0, 255],
    [255, 60, 120],
];

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    All,
    Basic,
    Favourites,
}

enum Dialog {
    None,
    Editor(Scene),
    Settings(Settings),
    Delete(u32, String),
}

struct App {
    client: Option<Client>,
    state: Option<State>,
    error: Option<(String, Instant)>,
    last_poll: Instant,
    tab: Tab,
    dialog: Dialog,
    pending: Option<Request>,
    last_sent: Instant,
    brightness_drag: Option<f32>,
    speed_drag: Option<f32>,
    basic: Option<Color32>,
    hex_input: String,
    preview: Animator,
    preview_cycle: f64,
    preview_scene: Option<u32>,
    last_frame: Instant,
    hs: Option<(f32, f32)>,
    /// Palette index and picker state for the selected scene color.
    picker: Option<(usize, widgets::PickerState)>,
    /// Set when a second launch requests focus for this window.
    raise: Arc<AtomicBool>,
}

fn connect_or_start() -> Option<Client> {
    if let Ok(c) = Client::connect() {
        return Some(c);
    }
    let _ = desktop::spawn_self(&["--service"]);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(c) = Client::connect() {
            return Some(c);
        }
    }
    None
}

/// Returns the socket path used by subsequent launches to raise this window.
fn window_socket_path() -> PathBuf {
    crate::ipc::socket_path().with_file_name("pegboard-lights-window.sock")
}

/// Returns true if the focus request was sent to an existing window.
fn raise_existing(path: &PathBuf) -> bool {
    match UnixStream::connect(path) {
        Ok(mut s) => s.write_all(b"raise\n").is_ok(),
        Err(_) => false,
    }
}

fn listen_for_raise(listener: UnixListener, ctx: egui::Context, flag: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        for mut conn in listener.incoming().flatten() {
            let _ = conn.set_read_timeout(Some(Duration::from_millis(200)));
            let _ = conn.read(&mut [0u8; 16]);
            flag.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
    });
}

pub fn run() -> i32 {
    let sock = window_socket_path();
    if raise_existing(&sock) {
        return 0;
    }
    let _ = std::fs::remove_file(&sock); // A crash can leave a stale socket.
    let listener = UnixListener::bind(&sock).ok();
    let code = open_window(listener);
    let _ = std::fs::remove_file(&sock);
    code
}

fn open_window(listener: Option<UnixListener>) -> i32 {
    let client = connect_or_start();
    let icon = egui::IconData { rgba: desktop::icon_rgba(64), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Pegboard Lights")
            .with_app_id(APP_ID)
            .with_inner_size([640.0, 800.0])
            .with_min_inner_size([560.0, 600.0])
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Pegboard Lights",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let app = App::new(client);
            if let Some(l) = listener {
                listen_for_raise(l, cc.egui_ctx.clone(), app.raise.clone());
            }
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("pegboard-lights: could not open window: {e}");
            1
        }
    }
}

impl App {
    fn new(client: Option<Client>) -> Self {
        let mut app = App {
            client,
            state: None,
            error: None,
            last_poll: Instant::now() - Duration::from_secs(10),
            tab: Tab::All,
            dialog: Dialog::None,
            pending: None,
            last_sent: Instant::now(),
            brightness_drag: None,
            speed_drag: None,
            basic: None,
            hex_input: String::new(),
            preview: Animator::new(7),
            preview_cycle: 0.0,
            preview_scene: None,
            last_frame: Instant::now(),
            hs: None,
            picker: None,
            raise: Arc::new(AtomicBool::new(false)),
        };
        app.call(Request::GetState);
        app
    }

    fn call(&mut self, req: Request) {
        if self.client.is_none() {
            // The user may have stopped the service deliberately. Only try to reconnect.
            self.client = Client::connect().ok();
        }
        let Some(client) = self.client.as_mut() else {
            self.state = None;
            return;
        };
        match client.call(&req) {
            Ok(Response::State(s)) => {
                if self.basic.is_none() {
                    self.basic = Some(c32(s.config.basic_color));
                    self.hex_input = to_hex(s.config.basic_color);
                }
                self.state = Some(*s);
            }
            Ok(Response::Err(e)) => self.error = Some((e, Instant::now())),
            Err(_) => {
                self.client = None;
                self.error = Some(("Lost the connection to the background service".into(), Instant::now()));
            }
        }
        self.last_poll = Instant::now();
    }

    /// Coalesces slider and color picker updates, sending at most one every 50 ms unless a flush is forced.
    fn send_throttled(&mut self, req: Request) {
        self.pending = Some(req);
        self.flush(false);
    }

    fn flush(&mut self, force: bool) {
        if self.pending.is_some() && (force || self.last_sent.elapsed() >= Duration::from_millis(50)) {
            let req = self.pending.take().unwrap();
            self.last_sent = Instant::now();
            self.call(req);
        }
    }

    fn status(state: &State) -> String {
        let c = &state.config;
        if !state.connected {
            return "Dock not connected".into();
        }
        if !c.power {
            return "Off".into();
        }
        match c.mode {
            Mode::Scene(id) => c.scene(id).map(|s| format!("{} · {}", s.name, s.effect.label())).unwrap_or_default(),
            Mode::Color(rgb) => format!("Basic colour · {}", to_hex(rgb)),
            Mode::Dock => "Built-in lighting mode".into(),
        }
    }

    fn header(&mut self, ui: &mut egui::Ui, state: &State) {
        let c = &state.config;
        let (tile_colors, lit): (Vec<Rgb>, bool) = match c.mode {
            _ if !c.power || !state.connected => (vec![], false),
            Mode::Scene(id) => match c.scene(id) {
                Some(s) => {
                    let dt = self.last_frame.elapsed().as_secs_f64().min(0.1);
                    if self.preview_scene == Some(id) {
                        self.preview_cycle += dt / s.period_s as f64;
                    } else {
                        self.preview_scene = Some(id);
                        self.preview_cycle = 0.0;
                    }
                    (self.preview.frame(&s.colors, s.effect, self.preview_cycle, 9), true)
                }
                None => (vec![], false),
            },
            Mode::Color(rgb) => (vec![rgb], true),
            Mode::Dock => (vec![[0x2C, 0xE5, 0x9A]], true),
        };
        self.last_frame = Instant::now();

        ui.horizontal(|ui| {
            widgets::dock_tile(ui, 104.0, &tile_colors, lit);
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    // Reserve space for the settings button before truncating the title.
                    let title_w = (ui.available_width() - 56.0).max(0.0);
                    ui.allocate_ui_with_layout(vec2(title_w, 44.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new("Pegboard Desk Dock Lights").size(26.0).strong()).truncate());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::gear_button(ui).clicked() {
                            self.dialog = Dialog::Settings(c.settings);
                        }
                    });
                });
                ui.label(RichText::new(Self::status(state)).size(15.0).color(MUTED));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let mut on = c.power;
                    if widgets::toggle(ui, &mut on).changed() {
                        self.call(Request::SetPower(on));
                    }
                    ui.add_space(10.0);
                    widgets::sun(ui);
                    let mut pct = self.brightness_drag.unwrap_or(c.brightness as f32 / 255.0 * 100.0);
                    ui.spacing_mut().slider_width = (ui.available_width() - 8.0).max(80.0);
                    let r = ui.add(egui::Slider::new(&mut pct, 1.0..=100.0).show_value(false).trailing_fill(true));
                    let level = (pct / 100.0 * 255.0).round().clamp(1.0, 255.0) as u8;
                    if r.changed() {
                        self.brightness_drag = Some(pct);
                        self.send_throttled(Request::SetBrightness(level));
                    }
                    if !r.dragged() && self.brightness_drag.is_some() && !r.changed() {
                        self.flush(true);
                        self.brightness_drag = None;
                    }
                    r.on_hover_text(format!("Brightness {pct:.0}%"));
                });
            });
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width() / 3.0;
        let top = ui.cursor().top();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (tab, label) in [(Tab::All, "All"), (Tab::Basic, "Basic"), (Tab::Favourites, "Favourites")] {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
                let selected = self.tab == tab;
                let color = if selected || resp.hovered() { TEXT } else { MUTED };
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(17.0), color);
                if selected {
                    let line = egui::Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 2.0), vec2(w * 0.6, 3.0));
                    ui.painter().rect_filled(line, CornerRadius::same(2), TEXT);
                }
                if resp.clicked() {
                    self.tab = tab;
                }
            }
        });
        let y = top + 48.0;
        let x = ui.max_rect().x_range();
        ui.painter().hline(x, y, Stroke::new(1.0, BORDER));
        ui.add_space(12.0);
    }

    fn scene_grid(&mut self, ui: &mut egui::Ui, state: &State, favourites_only: bool) {
        let scenes: Vec<Scene> =
            state.config.scenes.iter().filter(|s| !favourites_only || s.favourite).cloned().collect();
        if favourites_only && scenes.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No favourites yet").size(17.0));
                // Center the text and the scene card's heart icon as a single line.
                let font = egui::TextStyle::Body.resolve(ui.style());
                let (before, after) = ("Tap the", "on a scene to add it here.");
                let width = |t: &str| ui.painter().layout_no_wrap(t.into(), font.clone(), MUTED).size().x;
                let gap = ui.spacing().item_spacing.x;
                let total = width(before) + width(after) + 18.0 + gap * 2.0;
                ui.allocate_ui(vec2(total, 20.0), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(before).color(MUTED));
                        widgets::heart_icon(ui, 9.0);
                        ui.label(RichText::new(after).color(MUTED));
                    });
                });
            });
            return;
        }
        let gap = 14.0;
        let cols = if ui.available_width() < 470.0 { 1 } else { 2 };
        let w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        for row in scenes.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for scene in row {
                    self.scene_card(ui, state, scene, w);
                }
            });
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
    }

    fn scene_card(&mut self, ui: &mut egui::Ui, state: &State, scene: &Scene, w: f32) {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 92.0), Sense::click());
        let active = state.config.power && state.config.mode == Mode::Scene(scene.id);
        let fill = if resp.hovered() { CARD_HOVER } else { CARD };
        let stroke = if active { Stroke::new(2.0, ACCENT) } else { Stroke::new(1.0, BORDER) };
        ui.painter().rect(rect, CornerRadius::same(12), fill, stroke, StrokeKind::Inside);

        let strip = egui::Rect::from_min_size(rect.min + vec2(20.0, 18.0), vec2(w - 40.0, 8.0));
        widgets::palette_strip(ui, strip, &scene.colors);

        let name_w = w - 120.0;
        let mut name = scene.name.clone();
        let max_chars = (name_w / 9.0) as usize;
        if name.chars().count() > max_chars && max_chars > 3 {
            name = name.chars().take(max_chars - 1).collect::<String>() + "…";
        }
        let p = ui.painter();
        p.text(pos2(rect.left() + 20.0, rect.top() + 50.0), Align2::LEFT_CENTER, name, FontId::proportional(17.0), TEXT);
        p.text(
            pos2(rect.left() + 20.0, rect.top() + 72.0),
            Align2::LEFT_CENTER,
            format!("{} · {:.0} s", scene.effect.label(), scene.period_s),
            FontId::proportional(12.5),
            MUTED,
        );

        let heart_rect = egui::Rect::from_center_size(pos2(rect.right() - 66.0, rect.top() + 60.0), vec2(34.0, 34.0));
        if widgets::heart_button(ui, heart_rect, Id::unique(("heart", scene.id)), scene.favourite).clicked() {
            let mut s = scene.clone();
            s.favourite = !s.favourite;
            self.call(Request::SaveScene(s));
        }
        let dots_rect = egui::Rect::from_center_size(pos2(rect.right() - 28.0, rect.top() + 60.0), vec2(30.0, 34.0));
        let dots = widgets::dots_button(ui, dots_rect, Id::unique(("dots", scene.id)));
        egui::Popup::menu(&dots).show(|ui| {
            ui.set_min_width(150.0);
            if ui.button("Edit").clicked() {
                self.dialog = Dialog::Editor(scene.clone());
            }
            if ui.button("Duplicate").clicked() {
                let mut s = scene.clone();
                s.id = 0;
                s.favourite = false;
                s.name = format!("{} copy", scene.name);
                self.dialog = Dialog::Editor(s);
            }
            if ui.button(RichText::new("Delete").color(DANGER)).clicked() {
                self.dialog = Dialog::Delete(scene.id, scene.name.clone());
            }
        });

        if resp.clicked() {
            self.call(Request::PlayScene(scene.id));
        }
        resp.on_hover_text("Play this scene");
    }

    fn all_tab(&mut self, ui: &mut egui::Ui, state: &State) {
        if widgets::bar_button(ui, "Add scene", "+").clicked() {
            self.dialog = Dialog::Editor(Scene {
                id: 0,
                name: "My scene".into(),
                colors: vec![[0x2C, 0xE5, 0x9A], [0x3A, 0x86, 0xFF], [0xFF, 0x00, 0x6E]],
                effect: Effect::Wheel,
                period_s: 10.0,
                favourite: false,
            });
        }
        ui.add_space(14.0);
        self.scene_grid(ui, state, false);
    }

    fn basic_tab(&mut self, ui: &mut egui::Ui, state: &State) {
        let mut color = self.basic.unwrap_or(c32(state.config.basic_color));
        let active = state.config.power && matches!(state.config.mode, Mode::Color(_));
        ui.label(RichText::new("Pick a colour. It is applied as you choose and stays on the dock even after the app quits.").color(MUTED));
        ui.add_space(6.0);
        let mut send = false;
        ui.horizontal_wrapped(|ui| {
            for c in SWATCHES {
                if widgets::swatch(ui, c, active && color == c32(c)).clicked() {
                    color = c32(c);
                    self.hs = Some(widgets::rgb_to_hs(c));
                    send = true;
                }
            }
        });
        ui.add_space(10.0);
        let mut hs = self.hs.unwrap_or_else(|| widgets::rgb_to_hs([color.r(), color.g(), color.b()]));
        if widgets::hue_sat_field(ui, &mut hs, 190.0).changed() {
            color = c32(widgets::hsv_to_rgb(hs.0, hs.1, 1.0));
            send = true;
        }
        self.hs = Some(hs);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Hex");
            let r = ui.add(egui::TextEdit::singleline(&mut self.hex_input).id(Id::unique("hex")).desired_width(110.0).font(egui::TextStyle::Monospace));
            if r.lost_focus() || r.changed() {
                if let Some(rgb) = parse_hex(&self.hex_input) {
                    if c32(rgb) != color {
                        color = c32(rgb);
                        self.hs = Some(widgets::rgb_to_hs(rgb));
                        send = true;
                    }
                }
            }
            let (rect, _) = ui.allocate_exact_size(vec2(60.0, 28.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(6), color);
            if !active && ui.button("Apply").clicked() {
                send = true;
            }
        });
        if send {
            let rgb = [color.r(), color.g(), color.b()];
            if !ui.memory(|m| m.has_focus(Id::unique("hex"))) {
                self.hex_input = to_hex(rgb);
            }
            self.basic = Some(color);
            self.send_throttled(Request::SetColor(rgb));
        }
    }

    fn effect_and_speed(ui: &mut egui::Ui, effect: &mut Effect, period: &mut f32, id: &str) -> (bool, egui::Response) {
        let mut changed = false;
        ui.label(RichText::new("Effect").color(MUTED));
        egui::ComboBox::from_id_salt(id).selected_text(effect.label()).width(130.0).show_ui(ui, |ui| {
            for e in Effect::ALL {
                changed |= ui.selectable_value(effect, e, e.label()).changed();
            }
        });
        ui.add_space(12.0);
        ui.label(RichText::new("Speed").color(MUTED));
        ui.label(RichText::new("fast").small().color(MUTED));
        ui.spacing_mut().slider_width = (ui.available_width() - 110.0).max(80.0);
        let r = ui.add(egui::Slider::new(period, MIN_PERIOD..=MAX_PERIOD).show_value(false).step_by(1.0).trailing_fill(true));
        ui.label(RichText::new("slow").small().color(MUTED));
        ui.label(RichText::new(format!("{:.0} s", period)).strong());
        (changed, r.on_hover_text("Seconds per cycle: 1 is fastest, 60 is slowest"))
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, state: &State) {
        let c = &state.config;
        ui.horizontal(|ui| {
            if !state.connected {
                ui.label(RichText::new("Plug in the dock. It will be picked up automatically.").color(MUTED));
                return;
            }
            if !c.power {
                ui.label(RichText::new("The lights are off.").color(MUTED));
                return;
            }
            match c.mode {
                Mode::Scene(id) => {
                    let Some(scene) = c.scene(id) else { return };
                    let mut s = scene.clone();
                    if let Some(p) = self.speed_drag {
                        s.period_s = p;
                    }
                    let (effect_changed, r) = Self::effect_and_speed(ui, &mut s.effect, &mut s.period_s, "bar-effect");
                    if effect_changed {
                        self.call(Request::SaveScene(s.clone()));
                    }
                    if r.changed() {
                        self.speed_drag = Some(s.period_s);
                        self.send_throttled(Request::SaveScene(s.clone()));
                    } else if !r.dragged() && self.speed_drag.is_some() {
                        self.flush(true);
                        self.speed_drag = None;
                    }
                }
                Mode::Color(_) => {
                    ui.label(RichText::new("Showing a basic colour. Pick a scene to animate.").color(MUTED));
                }
                Mode::Dock => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("The dock is using its built-in lighting.").color(MUTED));
                        widgets::info_icon(ui, "Select a scene to override the dock's built-in lighting.");
                    });
                }
            }
        });
        if let Some((msg, at)) = &self.error {
            if at.elapsed() < Duration::from_secs(6) {
                ui.label(RichText::new(msg).color(DANGER));
            }
        }
    }

    fn modal_frame() -> Frame {
        Frame::new().fill(PANEL).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(24)).stroke(Stroke::new(1.0, BORDER))
    }

    fn dialogs(&mut self, ctx: &egui::Context, state: &State) {
        let dialog = std::mem::replace(&mut self.dialog, Dialog::None);
        self.dialog = match dialog {
            Dialog::None => Dialog::None,
            Dialog::Editor(scene) => self.editor(ctx, scene),
            Dialog::Settings(settings) => self.settings(ctx, state, settings),
            Dialog::Delete(id, name) => {
                let mut keep = true;
                let resp = egui::Modal::new(Id::unique("delete")).frame(Self::modal_frame()).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.heading(format!("Delete “{name}”?"));
                    ui.label(RichText::new("This can't be undone.").color(MUTED));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Delete").color(DANGER)).clicked() {
                            self.call(Request::DeleteScene(id));
                            keep = false;
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                    });
                });
                if keep && !resp.should_close() { Dialog::Delete(id, name) } else { Dialog::None }
            }
        };
    }

    fn editor(&mut self, ctx: &egui::Context, mut scene: Scene) -> Dialog {
        let mut done = false;
        let resp = egui::Modal::new(Id::unique("editor")).frame(Self::modal_frame()).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(if scene.id == 0 { "New scene" } else { "Edit scene" });
            ui.add_space(6.0);
            ui.label(RichText::new("Name").color(MUTED));
            ui.add(egui::TextEdit::singleline(&mut scene.name).desired_width(f32::INFINITY));
            ui.add_space(6.0);
            ui.label(RichText::new(format!("Colours (up to {MAX_COLORS})")).color(MUTED));
            let mut remove = None;
            const PER_ROW: usize = 4;
            let n = scene.colors.len();
            let gap = ui.spacing().item_spacing.x;
            let cell = vec2((ui.available_width() - gap * (PER_ROW - 1) as f32) / PER_ROW as f32, 62.0);
            let cells = n + usize::from(n < MAX_COLORS); // Allow space for the Add button.
            let mut add = false;
            for row in 0..cells.div_ceil(PER_ROW) {
                ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                    for i in row * PER_ROW..((row + 1) * PER_ROW).min(cells) {
                        ui.allocate_ui_with_layout(cell, Layout::top_down(Align::Min), |ui| {
                            ui.set_min_size(cell);
                            if i == n {
                                add = ui.add_sized([cell.x, 34.0], egui::Button::new("+ Add")).clicked();
                                return;
                            }
                            let c = &mut scene.colors[i];
                            let (rect, swatch) = ui.allocate_exact_size(vec2(cell.x, 34.0), Sense::click());
                            swatch.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Colour {}", i + 1))
                            });
                            let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&swatch));
                            let edge = if open || swatch.hovered() { TEXT } else { BORDER };
                            ui.painter().rect(rect, CornerRadius::same(6), c32(*c), Stroke::new(1.0, edge), StrokeKind::Inside);
                            let picker = &mut self.picker;
                            egui::Popup::from_toggle_button_response(&swatch)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .width(240.0)
                                .show(|ui| {
                                    ui.set_width(240.0);
                                    if !matches!(picker, Some((j, st)) if *j == i && st.is_for(*c)) {
                                        *picker = Some((i, widgets::PickerState::new(*c)));
                                    }
                                    let (_, st) = picker.as_mut().unwrap();
                                    widgets::color_picker(ui, c, st, Id::unique(("scene-hex", i)));
                                });
                            if n > 1 && ui.add_sized([cell.x, 22.0], egui::Button::new("Remove").small()).clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                });
            }
            if add {
                let last = *scene.colors.last().unwrap_or(&[255, 255, 255]);
                scene.colors.push(last);
            }
            if let Some(i) = remove {
                scene.colors.remove(i);
            }
            ui.add_space(4.0);
            let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
            widgets::palette_strip(ui, strip, &scene.colors);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                Self::effect_and_speed(ui, &mut scene.effect, &mut scene.period_s, "editor-effect");
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let ok = !scene.name.trim().is_empty() && !scene.colors.is_empty();
                if ui.add_enabled(ok, egui::Button::new(RichText::new("Save and play").strong())).clicked() {
                    let is_new = scene.id == 0;
                    self.call(Request::SaveScene(scene.clone()));
                    let id = if is_new {
                        self.state.as_ref().and_then(|s| s.config.scenes.last()).map(|s| s.id)
                    } else {
                        Some(scene.id)
                    };
                    if let Some(id) = id {
                        self.call(Request::PlayScene(id));
                    }
                    done = true;
                }
                if ui.button("Cancel").clicked() {
                    done = true;
                }
            });
        });
        if done || resp.should_close() { Dialog::None } else { Dialog::Editor(scene) }
    }

    fn settings(&mut self, ctx: &egui::Context, state: &State, mut st: Settings) -> Dialog {
        let mut done = false;
        let resp = egui::Modal::new(Id::unique("settings")).frame(Self::modal_frame()).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.heading("Settings");
            ui.add_space(6.0);
            ui.checkbox(&mut st.start_at_login, "Start at login (minimized)");
            ui.checkbox(&mut st.resume_on_start, "Restore last scene on startup");
            ui.add_space(6.0);
            const LIMIT_DETAIL: &str = "Calculated from the average combined RGB value per LED, ranging from 0 to 765.";
            ui.horizontal(|ui| {
                ui.label(RichText::new("Brightness limit").strong());
                widgets::info_icon(ui, LIMIT_DETAIL);
            });
            ui.label(
                RichText::new(
                    "Limits the LED brightness to prevent the dock from restarting. \
                     A value of 400 is recommended for this device.",
                )
                .small()
                .color(MUTED),
            );
            ui.spacing_mut().slider_width = 300.0;
            ui.add(egui::Slider::new(&mut st.max_power, 150..=765).step_by(5.0));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Colour order").strong());
                ui.radio_value(&mut st.order, ColorOrder::Grb, "GRB (Recommended)");
                ui.radio_value(&mut st.order, ColorOrder::Rgb, "RGB");
            });
            ui.add_space(6.0);
            if let Some(d) = &state.dock {
                ui.label(
                    RichText::new(format!("{} · Firmware {} · {} LEDs", d.model, d.firmware, d.zones)).small().color(MUTED),
                );
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Save").strong()).clicked() {
                    self.call(Request::SetSettings(st));
                    done = true;
                }
                if ui.button("Cancel").clicked() {
                    done = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(RichText::new("Stop background service").color(DANGER))
                        .on_hover_text("Stops animations. The dock goes back to its built-in scenes.")
                        .clicked()
                    {
                        self.call(Request::Quit);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
            ui.add_space(10.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let author = env!("CARGO_PKG_AUTHORS").split(':').next().unwrap_or_default();
                let author = author.split(" <").next().unwrap_or(author);
                ui.label(
                    RichText::new(format!("Pegboard Lights {} · by {author} ·", env!("CARGO_PKG_VERSION"))).small().color(MUTED),
                );
                ui.hyperlink_to(RichText::new("GitHub").small(), env!("CARGO_PKG_REPOSITORY"));
            });
        });
        if done || resp.should_close() { Dialog::None } else { Dialog::Settings(st) }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.raise.swap(false, Ordering::Relaxed) {
            let ctx = ui.ctx();
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            // Wayland compositors may deny focus requests. Request a taskbar highlight as a fallback.
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        self.flush(false);
        if self.last_poll.elapsed() > Duration::from_millis(500) {
            self.call(Request::GetState);
        }
        let ctx = ui.ctx().clone();
        let animating = self.pending.is_some()
            || self.state.as_ref().is_some_and(|s| s.config.power && matches!(s.config.mode, Mode::Scene(_)));
        ctx.request_repaint_after(Duration::from_millis(if animating { 40 } else { 500 }));

        let Some(state) = self.state.clone() else {
            egui::CentralPanel::default().frame(Frame::new().fill(BG).inner_margin(Margin::same(40))).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(120.0);
                    ui.heading("The background service is not running");
                    ui.label(RichText::new("It runs the lights and the tray icon.").color(MUTED));
                    ui.add_space(10.0);
                    if ui.button("Start it").clicked() {
                        self.client = connect_or_start();
                        self.call(Request::GetState);
                    }
                });
            });
            return;
        };

        egui::Panel::top("header")
            .frame(Frame::new().fill(BG).inner_margin(Margin { left: 28, right: 28, top: 26, bottom: 10 }))
            .show(ui, |ui| self.header(ui, &state));
        egui::Panel::bottom("bar")
            .frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(28, 14)))
            .show(ui, |ui| self.bottom_bar(ui, &state));
        egui::CentralPanel::default().frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(28, 6))).show(ui, |ui| {
            self.tabs(ui);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                Tab::All => self.all_tab(ui, &state),
                Tab::Basic => self.basic_tab(ui, &state),
                Tab::Favourites => self.scene_grid(ui, &state, true),
            });
        });
        self.dialogs(&ctx, &state);
    }
}
