mod autohide;
mod config;
mod focus;
mod install;
mod ipc;
mod render;
mod state;
mod ui;

const USAGE: &str = "glance: tiny always on top overlay for Claude Code sessions

usage:
  glance            run the overlay (same as `glance daemon`)
  glance hook       forward a Claude Code hook event on stdin to the overlay
  glance status     print the sessions the overlay knows about
  glance toggle     expand or collapse the panel (bind to a global shortcut)
  glance jump       focus the terminal of the session that most needs you
  glance autohide   toggle auto hide: show only when a session needs you
  glance install    add hooks to ~/.claude/settings.json and a systemd user service
  glance uninstall  remove both again";

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "daemon".into());
    let result = match arg.as_str() {
        "hook" => {
            ipc::run_hook();
            Ok(())
        }
        "daemon" => ui::run(),
        "status" => ipc::run_status(),
        "toggle" => ipc::send(&ipc::Request::Toggle).map(drop),
        "jump" => ipc::send(&ipc::Request::Jump).map(drop),
        "autohide" => ipc::send(&ipc::Request::AutoHide).map(drop),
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
