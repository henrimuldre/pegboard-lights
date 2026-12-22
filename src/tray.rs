//! KDE system tray icon (StatusNotifierItem).

use crate::config::Mode;
use crate::desktop::{self, APP_ID};
use crate::service::{SharedRef, lock};

pub struct Tray {
    pub shared: SharedRef,
}

fn open_window() {
    if let Err(e) = desktop::spawn_self(&[]) {
        eprintln!("pegboard-lights: could not open window: {e}");
    }
}

fn argb_icon(size: u32) -> ksni::Icon {
    let rgba = desktop::icon_rgba(size);
    let data = rgba.chunks_exact(4).flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
    ksni::Icon { width: size as i32, height: size as i32, data }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        "Pegboard Lights".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [22, 32, 48, 64].into_iter().map(argb_icon).collect()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        let s = lock(&self.shared);
        let description = if !s.connected {
            "Dock not connected".to_string()
        } else if !s.config.power {
            "Lights off".to_string()
        } else {
            match s.config.mode {
                Mode::Scene(id) => s.config.scene(id).map(|x| x.name.clone()).unwrap_or_default(),
                Mode::Color(c) => format!("Colour {}", crate::color::to_hex(c)),
                Mode::Dock => "Dock's built-in scenes".to_string(),
            }
        };
        ksni::ToolTip { title: "Pegboard Lights".into(), description, ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        open_window();
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let (power, dock_mode) = {
            let s = lock(&self.shared);
            (s.config.power, s.config.mode == Mode::Dock)
        };
        vec![
            StandardItem {
                label: "Open Pegboard Lights".into(),
                activate: Box::new(|_: &mut Self| open_window()),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Lights on".into(),
                checked: power,
                activate: Box::new(|t: &mut Self| {
                    let mut s = lock(&t.shared);
                    let on = !s.config.power;
                    s.config.set_power(on);
                    s.dirty = true;
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Use dock's built-in scenes".into(),
                enabled: !dock_mode,
                activate: Box::new(|t: &mut Self| {
                    let mut s = lock(&t.shared);
                    s.config.mode = Mode::Dock;
                    s.dirty = true;
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|t: &mut Self| lock(&t.shared).quit = true),
                ..Default::default()
            }
            .into(),
        ]
    }
}
