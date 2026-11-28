//! Jump to the terminal that runs a session. kitty remote control picks the tab where
//! available; then the platform raises the window that belongs to the nearest ancestor process
//! (KWin script on Linux, NSRunningApplication on macOS, SetForegroundWindow on Windows).

use crate::state::Origin;

/// Runs in a background thread so the overlay never stalls.
pub fn focus(origin: Origin) {
    std::thread::spawn(move || {
        #[cfg(unix)]
        kitty_focus(&origin);
        if let Err(e) = imp::activate(&origin) {
            eprintln!("glance: focus failed: {e}");
        }
    });
}

#[cfg(unix)]
fn quiet(cmd: &mut std::process::Command) -> bool {
    use std::process::Stdio;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(unix)]
fn kitty_focus(origin: &Origin) {
    let (Some(to), Some(id)) = (&origin.kitty_listen_on, &origin.kitty_window_id) else { return };
    // launchd starts the daemon with a bare PATH, so also try the app bundle.
    let bins: &[&str] = if cfg!(target_os = "macos") {
        &["kitty", "/Applications/kitty.app/Contents/MacOS/kitty"]
    } else {
        &["kitty"]
    };
    for bin in bins {
        let mut cmd = std::process::Command::new(bin);
        cmd.args(["@", "--to", to, "focus-window", "--match"]).arg(format!("id:{id}"));
        if quiet(&mut cmd) {
            return;
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use crate::state::Origin;
    use std::process::{Command, Stdio};

    pub fn activate(origin: &Origin) -> Result<(), String> {
        let pids = &origin.ancestors;
        if pids.is_empty() {
            return Err("no pids".into());
        }
        let list = pids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        // Prefer the nearest ancestor that owns a window (the terminal), regardless of list order.
        let script = format!(
            r#"const pids = [{list}];
let best = null, rank = 1e9;
for (const w of workspace.windowList()) {{
  if (!w.normalWindow) continue;
  const i = pids.indexOf(w.pid);
  if (i >= 0 && i < rank) {{ best = w; rank = i; }}
}}
if (best) {{
  if (best.minimized) best.minimized = false;
  if (best.desktops && best.desktops.length && !best.onAllDesktops) workspace.currentDesktop = best.desktops[0];
  workspace.activeWindow = best;
}}
"#
        );
        let name = format!("glance-focus-{}", std::process::id());
        let path = std::env::temp_dir().join(format!("{name}.js"));
        std::fs::write(&path, script).map_err(|e| e.to_string())?;
        let qdbus = |args: &[&str]| {
            Command::new("qdbus6")
                .args(["org.kde.KWin"])
                .args(args)
                .stderr(Stdio::null())
                .output()
                .map_err(|e| e.to_string())
        };
        // A stale script under the same name would block loading.
        let _ = qdbus(&["/Scripting", "org.kde.kwin.Scripting.unloadScript", &name]);
        let out = qdbus(&["/Scripting", "org.kde.kwin.Scripting.loadScript", path.to_str().unwrap(), &name])?;
        let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if id.is_empty() || id.starts_with('-') {
            return Err(format!("loadScript returned {id:?}"));
        }
        qdbus(&[&format!("/Scripting/Script{id}"), "org.kde.kwin.Script.run"])?;
        std::thread::sleep(std::time::Duration::from_millis(300));
        let _ = qdbus(&["/Scripting", "org.kde.kwin.Scripting.unloadScript", &name]);
        let _ = std::fs::remove_file(&path);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use crate::state::Origin;
    use objc2::rc::{Retained, autoreleasepool};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    /// NSApplicationActivateAllWindows | NSApplicationActivateIgnoringOtherApps.
    const ACTIVATE: usize = 1 | 2;

    /// Activate the app (terminal, editor) that owns the nearest ancestor process. Picks the
    /// app, not the exact window or tab; kitty remote control covers tabs.
    pub fn activate(origin: &Origin) -> Result<(), String> {
        autoreleasepool(|_| {
            for &pid in &origin.ancestors {
                let app: Option<Retained<AnyObject>> = unsafe {
                    msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid as i32]
                };
                let Some(app) = app else { continue };
                let ok: bool = unsafe { msg_send![&*app, activateWithOptions: ACTIVATE] };
                std::thread::sleep(std::time::Duration::from_millis(150));
                let active: bool = unsafe { msg_send![&*app, isActive] };
                if !active {
                    // macOS 14+ may refuse activation from a background app; LaunchServices doesn't.
                    let url: Option<Retained<AnyObject>> = unsafe { msg_send![&*app, bundleURL] };
                    let path: Option<Retained<AnyObject>> = url.and_then(|u| unsafe { msg_send![&*u, path] });
                    if let Some(path) = path {
                        let c: *const std::ffi::c_char = unsafe { msg_send![&*path, UTF8String] };
                        let path = unsafe { std::ffi::CStr::from_ptr(c) }.to_string_lossy().into_owned();
                        let _ = std::process::Command::new("open").args(["-a", &path]).status();
                    }
                }
                return if ok || active { Ok(()) } else { Err(format!("could not activate pid {pid}")) };
            }
            Err("no ancestor is an app".into())
        })
    }
}

#[cfg(windows)]
mod imp {
    use crate::state::Origin;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GW_OWNER, GetForegroundWindow, GetWindow, GetWindowThreadProcessId,
        IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };

    struct Search<'a> {
        pids: &'a [u32],
        best: Option<(usize, HWND)>,
    }

    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> i32 {
        let s = unsafe { &mut *(lp as *mut Search) };
        unsafe {
            if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if let Some(i) = s.pids.iter().position(|&p| p == pid) {
                if s.best.is_none_or(|(r, _)| i < r) {
                    s.best = Some((i, hwnd));
                }
            }
        }
        1
    }

    /// Raise the top level window of the nearest ancestor (Windows Terminal, VS Code, ...),
    /// falling back to the console window the hook saw. Picks the window, not the tab.
    pub fn activate(origin: &Origin) -> Result<(), String> {
        let mut s = Search { pids: &origin.ancestors, best: None };
        unsafe { EnumWindows(Some(each), &mut s as *mut Search as LPARAM) };
        let hwnd = s
            .best
            .map(|(_, h)| h)
            .or_else(|| origin.console_window.map(|h| h as usize as HWND))
            .ok_or("no window for session")?;
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            // Borrow the foreground thread's input state, which lifts the focus stealing guard.
            let fg = GetForegroundWindow();
            let fg_thread = GetWindowThreadProcessId(fg, std::ptr::null_mut());
            let me = GetCurrentThreadId();
            let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, 1) != 0;
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            if attached {
                AttachThreadInput(me, fg_thread, 0);
            }
        }
        Ok(())
    }
}
