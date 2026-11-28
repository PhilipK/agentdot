//! The overlay daemon alone. On Windows this is a GUI subsystem binary, so starting it at
//! login opens no console window; elsewhere it is the same as `glance daemon`.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    if let Err(e) = glance::run_daemon() {
        eprintln!("glance: {e}");
        std::process::exit(1);
    }
}
