//! Where the overlay's window comes from. A backend owns the window, feeds pointer and IPC events to
//! `overlay::Core`, asks it for a size, and presents what it paints.

#[cfg(any(not(windows), test))]
mod display;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod win32;

/// Run the overlay on this platform's backend.
pub fn run() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return wayland::run();
    #[cfg(target_os = "macos")]
    return macos::run();
    #[cfg(windows)]
    return win32::run();
    #[allow(unreachable_code)]
    Err("no overlay backend for this platform".into())
}
