//! Desktop integration: app menu entry, icon, autostart and starting our own processes.

use crate::config::home;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const APP_ID: &str = "pegboard-lights";
pub const ICON_SVG: &str = include_str!("../assets/pegboard-lights.svg");

fn exe() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().trim_end_matches(" (deleted)").to_string())
        .unwrap_or_else(|_| APP_ID.to_string())
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
}

fn autostart_file() -> PathBuf {
    crate::config::config_dir().parent().map(|p| p.join("autostart")).unwrap_or_default().join(format!("{APP_ID}.desktop"))
}

/// Start another copy of this program, detached from our process group (the window starts the service and the tray starts the window).
pub fn spawn_self(args: &[&str]) -> io::Result<()> {
    Command::new(exe())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|mut child| {
            // Collect its exit status when it ends, so no zombie is left behind.
            std::thread::spawn(move || child.wait());
        })
}

pub fn set_autostart(enabled: bool) -> io::Result<()> {
    let path = autostart_file();
    if !enabled {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(
        &path,
        format!(
            "[Desktop Entry]\nType=Application\nName=Pegboard Lights (background)\n\
             Comment=Keeps the Pegboard Desk Dock lights running\nExec=\"{}\" --service\n\
             Icon={APP_ID}\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
            exe()
        ),
    )
}

/// Install the app menu entry and icon for the current executable.
pub fn install() -> io::Result<()> {
    let data = data_home();
    let icon_dir = data.join("icons/hicolor/scalable/apps");
    fs::create_dir_all(&icon_dir)?;
    fs::write(icon_dir.join(format!("{APP_ID}.svg")), ICON_SVG)?;
    let apps = data.join("applications");
    fs::create_dir_all(&apps)?;
    fs::write(
        apps.join(format!("{APP_ID}.desktop")),
        format!(
            "[Desktop Entry]\nType=Application\nName=Pegboard Lights\n\
             GenericName=Desk dock lighting\nComment=Control the Nanoleaf Pegboard Desk Dock\n\
             Exec=\"{}\"\nIcon={APP_ID}\nTerminal=false\nCategories=Utility;Settings;HardwareSettings;\n\
             Keywords=nanoleaf;pegboard;rgb;lights;led;\nStartupWMClass={APP_ID}\n",
            exe()
        ),
    )?;
    println!("Installed app menu entry and icon under {}", data.display());
    Ok(())
}

/// The tray/window icon as RGBA pixels: a green rounded tile with pegboard holes.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let r = s * 0.22;
    let mut px = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // rounded square coverage
            let dx = (r - fx).max(fx - (s - r)).max(0.0);
            let dy = (r - fy).max(fy - (s - r)).max(0.0);
            let outside = (dx * dx + dy * dy).sqrt() - r;
            let alpha = (0.5 - outside).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            // 3 x 3 grid of dark holes
            let cell = s / 4.0;
            let hx = ((fx / cell).round() * cell - fx).abs();
            let hy = ((fy / cell).round() * cell - fy).abs();
            let in_grid = (fx / cell).round() as i32 >= 1
                && (fx / cell).round() as i32 <= 3
                && (fy / cell).round() as i32 >= 1
                && (fy / cell).round() as i32 <= 3;
            let hole = in_grid && (hx * hx + hy * hy).sqrt() < s * 0.07;
            let c: [u8; 3] = if hole { [20, 60, 45] } else { [0x2C, 0xE5, 0x9A] };
            let i = ((y * size + x) * 4) as usize;
            px[i..i + 3].copy_from_slice(&c);
            px[i + 3] = (alpha * 255.0) as u8;
        }
    }
    px
}
