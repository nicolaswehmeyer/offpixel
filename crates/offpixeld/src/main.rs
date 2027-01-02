//! `offpixeld`: the privileged half of the launcher. The home screen runs jailed and unprivileged;
//! this daemon, started as root by the boot hook, does the few things it may not do itself:
//!
//!   - keeps Offpixel the home screen (it stands in for LG's home app, and nothing may leave the screen empty),
//!   - launches apps and turns the panel off on request,
//!   - plays video on the hardware plane (see `player`),
//!   - repairs AirPlay when LG's service has lost its page (see `airplay`),
//!   - listens while the microphone key is held, if the user wants that (see `voice`),
//!   - runs the control service behind the settings menu (`offpixel-control`).
//!
//! Both sides talk over a Unix socket, one line per message. Every argument is checked against a strict
//! character set and passed as a process argument, never through a shell.
//!
//! UI to daemon: `launch <app>`, `screenoff`, `video load|live <url> <window>`,
//!               `video play|pause|stop`, `video rate <r>`, `video direct <url> <window>`,
//!               `video tell key|point|click ...`, `update check|install`,
//!               `weather <c|f> <language> [<place>]`, `places <language> <text>`, `early on|off`,
//!               `voice on|off`, `voice language <l>`
//! Daemon to UI: `version <v>`, `home`, `fg <app>`, `power <state>`, `video ready <ms>`, `video time <ms>`, `video end`,
//!               `video error <why>`, `update none|installing`, `update available <version>`,
//!               `update progress <percent>`, `update error <why>`, `update done|failed <version>`,
//!               `weather <json>`, `weather error <why>`, `places <json>`, `places error <why>`, `net on|off`,
//!               `early on|off`, `voice on|off <language>`, `voice progress <percent>`, `voice error <why>`

mod airplay;
mod connection;
mod decoder;
mod early;
mod home;
mod luna;
mod player;
mod update;
mod voice;
mod weather;

use player::Player;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SOCKET: &str = "/tmp/offpixel.sock";
/// Where the Home key arrives, see [`home_key`], and where other programs on the TV ask for a camera.
const HOME_SOCKET: &str = "/tmp/offpixel-home.sock";
/// The control service, loopback only.
const CONTROL_PORT: u16 = 9123;
/// Someone who runs a service of their own with the same interface puts this file there.
const OTHER_SERVICE: &str = "/var/lib/webosbrew/offpixel/external-service";
const OUR_APP: &str = "org.webosbrew.offpixel";
const STOCK_HOME: &str = "com.webos.app.home";
/// How long a running UI gets to bring itself to the front.
const RAISE_GRACE: Duration = Duration::from_millis(1200);

/// The connected UI, if any. Holds the last foreground/power line so a new UI starts informed.
#[derive(Clone, Default)]
struct Link(Arc<Mutex<LinkState>>);

#[derive(Default)]
struct LinkState {
    ui: Option<(u64, UnixStream)>,
    serial: u64,
    foreground: String,
    power: String,
    net: String,
}

impl Link {
    fn send(&self, line: &str) {
        if let Some((_, ui)) = &mut self.0.lock().unwrap().ui {
            let _ = writeln!(ui, "{line}");
        }
    }

    fn attach(&self, ui: UnixStream) -> u64 {
        let mut s = self.0.lock().unwrap();
        s.serial += 1;
        let now = [&s.foreground, &s.power, &s.net].map(String::clone);
        let serial = s.serial;
        s.ui = Some((serial, ui));
        drop(s);
        self.send(concat!("version ", env!("CARGO_PKG_VERSION")));
        for line in now.iter().filter(|l| !l.is_empty()) {
            self.send(line);
        }
        serial
    }

    /// Passes the state of the connection on if it is news.
    fn remember_net(&self, line: &str) {
        let old = std::mem::replace(&mut self.0.lock().unwrap().net, line.into());
        if old != line {
            self.send(line);
        }
    }

    fn shows(&self, app: &str) -> bool {
        let s = self.0.lock().unwrap();
        s.foreground.strip_prefix("fg ") == Some(app) && matches!(&*s.power, "" | "power Active")
    }

    fn has_ui(&self) -> bool {
        self.0.lock().unwrap().ui.is_some()
    }

    /// True if `serial` was still the current UI.
    fn detach(&self, serial: u64) -> bool {
        let mut s = self.0.lock().unwrap();
        let current = matches!(&s.ui, Some((n, _)) if *n == serial);
        if current {
            s.ui = None;
        }
        current
    }
}

fn main() {
    let name = std::env::args().next().unwrap_or_default();
    if name.ends_with(STOCK_HOME) {
        let why = std::env::args().nth(1).unwrap_or_default();
        if !is_preload(&why) {
            home_key();
        }
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--early") {
        // For uninstall.sh, and by hand.
        let on = std::env::args().nth(2).as_deref() == Some("on");
        if let Err(e) = early::set(on) {
            eprintln!("early start: {e}");
            std::process::exit(1);
        }
        return;
    }
    if std::env::args().nth(1).as_deref() == Some(CONTROL) {
        // Go down with the daemon, or its successor would find the port taken.
        unsafe { prctl(PR_SET_PDEATHSIG, 9, 0, 0, 0) };
        if let Err(e) = offpixel_control::run(CONTROL_PORT) {
            eprintln!("control service: {e}");
        }
        return;
    }
    if std::env::args().nth(1).as_deref() == Some(voice::ARGUMENT) {
        unsafe { prctl(PR_SET_PDEATHSIG, 9, 0, 0, 0) };
        voice::run();
        return;
    }
    Player::sweep();
    let link = Link::default();
    let player = Player::new(link.clone());

    let (l, p) = (link.clone(), player.clone());
    std::thread::spawn(move || watch_foreground(l, p));
    let (l, p) = (link.clone(), player.clone());
    std::thread::spawn(move || watch_power(l, p));

    let l = link.clone();
    std::thread::spawn(move || connection::watch_webos(l));
    let l = link.clone();
    std::thread::spawn(move || connection::watch_dns(l));
    let l = link.clone();
    std::thread::spawn(move || airplay::watch(l));
    let l = link.clone();
    std::thread::spawn(move || watch_nothing(l));
    let l = link.clone();
    std::thread::spawn(move || watch_home_key(l));
    std::thread::spawn(home::watch_removal);
    std::thread::spawn(home::watch_chooser);
    std::thread::spawn(voice::watch);
    let l = link.clone();
    std::thread::spawn(move || voice::begin(l));
    let l = link.clone();
    std::thread::spawn(move || {
        if early::look_after() {
            l.send(early::state().unwrap_or("early off")); // the settings may be open, or open later
        }
    });

    if !std::path::Path::new(OTHER_SERVICE).exists() {
        std::thread::spawn(keep_control_service);
    }

    let _ = std::fs::remove_file(SOCKET);
    let listener = UnixListener::bind(SOCKET).expect("bind socket");
    // The UI runs under an unprivileged uid.
    let _ = std::fs::set_permissions(SOCKET, std::fs::Permissions::from_mode(0o666));
    for ui in listener.incoming().flatten() {
        let (link, player) = (link.clone(), player.clone());
        std::thread::spawn(move || serve(ui, link, player));
    }
}

/// webOS also starts its home in the background, to have it ready. Coming forward then would cover the app in use.
fn is_preload(launch: &str) -> bool {
    let Ok(launch) = offpixel_json::parse(launch) else {
        return false;
    };
    let text = |k: &str| launch.get(k).and_then(|v| v.as_str()).unwrap_or("");
    text("reason") == "preload" || !text("preload").is_empty()
}

const CONTROL: &str = "--control";
const PR_SET_PDEATHSIG: i32 = 1;

extern "C" {
    fn prctl(option: i32, a: usize, b: usize, c: usize, d: usize) -> i32;
}

/// The control service is a process of its own: should it ever crash, the home screen does not notice.
fn keep_control_service() {
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    loop {
        if let Ok(mut child) = std::process::Command::new(&me).arg(CONTROL).spawn() {
            let _ = child.wait();
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// The boot hook puts this very program in the place of LG's native home app, `/usr/bin/com.webos.app.home`.
/// webOS then runs it for every press of the Home key. It tells the daemon and exits, without
/// opening a window.
fn home_key() {
    let told = UnixDatagram::unbound().and_then(|s| s.send_to(b"home", HOME_SOCKET));
    if told.is_err() {
        early::wait_for_webos();
        launch(OUR_APP); // the daemon is not up (yet)
    }
}

fn watch_home_key(link: Link) {
    let _ = std::fs::remove_file(HOME_SOCKET);
    let Ok(socket) = UnixDatagram::bind(HOME_SOCKET) else {
        return;
    };
    let mut buf = [0; 80];
    while let Ok(n) = socket.recv(&mut buf) {
        let Some(line) = request(&buf[..n]) else {
            continue;
        };
        link.send(line);
        if line != CLOSE_CAMERA {
            let link = link.clone();
            std::thread::spawn(move || bring_up(&link));
        }
    }
}

const CLOSE_CAMERA: &str = "camera";

/// What may be asked for: `home`, `camera <id>` to show a camera in full, `camera` to close it again.
fn request(said: &[u8]) -> Option<&str> {
    let line = std::str::from_utf8(said).ok()?.trim();
    let id = line.strip_prefix("camera ");
    let known = matches!(line, "home" | CLOSE_CAMERA) || id.is_some_and(|id| !id.trim().is_empty());
    (known && !line.contains(char::is_control)).then_some(line)
}

/// See to it that Offpixel gets to the front. A running UI comes forward by itself; launching would restart
/// it, so that is for when it is gone or stuck.
fn bring_up(link: &Link) {
    // While webOS starts, several reasons to come up arrive at once. One launch is enough.
    static WAITING: AtomicBool = AtomicBool::new(false);
    if WAITING.swap(true, Ordering::SeqCst) {
        return;
    }
    let waited = early::wait_for_webos();
    WAITING.store(false, Ordering::SeqCst);
    if waited && !is_nothing(&link.0.lock().unwrap().foreground, "") {
        return; // somebody has chosen an app meanwhile
    }
    if link.has_ui() {
        std::thread::sleep(RAISE_GRACE);
    }
    if !link.0.lock().unwrap().foreground.ends_with(OUR_APP) {
        launch(OUR_APP);
    }
}

fn serve(ui: UnixStream, link: Link, player: Player) {
    let Ok(reader) = ui.try_clone() else { return };
    let serial = link.attach(ui);
    if let Ok(result) = std::fs::read_to_string(update::RESULT) {
        // Left by the installer that has just replaced us both.
        link.send(&format!("update {}", result.trim()));
        let _ = std::fs::remove_file(update::RESULT);
    }
    if let Some(state) = early::state() {
        link.send(state);
    }
    if let Some(state) = voice::state() {
        link.send(&state);
    }
    for line in BufReader::new(reader).lines().map_while(Result::ok) {
        if let Some(request) = line.strip_prefix("weather ") {
            weather::handle(request, &link);
            continue;
        }
        if let Some(request) = line.strip_prefix("places ") {
            weather::search(request, &link);
            continue;
        }
        if let Some(request) = line.strip_prefix("voice ") {
            voice::handle(request, &link);
            continue;
        }
        let mut words = line.split(' ');
        match (words.next(), words.next(), words.next(), words.next()) {
            (Some("launch"), Some(id), None, _) => launch(id),
            (Some("update"), Some(what), None, _) => update::handle(what, &link),
            (Some("early"), Some(what @ ("on" | "off")), None, _) => {
                // Takes seconds, and the UI has more to say meanwhile.
                let (link, on) = (link.clone(), what == "on");
                std::thread::spawn(move || {
                    if let Err(e) = early::set(on) {
                        eprintln!("early start: {e}");
                    }
                    link.send(early::state().unwrap_or("early off"));
                });
            }
            (Some("glass"), what @ (None | Some("read")), None, _) => glass(what.is_some(), &link),
            (Some("screenoff"), None, _, _) => {
                luna::call(
                    "luna://com.webos.service.tvpower/power/turnOffScreen",
                    "{\"standbyMode\":\"active\"}",
                );
            }
            (Some("video"), Some(how @ ("load" | "live")), Some(url), Some(window)) => {
                player.load(url, window, how == "live")
            }
            (Some("video"), Some("direct"), Some(url), Some(window)) => player.direct(url, window),
            (Some("video"), Some("tell"), Some(_), _) => player.tell(&line),
            (Some("video"), Some("play"), None, _) => player.play(),
            (Some("video"), Some("pause"), None, _) => player.pause(),
            (Some("video"), Some("stop"), None, _) => player.stop(),
            (Some("video"), Some("rate"), Some(rate), _) => {
                player.rate(rate.parse().unwrap_or(1.0))
            }
            _ => eprintln!("ignored: {line:?}"),
        }
    }
    if link.detach(serial) {
        player.stop();
    }
}

/// A tiny picture of the running video, for the UI's frosted glass; `done` removes it again. The UI has no rights to ask
/// webOS for one.
fn glass(done: bool, link: &Link) {
    const FILE: &str = "/tmp/offpixel-glass.jpg";
    if done {
        let _ = std::fs::remove_file(FILE);
        return;
    }
    let link = link.clone();
    std::thread::spawn(move || {
        let payload = format!(
            r#"{{"path":"{FILE}","method":"VIDEO","format":"JPG","width":240,"height":136}}"#
        );
        let reply = luna::call("luna://com.webos.service.capture/executeOneShot", &payload);
        let taken = reply.and_then(|r| r.get("returnValue")?.as_bool()) == Some(true);
        let open = std::fs::Permissions::from_mode(0o644);
        if taken && std::fs::set_permissions(FILE, open).is_ok() {
            link.send(&format!("glass {FILE}"));
        }
    });
}

/// Bring Offpixel up whenever the stock home becomes the foreground app, and free the video decoder as
/// soon as any other app does.
///
/// Normal debounce is 1.5 s. If launches come fast (>= 3 within 10 s, i.e. something is relaunching the
/// UI in a loop), back off to one per 5 s, which keeps the TV usable without a watchdog.
fn watch_foreground(link: Link, player: Player) {
    let mut last: Option<Instant> = None;
    let mut recent: Vec<Instant> = Vec::new();
    luna::follow(
        "luna://com.webos.applicationManager/getForegroundAppInfo",
        "{\"subscribe\":true}",
        |reply| {
            let app = reply.get("appId").and_then(|v| v.as_str()).unwrap_or("");
            // If the user has chosen LG's home, it is an app like any other.
            let app = if app == STOCK_HOME && !home::is_ours() {
                "lg-home"
            } else {
                app
            };
            let line = format!("fg {app}");
            link.0.lock().unwrap().foreground = line.clone();
            link.send(&line);
            if app != STOCK_HOME {
                if app != OUR_APP && !app.is_empty() {
                    player.take_away();
                }
                return;
            }
            if home::has_chooser() {
                return; // it handles this, or the user wants LG's
            }
            let now = Instant::now();
            recent.retain(|t| now.duration_since(*t) < Duration::from_secs(10));
            let gap = Duration::from_millis(if recent.len() >= 3 { 5000 } else { 1500 });
            if last.is_none_or(|t| now.duration_since(t) >= gap) {
                last = Some(now);
                recent.push(now);
                let link = link.clone();
                std::thread::spawn(move || bring_up(&link));
            }
        },
    )
}

/// Start Offpixel when nothing or LG's home is in front: after power-on, and whenever an app leaves the screen empty.
fn watch_nothing(link: Link) {
    // We come up late in the boot, after webOS had its chance: hardly any reason to wait then.
    let mut empty = 4;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let state = link.0.lock().unwrap();
        let nothing = is_nothing(&state.foreground, &state.power);
        drop(state);
        empty = if nothing && home::is_ours() {
            empty + 1
        } else {
            0
        };
        if empty >= 6 {
            // For example after AirPlay, which does not go back to the app before.
            link.send("home");
            bring_up(&link);
            empty = -10; // leave it time to appear
        }
    }
}

fn is_nothing(foreground: &str, power: &str) -> bool {
    let app = foreground.strip_prefix("fg ").unwrap_or("");
    matches!(power, "" | "power Active") && (app.is_empty() || app == STOCK_HOME)
}

/// A media pipeline does not survive standby: stop it when the TV goes down, tell the UI when it is back.
fn watch_power(link: Link, player: Player) {
    luna::follow(
        "luna://com.webos.service.tvpower/power/getPowerState",
        "{\"subscribe\":true}",
        |reply| {
            let Some(state) = reply.get("state").and_then(|v| v.as_str()) else {
                return;
            };
            let line = format!("power {state}");
            link.0.lock().unwrap().power = line.clone();
            if state != "Active" {
                player.take_away();
            }
            link.send(&line);
        },
    )
}

fn launch(app_id: &str) {
    if is_valid_app_id(app_id) {
        luna::call(
            "luna://com.webos.applicationManager/launch",
            &launch_request(app_id),
        );
    }
}

/// webOS would cover the screen with a loading picture, its own with a spinner, until the app has drawn
/// something. Ours stays up instead and bridges the time itself.
fn launch_request(app_id: &str) -> String {
    format!("{{\"id\":\"{app_id}\",\"noSplash\":true,\"spinner\":false}}")
}

/// webOS app ids are reverse-DNS-ish: letters, digits, dot, dash, underscore.
fn is_valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::{is_nothing, is_preload, is_valid_app_id, launch_request, request};

    #[test]
    fn only_known_requests_reach_the_ui() {
        assert_eq!(request(b"home"), Some("home"));
        assert_eq!(request(b"camera door\n"), Some("camera door"));
        assert_eq!(request(b"camera "), Some("camera"));
        assert_eq!(request(b"camera a\nfg x"), None);
        assert_eq!(request(b"video stop"), None);
        assert_eq!(request(b"\xff"), None);
    }

    #[test]
    fn only_people_bring_the_home_screen_forward() {
        // As webOS 6.5 passes them.
        let key = r#"{"event":"launch","reason":"hotKey","parameters":{"launchType":"homeKey"}}"#;
        let preload = r#"{"parameters":{},"reason":"preload","event":"launch","preload":"full"}"#;
        assert!(!is_preload(key));
        assert!(!is_preload(r#"{"event":"launch","reason":"undefined"}"#));
        assert!(!is_preload(""));
        assert!(is_preload(preload));
    }

    #[test]
    fn an_empty_screen_counts_only_while_the_tv_is_on() {
        assert!(is_nothing("fg ", "power Active"));
        assert!(is_nothing("fg com.webos.app.home", "power Active"));
        assert!(!is_nothing("fg netflix", "power Active"));
        assert!(!is_nothing("fg ", "power Active Standby"));
        assert!(!is_nothing("fg ", "power Screen Off"));
    }

    #[test]
    fn launches_never_ask_for_a_loading_screen() {
        let request = offpixel_json::parse(&launch_request("netflix")).unwrap();
        let flag = |k| request.get(k).and_then(|v| v.as_bool());
        assert_eq!(
            (flag("noSplash"), flag("spinner")),
            (Some(true), Some(false))
        );
    }

    #[test]
    fn accepts_real_app_ids() {
        for id in [
            "netflix",
            "youtube.leanback.v4",
            "com.disney.disneyplus-prod",
        ] {
            assert!(is_valid_app_id(id), "{id}");
        }
    }

    #[test]
    fn rejects_injection_and_junk() {
        for id in [
            "",
            "a b",
            "a\"b",
            "a;b",
            "$(x)",
            "../x",
            "a\nb",
            &"x".repeat(200),
        ] {
            assert!(!is_valid_app_id(id), "{id:?}");
        }
    }
}
