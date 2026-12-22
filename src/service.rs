//! The background service: owns the dock, runs effects, serves the window, shows the tray.
//!
//! The engine reconciles: each tick it compares the saved config with what it last sent to the dock and sends only what changed.
//! Window and tray just edit the config. It holds the dock open only while streaming or applying a change.

use crate::color::{ColorOrder, Rgb, limit_power, pack, scale_brightness};
use crate::config::{Config, Mode, config_path};
use crate::desktop;
use crate::device::{Device, Event, find_hidraw};
use crate::effects::Animator;
use crate::ipc::{self, DockInfo, Request, Response, State};
use crate::protocol::*;
use crate::tray::Tray;
use ksni::blocking::TrayMethods;
use std::fs;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

pub struct Shared {
    pub config: Config,
    pub connected: bool,
    pub dock: Option<DockInfo>,
    pub dirty: bool,
    pub quit: bool,
}

pub type SharedRef = Arc<Mutex<Shared>>;

pub fn lock(s: &SharedRef) -> MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn state(&self) -> State {
        State { connected: self.connected, dock: self.dock.clone(), config: self.config.clone() }
    }
}

/// Apply one request from the window. Every reply carries the new state.
pub fn handle(shared: &SharedRef, req: Request) -> Response {
    let mut s = lock(shared);
    if req == Request::Quit {
        s.quit = true;
        return Response::State(Box::new(s.state()));
    }
    let c = &mut s.config;
    let result: Result<bool, String> = match req {
        Request::GetState | Request::Quit => Ok(false),
        Request::SetPower(on) => {
            c.set_power(on);
            Ok(true)
        }
        Request::SetBrightness(b) => {
            c.brightness = b.max(1);
            Ok(true)
        }
        Request::PlayScene(id) => match c.scene(id) {
            Some(_) => {
                c.play(Mode::Scene(id));
                Ok(true)
            }
            None => Err("That scene no longer exists".into()),
        },
        Request::SetColor(rgb) => {
            c.play(Mode::Color(rgb));
            c.basic_color = rgb;
            Ok(true)
        }
        Request::SaveScene(mut scene) => scene.sanitize().and_then(|()| {
            if scene.id == 0 {
                scene.id = c.next_id;
                c.next_id += 1;
                c.scenes.push(scene);
                Ok(true)
            } else if let Some(slot) = c.scenes.iter_mut().find(|x| x.id == scene.id) {
                *slot = scene;
                Ok(true)
            } else {
                Err("That scene no longer exists".into())
            }
        }),
        Request::DeleteScene(id) => {
            c.scenes.retain(|x| x.id != id);
            if c.mode == Mode::Scene(id) {
                c.mode = Mode::Dock;
            }
            Ok(true)
        }
        Request::SetSettings(mut st) => {
            st.max_power = st.max_power.min(765);
            let login_changed = st.start_at_login != c.settings.start_at_login;
            match login_changed.then(|| desktop::set_autostart(st.start_at_login)) {
                Some(Err(e)) => Err(format!("Could not change start at login: {e}")),
                _ => {
                    c.settings = st;
                    Ok(true)
                }
            }
        }
        Request::ReleaseToDock => {
            c.mode = Mode::Dock;
            Ok(true)
        }
    };
    match result {
        Ok(changed) => {
            s.dirty |= changed;
            Response::State(Box::new(s.state()))
        }
        Err(e) => Response::Err(e),
    }
}

#[derive(Debug)]
enum DevError {
    Gone,
    Timeout,
    Rejected,
}

struct Link {
    dev: Device,
    rx: Receiver<Event>,
    timeouts: u32,
    last_used: Instant,
}

/// What a basic-colour frame was built from; resend when any of it changes.
type ColorKey = (Rgb, ColorOrder, u32, u8);

/// The engine holds the dock open while the app is in charge of it: playing a scene, showing a colour or turned off.
/// It watches the button and the dock's power there, so a press or long press on the dock is noticed.
/// When the dock runs its own scenes it is released, so its button goes straight back to them.
struct Engine {
    shared: SharedRef,
    tray: Option<ksni::blocking::Handle<Tray>>,
    link: Option<Link>,
    present: bool,
    info: Option<DockInfo>,
    zones: usize,
    first_open: bool,
    applied_power: Option<bool>,
    applied_brightness: Option<u8>,
    applied_color: Option<ColorKey>,
    pressed: Option<Gesture>,
    animator: Animator,
    scene: Option<u32>,
    cycle: f64,
    last_scan: Option<Instant>,
    last_open_fail: Option<Instant>,
    last_save: Instant,
    last_poll: Option<Instant>,
    tray_key: Option<(bool, bool, bool)>,
}

const REPLY_TIMEOUT: Duration = Duration::from_millis(300);
const RESCAN_EVERY: Duration = Duration::from_secs(2);
const RELEASE_AFTER: Duration = Duration::from_millis(300);

fn streaming(cfg: &Config) -> bool {
    cfg.power && matches!(cfg.mode, Mode::Scene(id) if cfg.scene(id).is_some())
}

impl Engine {
    fn new(shared: SharedRef, tray: Option<ksni::blocking::Handle<Tray>>) -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        Engine {
            shared,
            tray,
            link: None,
            present: false,
            info: None,
            zones: 64,
            first_open: true,
            applied_power: None,
            applied_brightness: None,
            applied_color: None,
            pressed: None,
            animator: Animator::new(seed),
            scene: None,
            cycle: 0.0,
            last_scan: None,
            last_open_fail: None,
            last_save: Instant::now(),
            last_poll: None,
            tray_key: None,
        }
    }

    fn color_key(cfg: &Config, rgb: Rgb) -> ColorKey {
        (rgb, cfg.settings.order, cfg.settings.max_power, cfg.brightness.max(1))
    }

    /// Does the dock need to be open: the app is in charge of it or a change is pending?
    fn wants_link(&self, cfg: &Config) -> bool {
        streaming(cfg)
            || !cfg.power
            || matches!(cfg.mode, Mode::Color(_))
            || self.applied_power != Some(cfg.power)
            || (cfg.power && self.applied_brightness != Some(cfg.brightness.max(1)))
            || (cfg.power && matches!(cfg.mode, Mode::Color(rgb) if self.applied_color != Some(Self::color_key(cfg, rgb))))
    }

    fn request(&mut self, t: u8, payload: &[u8]) -> Result<Vec<u8>, DevError> {
        let link = self.link.as_mut().ok_or(DevError::Gone)?;
        link.dev.send(t, payload).map_err(|_| DevError::Gone)?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        loop {
            match link.rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Event::Reply(rt, p)) if rt == t | 0x80 => {
                    link.timeouts = 0;
                    link.last_used = Instant::now();
                    return match p.split_first() {
                        Some((0, rest)) => Ok(rest.to_vec()),
                        _ => Err(DevError::Rejected),
                    };
                }
                Ok(Event::Reply(..)) => {} // a late reply to an earlier request
                Ok(Event::Button(g)) => self.pressed = Some(g),
                Ok(Event::Gone) | Err(RecvTimeoutError::Disconnected) => return Err(DevError::Gone),
                Err(RecvTimeoutError::Timeout) => {
                    link.timeouts += 1;
                    return Err(DevError::Timeout);
                }
            }
        }
    }

    fn drain(&mut self) -> Result<(), DevError> {
        let Some(link) = self.link.as_mut() else { return Err(DevError::Gone) };
        loop {
            match link.rx.try_recv() {
                Ok(Event::Button(g)) => self.pressed = Some(g),
                Ok(Event::Reply(..)) => {}
                Ok(Event::Gone) | Err(TryRecvError::Disconnected) => return Err(DevError::Gone),
                Err(TryRecvError::Empty) => return Ok(()),
            }
        }
    }

    fn set_present(&mut self, present: bool) {
        if !present {
            self.info = None;
            self.applied_power = None;
            self.applied_brightness = None;
            self.applied_color = None;
        }
        self.present = present;
        let mut s = lock(&self.shared);
        s.connected = present;
        s.dock = if present { self.info.clone() } else { None };
    }

    /// While the dock is released, check every couple of seconds that it is still plugged in.
    fn scan(&mut self) {
        if self.last_scan.is_some_and(|t| t.elapsed() < RESCAN_EVERY) {
            return;
        }
        self.last_scan = Some(Instant::now());
        let present = find_hidraw().is_some();
        if present != self.present || (present && self.info.is_none()) {
            self.set_present(present);
        }
    }

    fn open(&mut self) {
        if self.last_open_fail.is_some_and(|t| t.elapsed() < RESCAN_EVERY) {
            return;
        }
        let opened = find_hidraw().and_then(|p| Device::open(&p).ok());
        let Some((dev, rx)) = opened else {
            self.last_open_fail = Some(Instant::now());
            return;
        };
        self.link = Some(Link { dev, rx, timeouts: 0, last_used: Instant::now() });

        if self.info.is_none() {
            let zones = self.request(GET_LENGTH, &[]).ok().and_then(|p| p.first().copied()).filter(|&z| z > 0);
            let model = self.request(GET_MODEL, &[]).ok().map(|p| String::from_utf8_lossy(&p).trim_matches(char::from(0)).trim().to_string());
            let firmware = self.request(GET_FIRMWARE, &[]).ok().and_then(|p| p.first().map(|v| format!("{}.{}", v >> 4, v & 0x0F)));
            self.zones = zones.map(usize::from).unwrap_or(64);
            self.info = Some(DockInfo {
                model: model.unwrap_or_else(|| "unknown".into()),
                firmware: firmware.unwrap_or_else(|| "?".into()),
                zones: self.zones,
            });
        }
        // The dock may have been changed with its own button since we last had it open.
        let power = self.request(GET_POWER, &[]).ok().and_then(|p| p.first().map(|&v| v == 1));
        let brightness = self.request(GET_BRIGHTNESS, &[]).ok().and_then(|p| p.first().copied());
        if power.is_none() {
            self.link = None; // not answering, try again later
            self.last_open_fail = Some(Instant::now());
            return;
        }
        self.applied_power = power;
        self.applied_brightness = brightness;
        self.applied_color = None;
        self.scene = None;
        self.last_poll = Some(Instant::now());
        self.set_present(true);

        if std::mem::take(&mut self.first_open) {
            let mut s = lock(&self.shared);
            if s.config.mode == Mode::Dock {
                // Starting up on built-in scenes: show what the dock is doing, change nothing.
                if let Some(p) = power {
                    s.config.power = p;
                }
                if let Some(b) = brightness.filter(|&b| b > 0) {
                    s.config.brightness = b;
                }
            }
        }
    }

    fn release(&mut self) {
        self.link = None;
        self.scene = None;
    }

    fn lost(&mut self) {
        self.release();
        self.last_scan = None;
        self.set_present(false);
    }

    /// The dock's button can turn it on or off without telling us (a long press sends no event), so ask it about once a second.
    /// Returns true if it changed by itself.
    fn poll_power(&mut self, cfg: &Config) -> Result<bool, DevError> {
        if self.applied_power != Some(cfg.power) || self.last_poll.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return Ok(false);
        }
        self.last_poll = Some(Instant::now());
        let Some(on) = self.request(GET_POWER, &[])?.first().map(|&v| v == 1) else { return Ok(false) };
        if on == cfg.power {
            return Ok(false);
        }
        // The dock was switched with its own button: it is running its own scenes now (or is off), so follow it rather than fight it.
        self.applied_power = Some(on);
        self.applied_brightness = Some(cfg.brightness.max(1));
        self.applied_color = None;
        self.scene = None;
        let mut s = lock(&self.shared);
        s.config.power = on;
        s.config.mode = Mode::Dock;
        s.dirty = true;
        Ok(true)
    }

    fn tick(&mut self, cfg: &Config, dt: f64) -> Result<(), DevError> {
        self.drain()?;
        if self.poll_power(cfg)? {
            return Ok(());
        }
        let (order, cap) = (cfg.settings.order, cfg.settings.max_power);
        if self.applied_power != Some(cfg.power) {
            if cfg.power {
                self.request(SET_POWER, &[1])?;
                // Power-on resets the dock's brightness; send ours again below.
                self.applied_brightness = None;
            } else {
                // The power command alone leaves the LEDs lit.
                // A long press on the dock blanks them and sets power 0 / brightness 0, so do the same: black frames first (they need power on), then power off.
                let black = pack(&vec![[0, 0, 0]; self.zones], order);
                self.request(SET_RGB, &black)?;
                self.request(SET_RGB, &black)?;
                self.request(SET_POWER, &[0])?;
            }
            self.applied_power = Some(cfg.power);
            self.applied_color = None;
        }
        if !cfg.power {
            self.scene = None;
            return Ok(());
        }
        let b = cfg.brightness.max(1);
        if self.applied_brightness != Some(b) {
            // Only affects the dock's built-in scenes.Frames we send are scaled below.
            self.request(SET_BRIGHTNESS, &[b])?;
            self.applied_brightness = Some(b);
        }
        match cfg.mode {
            Mode::Scene(id) => {
                let Some(scene) = cfg.scene(id) else {
                    lock(&self.shared).config.mode = Mode::Dock;
                    return Ok(());
                };
                if self.scene == Some(id) {
                    self.cycle += dt / scene.period_s as f64;
                } else {
                    self.scene = Some(id);
                    self.cycle = 0.0;
                }
                let mut frame = self.animator.frame(&scene.colors, scene.effect, self.cycle, self.zones);
                scale_brightness(&mut frame, b);
                limit_power(&mut frame, cap);
                self.request(SET_RGB, &pack(&frame, order))?;
                self.applied_color = None;
            }
            Mode::Color(rgb) => {
                self.scene = None;
                let key = Self::color_key(cfg, rgb);
                if self.applied_color != Some(key) {
                    let mut frame = vec![rgb; self.zones];
                    scale_brightness(&mut frame, b);
                    limit_power(&mut frame, cap);
                    let bytes = pack(&frame, order);
                    // The first frame after idle shows dimmer, so send it twice.
                    self.request(SET_RGB, &bytes)?;
                    self.request(SET_RGB, &bytes)?;
                    self.applied_color = Some(key);
                }
            }
            Mode::Dock => {
                self.scene = None;
                self.applied_color = None;
            }
        }
        Ok(())
    }

    /// A button press while we drive the lights hands the dock back to its own scenes.
    fn handle_button(&mut self) {
        let Some(g) = self.pressed.take() else { return };
        let mut s = lock(&self.shared);
        if !s.config.power {
            // The dock may have turned itself on; check right away.
            self.last_poll = None;
        } else if s.config.mode != Mode::Dock {
            s.config.mode = Mode::Dock;
            if g == Gesture::Long {
                s.config.power = false; // what a long press does on the dock itself
            }
            s.dirty = true;
        }
    }

    fn save(&mut self, force: bool) {
        if !force && self.last_save.elapsed() < Duration::from_secs(1) {
            return;
        }
        let cfg = {
            let mut s = lock(&self.shared);
            if !s.dirty {
                return;
            }
            s.dirty = false;
            s.config.clone()
        };
        self.last_save = Instant::now();
        if let Err(e) = cfg.save(&config_path()) {
            eprintln!("pegboard-lights: could not save config: {e}");
        }
    }

    fn update_tray(&mut self) {
        let key = {
            let s = lock(&self.shared);
            (s.config.power, s.config.mode == Mode::Dock, s.connected)
        };
        if self.tray_key != Some(key) {
            self.tray_key = Some(key);
            if let Some(t) = &self.tray {
                t.update(|_| {});
            }
        }
    }

    fn run(mut self) {
        let mut last = Instant::now();
        loop {
            let start = Instant::now();
            let cfg = {
                let s = lock(&self.shared);
                if s.quit {
                    break;
                }
                s.config.clone()
            };
            if self.link.is_none() {
                self.scan();
                if self.present && self.wants_link(&cfg) {
                    self.open();
                }
            }
            if self.link.is_some() {
                let dt = start.duration_since(last).as_secs_f64().min(0.25);
                match self.tick(&cfg, dt) {
                    Ok(()) | Err(DevError::Rejected) => {}
                    Err(DevError::Timeout) if self.link.as_ref().is_some_and(|l| l.timeouts < 5) => {}
                    Err(_) => self.lost(),
                }
                self.handle_button();
                let cfg = lock(&self.shared).config.clone();
                if !self.wants_link(&cfg) && self.link.as_ref().is_some_and(|l| l.last_used.elapsed() >= RELEASE_AFTER) {
                    self.release();
                }
            }
            last = start;
            self.save(false);
            self.update_tray();

            let interval = Duration::from_millis(if self.scene.is_some() { 33 } else { 50 });
            thread::sleep(interval.saturating_sub(start.elapsed()));
        }
        self.save(true);
    }
}

pub fn run() -> i32 {
    let path = ipc::socket_path();
    if UnixStream::connect(&path).is_ok() {
        eprintln!("pegboard-lights: service already running");
        return 0;
    }
    let _ = fs::remove_file(&path); // stale socket from a crash
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("pegboard-lights: cannot listen on {}: {e}", path.display());
            return 1;
        }
    };
    let mut config = Config::load(&config_path());
    if !config.settings.resume_on_start {
        config.mode = Mode::Dock;
    }
    let shared: SharedRef = Arc::new(Mutex::new(Shared { config, connected: false, dock: None, dirty: false, quit: false }));

    let h = shared.clone();
    let handler: ipc::Handler = Arc::new(move |req| handle(&h, req));
    thread::spawn(move || ipc::serve(listener, handler));

    let tray = match (Tray { shared: shared.clone() }).spawn() {
        Ok(handle) => Some(handle),
        Err(e) => {
            eprintln!("pegboard-lights: tray icon unavailable: {e}");
            None
        }
    };
    Engine::new(shared, tray).run();
    let _ = fs::remove_file(&path);
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Scene;
    use crate::effects::Effect;

    fn shared() -> SharedRef {
        Arc::new(Mutex::new(Shared { config: Config::default(), connected: false, dock: None, dirty: false, quit: false }))
    }

    fn state(r: Response) -> State {
        match r {
            Response::State(s) => *s,
            Response::Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn play_scene_turns_on() {
        let s = shared();
        state(handle(&s, Request::SetPower(false)));
        let st = state(handle(&s, Request::PlayScene(1)));
        assert_eq!((st.config.mode, st.config.power), (Mode::Scene(1), true));
        assert!(matches!(handle(&s, Request::PlayScene(999)), Response::Err(_)));
    }

    #[test]
    fn new_scene_gets_id_and_deleting_playing_scene_returns_to_dock() {
        let s = shared();
        let scene = Scene { id: 0, name: "Mine".into(), colors: vec![[1, 2, 3]], effect: Effect::Fade, period_s: 5.0, favourite: false };
        let st = state(handle(&s, Request::SaveScene(scene)));
        let id = st.config.scenes.last().unwrap().id;
        assert_eq!(id, 14);
        state(handle(&s, Request::PlayScene(id)));
        let st = state(handle(&s, Request::DeleteScene(id)));
        assert_eq!(st.config.mode, Mode::Dock);
        assert!(st.config.scene(id).is_none());
    }

    #[test]
    fn brightness_never_zero_and_cap_clamped() {
        let s = shared();
        assert_eq!(state(handle(&s, Request::SetBrightness(0))).config.brightness, 1);
        let mut st = Config::default().settings;
        st.max_power = 5000;
        assert_eq!(state(handle(&s, Request::SetSettings(st))).config.settings.max_power, 765);
    }
}
