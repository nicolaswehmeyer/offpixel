//! Everything that arrives from outside the UI thread: replies of the on-device control service
//! (`offpixel-control`, plain HTTP on loopback), the daemon's socket, and decoded pictures. Each source runs on its
//! own thread and wakes the event loop, so the UI sleeps while nothing happens.

use crate::gfx::Image;
use crate::sdl;
use crate::source::{self, Source};
pub use offpixel_json::quote;
use offpixel_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SERVICE: &str = "127.0.0.1:9123";
const DAEMON: &str = "/tmp/offpixel.sock";
/// SDL_USEREVENT: only there to end the event loop's wait.
const WAKE: u32 = 0x8000;

pub enum Msg {
    /// Reply to the request for this path; `None` if the service did not answer.
    Reply(String, Option<Value>),
    /// Something the service wants us to do (settings key, home key, toast, ...).
    Event(Value),
    /// One line from the daemon.
    Daemon(String),
    /// What the setup said, or why the Homebrew Channel did not run it.
    Setup(Result<String, String>),
    Picture(String, Option<Image>),
    /// The clip catalogue, the address it came from, and whether that is a server.
    Catalog(Value, String, bool),
    /// How reading the user's server is going.
    Source(Source),
}

#[derive(Clone)]
pub struct Net {
    tx: Sender<Msg>,
    daemon: Arc<Mutex<Option<UnixStream>>>,
    /// An app asked for before the daemon was there: right after power-on the UI is up first.
    waiting: Arc<Mutex<Option<String>>>,
    /// Counts the catalogues asked for. Whoever still looks for an older one gives up.
    catalogs: Arc<AtomicU32>,
}

impl Net {
    pub fn start() -> (Net, Receiver<Msg>) {
        let (tx, rx) = channel();
        let net = Net {
            tx,
            daemon: Arc::default(),
            waiting: Arc::default(),
            catalogs: Arc::default(),
        };
        let n = net.clone();
        std::thread::spawn(move || n.follow_daemon());
        let n = net.clone();
        std::thread::spawn(move || n.follow_events());
        (net, rx)
    }

    /// Connected to nothing.
    #[cfg(test)]
    pub fn silent() -> Net {
        Net {
            tx: channel().0,
            daemon: Arc::default(),
            waiting: Arc::default(),
            catalogs: Arc::default(),
        }
    }

    fn post(&self, msg: Msg) {
        if self.tx.send(msg).is_ok() {
            let mut event = [0u32; 16];
            event[0] = WAKE;
            unsafe { sdl::SDL_PushEvent(event.as_mut_ptr().cast()) };
        }
    }

    /// Ask the control service; the answer arrives as [`Msg::Reply`].
    pub fn get(&self, path: &str) {
        let (net, path) = (self.clone(), path.to_owned());
        std::thread::spawn(move || {
            let reply = service(&path, None, 15);
            net.post(Msg::Reply(path, reply));
        });
    }

    /// The same for what the home screen cannot do without. Right after power-on the service may still be
    /// starting, so keep asking.
    pub fn need(&self, path: &'static str) {
        let net = self.clone();
        std::thread::spawn(move || loop {
            if let Some(reply) = service(path, None, 15) {
                return net.post(Msg::Reply(path.into(), Some(reply)));
            }
            std::thread::sleep(Duration::from_secs(1));
        });
    }

    /// Ask the computer that sends a screen (docs/remote-screen.md); the answer arrives as [`Msg::Reply`] for `screen:<path>`.
    pub fn screen(&self, address: &str, path: &str) {
        let url = screen_url(address, path);
        let (net, path) = (self.clone(), path.to_owned());
        std::thread::spawn(move || {
            let reply = open(&url, 4096).ok();
            let reply =
                reply.and_then(|(_, b)| offpixel_json::parse(std::str::from_utf8(&b).ok()?).ok());
            net.post(Msg::Reply(format!("screen:{path}"), reply));
        });
    }

    /// Store launcher preferences; `json` is an object with only the changed keys.
    pub fn save_prefs(&self, json: &str) {
        let body = format!("{{\"prefs\":{},\"from\":\"launcher\"}}", quote(json));
        std::thread::spawn(move || service("/prefs/set", Some(&body), 10));
    }

    /// Read the start of a file on the server and throw it away.
    pub fn warm(&self, url: &str) {
        let url = url.to_owned();
        std::thread::spawn(move || {
            let (host, path) = split_url(&url)?;
            let mut s = TcpStream::connect(host.to_socket_addrs().ok()?.next()?).ok()?;
            s.set_read_timeout(Some(Duration::from_secs(25))).ok()?;
            write!(
                s,
                "GET {path} HTTP/1.0\r\nHost: {host}\r\nRange: bytes=0-8388607\r\n\r\n"
            )
            .ok()?;
            std::io::copy(&mut s, &mut std::io::sink()).ok()
        });
    }

    /// Only looks for the socket. The daemon talks to the last one who connected, so trying it out here could cut off our
    /// real connection.
    pub fn has_daemon() -> bool {
        std::path::Path::new(DAEMON).exists()
    }

    /// Run our `install.sh` as root. The Homebrew Channel does that for homebrew apps; an app itself has no rights.
    pub fn setup(&self, script: &std::path::Path) {
        let command = format!("sh '{}' --setup 2>&1", script.display());
        let request = format!("{{\"command\":{}}}", quote(&command));
        let net = self.clone();
        std::thread::spawn(move || {
            let out = std::process::Command::new("/usr/bin/luna-send-pub")
                .args(["-n", "1", "-w", "60000"])
                .args(["luna://org.webosbrew.hbchannel.service/exec", &request])
                .output();
            net.post(Msg::Setup(setup_reply(out)));
        });
    }

    pub fn daemon(&self, line: &str) {
        if let Some(s) = &mut *self.daemon.lock().unwrap() {
            let _ = writeln!(s, "{line}");
        } else if line.starts_with("launch ") {
            *self.waiting.lock().unwrap() = Some(line.into());
        }
    }

    pub fn picture(&self, key: &str, load: impl FnOnce() -> Option<Image> + Send + 'static) {
        if cfg!(test) {
            return; // no SDL_image on the development machine
        }
        let (net, key) = (self.clone(), key.to_owned());
        std::thread::spawn(move || net.post(Msg::Picture(key, load())));
    }

    /// The clip list: what is stored on the TV at once, then that of the user's server as soon as it can be reached.
    pub fn catalog(&self, stored: String, server: Option<String>) {
        let turn = self.catalogs.fetch_add(1, Ordering::SeqCst) + 1;
        let net = self.clone();
        std::thread::spawn(move || {
            let current = || net.catalogs.load(Ordering::SeqCst) == turn;
            let on_tv = std::fs::read_to_string(&stored).ok();
            if let Some(v) = on_tv.and_then(|s| offpixel_json::parse(&s).ok()) {
                net.post(Msg::Catalog(v, format!("file://{stored}"), false));
            } else if server.is_none() {
                net.post(Msg::Catalog(source::nothing(), String::new(), false));
            }
            let Some(server) = server else {
                return net.post(Msg::Source(Source::None));
            };
            net.post(Msg::Source(Source::Reading));
            for attempt in 0..u32::MAX {
                let read = source::read(&server);
                if !current() {
                    return;
                }
                match read {
                    Ok(v) => {
                        net.post(Msg::Source(source::count(&v)));
                        return net.post(Msg::Catalog(v, server, true));
                    }
                    Err(problem) => net.post(Msg::Source(Source::Failed(problem))),
                }
                std::thread::sleep(Duration::from_secs(if attempt < 12 { 10 } else { 60 }));
                if !current() {
                    return;
                }
            }
        });
    }

    fn follow_daemon(&self) {
        loop {
            if let Ok(s) = UnixStream::connect(DAEMON) {
                if let Ok(writer) = s.try_clone() {
                    *self.daemon.lock().unwrap() = Some(writer);
                    if let Some(line) = self.waiting.lock().unwrap().take() {
                        self.daemon(&line);
                    }
                    self.post(Msg::Daemon("connected".into()));
                    for line in BufReader::new(s).lines().map_while(Result::ok) {
                        self.post(Msg::Daemon(line));
                    }
                }
                *self.daemon.lock().unwrap() = None;
                self.post(Msg::Daemon("lost".into()));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    /// Long-poll the service for events.
    fn follow_events(&self) {
        let mut since = -1i64;
        loop {
            match service(&format!("/events?since={since}"), None, 40) {
                Some(v) => {
                    if let Some(Value::Arr(events)) = v.get("events") {
                        for e in events {
                            self.post(Msg::Event(e.clone()));
                        }
                    }
                    since = v.get("seq").and_then(Value::as_i64).unwrap_or(since);
                }
                None => std::thread::sleep(Duration::from_secs(5)),
            }
        }
    }
}

fn service(path: &str, body: Option<&str>, timeout: u64) -> Option<Value> {
    let reply = http(SERVICE, path, body, timeout)?;
    offpixel_json::parse(std::str::from_utf8(&reply).ok()?).ok()
}

/// The Homebrew Channel answers with what the command printed, also when it failed.
fn setup_reply(out: std::io::Result<std::process::Output>) -> Result<String, String> {
    let out = out.map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let Ok(reply) = offpixel_json::parse(text.trim()) else {
        return Err(text);
    };
    let field = |k: &str| {
        reply
            .get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    match (field("stdoutString"), field("errorText")) {
        (Some(said), _) => Ok(said.into()),
        (None, Some(why)) => Err(why.into()),
        _ => Err(text),
    }
}

/// The icon of an app. webOS keeps us out of other apps' folders; the service is allowed in.
pub fn icon(id: &str) -> Option<Vec<u8>> {
    http(SERVICE, &format!("/icon?id={}", encode(id)), None, 10)
}

/// Host with port, and path, of an `http://` URL.
fn split_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("http://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let port = if host.contains(':') { "" } else { ":80" };
    Some((format!("{host}{port}"), path.into()))
}

/// Why an address could not be opened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    Address,
    Https,
    /// Nobody there, or the connection broke.
    Silence,
    Status(u16),
}

/// Largest picture we fetch.
const MAX_PICTURE: usize = 60 << 20;

/// GET an `http://` URL.
pub fn fetch(url: &str) -> Option<Vec<u8>> {
    open(url, MAX_PICTURE).ok().map(|(_, body)| body)
}

/// GET an `http://` URL and follow where it leads. Gives the address the answer came from, and the answer.
pub fn open(url: &str, limit: usize) -> Result<(String, Vec<u8>), Fault> {
    let mut url = url.to_owned();
    for _ in 0..5 {
        let (host, path) = split_url(&url).ok_or(Fault::Address)?;
        let reply = exchange(&host, &path, None, 15, limit).ok_or(Fault::Silence)?;
        match (reply.status, reply.location) {
            (200, _) => return Ok((url, reply.body)),
            (301 | 302 | 303 | 307 | 308, Some(to)) => {
                let to = to.replace(' ', "%20"); // Caddy forgets to
                url = match to.split_once("://") {
                    Some(("http", _)) => to,
                    Some(_) => return Err(Fault::Https),
                    None if to.starts_with('/') => {
                        let end = url.len() - path.len();
                        format!("{}{to}", &url[..end])
                    }
                    None => format!("{}{to}", &url[..=url.rfind('/').unwrap_or(0)]),
                }
            }
            (status, _) => return Err(Fault::Status(status)),
        }
    }
    Err(Fault::Silence)
}

fn http(host: &str, path: &str, body: Option<&str>, timeout: u64) -> Option<Vec<u8>> {
    let reply = exchange(host, path, body, timeout, usize::MAX)?;
    (reply.status == 200).then_some(reply.body)
}

struct Reply {
    status: u16,
    location: Option<String>,
    body: Vec<u8>,
}

fn exchange(
    host: &str,
    path: &str,
    body: Option<&str>,
    timeout: u64,
    limit: usize,
) -> Option<Reply> {
    let addr = host.to_socket_addrs().ok()?.next()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(4)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(timeout)))
        .ok()?;
    let request = match body {
        None => format!("GET {path} HTTP/1.0\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
        Some(b) => format!(
            "POST {path} HTTP/1.0\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
            b.len()
        ),
    };
    s.write_all(request.as_bytes()).ok()?;
    let mut reply = Vec::new();
    s.take(limit as u64).read_to_end(&mut reply).ok()?;
    let end = reply.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&reply[..end]).into_owned();
    let location = head.lines().find_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.eq_ignore_ascii_case("location")
            .then(|| value.trim().to_owned())
    });
    Some(Reply {
        status: head.get(9..12)?.parse().ok()?,
        location,
        body: reply.split_off(end + 4),
    })
}

/// Where the computer that sends a screen answers.
pub fn screen_url(address: &str, path: &str) -> String {
    let host = address.trim().trim_start_matches("http://");
    format!("http://{}{path}", host.trim_end_matches('/'))
}

/// Percent-encode a query value.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_and_encoding() {
        let url = split_url("http://h:81/a/b.mp4").unwrap();
        assert_eq!(url, ("h:81".into(), "/a/b.mp4".into()));
        assert_eq!(quote("{\"a\":1}"), "\"{\\\"a\\\":1}\"");
        assert_eq!(encode("Feste Zeiten ä"), "Feste%20Zeiten%20%C3%A4");
    }
}
