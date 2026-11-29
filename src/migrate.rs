//! Moving over from agentdot, as agentimals was called up to 0.4.0.

use std::path::{Path, PathBuf};

const CONFIG: [&str; 3] = ["config.json", "critters.json", "statusline.json"];
const RUNTIME: [&str; 3] = ["state.json", "autohide.json", "mute.json"];

/// agentdot's counterpart to `ipc::runtime_dir`.
pub fn old_runtime_dir() -> PathBuf {
    let dir = crate::ipc::runtime_dir();
    if cfg!(target_os = "linux") { dir } else { dir.with_file_name("agentdot") }
}

/// The first time agentimals runs, copy agentdot's settings, critters, kept status line and
/// running sessions. agentdot's own files stay where they are.
pub fn run() {
    let path = crate::config::path();
    let Some(new) = path.parent() else { return };
    copy_once(&new.with_file_name("agentdot"), new, &old_runtime_dir(), &crate::ipc::runtime_dir());
}

/// The config folder existing means it has been done, so files deleted later stay deleted.
fn copy_once(old: &Path, new: &Path, old_run: &Path, new_run: &Path) {
    if new.exists() {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(new) {
        return eprintln!("agentimals: {}: {e}", new.display());
    }
    let config = CONFIG.iter().map(|f| (old.join(f), new.join(f)));
    let runtime =
        RUNTIME.iter().map(|f| (old_run.join(format!("agentdot-{f}")), new_run.join(format!("agentimals-{f}"))));
    for (from, to) in config.chain(runtime) {
        if !from.exists() || to.exists() {
            continue;
        }
        if let Err(e) = std::fs::copy(&from, &to) {
            eprintln!("agentimals: could not copy {}: {e}", from.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agentdot_files_are_copied_once() {
        let t = std::env::temp_dir().join(format!("agentimals-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (old, new, run) = (t.join("agentdot"), t.join("agentimals"), t.join("run"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&run).unwrap();
        for f in CONFIG {
            std::fs::write(old.join(f), f).unwrap();
        }
        std::fs::write(run.join("agentdot-mute.json"), "muted").unwrap();
        copy_once(&old, &new, &run, &run);
        for f in CONFIG {
            assert_eq!(std::fs::read_to_string(new.join(f)).unwrap(), f);
            assert!(old.join(f).exists());
        }
        assert_eq!(std::fs::read_to_string(run.join("agentimals-mute.json")).unwrap(), "muted");
        assert!(!run.join("agentimals-state.json").exists());
        // Deleting the config for a fresh start does not bring agentdot's back.
        std::fs::remove_file(new.join("config.json")).unwrap();
        copy_once(&old, &new, &run, &run);
        assert!(!new.join("config.json").exists());
        let _ = std::fs::remove_dir_all(&t);
    }
}
