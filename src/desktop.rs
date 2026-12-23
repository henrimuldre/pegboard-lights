//! Desktop integration for autostart, application icons and process management.

use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const APP_ID: &str = "pegboard-lights";

fn exe() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().trim_end_matches(" (deleted)").to_string())
        .unwrap_or_else(|_| APP_ID.to_string())
}

fn autostart_file() -> PathBuf {
    crate::config::config_dir().parent().map(|p| p.join("autostart")).unwrap_or_default().join(format!("{APP_ID}.desktop"))
}

/// Starts a new instance in a separate process group.
/// The window starts the service this way and the tray opens the window.
pub fn spawn_self(args: &[&str]) -> io::Result<()> {
    Command::new(exe())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|mut child| {
            // Wait for the child in a background thread so it doesn't become a zombie.
            std::thread::spawn(move || child.wait());
        })
}

/// Extracts the quoted executable path from the autostart entry's Exec line.
fn autostart_program(entry: &str) -> Option<PathBuf> {
    let exec = entry.lines().find_map(|l| l.strip_prefix("Exec="))?;
    let path = exec.strip_prefix('"')?.split('"').next()?;
    Some(PathBuf::from(path))
}

/// Updates the autostart entry if the original executable is missing, for example after switching from a source build to a package.
pub fn repair_autostart() -> io::Result<()> {
    let Ok(entry) = fs::read_to_string(autostart_file()) else {
        return Ok(());
    };
    match autostart_program(&entry) {
        Some(program) if !program.exists() => set_autostart(true),
        _ => Ok(()),
    }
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

/// Renders the tray and window icon as RGBA pixels.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let r = s * 0.22;
    let mut px = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Use the distance from the rounded edge to smooth the corners.
            let dx = (r - fx).max(fx - (s - r)).max(0.0);
            let dy = (r - fy).max(fy - (s - r)).max(0.0);
            let outside = (dx * dx + dy * dy).sqrt() - r;
            let alpha = (0.5 - outside).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            // Shade a 3 x 3 grid of holes on the green tile.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_program_from_a_login_entry() {
        let entry = "[Desktop Entry]\nType=Application\nExec=\"/home/u/.local/bin/pegboard-lights\" --service\nIcon=x\n";
        assert_eq!(autostart_program(entry), Some(PathBuf::from("/home/u/.local/bin/pegboard-lights")));
        assert_eq!(autostart_program("[Desktop Entry]\nExec=pegboard-lights --service\n"), None);
        assert_eq!(autostart_program("[Desktop Entry]\n"), None);
    }
}
