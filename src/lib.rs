pub mod autohide;
pub mod config;
pub mod critters;
pub mod focus;
pub mod install;
pub mod ipc;
pub mod limits;
pub mod overlay;
pub mod pet;
pub mod proc;
pub mod render;
pub mod repo;
pub mod settings;
mod settings_window;
pub mod shapes;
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

/// Open the settings window (`agentdot settings`).
pub fn run_settings() -> Result<(), String> {
    settings_window::run()
}

/// Run the overlay on this platform's backend.
pub fn run_daemon() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return ui_wayland::run();
    #[cfg(target_os = "macos")]
    return ui_macos::run();
    #[cfg(windows)]
    return ui_windows::run();
    #[allow(unreachable_code)]
    Err("no overlay backend for this platform".into())
}
