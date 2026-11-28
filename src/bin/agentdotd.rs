//! The overlay daemon alone. On Windows this is a GUI subsystem binary, so starting it at
//! login opens no console window; elsewhere it is the same as `agentdot daemon`. The daemon
//! starts the settings window as `agentdotd settings`, so that opens no console either.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let result = match std::env::args().nth(1).as_deref() {
        Some("settings") => agentdot::run_settings(),
        _ => agentdot::run_daemon(),
    };
    if let Err(e) = result {
        eprintln!("agentdot: {e}");
        std::process::exit(1);
    }
}
