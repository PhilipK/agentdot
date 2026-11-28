use crate::render::Palette;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

impl Corner {
    /// The name `corner` takes in config.json.
    pub fn name(self) -> &'static str {
        match self {
            Corner::TopRight => "top-right",
            Corner::TopLeft => "top-left",
            Corner::BottomRight => "bottom-right",
            Corner::BottomLeft => "bottom-left",
        }
    }
}

/// `~/.config/agentdot/config.json`; every field optional.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Config {
    pub corner: Corner,
    /// Gap to the screen edges in logical pixels.
    pub margin: i32,
    /// Play a sound when a session needs permission or has a question.
    pub sound_needs_input: bool,
    /// Play a sound when a session finishes its turn.
    pub sound_done: bool,
    /// Sound volume, 0.0 to 1.0 (ignored on Windows).
    pub volume: f32,
    /// Overall opacity of the collapsed pill, 0.0 to 1.0.
    pub opacity: f32,
    /// Hide the pill entirely when no sessions run.
    pub hide_when_empty: bool,
    /// Stay hidden until a session finishes, asks something or fails. `agentdot autohide` overrides.
    pub auto_hide: bool,
    /// In auto hide mode, how long an unseen finished turn keeps the pill shown.
    pub auto_hide_linger_secs: u64,
    /// Trace 5 hour usage around the pill and list it in the panel.
    pub show_session_limit: bool,
    /// Color the usage ring and bar by level (green, yellow, orange, red); off keeps them `usage`.
    pub session_limit_levels: bool,
    /// Draw each session's dot as its own shape; off draws plain circles.
    pub session_shapes: bool,
    /// macOS: show the dots in the menu bar instead of a screen corner, falling back to the
    /// corner while the menu bar is hidden (fullscreen apps, auto hidden menu bar).
    pub menu_bar: bool,
    /// Dim a working session and show "quiet 12m" once it has shown no sign of life for this
    /// many minutes; 0 turns it off.
    pub stuck_after_mins: u64,
    /// Colors by role, each `#rrggbb`; unset ones keep the default.
    pub colors: Palette,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            corner: Corner::TopRight,
            margin: 14,
            sound_needs_input: true,
            sound_done: false,
            volume: 0.5,
            opacity: 0.9,
            hide_when_empty: true,
            auto_hide: false,
            auto_hide_linger_secs: 25,
            show_session_limit: true,
            session_limit_levels: true,
            session_shapes: false,
            menu_bar: true,
            stuck_after_mins: 10,
            colors: Palette::default(),
        }
    }
}

/// The user's home directory (`HOME`, or `USERPROFILE` on Windows).
pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// `$XDG_CONFIG_HOME/agentdot/config.json` (default `~/.config`), `%APPDATA%\agentdot\config.json` on Windows.
pub fn path() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
    };
    base.unwrap_or_else(|| home().join(".config")).join("agentdot").join("config.json")
}

/// The config, or why config.json could not be read. A missing file is all defaults.
pub fn try_load() -> Result<Config, String> {
    match std::fs::read_to_string(path()) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn load() -> Config {
    try_load().unwrap_or_else(|e| {
        eprintln!("agentdot: bad config, using defaults: {e}");
        Config::default()
    })
}

/// Set one top level field of config.json, keeping every other field and their order.
pub fn set(key: &str, value: Value) -> Result<(), String> {
    set_in(&path(), key, value)
}

fn set_in(path: &Path, key: &str, value: Value) -> Result<(), String> {
    let mut root = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("config.json: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Object(Default::default()),
        Err(e) => return Err(e.to_string()),
    };
    let obj = root.as_object_mut().ok_or("config.json is not a JSON object")?;
    obj.insert(key.to_string(), value);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())? + "\n";
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_shapes_default_off() {
        let cfg: Config = serde_json::from_str("{}").unwrap();
        assert!(!cfg.session_shapes);
        let cfg: Config = serde_json::from_str(r#"{"session_shapes": true}"#).unwrap();
        assert!(cfg.session_shapes);
    }

    #[test]
    fn session_limit_levels_default_on() {
        let cfg: Config = serde_json::from_str("{}").unwrap();
        assert!(cfg.session_limit_levels);
        let cfg: Config = serde_json::from_str(r#"{"session_limit_levels": false}"#).unwrap();
        assert!(!cfg.session_limit_levels);
    }

    #[test]
    fn set_keeps_other_fields_in_order() {
        let dir = std::env::temp_dir().join(format!("agentdot-cfg-{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = std::fs::remove_dir_all(&dir);
        // Missing file and directory: created with just the one field.
        set_in(&path, "sound_done", Value::Bool(true)).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\n  \"sound_done\": true\n}\n");

        std::fs::write(&path, r##"{"volume": 0.3, "colors": {"working": "#89b4fa"}, "margin": 20}"##).unwrap();
        set_in(&path, "corner", Value::from(Corner::BottomLeft.name())).unwrap();
        set_in(&path, "volume", Value::from(0.75)).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["volume", "colors", "margin", "corner"]);
        assert_eq!(v["volume"], 0.75);
        assert_eq!(v["colors"]["working"], "#89b4fa");
        let cfg: Config = serde_json::from_value(v).unwrap();
        assert_eq!(cfg.corner, Corner::BottomLeft);

        // A broken file is left alone rather than overwritten.
        std::fs::write(&path, "{ nope").unwrap();
        assert!(set_in(&path, "volume", Value::from(1.0)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ nope");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
