//! Local socket protocol between `agentimals hook` / `agentimals status` and the daemon: a unix socket
//! on Linux and macOS, a named pipe on Windows. One JSON line per request.

use crate::state::{Agent, HookMsg, Origin};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Request {
    Hook(Box<HookMsg>),
    Status,
    /// Expand or collapse the panel (for a global shortcut).
    Toggle,
    /// Focus the session that most needs the user.
    Jump,
    /// Toggle auto hide mode (for a global shortcut).
    AutoHide,
    /// Mute or unmute all sounds (for a global shortcut).
    Mute,
    /// Plan usage from `agentimals statusline`.
    Limits(crate::limits::Update),
    /// Context window use of a session, in percent, from `agentimals statusline`.
    Context { session: String, used: u8 },
    /// Read config.json and the runtime auto hide and mute choices again (from the settings window).
    Reload,
    /// Type `text` into a session's terminal and press Enter (from the message window or
    /// `agentimals message`).
    Send { session: String, text: String },
    /// Stop the daemon.
    Quit,
}

/// Per user directory for the socket and the state file.
pub fn runtime_dir() -> PathBuf {
    #[cfg(target_os = "linux")]
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    // launchd agents and terminals can see different TMPDIRs, so use a fixed path.
    #[cfg(target_os = "macos")]
    let dir = crate::config::home().join("Library/Caches/agentimals");
    #[cfg(windows)]
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("agentimals"))
        .unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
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

fn origin() -> Origin {
    let chain = crate::proc::ancestors(24);
    // The nearest agent CLI in the chain owns this session.
    let agent = chain.iter().find_map(|(p, n)| Agent::from_process(n).map(|a| (*p, a)));
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    Origin {
        kitty_window_id: env("KITTY_WINDOW_ID"),
        kitty_listen_on: env("KITTY_LISTEN_ON"),
        ancestors: chain.into_iter().map(|(p, _)| p).collect(),
        agent_pid: agent.map(|(p, _)| p),
        agent: agent.map(|(_, a)| a).unwrap_or_default(),
        console_window: console_window(),
        iterm_session_id: env("ITERM_SESSION_ID"),
        tmux: env("TMUX"),
        tmux_pane: env("TMUX_PANE"),
    }
}

#[cfg(windows)]
fn console_window() -> Option<u64> {
    let h = unsafe { windows_sys::Win32::System::Console::GetConsoleWindow() };
    (!h.is_null()).then_some(h as usize as u64)
}

#[cfg(not(windows))]
fn console_window() -> Option<u64> {
    None
}

/// Let the daemon take the foreground: on Windows only a process that just got input may.
pub fn allow_foreground() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
            windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY,
        );
    }
}

/// `agentimals hook`: forward the hook JSON on stdin to the daemon. Never fails loudly:
/// a missing daemon must not disturb the agent.
pub fn run_hook() {
    let mut input = String::new();
    let _ = std::io::stdin().take(4 * 1024 * 1024).read_to_string(&mut input);
    let Ok(mut payload) = serde_json::from_str::<Value>(&input) else { return };
    trim(&mut payload, 0);
    let req = Request::Hook(Box::new(HookMsg { origin: origin(), payload, ts: now_ms() }));
    let Ok(mut stream) = imp::connect() else { return };
    if let Ok(mut line) = serde_json::to_vec(&req) {
        line.push(b'\n');
        let _ = stream.write_all(&line);
    }
}

/// Send a request to the daemon, returning the connected stream for a reply.
pub fn send(req: &Request) -> Result<Conn, String> {
    let stream = imp::connect().map_err(|e| format!("daemon not running: {e}"))?;
    send_on(stream, req)
}

/// Stop a running agentdot daemon. Returns false when there is none.
pub fn quit_agentdot() -> bool {
    imp::connect_agentdot().is_ok_and(|stream| send_on(stream, &Request::Quit).is_ok())
}

fn send_on(mut stream: Conn, req: &Request) -> Result<Conn, String> {
    let mut line = serde_json::to_vec(req).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stream.write_all(&line).map_err(|e| e.to_string())?;
    Ok(stream)
}

/// `agentimals status`: print the daemon's session table.
pub fn run_status() -> Result<(), String> {
    let stream = send(&Request::Status)?;
    let mut out = String::new();
    BufReader::new(stream).read_line(&mut out).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    println!("{}", serde_json::to_string_pretty(&v).unwrap());
    Ok(())
}

/// Write a reply off the UI thread, so a slow client never stalls drawing.
pub fn reply(mut conn: Conn, mut bytes: Vec<u8>) {
    bytes.push(b'\n');
    std::thread::spawn(move || {
        let _ = conn.write_all(&bytes);
        imp::flush(&conn);
    });
}

pub type Deliver = Arc<dyn Fn(Request, Conn) + Send + Sync>;

/// Bind the socket (refusing to run twice), then hand every request to `deliver` from
/// background threads.
pub fn serve(deliver: Deliver) -> Result<(), String> {
    let listener = imp::listen()?;
    std::thread::spawn(move || {
        imp::accept_loop(listener, move |conn| {
            let deliver = deliver.clone();
            std::thread::spawn(move || {
                let Ok(reader) = conn.try_clone() else { return };
                let mut line = String::new();
                if BufReader::new(reader).read_line(&mut line).is_err() {
                    return;
                }
                if let Ok(req) = serde_json::from_str::<Request>(&line) {
                    deliver(req, conn);
                }
            });
        })
    });
    Ok(())
}

#[cfg(unix)]
pub type Conn = std::os::unix::net::UnixStream;
#[cfg(windows)]
pub type Conn = std::fs::File;

#[cfg(unix)]
mod imp {
    use super::Conn;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    fn socket_path() -> PathBuf {
        super::runtime_dir().join("agentimals.sock")
    }

    pub fn connect() -> std::io::Result<Conn> {
        open(&socket_path())
    }

    pub fn connect_agentdot() -> std::io::Result<Conn> {
        open(&crate::migrate::old_runtime_dir().join("agentdot.sock"))
    }

    fn open(path: &Path) -> std::io::Result<Conn> {
        let s = UnixStream::connect(path)?;
        s.set_read_timeout(Some(Duration::from_secs(2))).ok();
        s.set_write_timeout(Some(Duration::from_millis(500))).ok();
        Ok(s)
    }

    pub fn flush(_: &Conn) {}

    pub fn listen() -> Result<UnixListener, String> {
        let path = socket_path();
        if UnixStream::connect(&path).is_ok() {
            return Err("agentimals is already running".into());
        }
        let _ = std::fs::remove_file(&path);
        UnixListener::bind(&path).map_err(|e| format!("bind {}: {e}", path.display()))
    }

    pub fn accept_loop(listener: UnixListener, mut each: impl FnMut(Conn)) {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            each(stream);
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::Conn;
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, WaitNamedPipeW,
    };

    fn pipe_name(app: &str) -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        format!(r"\\.\pipe\{app}-{user}")
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub fn connect() -> std::io::Result<Conn> {
        open(pipe_name("agentimals"))
    }

    pub fn connect_agentdot() -> std::io::Result<Conn> {
        open(pipe_name("agentdot"))
    }

    fn open(name: String) -> std::io::Result<Conn> {
        let mut tries = 0;
        loop {
            match std::fs::OpenOptions::new().read(true).write(true).open(&name) {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && tries < 5 => {
                    tries += 1;
                    unsafe { WaitNamedPipeW(wide(&name).as_ptr(), 200) };
                }
                r => return r,
            }
        }
    }

    /// Wait until the client has read the reply; closing earlier can drop it.
    pub fn flush(conn: &Conn) {
        let _ = conn.sync_all();
    }

    pub struct Listener {
        name: Vec<u16>,
        first: Option<HANDLE>,
    }

    // The pending pipe handle moves to the accept thread once.
    unsafe impl Send for Listener {}

    fn instance(name: &[u16], first: bool) -> Result<HANDLE, u32> {
        let flags = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let h = unsafe {
            CreateNamedPipeW(name.as_ptr(), flags, mode, PIPE_UNLIMITED_INSTANCES, 65536, 65536, 0, std::ptr::null())
        };
        if h == INVALID_HANDLE_VALUE { Err(unsafe { GetLastError() }) } else { Ok(h) }
    }

    pub fn listen() -> Result<Listener, String> {
        let name = wide(&pipe_name("agentimals"));
        match instance(&name, true) {
            Ok(h) => Ok(Listener { name, first: Some(h) }),
            Err(ERROR_ACCESS_DENIED) => Err("agentimals is already running".into()),
            Err(e) => Err(format!("create pipe: error {e}")),
        }
    }

    pub fn accept_loop(mut l: Listener, mut each: impl FnMut(Conn)) {
        loop {
            let h = match l.first.take().map(Ok).unwrap_or_else(|| instance(&l.name, false)) {
                Ok(h) => h,
                Err(_) => {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    continue;
                }
            };
            let ok = unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) } != 0
                || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
            if !ok {
                unsafe { CloseHandle(h) };
                continue;
            }
            each(unsafe { std::fs::File::from_raw_handle(h as _) });
        }
    }
}
