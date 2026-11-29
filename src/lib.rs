pub mod autohide;
pub mod config;
pub mod critters;
pub mod focus;
pub mod install;
pub mod ipc;
pub mod limits;
mod message_window;
pub mod migrate;
pub mod overlay;
pub mod pet;
pub mod proc;
pub mod render;
pub mod repo;
pub mod settings;
mod settings_window;
mod shell;
pub mod sound;
pub mod state;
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

/// `agentimals message <session> [text]`: send `text` to the session, or open a small window to
/// type it in (also the speech bubble on a panel row).
pub fn run_message(session: &str, text: Option<String>) -> Result<(), String> {
    if !config::try_load()?.messages {
        return Err("messages are off: turn on \"Message bubble in the panel\" in the settings, or set \"messages\": true in config.json".into());
    }
    match text {
        Some(text) => message_window::send(session, &text),
        None => message_window::run(session),
    }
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
