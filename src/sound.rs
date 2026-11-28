//! Alert sounds through each platform's stock player and sound files.

use crate::state::Alert;
use std::path::Path;

/// Runtime choice from `agentdot mute`. Muted silences every sound; false when never toggled.
pub fn load_muted(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("muted")?.as_bool())
        .unwrap_or(false)
}

pub fn save_muted(path: &Path, muted: bool) {
    let _ = std::fs::write(path, serde_json::json!({ "muted": muted }).to_string());
}

/// Play the sound for `alert` without blocking.
pub fn play(alert: Alert, volume: f32) {
    std::thread::spawn(move || imp::play(alert, volume));
}

#[cfg(not(windows))]
fn run(cmd: &str, args: &[&str]) {
    let _ = std::process::Command::new(cmd)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(target_os = "linux")]
mod imp {
    use crate::state::Alert;

    pub fn play(alert: Alert, volume: f32) {
        let file = match alert {
            Alert::NeedsInput => "message.oga",
            Alert::Done => "complete.oga",
        };
        let path = format!("/usr/share/sounds/freedesktop/stereo/{file}");
        super::run("pw-play", &["--volume", &volume.to_string(), &path]);
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use crate::state::Alert;

    pub fn play(alert: Alert, volume: f32) {
        let file = match alert {
            Alert::NeedsInput => "Ping",
            Alert::Done => "Glass",
        };
        let path = format!("/System/Library/Sounds/{file}.aiff");
        super::run("afplay", &["-v", &volume.to_string(), &path]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_round_trips() {
        let dir = std::env::temp_dir().join(format!("agentdot-mute-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("agentdot-mute.json");
        let _ = std::fs::remove_file(&path);
        assert!(!load_muted(&path));
        save_muted(&path, true);
        assert!(load_muted(&path));
        save_muted(&path, false);
        assert!(!load_muted(&path));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(windows)]
mod imp {
    use crate::state::Alert;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_FILENAME, SND_NODEFAULT, SND_SYNC};

    /// PlaySound has no volume control; the system volume applies.
    pub fn play(alert: Alert, _volume: f32) {
        let file = match alert {
            Alert::NeedsInput => "Windows Notify Messaging.wav",
            Alert::Done => "Windows Notify System Generic.wav",
        };
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let path: Vec<u16> = format!(r"{dir}\Media\{file}").encode_utf16().chain(Some(0)).collect();
        unsafe { PlaySoundW(path.as_ptr(), std::ptr::null_mut(), SND_FILENAME | SND_NODEFAULT | SND_SYNC) };
    }
}
