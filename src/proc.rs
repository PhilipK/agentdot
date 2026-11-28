//! Process tree lookups: parent pids, process names, liveness.

/// Ancestors of the current process, nearest first, as (pid, name). Stops at init or after `max`.
pub fn ancestors(max: usize) -> Vec<(u32, String)> {
    imp::ancestors(max)
}

/// `pid` and its ancestors, nearest first, as (pid, name). Stops at init or after `max`.
#[cfg(unix)]
pub fn chain_from(pid: u32, max: usize) -> Vec<(u32, String)> {
    imp::chain_from(pid, max)
}

/// True while a process with this pid exists.
pub fn alive(pid: u32) -> bool {
    imp::alive(pid)
}

/// Name match that ignores case and a trailing `.exe`.
pub fn is_named(name: &str, want: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.strip_suffix(".exe").unwrap_or(&n) == want
}

#[cfg(target_os = "linux")]
mod imp {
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

    pub fn ancestors(max: usize) -> Vec<(u32, String)> {
        chain_from(std::os::unix::process::parent_id(), max)
    }

    pub fn chain_from(mut pid: u32, max: usize) -> Vec<(u32, String)> {
        let mut out = Vec::new();
        while pid > 1 && out.len() < max {
            out.push((pid, comm(pid)));
            match parent_of(pid) {
                Some(p) => pid = p,
                None => break,
            }
        }
        out
    }

    pub fn alive(pid: u32) -> bool {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
}

#[cfg(target_os = "macos")]
mod imp {
    fn info(pid: u32) -> Option<(u32, String)> {
        let mut bi: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let n = unsafe {
            libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&mut bi as *mut libc::proc_bsdinfo).cast(), size)
        };
        if n != size {
            return None;
        }
        // pbi_name holds the longer name; pbi_comm is cut at 16 bytes.
        let field = if bi.pbi_name[0] != 0 { &bi.pbi_name[..] } else { &bi.pbi_comm[..] };
        let bytes: Vec<u8> = field.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
        Some((bi.pbi_ppid, String::from_utf8_lossy(&bytes).into_owned()))
    }

    pub fn ancestors(max: usize) -> Vec<(u32, String)> {
        chain_from(std::os::unix::process::parent_id(), max)
    }

    pub fn chain_from(mut pid: u32, max: usize) -> Vec<(u32, String)> {
        let mut out = Vec::new();
        while pid > 1 && out.len() < max {
            let Some((ppid, name)) = info(pid) else { break };
            out.push((pid, name));
            pid = ppid;
        }
        out
    }

    pub fn alive(pid: u32) -> bool {
        let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, INVALID_HANDLE_VALUE, STILL_ACTIVE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    /// pid -> (parent pid, exe name) for every process.
    fn table() -> HashMap<u32, (u32, String)> {
        let mut map = HashMap::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return map;
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e) != 0;
            while ok {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                let name = String::from_utf16_lossy(&e.szExeFile[..len]);
                map.insert(e.th32ProcessID, (e.th32ParentProcessID, name));
                ok = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        map
    }

    pub fn ancestors(max: usize) -> Vec<(u32, String)> {
        let map = table();
        let mut out = Vec::new();
        let Some(&(mut pid, _)) = map.get(&std::process::id()) else { return out };
        // Windows reuses pids and keeps stale parent ids, so guard against loops.
        while pid > 4 && out.len() < max && !out.iter().any(|(p, _)| *p == pid) {
            let Some((ppid, name)) = map.get(&pid) else { break };
            out.push((pid, name.clone()));
            pid = *ppid;
        }
        out
    }

    pub fn alive(pid: u32) -> bool {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                // Elevated processes refuse us but still exist.
                return GetLastError() == ERROR_ACCESS_DENIED;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code) != 0;
            CloseHandle(h);
            ok && code == STILL_ACTIVE as u32
        }
    }
}
