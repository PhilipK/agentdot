use agentdot::{install, ipc};

const USAGE: &str = "agentdot: tiny always on top overlay for Claude Code and Copilot CLI sessions

usage:
  agentdot            run the overlay (same as `agentdot daemon`)
  agentdot hook       forward a Claude Code or Copilot CLI hook event on stdin to the overlay
  agentdot statusline forward usage limits from the status line, then run the wrapped one
  agentdot status     print the sessions the overlay knows about
  agentdot toggle     expand or collapse the panel (bind to a global shortcut)
  agentdot jump       focus the terminal of the session that most needs you
  agentdot autohide   toggle auto hide: show only when a session needs you
  agentdot mute       mute or unmute all sounds
  agentdot settings   open the settings window (also the cog in the panel)
  agentdot quit       stop the overlay
  agentdot install    add hooks to ~/.claude/settings.json (and ~/.copilot/hooks) and start the overlay at login
  agentdot uninstall  remove both again";

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "daemon".into());
    let result = match arg.as_str() {
        "hook" => {
            ipc::run_hook();
            Ok(())
        }
        "statusline" => {
            agentdot::limits::run_statusline();
            Ok(())
        }
        "daemon" => agentdot::run_daemon(),
        "status" => ipc::run_status(),
        "toggle" => ipc::send(&ipc::Request::Toggle).map(drop),
        "jump" => {
            ipc::allow_foreground();
            ipc::send(&ipc::Request::Jump).map(drop)
        }
        "autohide" => ipc::send(&ipc::Request::AutoHide).map(drop),
        "mute" => ipc::send(&ipc::Request::Mute).map(drop),
        "settings" => agentdot::run_settings(),
        "quit" => ipc::send(&ipc::Request::Quit).map(drop),
        "install" => install::install(),
        "uninstall" => install::uninstall(),
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("agentdot: {e}");
        std::process::exit(1);
    }
}
