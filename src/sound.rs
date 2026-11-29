//! Alert sounds through each platform's stock player: its own sound files, or critter voices.

use crate::critters::Species;
use crate::state::Alert;
use std::path::Path;

/// Runtime choice from `agentimals mute`. Muted silences every sound; false when never toggled.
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

/// Play the sound for `alert` without blocking, in the voice of a species or as a system sound.
pub fn play(alert: Alert, voice: Option<Species>, volume: f32) {
    std::thread::spawn(move || match voice {
        Some(species) => imp::play_voice(species, alert, volume),
        None => imp::play(alert, volume),
    });
}

/// Write a voice to `dir` for players that want a file; left there for the next time. The file
/// is replaced whole, as another thread may be playing it.
#[cfg(any(not(windows), test))]
fn voice_file(dir: &Path, species: Species, alert: Alert) -> std::io::Result<std::path::PathBuf> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let wav = crate::voice::wav(species, alert, 1.0);
    let path = dir.join(format!("{}-{}.wav", species.name(), format!("{alert:?}").to_lowercase()));
    // Not just any file by that name: an older version's may sound different.
    if std::fs::read(&path).is_ok_and(|old| old == wav) {
        return Ok(path);
    }
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&tmp, wav)?;
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Play a voice with `player`, which takes a path; the system sound if it can't be written.
#[cfg(not(windows))]
fn play_file(species: Species, alert: Alert, volume: f32, player: fn(&str, f32)) {
    match voice_file(&crate::ipc::runtime_dir().join("agentimals-voices"), species, alert) {
        Ok(path) => player(&path.to_string_lossy(), volume),
        Err(e) => {
            eprintln!("agentimals: critter voice: {e}");
            imp::play(alert, volume);
        }
    }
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
    use crate::critters::Species;
    use crate::state::Alert;

    pub fn play(alert: Alert, volume: f32) {
        let file = match alert {
            Alert::NeedsInput | Alert::Failed => "message.oga",
            Alert::Done => "complete.oga",
        };
        play_path(&format!("/usr/share/sounds/freedesktop/stereo/{file}"), volume);
    }

    pub fn play_voice(species: Species, alert: Alert, volume: f32) {
        super::play_file(species, alert, volume, play_path);
    }

    fn play_path(path: &str, volume: f32) {
        super::run("pw-play", &["--volume", &volume.to_string(), path]);
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use crate::critters::Species;
    use crate::state::Alert;

    pub fn play(alert: Alert, volume: f32) {
        let file = match alert {
            Alert::NeedsInput | Alert::Failed => "Ping",
            Alert::Done => "Glass",
        };
        play_path(&format!("/System/Library/Sounds/{file}.aiff"), volume);
    }

    pub fn play_voice(species: Species, alert: Alert, volume: f32) {
        super::play_file(species, alert, volume, play_path);
    }

    fn play_path(path: &str, volume: f32) {
        super::run("afplay", &["-v", &volume.to_string(), path]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_files_are_written_once_and_replaced_when_stale() {
        let dir = std::env::temp_dir().join(format!("agentimals-voice-test-{}", std::process::id()));
        let cat = Species::by_name("cat").unwrap();
        let path = voice_file(&dir, cat, Alert::NeedsInput).unwrap();
        let wav = crate::voice::wav(cat, Alert::NeedsInput, 1.0);
        assert_eq!(std::fs::read(&path).unwrap(), wav);
        std::fs::write(&path, "stale").unwrap();
        assert_eq!(voice_file(&dir, cat, Alert::NeedsInput).unwrap(), path);
        assert_eq!(std::fs::read(&path).unwrap(), wav);
        assert_ne!(voice_file(&dir, cat, Alert::Failed).unwrap(), path);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mute_round_trips() {
        let dir = std::env::temp_dir().join(format!("agentimals-mute-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("agentimals-mute.json");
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
    use crate::critters::Species;
    use crate::state::Alert;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_FILENAME, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

    /// PlaySound has no volume control; the system volume applies.
    pub fn play(alert: Alert, _volume: f32) {
        let file = match alert {
            Alert::NeedsInput | Alert::Failed => "Windows Notify Messaging.wav",
            Alert::Done => "Windows Notify System Generic.wav",
        };
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let path: Vec<u16> = format!(r"{dir}\Media\{file}").encode_utf16().chain(Some(0)).collect();
        unsafe { PlaySoundW(path.as_ptr(), std::ptr::null_mut(), SND_FILENAME | SND_NODEFAULT | SND_SYNC) };
    }

    /// From memory, with the volume in the samples.
    pub fn play_voice(species: Species, alert: Alert, volume: f32) {
        let wav = crate::voice::wav(species, alert, volume);
        // Synchronous, so the buffer outlives the sound.
        unsafe { PlaySoundW(wav.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_NODEFAULT | SND_SYNC) };
    }
}
