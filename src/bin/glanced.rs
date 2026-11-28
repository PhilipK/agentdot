//! The overlay daemon alone. On Windows this is a GUI subsystem binary, so starting it at
//! login opens no console window; elsewhere it is the same as `glance daemon`. The daemon
//! starts the settings window as `glanced settings`, so that opens no console either.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let result = match std::env::args().nth(1).as_deref() {
        Some("settings") => glance::run_settings(),
        _ => glance::run_daemon(),
    };
    if let Err(e) = result {
        eprintln!("glance: {e}");
        std::process::exit(1);
    }
}
