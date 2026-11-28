//! Wire glance into Claude Code (settings.json hooks) and systemd (user service).

use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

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
];

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn settings_path() -> PathBuf {
    home().join(".claude").join("settings.json")
}

fn unit_path() -> PathBuf {
    home().join(".config/systemd/user/glance.service")
}

fn is_ours(entry: &Value) -> bool {
    entry["hooks"]
        .as_array()
        .map(|hs| hs.iter().any(|h| h["command"].as_str().is_some_and(|c| c.ends_with("glance hook"))))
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
        std::fs::copy(&path, path.with_extension("json.glance-backup")).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| e.to_string())
}

pub fn install() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy();
    let command = format!("{exe} hook");

    let mut settings = strip(read_settings()?);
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

    let unit = format!(
        "[Unit]
Description=glance: Claude Code session overlay
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart={exe} daemon
Restart=on-failure
RestartSec=2

[Install]
WantedBy=graphical-session.target
"
    );
    let path = unit_path();
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&path, unit).map_err(|e| e.to_string())?;
    let ok = Command::new("systemctl").args(["--user", "daemon-reload"]).status().is_ok_and(|s| s.success())
        && Command::new("systemctl")
            .args(["--user", "enable", "--now", "glance.service"])
            .status()
            .is_ok_and(|s| s.success());
    if !ok {
        return Err("systemctl enable failed".into());
    }
    let _ = Command::new("systemctl").args(["--user", "restart", "glance.service"]).status();
    println!("service enabled: {}", path.display());
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    write_settings(&strip(read_settings()?))?;
    let _ = Command::new("systemctl").args(["--user", "disable", "--now", "glance.service"]).status();
    let _ = std::fs::remove_file(unit_path());
    let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
    println!("glance hooks and service removed");
    Ok(())
}
