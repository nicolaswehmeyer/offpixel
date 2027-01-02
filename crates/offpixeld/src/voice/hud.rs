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
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

    fn is_there(&self) -> bool {
        !self.0.lock().unwrap().shown.is_empty()
    }

    /// Has the program started, which then waits out of sight. The app manager takes its time, so it is asked with the
    /// first key of the remote and not only with the microphone's.
    pub fn start(&self) {
        if !self.is_there() {
            std::thread::spawn(|| {
                let ask = format!("{{\"id\":\"{APP}\",\"noSplash\":true,\"spinner\":false}}");
                luna::call("luna://com.webos.applicationManager/launch", &ask)
            });
        }
    }

    /// The sign that the microphone is about to open. Returns when it is on the screen: ours, or LG's own message where the
    /// app manager does not know our program yet, as before the first restart after the installation.
    pub fn listening(&self, language: &str) {
        self.say("listening", &("Listening", vec![]));
        if self.is_there() {
            return;
        }
        self.start();
        let until = Instant::now() + Duration::from_millis(1200);
        while !self.is_there() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        if !self.is_there() {
            toast(match language {
                "de" => "Mikrofon an",
                "fr" => "Micro ouvert",
                "es" => "Micrófono abierto",
                _ => "Microphone on",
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

    /// For a result. Without the pill, LG's own message shows what was heard.
    pub fn result(&self, kind: &str, said: &Said, heard: &str) {
        self.say(kind, said);
        if !self.is_there() && !heard.is_empty() {
            toast(&heard.chars().take(120).collect::<String>());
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

fn toast(text: &str) {
    let ask = format!(
        "{{\"message\":{},\"sourceId\":\"{}\",\"noaction\":true}}",
        quote(text),
        crate::OUR_APP
    );
    luna::call("luna://com.webos.notification/createToast", &ask);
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

/// Whether the other end is our own program: the very file, whatever its jail calls it. Its folder belongs to root.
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
    let file = |path: String| std::fs::metadata(path).map(|m| (m.dev(), m.ino())).ok();
    let theirs = file(format!("/proc/{}/exe", peer.process));
    asked == 0
        && theirs.is_some()
        && theirs == file(format!("{}/{APP}/offpixel-ui", crate::home::APPS))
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
