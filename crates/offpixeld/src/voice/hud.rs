//! What the user sees: a small pill above the app in front, drawn by a program of its own without rights (`offpixel-ui` started
//! under another app id, see `crates/offpixel-ui/src/hud.rs`). It connects to us and is told what to show, one line each:
//! the kind, a sentence in English with gaps, and what belongs into them, separated by tabs.
//!
//! What is said in a room is nobody else's business, so only that program may connect.

use super::act::Said;
use crate::luna;
use offpixel_json::quote;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};

pub const APP: &str = "org.webosbrew.offpixel.voice";
const SOCKET: &str = "/tmp/offpixel-voice.sock";

#[derive(Default)]
struct State {
    /// What a program that connects late is told first.
    now: String,
    shown: Vec<UnixStream>,
}

#[derive(Clone)]
pub struct Hud(Arc<Mutex<State>>);

impl Hud {
    pub fn open() -> Hud {
        let hud = Hud(Arc::default());
        let _ = std::fs::remove_file(SOCKET);
        if let Ok(listener) = UnixListener::bind(SOCKET) {
            let _ = std::fs::set_permissions(SOCKET, std::fs::Permissions::from_mode(0o666));
            let hud = hud.clone();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    if !is_ours(&stream) || stream.set_nonblocking(true).is_err() {
                        continue;
                    }
                    let mut s = hud.0.lock().unwrap();
                    if s.now.is_empty() || writeln!(stream, "{}", s.now).is_ok() {
                        s.shown.push(stream);
                    }
                }
            });
        }
        hud
    }

    fn send(&self, line: &str) {
        let mut s = self.0.lock().unwrap();
        s.shown.retain_mut(|to| writeln!(to, "{line}").is_ok());
    }

    /// Has the program started if it is not there. The app manager takes its time, so nobody waits for it.
    pub fn listening(&self) {
        self.say("listening", &("Listening", vec![]));
        if self.0.lock().unwrap().shown.is_empty() {
            std::thread::spawn(|| {
                let ask = format!("{{\"id\":\"{APP}\",\"noSplash\":true,\"spinner\":false}}");
                luna::call("luna://com.webos.applicationManager/launch", &ask)
            });
        }
    }

    /// How loud it is right now, 0 to 100.
    pub fn level(&self, level: u32) {
        self.send(&format!("level\t{level}"));
    }

    pub fn say(&self, kind: &str, said: &Said) {
        let line = line(kind, said);
        self.0.lock().unwrap().now = line.clone();
        self.send(&line);
    }

    /// For a result. Without the pill, as before the first restart after the installation, LG's own message shows
    /// what was heard.
    pub fn result(&self, kind: &str, said: &Said, heard: &str) {
        self.say(kind, said);
        if self.0.lock().unwrap().shown.is_empty() && !heard.is_empty() {
            let text: String = heard.chars().take(120).collect();
            let ask = format!(
                "{{\"message\":{},\"sourceId\":\"{}\",\"noaction\":true}}",
                quote(&text),
                crate::OUR_APP
            );
            luna::call("luna://com.webos.notification/createToast", &ask);
        }
    }

    pub fn hide(&self) {
        self.say("hide", &("", vec![]));
    }

    /// Ends the program.
    pub fn close(&self) {
        let mut s = self.0.lock().unwrap();
        s.now.clear();
        s.shown.clear();
    }
}

fn line(kind: &str, (text, parts): &Said) -> String {
    let clean = |s: &str| s.replace(|c: char| c.is_control(), " ");
    let mut line = format!("{kind}\t{text}");
    for part in parts {
        line.push('\t');
        line.push_str(&clean(part));
    }
    line
}

/// Whether the other end is our own program. Apps cannot write into each other's folders.
fn is_ours(stream: &UnixStream) -> bool {
    #[repr(C)]
    #[derive(Default)]
    struct Peer {
        process: i32,
        user: u32,
        group: u32,
    }
    extern "C" {
        fn getsockopt(fd: i32, level: i32, name: i32, value: *mut Peer, size: *mut u32) -> i32;
    }
    let (mut peer, mut size) = (Peer::default(), size_of::<Peer>() as u32);
    let asked = unsafe { getsockopt(stream.as_raw_fd(), 1, 17, &mut peer, &mut size) };
    asked == 0
        && std::fs::read_link(format!("/proc/{}/exe", peer.process))
            .is_ok_and(|exe| exe.ends_with(format!("{APP}/offpixel-ui")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_said_cannot_start_a_line_of_its_own() {
        let said = (
            "Searching {} for {}",
            vec!["YouTube".into(), "a\nhide\tb".into()],
        );
        assert_eq!(
            line("done", &said),
            "done\tSearching {} for {}\tYouTube\ta hide b"
        );
    }
}
