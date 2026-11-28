use glance::{install, ipc};

const USAGE: &str = "glance: tiny always on top overlay for Claude Code and Copilot CLI sessions

usage:
  glance            run the overlay (same as `glance daemon`)
  glance hook       forward a Claude Code or Copilot CLI hook event on stdin to the overlay
  glance statusline forward usage limits from the status line, then run the wrapped one
  glance status     print the sessions the overlay knows about
  glance toggle     expand or collapse the panel (bind to a global shortcut)
  glance jump       focus the terminal of the session that most needs you
  glance autohide   toggle auto hide: show only when a session needs you
  glance mute       mute or unmute all sounds
  glance settings   open the settings window (also the cog in the panel)
  glance quit       stop the overlay
  glance install    add hooks to ~/.claude/settings.json (and ~/.copilot/hooks) and start the overlay at login
  glance uninstall  remove both again";

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "daemon".into());
    let result = match arg.as_str() {
        "hook" => {
            ipc::run_hook();
            Ok(())
        }
        "statusline" => {
            glance::limits::run_statusline();
            Ok(())
        }
        "daemon" => glance::run_daemon(),
        "status" => ipc::run_status(),
        "toggle" => ipc::send(&ipc::Request::Toggle).map(drop),
        "jump" => {
            ipc::allow_foreground();
            ipc::send(&ipc::Request::Jump).map(drop)
        }
        "autohide" => ipc::send(&ipc::Request::AutoHide).map(drop),
        "mute" => ipc::send(&ipc::Request::Mute).map(drop),
        "settings" => glance::run_settings(),
        "quit" => ipc::send(&ipc::Request::Quit).map(drop),
        "install" => install::install(),
        "uninstall" => install::uninstall(),
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("glance: {e}");
        std::process::exit(1);
    }
}
