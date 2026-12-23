//! Saved settings and scenes (default path ~/.config/pegboard-lights/config.json).

use crate::color::{ColorOrder, Rgb, parse_hex};
use crate::effects::Effect;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const MIN_PERIOD: f32 = 1.0;
pub const MAX_PERIOD: f32 = 60.0;
pub const MAX_COLORS: usize = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: u32,
    pub name: String,
    pub colors: Vec<Rgb>,
    #[serde(default)]
    pub effect: Effect,
    /// Seconds per cycle, 1 (fast) to 60 (slow).
    pub period_s: f32,
    #[serde(default)]
    pub favourite: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Maximum average R+G+B per LED. Set to 0 to disable the limit.
    /// The dock ran without resets at 400 in testing. Brighter frames may reset the dock.
    /// The reset threshold has not been established.
    pub max_power: u32,
    pub order: ColorOrder,
    pub resume_on_start: bool,
    pub start_at_login: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { max_power: 400, order: ColorOrder::Grb, resume_on_start: true, start_at_login: false }
    }
}

/// Lighting control mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// The service streams scene frames to the dock.
    Scene(u32),
    /// The dock holds a fixed color without continuous streaming.
    Color(Rgb),
    /// The dock runs its built-in scenes and handles button presses.
    #[default]
    Dock,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub scenes: Vec<Scene>,
    pub settings: Settings,
    pub mode: Mode,
    pub power: bool,
    pub brightness: u8,
    pub basic_color: Rgb,
    pub next_id: u32,
    /// Last scene or color played from the app.
    /// Turning the lights on from the window or tray restores it after the dock ran its built-in scenes, because the host cannot restart those.
    pub resume: Option<Mode>,
}

const BUILT_IN: &[(&str, &[&str], Effect, f32)] = &[
    ("Pandora", &["#0505AF", "#FE3FFF", "#3FFFB5"], Effect::Wheel, 10.0),
    ("Japanese Streets", &["#B0E0C6", "#659E9D", "#41739B", "#7B4079", "#684773"], Effect::Flow, 15.0),
    ("Xbox", &["#0E7A0D", "#3FDB3F", "#9BF00B", "#00FF88"], Effect::Highlight, 6.0),
    ("Neon Arcade", &["#FF006E", "#8338EC", "#3A86FF", "#00F5D4"], Effect::Wheel, 6.0),
    ("Synthwave", &["#FF2A6D", "#D300C5", "#7B2CFF", "#05D9E8"], Effect::Flow, 10.0),
    ("Aurora", &["#00FFA3", "#00B3FF", "#7A00FF", "#00FFD5"], Effect::Flow, 15.0),
    ("Ice", &["#E0FBFF", "#7FDBFF", "#0074D9", "#001F8F"], Effect::Random, 10.0),
    ("Candlelight", &["#B37C45", "#E99F5D", "#FFA764"], Effect::Random, 4.0),
    ("Digital Dream", &["#2FBAFF", "#FF30E5", "#FD3033", "#FC5432", "#FC8C2E"], Effect::Wheel, 8.0),
    ("Fireplace", &["#FB6931", "#C74C2F", "#A43230", "#2E1008"], Effect::Random, 3.0),
    ("Jungler", &["#2EFD2F", "#42BD31", "#D2FF2E", "#C8C32E", "#92FF32"], Effect::Wheel, 12.0),
    ("Lava Lamp", &["#FF3032", "#FDC234", "#FC8D33"], Effect::Flow, 20.0),
    ("Minimalist", &["#FEFEFE", "#EAEAEA", "#CFCFCF", "#ACACAC", "#818181"], Effect::Fade, 20.0),
];

impl Default for Config {
    fn default() -> Self {
        let scenes: Vec<Scene> = BUILT_IN
            .iter()
            .enumerate()
            .map(|(i, (name, colors, effect, period))| Scene {
                id: i as u32 + 1,
                name: name.to_string(),
                colors: colors.iter().map(|h| parse_hex(h).expect("built-in colour")).collect(),
                effect: *effect,
                period_s: *period,
                favourite: false,
            })
            .collect();
        let next_id = scenes.len() as u32 + 1;
        Config {
            scenes,
            settings: Settings::default(),
            mode: Mode::Dock,
            power: true,
            brightness: 255,
            basic_color: [255, 147, 41],
            next_id,
            resume: None,
        }
    }
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".config"));
    base.join("pegboard-lights")
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

impl Scene {
    /// Validates the scene name and palette, limits the number of colors and normalizes the cycle duration.
    pub fn sanitize(&mut self) -> Result<(), String> {
        self.name = self.name.trim().to_string();
        if self.name.is_empty() {
            return Err("A scene needs a name".into());
        }
        if self.colors.is_empty() {
            return Err("A scene needs at least one colour".into());
        }
        self.colors.truncate(MAX_COLORS);
        self.period_s = if self.period_s.is_finite() {
            self.period_s.clamp(MIN_PERIOD, MAX_PERIOD)
        } else {
            10.0
        };
        Ok(())
    }
}

impl Config {
    pub fn scene(&self, id: u32) -> Option<&Scene> {
        self.scenes.iter().find(|s| s.id == id)
    }

    /// Activates the mode and remembers the last scene or color for [Config::set_power].
    pub fn play(&mut self, mode: Mode) {
        self.mode = mode;
        self.power = true;
        if mode != Mode::Dock {
            self.resume = Some(mode);
        }
    }

    /// Sets the power state from the window or tray.
    /// Switching on in dock mode restores the last scene or color if available.
    /// Otherwise, the first scene takes precedence over the basic color.
    pub fn set_power(&mut self, on: bool) {
        if on && !self.power && self.mode == Mode::Dock {
            self.mode = match self.resume {
                Some(Mode::Scene(id)) if self.scene(id).is_some() => Mode::Scene(id),
                Some(Mode::Color(rgb)) => Mode::Color(rgb),
                _ => self.scenes.first().map(|s| Mode::Scene(s.id)).unwrap_or(Mode::Color(self.basic_color)),
            };
        }
        self.power = on;
    }

    /// Loads the configuration, falling back to defaults on read or parse errors.
    /// If deserialization fails, attempts to rename the file to "config.json.bak".
    pub fn load(path: &Path) -> Config {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) => return Config::default(),
        };
        match serde_json::from_str::<Config>(&text) {
            Ok(mut c) => {
                c.scenes.retain_mut(|s| s.sanitize().is_ok());
                let max_id = c.scenes.iter().map(|s| s.id).max().unwrap_or(0);
                c.next_id = c.next_id.max(max_id + 1);
                c.brightness = c.brightness.max(1);
                if let Mode::Scene(id) = c.mode {
                    if c.scene(id).is_none() {
                        c.mode = Mode::Dock;
                    }
                }
                if c.resume.is_none() && c.mode != Mode::Dock {
                    c.resume = Some(c.mode);
                }
                c
            }
            Err(e) => {
                eprintln!("pegboard-lights: config unreadable ({e}); starting with defaults");
                let _ = fs::rename(path, path.with_extension("json.bak"));
                Config::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_on_from_dock_resumes_last_app_mode() {
        let mut c = Config::default();
        c.set_power(false);
        c.set_power(true);
        assert_eq!(c.mode, Mode::Scene(1), "nothing played yet: first scene");

        c.play(Mode::Color([1, 2, 3]));
        c.mode = Mode::Dock; // Simulate a physical button press.
        c.set_power(false);
        c.set_power(true);
        assert_eq!((c.mode, c.power), (Mode::Color([1, 2, 3]), true));

        c.play(Mode::Scene(5));
        c.set_power(false);
        c.set_power(true);
        assert_eq!(c.mode, Mode::Scene(5), "off/on while playing keeps the scene");

        c.mode = Mode::Dock;
        c.scenes.retain(|s| s.id != 5);
        c.set_power(false);
        c.set_power(true);
        assert_eq!(c.mode, Mode::Scene(1), "deleted scene falls back to the first");
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pegboard-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn defaults_have_pandora() {
        let c = Config::default();
        let p = c.scenes.iter().find(|s| s.name == "Pandora").unwrap();
        assert_eq!(p.colors, vec![[0x05, 0x05, 0xAF], [0xFE, 0x3F, 0xFF], [0x3F, 0xFF, 0xB5]]);
        assert_eq!(c.scenes.len(), 13);
        assert_eq!(c.mode, Mode::Dock);
    }

    #[test]
    fn save_load_round_trip() {
        let d = temp_dir("rt");
        let path = d.join("config.json");
        let mut c = Config::default();
        c.play(Mode::Scene(3));
        c.brightness = 120;
        c.scenes[0].favourite = true;
        c.save(&path).unwrap();
        assert_eq!(Config::load(&path), c);
    }

    #[test]
    fn corrupt_file_gives_defaults_and_backup() {
        let d = temp_dir("bad");
        let path = d.join("config.json");
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert!(d.join("config.json.bak").exists());
    }

    #[test]
    fn missing_scene_mode_falls_back_to_dock() {
        let d = temp_dir("mode");
        let path = d.join("config.json");
        let mut c = Config::default();
        c.mode = Mode::Scene(999);
        c.save(&path).unwrap();
        assert_eq!(Config::load(&path).mode, Mode::Dock);
    }

    #[test]
    fn sanitize_clamps() {
        let mut s = Scene { id: 1, name: "  x ".into(), colors: vec![[1, 2, 3]; 12], effect: Effect::Wheel, period_s: 500.0, favourite: false };
        s.sanitize().unwrap();
        assert_eq!((s.name.as_str(), s.colors.len(), s.period_s), ("x", MAX_COLORS, MAX_PERIOD));
        s.colors.clear();
        assert!(s.sanitize().is_err());
    }
}
