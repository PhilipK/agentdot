//! Unix socket protocol between `glance hook` / `glance status` and the daemon.

use crate::state::{HookMsg, Origin};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Request {
    Hook(HookMsg),
    Status,
    /// Expand or collapse the panel (for a global shortcut).
    Toggle,
    /// Focus the session that most needs the user.
    Jump,
    /// Toggle auto hide mode (for a global shortcut).
    AutoHide,
}

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    dir.join("glance.sock")
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Shrink a hook payload: drop tool output, cap long strings. Keeps socket traffic tiny.
fn trim(v: &mut Value, depth: usize) {
    match v {
        Value::String(s) if s.len() > 400 => {
            let mut cut = 400;
            while !s.is_char_boundary(cut) {
                cut -= 1;
            }
            s.truncate(cut);
        }
        Value::Object(m) => {
            m.remove("tool_response");
            for (_, x) in m.iter_mut() {
                if depth > 3 {
                    *x = Value::Null;
                } else {
                    trim(x, depth + 1);
                }
            }
        }
        Value::Array(a) => {
            a.truncate(8);
            for x in a {
                trim(x, depth + 1);
            }
        }
        _ => {}
    }
}

fn parent_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Format: pid (comm) state ppid ...; comm may hold spaces, so split after the last ')'.
    let rest = &stat[stat.rfind(')')? + 2..];
    rest.split_whitespace().nth(1)?.parse().ok()
}

fn comm(pid: u32) -> String {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn origin() -> Origin {
    let mut ancestors = Vec::new();
    let mut pid = std::os::unix::process::parent_id();
    while pid > 1 && ancestors.len() < 24 {
        ancestors.push(pid);
        match parent_of(pid) {
            Some(p) => pid = p,
            None => break,
        }
    }
    let claude_pid = ancestors.iter().copied().find(|&p| comm(p) == "claude");
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    Origin {
        kitty_window_id: env("KITTY_WINDOW_ID"),
        kitty_listen_on: env("KITTY_LISTEN_ON"),
        ancestors,
        claude_pid,
    }
}

/// `glance hook`: forward the hook JSON on stdin to the daemon. Never fails loudly:
/// a missing daemon must not disturb Claude.
pub fn run_hook() {
    let mut input = String::new();
    let _ = std::io::stdin().take(4 * 1024 * 1024).read_to_string(&mut input);
    let Ok(mut payload) = serde_json::from_str::<Value>(&input) else { return };
    trim(&mut payload, 0);
    let req = Request::Hook(HookMsg { origin: origin(), payload, ts: now_ms() });
    let Ok(mut stream) = UnixStream::connect(socket_path()) else { return };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    if let Ok(mut line) = serde_json::to_vec(&req) {
        line.push(b'\n');
        let _ = stream.write_all(&line);
    }
}

/// Send a request to the daemon, returning the connected stream for a reply.
pub fn send(req: &Request) -> Result<UnixStream, String> {
    let mut stream = UnixStream::connect(socket_path()).map_err(|e| format!("daemon not running: {e}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    let mut line = serde_json::to_vec(req).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stream.write_all(&line).map_err(|e| e.to_string())?;
    Ok(stream)
}

/// `glance status`: print the daemon's session table.
pub fn run_status() -> Result<(), String> {
    let stream = send(&Request::Status)?;
    let mut out = String::new();
    BufReader::new(stream).read_line(&mut out).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    println!("{}", serde_json::to_string_pretty(&v).unwrap());
    Ok(())
}
