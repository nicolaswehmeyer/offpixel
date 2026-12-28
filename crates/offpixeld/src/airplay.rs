//! Repairs AirPlay after a start.
//!
//! LG's AirPlay service opens a hidden page after power-on and then believes that it is there. While the TV starts, webOS
//! restarts its web runtime once more, which takes the page away. The TV still shows up on the iPhone, but nothing
//! happens when somebody connects, until the next standby. Restarting the service opens the page again.

use crate::{luna, Link};
use offpixel_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const TICK: Duration = Duration::from_secs(5);
/// How long everything is there but the page, before we step in.
const PATIENCE: u32 = 3;
const TRIES: u32 = 2;
/// AirPlay may be switched off, then nothing ever comes. Five minutes.
const GIVE_UP: u32 = 60;

/// One look at the TV. `page` is `None` if webOS did not answer.
struct Seen {
    service: bool,
    /// The process of the web runtime, 0 for none.
    runtime: u32,
    page: Option<bool>,
}

/// What has been seen since the TV was turned on, or the web runtime started again.
#[derive(Default)]
struct Since {
    looks: u32,
    missing: u32,
    tries: u32,
    runtime: u32,
    done: bool,
}

impl Since {
    /// Whether to restart the service now.
    fn look(&mut self, seen: Seen) -> bool {
        self.looks += 1;
        self.runtime = seen.runtime;
        self.done = seen.page == Some(true) || self.looks >= GIVE_UP;
        if self.done || !seen.service || seen.runtime == 0 || seen.page.is_none() {
            self.missing = 0;
            return false;
        }
        self.missing += 1;
        if self.missing < PATIENCE {
            return false;
        }
        self.missing = 0;
        self.tries += 1;
        self.done = self.tries >= TRIES;
        true
    }
}

pub fn watch(link: Link) {
    let mut since = Since::default();
    loop {
        std::thread::sleep(TICK);
        if link.0.lock().unwrap().power != "power Active" {
            since = Since::default();
            continue;
        }
        // Costs next to nothing while all is well.
        if since.done && !Path::new(&format!("/proc/{}", since.runtime)).exists() {
            since = Since::default();
        }
        if !since.done && since.look(look()) {
            restart();
        }
    }
}

fn look() -> Seen {
    let (service, runtime) = (quietly("pidof", &["airplay"]), runtime());
    let page = if service && runtime != 0 {
        luna::call("luna://com.webos.applicationManager/running", "{}")
            .as_ref()
            .and_then(has_page)
    } else {
        None
    };
    Seen {
        service,
        runtime,
        page,
    }
}

fn has_page(reply: &Value) -> Option<bool> {
    let Some(Value::Arr(apps)) = reply.get("running") else {
        return None;
    };
    let is_it = |a: &Value| a.get("id").and_then(Value::as_str) == Some("airplay");
    Some(apps.iter().any(is_it))
}

fn runtime() -> u32 {
    let mut ask = Command::new("systemctl");
    ask.args(["show", "-p", "MainPID", "webapp-mgr"]);
    let said = ask.stdin(Stdio::null()).stderr(Stdio::null()).output();
    said.map_or(0, |o| main_pid(&String::from_utf8_lossy(&o.stdout)))
}

fn main_pid(said: &str) -> u32 {
    let pid = said.trim().strip_prefix("MainPID=");
    pid.and_then(|p| p.parse().ok()).unwrap_or(0)
}

fn restart() {
    quietly("killall", &["-9", "airplay"]);
    quietly("systemctl", &["restart", "airplay-adaptor"]);
}

fn quietly(program: &str, args: &[&str]) -> bool {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    command.status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(service: bool, runtime: u32, page: Option<bool>) -> Seen {
        Seen {
            service,
            runtime,
            page,
        }
    }

    #[test]
    fn a_lost_page_is_brought_back_but_not_for_ever() {
        let mut s = Since::default();
        assert!(!s.look(seen(true, 0, None)), "the runtime is late");
        let restarts = (0..20).filter(|_| !s.done && s.look(seen(true, 7, Some(false))));
        assert_eq!(restarts.count(), 2);
    }

    #[test]
    fn healthy_or_switched_off_it_is_left_alone() {
        let mut s = Since::default();
        assert!(!s.look(seen(true, 7, Some(false))));
        assert!(!s.look(seen(true, 7, Some(true))) && s.done);
        let mut s = Since::default();
        assert!((0..GIVE_UP).all(|_| !s.look(seen(false, 7, None))) && s.done);
        let mut s = Since::default();
        assert!((0..9).all(|_| !s.look(seen(true, 7, None))), "no answer");
    }

    #[test]
    fn the_runtime_is_remembered() {
        let mut s = Since::default();
        s.look(seen(true, 7, Some(true)));
        assert!(s.done && s.runtime == 7);
        assert_eq!(
            (
                main_pid("MainPID=6581\n"),
                main_pid("MainPID=0"),
                main_pid("")
            ),
            (6581, 0, 0)
        );
    }

    #[test]
    fn the_page_is_found_among_the_apps() {
        let page = |s: &str| has_page(&offpixel_json::parse(s).unwrap());
        assert_eq!(
            page(r#"{"running":[{"id":"netflix"},{"id":"airplay"}]}"#),
            Some(true)
        );
        assert_eq!(page(r#"{"running":[]}"#), Some(false));
        assert_eq!(page(r#"{"returnValue":false}"#), None);
    }
}
