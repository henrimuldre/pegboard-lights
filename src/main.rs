mod color;
mod config;
mod desktop;
mod device;
mod effects;
mod ipc;
mod protocol;
mod service;
mod tray;
mod ui;

const HELP: &str = "Pegboard Lights: control the Nanoleaf Pegboard Desk Dock

Usage:
  pegboard-lights            open the window (starts the background service if needed)
  pegboard-lights --service  run only the background service (lights + tray icon)
  pegboard-lights --install  add the app to the application menu
  pegboard-lights --version  print the version
";

fn main() {
    let arg = std::env::args().nth(1);
    let code = match arg.as_deref() {
        Some("--service") => service::run(),
        Some("--install") => match desktop::install() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("install failed: {e}");
                1
            }
        },
        Some("-V" | "--version") => {
            println!("pegboard-lights {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("-h" | "--help") => {
            print!("{HELP}");
            0
        }
        None => ui::run(),
        Some(other) => {
            eprintln!("unknown option {other}\n\n{HELP}");
            2
        }
    };
    std::process::exit(code);
}
