use crate::render::Palette;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}


/// `~/.config/glance/config.json`; every field optional.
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
    /// Stay hidden until a session finishes, asks something or fails. `glance autohide` overrides.
    pub auto_hide: bool,
    /// In auto hide mode, how long an unseen finished turn keeps the pill shown.
    pub auto_hide_linger_secs: u64,
    /// Trace 5 hour usage around the pill and list it in the panel.
    pub show_session_limit: bool,
    /// Color the usage ring and bar by level (green, yellow, orange, red); off keeps them `usage`.
    pub session_limit_levels: bool,
    /// Draw each session's dot as its own shape; off draws plain circles.
    pub session_shapes: bool,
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
            session_shapes: true,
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

/// `$XDG_CONFIG_HOME/glance/config.json` (default `~/.config`), `%APPDATA%\glance\config.json` on Windows.
pub fn path() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
    };
    base.unwrap_or_else(|| home().join(".config")).join("glance").join("config.json")
}

pub fn load() -> Config {
    match std::fs::read_to_string(path()) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("glance: bad config, using defaults: {e}");
            Config::default()
        }),
        Err(_) => Config::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_shapes_default_on() {
        let cfg: Config = serde_json::from_str("{}").unwrap();
        assert!(cfg.session_shapes);
        let cfg: Config = serde_json::from_str(r#"{"session_shapes": false}"#).unwrap();
        assert!(!cfg.session_shapes);
    }

    #[test]
    fn session_limit_levels_default_on() {
        let cfg: Config = serde_json::from_str("{}").unwrap();
        assert!(cfg.session_limit_levels);
        let cfg: Config = serde_json::from_str(r#"{"session_limit_levels": false}"#).unwrap();
        assert!(!cfg.session_limit_levels);
    }
}
