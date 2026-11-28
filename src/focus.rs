//! Jump to the terminal that runs a session: kitty remote control picks the tab,
//! a one shot KWin script raises the window.

use crate::state::Origin;
use std::process::{Command, Stdio};

fn quiet(cmd: &mut Command) -> bool {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Runs in a background thread so the overlay never stalls on D-Bus.
pub fn focus(origin: Origin) {
    std::thread::spawn(move || {
        if let (Some(to), Some(id)) = (&origin.kitty_listen_on, &origin.kitty_window_id) {
            quiet(Command::new("kitty").args(["@", "--to", to, "focus-window", "--match"]).arg(format!("id:{id}")));
        }
        if let Err(e) = kwin_activate(&origin.ancestors) {
            eprintln!("glance: focus failed: {e}");
        }
    });
}

fn kwin_activate(pids: &[u32]) -> Result<(), String> {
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
