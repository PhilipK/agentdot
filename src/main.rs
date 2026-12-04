use agentimals::{install, ipc};

const USAGE: &str = "agentimals: tiny always on top overlay for Claude Code and Copilot CLI sessions

usage:
  agentimals            run the overlay (same as `agentimals daemon`)
  agentimals hook       forward a Claude Code or Copilot CLI hook event on stdin to the overlay
  agentimals statusline forward usage limits from the status line, then run the wrapped one
  agentimals status     print the sessions the overlay knows about
  agentimals toggle     expand or collapse the panel (bind to a global shortcut)
  agentimals jump       focus the terminal of the session that most needs you
  agentimals listen     play the first answer read aloud you have not heard, or stop it (read_aloud)
  agentimals autohide   toggle auto hide: show only when a session needs you
  agentimals mute       mute or unmute all sounds
  agentimals settings   open the settings window (also the cog in the panel)
  agentimals quit       stop the overlay
  agentimals install    add hooks to ~/.claude/settings.json (and ~/.copilot/hooks) and start the overlay at login
  agentimals uninstall  remove both again
  agentimals --version  print the version (also -V)";

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "daemon".into());
    let result = match arg.as_str() {
        "hook" => {
            ipc::run_hook();
            Ok(())
        }
        "statusline" => {
            agentimals::statusline::run();
            Ok(())
        }
        "daemon" => agentimals::run_daemon(),
        "status" => ipc::run_status(),
        "toggle" => ipc::send(&ipc::Request::Toggle).map(drop),
        "jump" => {
            ipc::allow_foreground();
            ipc::send(&ipc::Request::Jump).map(drop)
        }
        "listen" => ipc::send(&ipc::Request::Listen).map(drop),
        "autohide" => ipc::send(&ipc::Request::AutoHide).map(drop),
        "mute" => ipc::send(&ipc::Request::Mute).map(drop),
        "settings" => agentimals::run_settings(),
        // The message box, when the daemon runs as `agentimals daemon`; not for use by hand.
        "message" => match std::env::args().nth(2) {
            Some(session) => agentimals::run_message(&session),
            None => Err("the message box opens from the bubble in the panel".into()),
        },
        "quit" => ipc::send(&ipc::Request::Quit).map(drop),
        "install" => install::install(),
        "uninstall" => install::uninstall(),
        "--version" | "-V" => {
            println!("agentimals {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("agentimals: {e}");
        std::process::exit(1);
    }
}
