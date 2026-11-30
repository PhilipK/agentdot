pub mod agents;
pub mod animals;
pub mod autohide;
pub mod burrow;
pub mod busy;
pub mod clock;
pub mod config;
pub mod critters;
pub mod display;
pub mod focus;
pub mod install;
pub mod ipc;
pub mod limits;
pub mod message_window;
pub mod migrate;
pub mod overlay;
pub mod pet;
mod private;
pub mod proc;
pub mod render;
pub mod repo;
pub mod session;
pub mod settings;
mod settings_window;
mod shell;
pub mod sound;
mod text;
pub mod tiles;
pub mod transcript;
pub mod voice;

#[cfg(target_os = "linux")]
mod ui_wayland;
#[cfg(target_os = "macos")]
mod ui_macos;
#[cfg(windows)]
mod ui_windows;

/// Open the settings window (`agentimals settings`).
pub fn run_settings() -> Result<(), String> {
    migrate::run();
    settings_window::run()
}

/// The message box for a session, started by the daemon when its speech bubble is clicked. It
/// can only send with the key the daemon hands it on stdin.
pub fn run_message(session: &str) -> Result<(), String> {
    if !config::try_load()?.messages {
        return Err("messages are off: turn on \"Message bubble\" in the settings, or set \"messages\": true in config.json".into());
    }
    message_window::run(session)
}

/// Run the overlay on this platform's backend.
pub fn run_daemon() -> Result<(), String> {
    migrate::run();
    #[cfg(target_os = "linux")]
    return ui_wayland::run();
    #[cfg(target_os = "macos")]
    return ui_macos::run();
    #[cfg(windows)]
    return ui_windows::run();
    #[allow(unreachable_code)]
    Err("no overlay backend for this platform".into())
}
