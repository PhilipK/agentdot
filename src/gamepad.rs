//! Two buttons on a game controller for the walkie talkie, read straight from Linux's input
//! devices: only game controllers (those with a joystick handler), never keyboards or mice, and only
//! the two buttons in the config. Linux gives a controller's device to whoever sits at the machine,
//! so no special rights are needed. Other platforms read nothing yet.

use serde::{Deserialize, Serialize};

/// What a controller button is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pad {
    /// Tap: hear the next answer. Hold: who needs you.
    Listen,
    /// Hold to talk, let go to send.
    Talk,
}

/// Start watching controllers in the background, as they come and go.
pub fn start() {
    #[cfg(target_os = "linux")]
    std::thread::spawn(imp::watch);
}

/// The event devices of game controllers in `/proc/bus/input/devices`: those with a joystick
/// handler (`js0`) as well as an event one.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn controllers(devices: &str) -> Vec<String> {
    devices
        .split("\n\n")
        .filter_map(|block| {
            let handlers = block.lines().find_map(|l| l.strip_prefix("H: Handlers="))?;
            let words: Vec<&str> = handlers.split_whitespace().collect();
            let pad = words.iter().any(|w| w.strip_prefix("js").is_some_and(|n| n.parse::<u32>().is_ok()));
            let event = words.iter().find(|w| w.strip_prefix("event").is_some_and(|n| n.parse::<u32>().is_ok()))?;
            pad.then(|| event.to_string())
        })
        .collect()
}

#[cfg(target_os = "linux")]
mod imp {
    use super::Pad;
    use crate::ipc::{self, Request};
    use std::collections::HashSet;
    use std::io::Read;
    use std::sync::atomic::{AtomicU16, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    const EV_KEY: u16 = 1;

    /// The button codes in use, from the config; 0 for none.
    static LISTEN: AtomicU16 = AtomicU16::new(0);
    static TALK: AtomicU16 = AtomicU16::new(0);

    /// Look for controllers every few seconds, and read each one found in a thread of its own until
    /// it goes away.
    pub fn watch() {
        let open: Arc<Mutex<HashSet<String>>> = Arc::default();
        loop {
            let cfg = crate::config::try_load().ok().filter(|c| c.walkie);
            let (listen, talk) = cfg.map_or((0, 0), |c| (c.pad_listen, c.pad_talk));
            LISTEN.store(listen, Ordering::Relaxed);
            TALK.store(talk, Ordering::Relaxed);
            if listen != 0 || talk != 0 {
                let devices = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
                for event in super::controllers(&devices) {
                    if open.lock().unwrap_or_else(|p| p.into_inner()).insert(event.clone()) {
                        let open = open.clone();
                        std::thread::spawn(move || {
                            read(&event);
                            open.lock().unwrap_or_else(|p| p.into_inner()).remove(&event);
                        });
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    }

    /// Hand presses and releases of the two buttons to the daemon, until the device goes away or
    /// both buttons are turned off.
    fn read(event: &str) {
        let Ok(mut dev) = std::fs::File::open(format!("/dev/input/{event}")) else { return };
        let mut buf = [0u8; std::mem::size_of::<libc::input_event>()];
        while dev.read_exact(&mut buf).is_ok() {
            let ev: libc::input_event = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast()) };
            let (listen, talk) = (LISTEN.load(Ordering::Relaxed), TALK.load(Ordering::Relaxed));
            if listen == 0 && talk == 0 {
                return;
            }
            // 1 pressed, 0 let go, 2 held down and repeating.
            if ev.type_ != EV_KEY || ev.value > 1 {
                continue;
            }
            let button = match ev.code {
                0 => None,
                c if c == listen => Some(Pad::Listen),
                c if c == talk => Some(Pad::Talk),
                _ => None,
            };
            if let Some(button) = button {
                let _ = ipc::send(&Request::Pad { button, down: ev.value == 1 });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_controllers_are_read() {
        let devices = "I: Bus=0003\nN: Name=\"Keychron K3 Pro Keyboard\"\nH: Handlers=sysrq kbd leds event17 \n\n\
                       I: Bus=0005\nN: Name=\"Logitech MX Master 3S\"\nH: Handlers=event15 mouse0 \n\n\
                       I: Bus=0005\nN: Name=\"8BitDo Ultimate 2C Wireless\"\nH: Handlers=event19 js0 \n";
        assert_eq!(super::controllers(devices), ["event19"]);
        assert!(super::controllers("").is_empty());
    }
}
