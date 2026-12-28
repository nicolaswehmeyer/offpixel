//! Hardware video for the UI. webOS decodes the clip and scans it out on the video plane, underneath
//! the UI's transparent surface, so playback costs neither GPU nor UI frames. The UI cannot reach
//! `com.webos.media` from its jail; this daemon drives it and relays the few events the UI needs.

use crate::{decoder, luna, Link};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MEDIA: &str = "luna://com.webos.media";

/// For cameras: by default the player collects some five seconds of video before it starts, and stays that
/// far behind. Measured from load to moving picture: 5.4 s without this, 1.5 s with it.
const LIVE: &str = concat!(
    ",\"transmission\":{\"contentsType\":\"LIVE\"}",
    ",\"bufferControl\":{\"preBufferTime\":200,\"bufferingMinTime\":100,",
    "\"bufferingMaxTime\":1000,\"userBufferCtrl\":true}"
);

#[derive(Default)]
struct Session {
    id: String,
    events: Option<Child>,
    /// The decoder that runs instead of the media player, and what it is told.
    decoder: Option<(Child, Option<ChildStdin>)>,
}

#[derive(Clone)]
pub struct Player {
    session: Arc<Mutex<Session>>,
    link: Link,
}

impl Player {
    pub fn new(link: Link) -> Self {
        Self {
            session: Arc::default(),
            link,
        }
    }

    /// Unload whatever an earlier daemon left behind; the media server keeps such sessions forever.
    pub fn sweep() {
        let Some(offpixel_json::Value::Arr(all)) =
            luna::call(&format!("{MEDIA}/getActivePipelines"), "{}")
        else {
            return;
        };
        let get =
            |p: &offpixel_json::Value, k| p.get(k).and_then(|v| v.as_str().map(str::to_owned));
        for id in all
            .iter()
            .filter(|p| get(p, "appId").as_deref() == Some(crate::OUR_APP))
            .filter_map(|p| get(p, "id"))
            .filter(|id| is_safe_token(id))
        {
            luna::call(
                &format!("{MEDIA}/unload"),
                &format!("{{\"mediaId\":\"{id}\"}}"),
            );
        }
    }

    /// Load a clip into the UI's exported window. It decodes the first frame and waits for `play`.
    pub fn load(&self, url: &str, window: &str, live: bool) {
        self.stop();
        if !is_safe_url(url) || !is_safe_token(window) {
            return self.link.send("video error rejected");
        }
        let payload = format!(
            "{{\"uri\":\"{url}\",\"type\":\"media\",\"payload\":{{\"option\":{{\"appId\":\"{}\",\"windowId\":\"{window}\"{}}}}}}}",
            crate::OUR_APP,
            if live { LIVE } else { "" }
        );
        let id = luna::call(&format!("{MEDIA}/load"), &payload)
            .and_then(|r| r.get("mediaId")?.as_str().map(str::to_owned));
        let Some(id) = id.filter(|id| is_safe_token(id)) else {
            return self.link.send("video error load");
        };
        let request = format!("{{\"mediaId\":\"{id}\"}}");
        let Ok(mut events) = luna::subscribe(&format!("{MEDIA}/subscribe"), &request) else {
            return self.link.send("video error subscribe");
        };
        let replies = luna::replies(&mut events);
        *self.session.lock().unwrap() = Session {
            id: id.clone(),
            events: Some(events),
            decoder: None,
        };
        if live {
            // Some senders deliver nothing before they are told to play, and without data the player never says it is ready.
            self.play();
        }
        let this = self.clone();
        std::thread::spawn(move || {
            let mut duration = 0;
            for reply in replies {
                // A clip that was replaced may still flush events; they no longer concern the UI.
                if this.session.lock().unwrap().id != id {
                    break;
                }
                if let Some(line) = describe(&reply, &mut duration) {
                    this.link.send(&line);
                }
            }
        });
    }

    /// A remote screen that is decoded right away, without the player. `video error direct` if this TV cannot do it.
    pub fn direct(&self, url: &str, window: &str) {
        self.stop();
        let start = || {
            if !is_safe_url(url) || !is_safe_token(window) || !decoder::prepare() {
                return None;
            }
            let mut program = Command::new(decoder::PROGRAM)
                .args([url, window])
                .env("XDG_RUNTIME_DIR", "/tmp/xdg")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            Some((program.stdin.take(), program.stdout.take()?, program))
        };
        let Some((stdin, stdout, program)) = start() else {
            return self.link.send("video error direct");
        };
        let id = format!("direct-{}", program.id());
        *self.session.lock().unwrap() = Session {
            id: id.clone(),
            events: None,
            decoder: Some((program, stdin)),
        };
        let this = self.clone();
        std::thread::spawn(move || {
            let mut last = "video error direct";
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                match line.as_str() {
                    "live" => {
                        this.link.send("video time 0");
                        last = "video error playback";
                    }
                    "over" => last = "video end",
                    _ => {} // LG's library talks as well
                }
            }
            if this.session.lock().unwrap().id == id {
                this.stop();
                this.link.send(last);
            }
        });
    }

    /// Pass on what the remote does: `video tell key up`.
    pub fn tell(&self, line: &str) {
        let Some(what) = line.trim().strip_prefix("video tell ") else {
            return;
        };
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b' ';
        if what.len() > 40 || !what.bytes().all(plain) {
            return;
        }
        if let Some((_, Some(stdin))) = &mut self.session.lock().unwrap().decoder {
            let _ = stdin.write_all(format!("{what}\n").as_bytes());
        }
    }

    pub fn play(&self) {
        self.request("play", "");
    }

    pub fn pause(&self) {
        self.request("pause", "");
    }

    pub fn rate(&self, rate: f64) {
        if (0.1..=2.0).contains(&rate) {
            self.request(
                "setPlayRate",
                &format!(",\"playRate\":{rate},\"audioOutput\":false"),
            );
        }
    }

    /// `stop`, on our own initiative: tell the UI, so it does not wait for a clip that is gone.
    pub fn take_away(&self) {
        if !self.session.lock().unwrap().id.is_empty() {
            self.stop();
            self.link.send("video error stopped");
        }
    }

    /// Unload and give the decoder back, so the next app finds it free.
    pub fn stop(&self) {
        let session = std::mem::take(&mut *self.session.lock().unwrap());
        if let Some(mut events) = session.events {
            let _ = events.kill();
            let _ = events.wait();
        }
        if let Some((mut program, stdin)) = session.decoder {
            // Without anybody to listen to it gives the decoder back and ends.
            drop(stdin);
            for _ in 0..40 {
                if !matches!(program.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = program.kill();
            let _ = program.wait();
            return;
        }
        if !session.id.is_empty() {
            luna::call(
                &format!("{MEDIA}/unload"),
                &format!("{{\"mediaId\":\"{}\"}}", session.id),
            );
        }
    }

    fn request(&self, method: &str, extra: &str) {
        let id = self.session.lock().unwrap().id.clone();
        if !id.is_empty() && !id.starts_with("direct-") {
            luna::call(
                &format!("{MEDIA}/{method}"),
                &format!("{{\"mediaId\":\"{id}\"{extra}}}"),
            );
        }
    }
}

/// Translate a media-server event into the UI's line protocol.
fn describe(event: &offpixel_json::Value, duration: &mut i64) -> Option<String> {
    if let Some(offpixel_json::Value::Arr(programs)) = event.path(&["sourceInfo", "programInfo"]) {
        *duration = programs.first()?.get("duration")?.as_i64()?;
        return None;
    }
    if event.get("loadCompleted").is_some() {
        return Some(format!("video ready {duration}"));
    }
    if let Some(t) = event.path(&["currentTime", "currentTime"]) {
        return Some(format!("video time {}", t.as_i64()?));
    }
    if event.get("endOfStream").is_some() {
        return Some("video end".into());
    }
    if event.get("error").is_some() || event.get("unloadCompleted").is_some() {
        return Some("video error playback".into());
    }
    None
}

fn is_safe_url(url: &str) -> bool {
    ["http://", "https://", "rtsp://", "file:///"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
        && url.len() < 512
        && url
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\' | b'\''))
}

fn is_safe_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_cannot_break_out_of_the_payload() {
        assert!(is_safe_url("http://media.lan:8123/local/a-b.mp4"));
        for bad in [
            "http://x/\"}",
            "ftp://x/a",
            "http://x/a b",
            "http://x/\\",
            "",
        ] {
            assert!(!is_safe_url(bad), "{bad}");
        }
    }

    #[test]
    fn media_events_become_lines() {
        let mut d = 0;
        let ev = |s: &str| offpixel_json::parse(s).unwrap();
        let info = ev(r#"{"sourceInfo":{"programInfo":[{"duration":320600}]}}"#);
        assert_eq!(describe(&info, &mut d), None);
        let ready = ev(r#"{"loadCompleted":{"mediaId":"_a"}}"#);
        assert_eq!(describe(&ready, &mut d).unwrap(), "video ready 320600");
        let time = ev(r#"{"currentTime":{"currentTime":371,"mediaId":"_a"}}"#);
        assert_eq!(describe(&time, &mut d).unwrap(), "video time 371");
        assert_eq!(describe(&ev(r#"{"bufferRange":{}}"#), &mut d), None);
    }
}
