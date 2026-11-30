//! Wire agentimals into Claude Code (settings.json hooks) and Copilot CLI (a hooks file), and start
//! the overlay at login:
//! a systemd user service on Linux, a LaunchAgent on macOS, a Run registry value on Windows.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const EVENTS: &[&str] = &[
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Notification",
    "Stop",
    "StopFailure",
    "SubagentStart",
    "SubagentStop",
    "PreCompact",
    "PostCompact",
    "PermissionDenied",
    "TaskCreated",
    "TaskCompleted",
];

/// Copilot CLI events, under their Claude style aliases so the payloads come in Claude's shape.
/// PermissionRequest is left out: Copilot fires it before checking whether the tool needs a
/// prompt at all; the permission_prompt Notification marks real prompts. Subagent events are
/// left out as Copilot documents no alias for the start event.
const COPILOT_EVENTS: &[&str] = &[
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "Notification",
    "Stop",
    "ErrorOccurred",
];

/// `~/.copilot` (or `$COPILOT_HOME`), when Copilot CLI has been used on this machine.
fn copilot_home() -> Option<PathBuf> {
    let dir = std::env::var_os("COPILOT_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::config::home().join(".copilot"));
    dir.is_dir().then_some(dir)
}

fn copilot_hooks_path(home: &Path) -> PathBuf {
    home.join("hooks").join("agentimals.json")
}

/// Copilot CLI hooks file. Copilot runs `bash` on Linux and macOS and `powershell` on Windows.
fn copilot_hooks(exe: &Path) -> Value {
    let path = exe.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let quoted = format!("'{}'", path.replace('\'', "'\\''"));
    let bash = format!("{} hook", if cfg!(windows) { quoted.replace('\\', "/") } else { quoted });
    let powershell = format!("& '{}' hook", path.replace('\'', "''"));
    let entry = json!([{"type": "command", "bash": bash, "powershell": powershell, "timeoutSec": 5}]);
    let hooks: serde_json::Map<String, Value> =
        COPILOT_EVENTS.iter().map(|e| (e.to_string(), entry.clone())).collect();
    json!({"version": 1, "hooks": hooks})
}

fn create_parent(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(dir) => std::fs::create_dir_all(dir).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

fn install_copilot(exe: &Path) -> Result<(), String> {
    let Some(home) = copilot_home() else { return Ok(()) };
    let path = copilot_hooks_path(&home);
    create_parent(&path)?;
    let text = serde_json::to_string_pretty(&copilot_hooks(exe)).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("Copilot CLI hooks written to {}", path.display());
    Ok(())
}

fn uninstall_copilot() {
    if let Some(home) = copilot_home() {
        let _ = std::fs::remove_file(copilot_hooks_path(&home));
    }
}

fn settings_path() -> PathBuf {
    crate::config::home().join(".claude").join("settings.json")
}

/// An `agentimals <sub>` command line. Claude Code on Windows runs hooks through Git Bash, which eats
/// backslashes, so use forward slashes there; quote paths with spaces.
fn command(exe: &Path, sub: &str) -> String {
    let mut path = exe.to_string_lossy().into_owned();
    if cfg!(windows) {
        path = path.trim_start_matches(r"\\?\").replace('\\', "/");
    }
    if path.contains(' ') {
        path = format!("\"{path}\"");
    }
    format!("{path} {sub}")
}

/// Whether a command line runs `agentimals <sub>`, or agentdot as it used to be called.
fn runs_us(v: &Value, sub: &str) -> bool {
    v["command"].as_str().is_some_and(|c| {
        c.strip_suffix(sub).is_some_and(|c| c.ends_with(' ')) && (c.contains("agentimals") || c.contains("agentdot"))
    })
}

fn is_ours_statusline(v: &Value) -> bool {
    runs_us(v, "statusline")
}

/// Put `agentimals statusline` in front of the user's status line (it only receives the usage
/// limits), keeping the original to run after it. Other fields like `padding` stay.
fn wrap_statusline(settings: &mut Value, ours: &str) -> Result<(), String> {
    let obj = settings.as_object_mut().ok_or("settings.json is not an object")?;
    let saved = crate::limits::wrapped_path();
    let current = obj.get("statusLine").cloned();
    let mut line = match current {
        Some(v) if is_ours_statusline(&v) => v,
        Some(v) if v.get("command").is_some() => {
            create_parent(&saved)?;
            std::fs::write(&saved, serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            println!("status line wrapped, original kept in {}", saved.display());
            v
        }
        _ => {
            let _ = std::fs::remove_file(&saved);
            json!({"type": "command"})
        }
    };
    line["command"] = json!(ours);
    obj.insert("statusLine".into(), line);
    Ok(())
}

/// Give the user's status line back, or drop ours if there was none.
fn unwrap_statusline(settings: &mut Value) {
    let Some(obj) = settings.as_object_mut() else { return };
    if !obj.get("statusLine").is_some_and(is_ours_statusline) {
        return;
    }
    let saved = crate::limits::wrapped_path();
    match std::fs::read_to_string(&saved).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(orig) => obj.insert("statusLine".into(), orig),
        None => obj.remove("statusLine"),
    };
    let _ = std::fs::remove_file(saved);
}

fn is_ours(entry: &Value) -> bool {
    entry["hooks"]
        .as_array()
        .map(|hs| hs.iter().any(|h| runs_us(h, "hook")))
        .unwrap_or(false)
}

/// Remove our hook entries from settings, returning the edited document.
fn strip(mut settings: Value) -> Value {
    if let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) {
        for list in hooks.values_mut() {
            if let Some(arr) = list.as_array_mut() {
                arr.retain(|e| !is_ours(e));
            }
        }
        hooks.retain(|_, v| v.as_array().is_none_or(|a| !a.is_empty()));
    }
    settings
}

fn read_settings() -> Result<Value, String> {
    match std::fs::read_to_string(settings_path()) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("settings.json: {e}")),
        Err(_) => Ok(json!({})),
    }
}

fn write_settings(v: &Value) -> Result<(), String> {
    let path = settings_path();
    if path.exists() {
        std::fs::copy(&path, path.with_extension("json.agentimals-backup")).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| e.to_string())
}

/// Stop agentdot and its autostart and take over its files. Its hooks and status line are ours
/// to replace, see `runs_us`.
fn replace_agentdot() {
    autostart::remove_agentdot();
    if crate::ipc::quit_agentdot() {
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    if let Some(home) = copilot_home() {
        let _ = std::fs::remove_file(home.join("hooks").join("agentdot.json"));
    }
    crate::migrate::run();
}

pub fn install() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let statusline = command(&exe, "statusline");
    let command = command(&exe, "hook");
    replace_agentdot();

    let mut settings = strip(read_settings()?);
    wrap_statusline(&mut settings, &statusline)?;
    let hooks = settings
        .as_object_mut()
        .ok_or("settings.json is not an object")?
        .entry("hooks")
        .or_insert_with(|| json!({}));
    for event in EVENTS {
        let list = hooks
            .as_object_mut()
            .ok_or("hooks is not an object")?
            .entry(*event)
            .or_insert_with(|| json!([]));
        list.as_array_mut()
            .ok_or("hook list is not an array")?
            .push(json!({"hooks": [{"type": "command", "command": command, "timeout": 5}]}));
    }
    write_settings(&settings)?;
    println!("hooks added to {}", settings_path().display());
    install_copilot(&exe)?;
    autostart::install(&exe)
}

pub fn uninstall() -> Result<(), String> {
    let mut settings = strip(read_settings()?);
    unwrap_statusline(&mut settings);
    write_settings(&settings)?;
    uninstall_copilot();
    autostart::uninstall();
    println!("agentimals hooks and autostart removed");
    Ok(())
}

#[cfg(target_os = "linux")]
mod autostart {
    use super::create_parent;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn unit_path(unit: &str) -> PathBuf {
        crate::config::home().join(".config/systemd/user").join(unit)
    }

    pub fn install(exe: &Path) -> Result<(), String> {
        let unit = format!(
            "[Unit]
Description=agentimals: Claude Code session overlay
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart={} daemon
Restart=on-failure
RestartSec=2

[Install]
WantedBy=graphical-session.target
",
            exe.display()
        );
        let path = unit_path("agentimals.service");
        create_parent(&path)?;
        std::fs::write(&path, unit).map_err(|e| e.to_string())?;
        let ok = Command::new("systemctl").args(["--user", "daemon-reload"]).status().is_ok_and(|s| s.success())
            && Command::new("systemctl")
                .args(["--user", "enable", "--now", "agentimals.service"])
                .status()
                .is_ok_and(|s| s.success());
        if !ok {
            return Err("systemctl enable failed".into());
        }
        let _ = Command::new("systemctl").args(["--user", "restart", "agentimals.service"]).status();
        println!("service enabled: {}", path.display());
        Ok(())
    }

    pub fn uninstall() {
        remove("agentimals.service");
    }

    pub fn remove_agentdot() {
        if unit_path("agentdot.service").exists() {
            remove("agentdot.service");
        }
    }

    fn remove(unit: &str) {
        let _ = Command::new("systemctl").args(["--user", "disable", "--now", unit]).status();
        let _ = std::fs::remove_file(unit_path(unit));
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
    }
}

#[cfg(target_os = "macos")]
mod autostart {
    use super::create_parent;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const LABEL: &str = "net.local.agentimals";

    fn plist_path(label: &str) -> PathBuf {
        crate::config::home().join(format!("Library/LaunchAgents/{label}.plist"))
    }

    fn domain() -> String {
        format!("gui/{}", unsafe { libc::getuid() })
    }

    fn escape(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    pub fn install(exe: &Path) -> Result<(), String> {
        let log = crate::ipc::runtime_dir().join("agentimals.log");
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array><string>{exe}</string><string>daemon</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>LimitLoadToSessionType</key><string>Aqua</string>
  <key>ProcessType</key><string>Interactive</string>
  <key>StandardErrorPath</key><string>{log}</string>
</dict>
</plist>
"#,
            exe = escape(&exe.to_string_lossy()),
            log = escape(&log.to_string_lossy()),
        );
        let path = plist_path(LABEL);
        create_parent(&path)?;
        std::fs::write(&path, plist).map_err(|e| e.to_string())?;
        // Replace a loaded older copy.
        let _ = Command::new("launchctl").args(["bootout", &format!("{}/{LABEL}", domain())]).output();
        let ok = Command::new("launchctl")
            .args(["bootstrap", &domain()])
            .arg(&path)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err("launchctl bootstrap failed".into());
        }
        println!("launch agent loaded: {}", path.display());
        Ok(())
    }

    pub fn uninstall() {
        remove(LABEL);
    }

    pub fn remove_agentdot() {
        remove("net.local.agentdot");
    }

    fn remove(label: &str) {
        let _ = Command::new("launchctl").args(["bootout", &format!("{}/{label}", domain())]).output();
        let _ = std::fs::remove_file(plist_path(label));
    }
}

#[cfg(windows)]
mod autostart {
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// `agentimalsd.exe` next to `agentimals.exe`: same daemon, but no console window.
    fn daemon_exe(exe: &Path) -> Result<PathBuf, String> {
        let d = exe.with_file_name("agentimalsd.exe");
        if d.exists() { Ok(d) } else { Err(format!("{} not found; copy it next to agentimals.exe", d.display())) }
    }

    fn stop_running() {
        if crate::ipc::send(&crate::ipc::Request::Quit).is_ok() {
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
    }

    pub fn install(exe: &Path) -> Result<(), String> {
        let daemon = daemon_exe(exe)?;
        let value = wide(&format!("\"{}\"", daemon.display()));
        let err = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(RUN).as_ptr(),
                wide("agentimals").as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        if err != 0 {
            return Err(format!("registry write failed: error {err}"));
        }
        stop_running();
        std::process::Command::new(&daemon)
            .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("start {}: {e}", daemon.display()))?;
        println!("starts at login (HKCU\\{RUN}\\agentimals) and is running now");
        Ok(())
    }

    pub fn uninstall() {
        remove("agentimals");
        stop_running();
    }

    pub fn remove_agentdot() {
        remove("agentdot");
    }

    fn remove(value: &str) {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(value).as_ptr()) };
    }
}

#[cfg(all(test, unix))]
mod tests {
    use serde_json::json;

    #[test]
    fn agentdot_commands_are_ours() {
        let cmd = |c: &str| json!({ "command": c });
        assert!(super::is_ours_statusline(&cmd("/bin/agentdot statusline")));
        assert!(super::is_ours_statusline(&cmd("/bin/agentimals statusline")));
        assert!(!super::is_ours_statusline(&cmd("bash statusline.sh")));
        let settings = json!({"hooks": {
            "Stop": [{"hooks": [cmd("/bin/agentdot hook")]}, {"hooks": [cmd("other hook")]}],
            "SessionEnd": [{"hooks": [cmd("/bin/agentimals hook")]}],
        }});
        assert_eq!(super::strip(settings), json!({"hooks": {"Stop": [{"hooks": [cmd("other hook")]}]}}));
    }

    #[test]
    fn copilot_hooks_quote_the_path() {
        let v = super::copilot_hooks(std::path::Path::new("/home/a b/it's/agentimals"));
        assert_eq!(v["version"], 1);
        let e = &v["hooks"]["PreToolUse"][0];
        assert_eq!(e["bash"], r"'/home/a b/it'\''s/agentimals' hook");
        assert_eq!(e["powershell"], "& '/home/a b/it''s/agentimals' hook");
        assert!(v["hooks"].get("PermissionRequest").is_none());
    }
}
