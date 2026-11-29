use agentimals::{install, ipc};

const USAGE: &str = "agentimals: tiny always on top overlay for Claude Code and Copilot CLI sessions

usage:
  agentimals            run the overlay (same as `agentimals daemon`)
  agentimals hook       forward a Claude Code or Copilot CLI hook event on stdin to the overlay
  agentimals statusline forward usage limits from the status line, then run the wrapped one
  agentimals status     print the sessions the overlay knows about
  agentimals toggle     expand or collapse the panel (bind to a global shortcut)
  agentimals jump       focus the terminal of the session that most needs you
  agentimals autohide   toggle auto hide: show only when a session needs you
  agentimals mute       mute or unmute all sounds
  agentimals settings   open the settings window (also the cog in the panel)
  agentimals message <session id> [text]
                        type text into a session's terminal and press Enter; without text, open
                        a box to write it in (also the speech bubble on a panel row)
  agentimals quit       stop the overlay
  agentimals install    add hooks to ~/.claude/settings.json (and ~/.copilot/hooks) and start the overlay at login
  agentimals uninstall  remove both again";

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "daemon".into());
    let result = match arg.as_str() {
        "hook" => {
            ipc::run_hook();
            Ok(())
        }
        "statusline" => {
            agentimals::limits::run_statusline();
            Ok(())
        }
        "daemon" => agentimals::run_daemon(),
        "status" => ipc::run_status(),
        "toggle" => ipc::send(&ipc::Request::Toggle).map(drop),
        "jump" => {
            ipc::allow_foreground();
            ipc::send(&ipc::Request::Jump).map(drop)
        }
        "autohide" => ipc::send(&ipc::Request::AutoHide).map(drop),
        "mute" => ipc::send(&ipc::Request::Mute).map(drop),
        "settings" => agentimals::run_settings(),
        "message" => match std::env::args().nth(2) {
            Some(session) => {
                let words: Vec<String> = std::env::args().skip(3).collect();
                agentimals::run_message(&session, (!words.is_empty()).then(|| words.join(" ")))
            }
            None => Err("usage: agentimals message <session id> [text]".into()),
        },
        "quit" => ipc::send(&ipc::Request::Quit).map(drop),
        "install" => install::install(),
        "uninstall" => install::uninstall(),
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
