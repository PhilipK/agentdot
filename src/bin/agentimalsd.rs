//! The overlay daemon alone. On Windows this is a GUI subsystem binary, so starting it at
//! login opens no console window; elsewhere it is the same as `agentimals daemon`. The daemon
//! starts the settings and message windows as `agentimalsd settings` and
//! `agentimalsd message <session>`, so those open no console either.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let mut args = std::env::args().skip(1);
    let result = match args.next().as_deref() {
        Some("settings") => agentimals::run_settings(),
        Some("message") => match args.next() {
            Some(session) => agentimals::run_message(&session, None),
            None => Err("usage: agentimalsd message <session id>".into()),
        },
        _ => agentimals::run_daemon(),
    };
    if let Err(e) = result {
        eprintln!("agentimals: {e}");
        std::process::exit(1);
    }
}
