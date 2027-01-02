//! `offpixel-ui`: the Offpixel home screen, drawn on the GPU through the TV's own SDL2.
//!
//! The surface is transparent where nothing is drawn; the moving background plays on the hardware
//! video plane below it (`wall`). The UI therefore only draws while something on it changes and sleeps
//! otherwise, even with 4K video running.
//!
//!   gfx, sdl   drawing          home       tiles, pill, drop-down panel
//!   net        everything async  menu, pages, keyboard   settings
//!   wall       video wallpapers          main       event loop, screensaver, camera view
//!   widgets    clock, date and weather

mod gfx;
mod glass;
mod hand;
mod home;
mod hud;
mod keyboard;
mod lang;
mod menu;
mod net;
mod pages;
mod photo;
mod sdl;
mod setup;
mod shell;
mod source;
mod wall;
mod widgets;

use gfx::{rect, rgb, smooth, Align, Gfx, Image, Spring, Style, Tex, BLACK, H, W, WHITE};
use home::CAMERA;
use lang::{fill, tr};
use net::{encode, Msg, Net};
use offpixel_json::Value;
use pages::State;
use sdl::Rect;
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const APP_ID: &str = "org.webosbrew.offpixel";
const HOMEBREW_CHANNEL: &str = "org.webosbrew.hbchannel";

/// A tile on its way into an app ends at the size of its artwork, so it stays perfectly sharp.
const OPEN_W: f32 = 500.0;
const OPEN_H: f32 = 280.0;
const OPEN_R: f32 = 40.0;
/// An app that has not appeared by then will not.
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);

/// OK held this long opens the context menu or starts moving a row.
const HOLD: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
}

/// What a view asks the app to do.
#[derive(Debug)]
pub enum Request {
    Launch(String),
    Toast(String),
    OpenSettings,
    OpenCamera(String),
    ScreenOff,
    StartSaver,
    Restart,
    /// Look at the user's server again.
    ReadServer,
}

enum Input {
    Down(Key, bool),
    Up(Key),
    Pointer(f32, f32, bool),
}

/// Decode an SDL event. LG's SDL2 puts four extra bytes (the device id) before the key state, so key
/// fields sit at 16/17/20 instead of 12/13/16; mouse events use the stock layout.
fn decode(ev: &[u8; 64]) -> Option<Input> {
    let int = |o: usize| i32::from_ne_bytes(ev[o..o + 4].try_into().unwrap());
    let kind = int(0) as u32;
    match kind {
        0x300 | 0x301 => {
            let key = match int(20) {
                82 => Key::Up,
                81 => Key::Down,
                80 => Key::Left,
                79 => Key::Right,
                40 => Key::Ok,
                41 | 482 => Key::Back,
                _ => return None,
            };
            Some(if kind == 0x300 {
                Input::Down(key, ev[17] != 0)
            } else {
                Input::Up(key)
            })
        }
        0x400 | 0x401 => Some(Input::Pointer(
            int(20) as f32,
            int(24) as f32,
            kind == 0x401,
        )),
        _ => None,
    }
}

struct App {
    /// The folder of the app.
    dir: String,
    /// Only on the first start after an installation on the TV.
    setup: Option<setup::Setup>,
    /// The version of the daemon has been looked at.
    greeted: bool,
    base: String,
    /// Videos and stills for the background.
    wallpapers: String,
    /// Where the last known preferences and apps are kept, so the first frame is right.
    cache: String,
    /// Every app and camera that can have a tile.
    apps: Vec<home::App>,
    icons: Icons,
    /// The video catalogue in use: its address, and a stamp that changes when its content does.
    catalog: (String, String),
    /// The last question about the weather, when it was asked, and when the last answers came.
    weather_question: String,
    offline_since: Option<Instant>,
    weather_asked: Instant,
    weather_known: Instant,
    weather_got: Instant,
    net: Net,
    st: State,
    wall: wall::Wall,
    glass: glass::Glass,
    home: home::Home,
    menu: menu::Menu,
    art: HashMap<String, Tex>,
    clock: String,
    /// In front and the panel is on.
    front: bool,
    /// webOS has given us the foreground. Video loaded before that is suspended at once.
    focused: bool,
    /// We have been in front since we were started.
    arrived: bool,
    raise: bool,
    /// A camera asked for from outside while another app was in front: shown once we have the screen.
    wanted_camera: Option<(String, Instant)>,
    awake: bool,
    saver: bool,
    saver_mix: Spring,
    last_input: Instant,
    pointer: Option<(f32, f32)>,
    hand: hand::Hand,
    caption: Instant,
    held: Option<Instant>,
    opening: Option<Opening>,
    toast: (String, Instant),
    toast_mix: Spring,
    start: Option<Start>,
    ready: bool,
    camera: Option<Camera>,
    /// The remote screen comes the direct way: it hears every key at once, and the pointer.
    direct: bool,
    applied: String,
    dirty: bool,
}

/// The way into an app: its tile glides to the middle while everything else goes dark, and its logo rests
/// there until the app has drawn its first frame. It replaces webOS's spinner.
struct Opening {
    /// Where the tile takes off; without one the screen just goes dark.
    from: Option<Rect>,
    id: String,
    mix: Spring,
    since: Instant,
    /// The background video has been let go.
    released: bool,
}

/// The first seconds after power-on: logo on black, then the home screen, one after the other.
struct Start {
    since: Instant,
    logo: bool,
    leave: Option<Instant>,
    warmed: bool,
}

struct Camera {
    id: String,
    name: String,
    ptz: bool,
    live: bool,
    mix: Spring,
    panned: bool,
}

fn main() {
    let home = std::env::var("HOME").unwrap_or_default();
    if home.ends_with(hud::APP_ID) {
        return hud::run(&home);
    }
    // SAM politely kills background apps. The home screen has to survive that: the daemon would bring it
    // straight back, in a loop. SIGKILL still works.
    unsafe {
        sdl::signal(15, 1);
        sdl::signal(1, 1);
    }
    // webOS discards our stderr; leave a trace where it can be found.
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write("/tmp/offpixel-ui.crash", info.to_string());
    }));
    let dir = std::env::var("HOME")
        .unwrap_or_else(|_| format!("/media/developer/apps/usr/palm/applications/{APP_ID}"));
    let base = format!("{dir}/assets");
    let gfx = match Gfx::open(&base) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("cannot open the screen: {e}");
            std::process::exit(1);
        }
    };
    let (net, inbox) = Net::start();
    let mut app = App::new(base, &dir, net, &gfx);
    let mut last = Instant::now();
    let mut busy = true;
    loop {
        let mut event = [0u64; 8];
        let ptr = event.as_mut_ptr().cast();
        // Asleep unless something moves; the timeout only serves clocks and timers.
        let mut got = if busy {
            unsafe { sdl::SDL_PollEvent(ptr) != 0 }
        } else {
            let nap = if app.glass.fades() { 90 } else { 200 };
            unsafe { sdl::SDL_WaitEventTimeout(ptr, nap) != 0 }
        };
        while got {
            let bytes: [u8; 64] = unsafe { std::mem::transmute(event) };
            if let Some(input) = decode(&bytes) {
                app.remote(input);
            }
            got = unsafe { sdl::SDL_PollEvent(ptr) != 0 };
        }
        while let Ok(msg) = inbox.try_recv() {
            app.message(msg, &gfx);
        }
        // After a sleep, start animations from now rather than jumping ahead.
        let dt = if busy {
            last.elapsed().as_secs_f32().min(0.05)
        } else {
            1.0 / 60.0
        };
        let passed = last.elapsed().as_secs_f32().min(0.25);
        last = Instant::now();
        busy = app.step(dt);
        app.dirty |= app.step_glass(passed);
        if app.front && (busy || std::mem::take(&mut app.dirty)) {
            gfx.begin();
            app.draw(&gfx);
            gfx.present();
        } else if busy {
            std::thread::sleep(Duration::from_millis(16));
        }
    }
}

impl App {
    fn new(base: String, dir: &str, net: Net, gfx: &Gfx) -> App {
        let cache = format!("{dir}/cache.json");
        let mut st = State::default();
        if let Some(cache) = std::fs::read_to_string(&cache)
            .ok()
            .and_then(|s| offpixel_json::parse(&s).ok())
        {
            if let Some(Value::Obj(prefs)) = cache.get("prefs") {
                st.prefs.extend(prefs.clone());
            }
            for path in ["/apps", "/cameras"] {
                if let Some(reply) = cache.get(path) {
                    st.replies.insert(path.into(), reply.clone());
                }
            }
        }
        lang::choose(&st.pref("language", "auto"));
        let start_logo = st.pref("startLogo", "offpixel");
        let (own, ours) = (format!("{base}/start.png"), format!("{base}/logo.png"));
        let custom = start_logo == "own";
        net.picture("art:start", move || {
            let own = custom.then(|| Image::load(&own)).flatten();
            own.map(|i| i.fit(720, 405)).or_else(|| Image::load(&ours))
        });
        for path in [
            "/prefs", "/inputs", "/status", "/system", "/apps", "/cameras",
        ] {
            net.need(path);
        }
        let now = Instant::now();
        let setup = setup::Setup::needed(dir, &net);
        let mut app = App {
            dir: dir.into(),
            greeted: false,
            glass: glass::Glass::new(net.clone()),
            wall: wall::Wall::new(net.clone(), &format!("{dir}/wallpapers"), &gfx.window),
            home: home::Home::new(net.clone()),
            menu: menu::Menu::new(net.clone()),
            start: setup.is_none().then(|| Start {
                since: now,
                logo: start_logo != "off",
                leave: None,
                warmed: false,
            }),
            setup,
            base,
            cache,
            apps: Vec::new(),
            icons: Icons::new(format!("{dir}/icons")),
            catalog: ("-".into(), String::new()),
            weather_question: String::new(),
            offline_since: None,
            weather_asked: Instant::now(),
            weather_known: Instant::now(),
            weather_got: Instant::now(),
            wallpapers: format!("{dir}/wallpapers"),
            net,
            st,
            art: HashMap::new(),
            clock: String::new(),
            front: true,
            focused: false,
            arrived: false,
            raise: false,
            wanted_camera: None,
            awake: true,
            saver: false,
            saver_mix: Spring::default(),
            last_input: now,
            pointer: None,
            hand: hand::Hand::default(),
            caption: now,
            held: None,
            opening: None,
            toast: (String::new(), now),
            toast_mix: Spring::default(),
            ready: false,
            camera: None,
            direct: false,
            applied: String::new(),
            dirty: true,
        };
        app.load_apps();
        app.apply_prefs();
        app
    }

    /// Take over the apps and cameras the service knows, and fetch the pictures of new ones.
    fn load_apps(&mut self) {
        let list = |path: &str, key: &str| {
            let reply = self.st.replies.get(path);
            reply
                .and_then(|r| r.get(key))
                .cloned()
                .unwrap_or(Value::Null)
        };
        let apps = home::apps(
            &list("/apps", "apps"),
            &list("/cameras", "cameras"),
            self.st.screen().as_deref(),
        );
        if apps == self.apps {
            return;
        }
        // With videos the start waits for the first picture, without them only for the apps.
        self.ready |= self.st.pref("catalog", "").is_empty() && self.own_catalog().is_none();
        for app in apps.iter().filter(|a| !self.apps.contains(a)) {
            self.load_art(app);
        }
        self.apps = apps;
        self.applied.clear();
        self.apply_prefs();
    }

    /// Pictures for the three states of a tile: at rest, on its way into the app, and its logo alone.
    /// `tiles/<id>.png` and `tiles/<id>-logo.png` win over the icon the app brought along.
    fn load_art(&self, app: &home::App) {
        // Prepared at the size of the focused tile, so it is sharp when it matters.
        let k = 1.0 + home::LIFT;
        let grid = self.home.look.grid;
        let small = ((grid.w * k) as i32, (grid.h * k) as i32);
        let large = (OPEN_W as i32, OPEN_H as i32);
        let own = format!("{}/tiles/{}", self.base, app.id.replace(':', "-"));
        let ground = Some(rgb(app.tint));
        for (kind, file, size, radius, ground) in [
            ("", ".png", small, home::TILE_R * k * grid.w / 250.0, ground),
            ("open:", ".png", large, OPEN_R, ground),
            ("logo:", "-logo.png", large, 1.0, None),
        ] {
            let own = format!("{own}{file}");
            let (id, icons, has_icon) = (app.id.clone(), self.icons.clone(), !app.icon.is_empty());
            // The computer behind a remote screen may bring its own.
            let sent = (app.id == home::screen_tile()).then(|| {
                let what = if kind == "logo:" {
                    "/logo.png"
                } else {
                    "/tile.png"
                };
                net::screen_url(&self.st.pref("remoteScreen", ""), what)
            });
            self.net.picture(&format!("art:{kind}{}", app.id), move || {
                let sent = || Image::decode(&net::fetch(&sent?)?);
                let img = match Image::load(&own).or_else(sent) {
                    Some(i) if kind.is_empty() => i.shrink(size.0, size.1).lit(),
                    Some(i) => i.shrink(size.0, size.1),
                    // Without an icon the name stands on the tile, as text.
                    None if !has_icon => return None,
                    None => Image::tile(icons.get(&id)?, ground, size.0, size.1),
                };
                Some(if kind.is_empty() {
                    img.continuous(radius)
                } else {
                    img.round(radius)
                })
            });
        }
    }

    // ---- input ------------------------------------------------------------------------------------

    /// Everything the remote does arrives here.
    fn remote(&mut self, input: Input) {
        let pointed = self.hand.points();
        let turn = self.hand.turn(&input, Instant::now());
        if self.hand.points() != pointed {
            unsafe { sdl::SDL_webOSCursorVisibility(!pointed as i32) };
        }
        match turn {
            hand::Turn::Take => self.input(input),
            hand::Turn::Ignore => {}
            hand::Turn::Ok => {
                self.input(Input::Down(Key::Ok, false));
                self.input(Input::Up(Key::Ok));
            }
        }
    }

    fn input(&mut self, input: Input) {
        self.last_input = Instant::now();
        self.dirty = true;
        if let Some(setup) = &mut self.setup {
            let next = match input {
                Input::Down(key, false) => setup.key(key),
                Input::Pointer(x, y, click) => setup.pointer(x, y, click),
                _ => setup::Next::Stay,
            };
            match next {
                setup::Next::Stay => {}
                setup::Next::Leave => std::process::exit(0),
                setup::Next::Store => self.serve(Some(Request::Launch(HOMEBREW_CHANNEL.into()))),
            }
            self.end_setup();
            return;
        }
        if self.saver {
            let wake = match input {
                Input::Down(_, repeat) => !repeat,
                Input::Up(_) => false,
                // The remote's gyroscope trembles; only a real movement counts.
                Input::Pointer(x, y, click) => {
                    let (px, py) = *self.pointer.get_or_insert((x, y));
                    click || (x - px).hypot(y - py) > 12.0
                }
            };
            if wake {
                self.stop_saver();
            }
            return;
        }
        if self.opening.is_some() && self.camera.is_none() {
            // On the way into an app; only Back still counts.
            if matches!(input, Input::Down(Key::Back, _)) {
                self.abandon_opening();
            }
            return;
        }
        let request = match input {
            Input::Pointer(x, y, click) if self.camera.is_none() => {
                if self.menu.is_open() {
                    self.menu.pointer(x, y, click, &mut self.st)
                } else {
                    self.home.pointer(x, y, click, &mut self.st)
                }
            }
            Input::Pointer(x, y, click) => {
                if self.direct {
                    let what = if click { "click" } else { "point" };
                    self.net.daemon(&format!("video tell {what} {x:.0} {y:.0}"));
                }
                None
            }
            Input::Down(key, repeat) if self.camera.is_some() => {
                self.camera_key(key, repeat);
                None
            }
            Input::Down(Key::Ok, true) => None,
            Input::Down(Key::Ok, false) if self.wants_hold() => {
                self.held = Some(Instant::now());
                self.home.set_pressed(true);
                None
            }
            Input::Down(key, _) => self.key(key),
            Input::Up(Key::Ok) if self.held.take().is_some() => {
                self.home.set_pressed(false);
                self.key(Key::Ok)
            }
            Input::Up(_) => {
                if let Some(c) = &mut self.camera {
                    if std::mem::take(&mut c.panned) {
                        self.net.get(&format!("/cameras/stop?id={}", encode(&c.id)));
                    }
                }
                None
            }
        };
        self.serve(request);
        self.apply_prefs();
    }

    fn end_setup(&mut self) {
        self.setup.take_if(|s| s.is_done());
    }

    fn wants_hold(&self) -> bool {
        if self.menu.is_open() {
            self.menu.wants_hold()
        } else {
            self.home.wants_hold()
        }
    }

    fn key(&mut self, key: Key) -> Option<Request> {
        if self.menu.is_open() {
            self.menu.key(key, &mut self.st)
        } else {
            self.home.key(key, &mut self.st)
        }
    }

    fn serve(&mut self, request: Option<Request>) {
        match request {
            None => {}
            Some(Request::Launch(id)) => {
                self.net.daemon(&format!("launch {id}"));
                self.begin_opening(&id);
            }
            Some(Request::Toast(text)) => {
                self.toast = (tr(&text).into(), Instant::now());
                self.toast_mix.to = 1.0;
            }
            Some(Request::OpenSettings) => self.menu.open(&mut self.st),
            Some(Request::OpenCamera(id)) => self.open_camera(id),
            Some(Request::ScreenOff) => self.net.daemon("screenoff"),
            Some(Request::StartSaver) => self.start_saver(),
            // The daemon sees the stock home come forward and starts us again.
            Some(Request::Restart) => std::process::exit(0),
            Some(Request::ReadServer) => {
                self.catalog = ("-".into(), String::new());
                self.applied.clear();
                self.apply_prefs();
            }
        }
    }

    fn begin_opening(&mut self, id: &str) {
        let mut mix = Spring::default();
        mix.to = 1.0;
        self.opening = Some(Opening {
            from: self.home.tile_rect(id).filter(|_| !self.menu.is_open()),
            id: id.into(),
            mix,
            since: Instant::now(),
            released: false,
        });
    }

    /// Give up on an app that was asked for and show the home screen again.
    fn cancel_opening(&mut self) {
        if self.opening.take().is_some() {
            self.regain();
        }
    }

    /// The user changed their mind on the way: stop the app too, or it would still come up.
    fn abandon_opening(&mut self) {
        if let Some(o) = self.opening.as_ref().filter(|_| self.camera.is_none()) {
            self.net.get(&format!("/app/close?id={}&quiet=1", o.id));
        }
        self.cancel_opening();
    }

    // ---- messages ---------------------------------------------------------------------------------

    fn message(&mut self, msg: Msg, gfx: &Gfx) {
        match msg {
            Msg::Reply(path, reply) => {
                if path == "/prefs" {
                    if let Some(Value::Obj(m)) = &reply {
                        self.st.prefs.extend(m.clone());
                        self.apply_prefs();
                        self.look_for_screen();
                    }
                } else if let Some(r) = reply.as_ref().filter(|r| r.get("error").is_none()) {
                    // `pending` replies echo the request; ours is already on screen.
                    if !path.starts_with("/set?") {
                        self.st.replies.insert(path.clone(), r.clone());
                    }
                }
                if matches!(path.as_str(), "/apps" | "/cameras") {
                    self.load_apps();
                } else if path.starts_with("/cameras/open?") {
                    self.play_camera(reply.as_ref());
                } else if path == "screen:/open" {
                    if self.shows_screen() {
                        self.play_screen(reply.as_ref());
                    }
                } else if path.starts_with("screen:/key") {
                    let over = reply.as_ref().is_none_or(|r| r.get("closed").is_some());
                    if over && self.shows_screen() {
                        self.close_camera();
                    }
                } else if path == "screen:/" {
                    let tile = |a: &&home::App| a.id == home::screen_tile();
                    let known = self.apps.iter().find(tile).cloned();
                    self.load_apps();
                    // It may not have been there when the tile was made.
                    if let Some(app) = known.filter(|a| !self.art.contains_key(&a.id)) {
                        if reply.is_some() {
                            self.load_art(&app);
                        }
                    }
                } else if path.starts_with("/cameras/") {
                    self.net.get("/cameras");
                }
                let request = self.menu.reply(&path, reply.as_ref(), &mut self.st);
                self.serve(request);
                self.dirty = true;
            }
            Msg::Event(e) => self.event(&e),
            Msg::Daemon(line) => {
                self.daemon(&line);
                if std::mem::take(&mut self.raise) {
                    gfx.raise();
                }
            }
            Msg::Setup(said) => {
                if let Some(setup) = &mut self.setup {
                    setup.result(&said);
                    self.end_setup();
                }
                self.dirty = true;
            }
            Msg::Picture(key, img) => {
                match key.split_once(':') {
                    Some(("still", id)) => {
                        self.wall.picture(gfx, id, img);
                        self.ready = true;
                    }
                    Some(("glass", _)) => {
                        self.net.daemon("glass read");
                        self.glass.answered();
                        // The clip may have changed meanwhile; then its still knows better.
                        if let Some(img) = img.filter(|_| self.wall.plays()) {
                            self.glass.show(gfx.upload(&img));
                        }
                    }
                    Some((_, id)) => {
                        if let Some(img) = img {
                            self.art.insert(id.into(), gfx.upload(&img));
                        }
                    }
                    None => {}
                }
                self.dirty = true;
            }
            Msg::Source(source) => {
                self.st.source = source;
                self.menu.refresh(&self.st);
                self.dirty = true;
            }
            Msg::Catalog(v, url, live) => {
                let known = self.wall.clips().len();
                self.wall.set_catalog(&v, &url);
                self.applied.clear();
                self.apply_prefs();
                if !live || self.wall.clips().len() != known {
                    for c in self.wall.clips() {
                        let path = format!("{}/{}-thumb.jpg", self.wallpapers, c.id);
                        self.net.picture(&format!("art:{}", c.id), move || {
                            Image::load(&path).map(|i| i.round(40.0))
                        });
                    }
                }
            }
        }
    }

    fn event(&mut self, e: &Value) {
        let text = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("");
        match (text("type"), text("action")) {
            ("settings", _) => {
                self.leave_overlays();
                self.home.focus_pill();
                self.menu.open(&mut self.st);
            }
            ("home", _) => self.leave_overlays(),
            ("inputs", _) => self.net.get("/inputs"),
            ("prefs", _) => self.net.get("/prefs"),
            ("apps", _) => self.net.get("/apps"),
            ("saver", "start") => self.start_saver(),
            ("saver", _) => self.stop_saver(),
            ("camera", "Open") => {
                let id = text("id").to_owned();
                self.leave_overlays();
                self.open_camera(id);
            }
            ("camera", _) => self.close_camera(),
            ("toast", _) => self.serve(Some(Request::Toast(text("text").into()))),
            _ => {}
        }
        self.last_input = Instant::now();
        self.dirty = true;
    }

    fn leave_overlays(&mut self) {
        self.stop_saver();
        self.abandon_opening();
        self.close_camera();
        if self.menu.is_open() {
            self.menu.close();
        }
        self.home.reset();
    }

    fn daemon(&mut self, line: &str) {
        let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
        if what != "connected" && !std::mem::replace(&mut self.greeted, true) {
            // The version comes first; a daemon older than 0.9.0 does not say it.
            if (what, rest) != ("version", env!("CARGO_PKG_VERSION")) {
                setup::renew(&self.dir, &self.net);
            }
        }
        match what {
            "home" => {
                if self.focused {
                    self.leave_overlays();
                    self.last_input = Instant::now();
                    self.dirty = true;
                }
                self.raise = !self.focused;
            }
            "camera" if rest.is_empty() => {
                self.wanted_camera = None;
                self.close_camera();
                self.dirty = true;
            }
            "camera" if !self.focused => {
                self.wanted_camera = Some((rest.into(), Instant::now()));
                self.raise = true;
            }
            "camera" => {
                if self.camera.as_ref().is_none_or(|c| c.id != rest) {
                    self.leave_overlays();
                    self.open_camera(rest.into());
                }
                self.last_input = Instant::now();
                self.dirty = true;
            }
            "fg" => {
                let front = rest == APP_ID;
                let away = !matches!(rest, "" | "com.webos.app.home") && !front;
                if away || front && !self.focused {
                    // The app has taken over, or we are back from it.
                    self.opening = None;
                }
                if front && !self.focused {
                    self.leave_overlays();
                    self.last_input = Instant::now();
                    // The pointer comes back wherever it was; that must not choose an app.
                    self.hand.rest(Instant::now());
                    self.net.get("/inputs");
                    if self.st.screen().is_some() && !self.art.contains_key(&home::screen_tile()) {
                        self.ask_screen("/");
                    }
                }
                // Nothing or the stock home in front is a stopover on the way to us. Keep drawing then:
                // webOS only brings a window forward once it has content. For the same reason a program that was
                // started while an app is in front has to draw until it has arrived, or it never would.
                self.focused = front;
                self.arrived |= front;
                if front {
                    if let Some((id, asked)) = self.wanted_camera.take() {
                        if asked.elapsed() < Duration::from_secs(10) {
                            self.open_camera(id);
                        }
                    }
                }
                self.front = !self.arrived || !away;
                // Come forward ourselves; a launch would restart us.
                self.raise |= rest == "com.webos.app.home";
                self.regain();
            }
            "net" => {
                self.offline_since = (rest == "off").then(Instant::now);
                if rest == "on" {
                    // Do not wait for the next turn with what was missed.
                    self.weather_question.clear();
                }
            }
            "early" => {
                self.st.early = Some(rest == "on");
                self.menu.refresh(&self.st);
                self.dirty = true;
            }
            "voice" => {
                pages::Voice::read(&mut self.st, rest);
                self.menu.refresh(&self.st);
                self.dirty = true;
            }
            "glass" if rest.is_empty() => {}
            "glass" => {
                let path = rest.to_owned();
                let load = move || Image::load(&path).map(|i| i.frost());
                self.net.picture("glass:video", load);
            }
            "places" => {
                self.st.places = pages::Places::read(rest);
                self.menu.refresh(&self.st);
                self.dirty = true;
            }
            "weather" => {
                self.weather_known = Instant::now();
                match rest.strip_prefix("error ") {
                    Some(why) => {
                        self.st.weather_error = why.into();
                        // Yesterday's weather is worse than none.
                        if self.weather_got.elapsed() > WEATHER_STALE {
                            self.st.weather = None;
                        }
                    }
                    None => {
                        self.st.weather_error.clear();
                        self.weather_got = Instant::now();
                        self.st.weather = offpixel_json::parse(rest)
                            .ok()
                            .and_then(|v| widgets::Weather::read(&v));
                    }
                }
                self.menu.refresh(&self.st);
                self.dirty = true;
            }
            "update" => match rest.split_once(' ') {
                Some((what @ ("done" | "failed"), version)) => {
                    let text = if what == "done" {
                        "Offpixel was updated to version {}"
                    } else {
                        "Version {} did not start. The previous version was restored."
                    };
                    self.serve(Some(Request::Toast(fill(text, &[version]))));
                }
                _ => {
                    if let Some(update) = pages::Update::read(rest) {
                        self.st.update = update;
                        self.menu.refresh(&self.st);
                        self.dirty = true;
                    }
                }
            },
            "power" => {
                self.awake = rest == "Active";
                self.last_input = Instant::now();
                self.regain();
            }
            "video" => match &mut self.camera {
                Some(c) => {
                    match rest.split(' ').next() {
                        Some("ready") => self.net.daemon("video play"),
                        Some("time") if !c.live => self.camera_lives(),
                        Some("error") if rest == "error direct" => {
                            self.direct = false;
                            let reply = self.st.replies.get("screen:/open").cloned();
                            self.play_camera(reply.as_ref());
                        }
                        // It has said goodbye.
                        Some("end") if self.direct => self.close_camera(),
                        Some("error" | "end") => self.camera_failed(),
                        _ => return,
                    }
                    self.dirty = true;
                }
                None => self.wall.video(rest),
            },
            "connected" => {
                // A restarted daemon knows nothing of our clip.
                self.wall.allow(false);
                self.regain();
                // Whatever was asked before went nowhere.
                self.weather_question.clear();
            }
            _ => {}
        }
    }

    fn regain(&mut self) {
        self.wall
            .allow(self.focused && self.awake && self.camera.is_none());
        self.dirty = true;
    }

    /// Bring everything that depends on preferences in line; cheap when nothing changed.
    fn apply_prefs(&mut self) {
        let prefs = Value::Obj(
            self.st
                .prefs
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        let text = json(&prefs);
        if text == self.applied {
            return;
        }
        // A server of the user's own, or what is stored on the TV.
        let server = self.st.pref("catalog", "");
        let own = || self.own_catalog().unwrap_or_default();
        let catalog = (
            if server.is_empty() {
                own()
            } else {
                server.clone()
            },
            self.st.pref("wallpapers", ""),
        );
        if catalog != self.catalog {
            self.catalog = catalog;
            self.net.catalog(
                format!("{}/catalog.json", self.wallpapers),
                Some(server).filter(|c| !c.is_empty()),
            );
        }
        lang::choose(&self.st.pref("language", "auto"));
        let look = home::Look::read(&self.st);
        if look != self.home.look {
            let resized = look.grid != self.home.look.grid;
            self.home.look = look;
            if resized {
                for app in &self.apps {
                    self.load_art(app);
                }
            }
        }
        let shuffle = self.st.flag("shuffle", false);
        self.wall.arrange(
            &self.st.list("screensaverOrder"),
            &self.st.list("aerialsOff"),
            shuffle,
        );
        self.st.clips = self.wall.clips().to_vec();
        let hidden: Vec<String> = self
            .apps
            .iter()
            .map(|a| a.id.clone())
            .filter(|id| !self.st.has_tile(id))
            .collect();
        self.home
            .arrange(&self.apps, &self.st.list("tileOrder"), &hidden);
        self.wall
            .set_rate(self.st.pref("speed", "1").parse().unwrap_or(1.0));
        if self.st.flag("liveWallpaper", true) || self.saver {
            self.wall.start();
        } else if self.wall.is_on() {
            self.wall.stop();
        }
        self.remember(&text);
        self.applied = text;
        self.dirty = true;
    }

    /// Address of the videos stored on the TV, if there are any.
    fn own_catalog(&self) -> Option<String> {
        let path = format!("{}/catalog.json", self.wallpapers);
        std::path::Path::new(&path)
            .exists()
            .then(|| format!("file://{path}"))
    }

    fn remember(&self, prefs: &str) {
        let list = |path: &str, key: &str, fields: &[&str]| {
            let Some(Value::Arr(all)) = self.st.replies.get(path).and_then(|r| r.get(key)) else {
                return Value::Null;
            };
            let pick = |v: &Value| {
                let kept = fields
                    .iter()
                    .filter_map(|f| Some(((*f).to_owned(), v.get(f)?.clone())));
                Value::Obj(kept.collect())
            };
            Value::Obj([(key.to_owned(), Value::Arr(all.iter().map(pick).collect()))].into())
        };
        let apps = list(
            "/apps",
            "apps",
            &["id", "title", "icon", "color", "optional"],
        );
        // Never the address: it may hold a password.
        let cameras = list("/cameras", "cameras", &["id", "name", "ptz", "warm"]);
        let text = format!(
            "{{\"prefs\":{prefs},\"/apps\":{},\"/cameras\":{}}}",
            json(&apps),
            json(&cameras)
        );
        let _ = std::fs::write(&self.cache, text);
    }

    /// Ask for the weather now and then, but only while somebody wants to see it.
    fn follow_weather(&mut self) {
        let place = self.st.pref("weatherPlace", "");
        let off = self.st.pref("widgetWeather", "off") == "off";
        if off || !self.front || !self.awake || self.offline_since.is_some() {
            return;
        }
        let unit = self.st.pref("weatherUnit", "c");
        let question = format!("weather {unit} {} {}", lang::code(), place.trim());
        let answered = self.weather_known > self.weather_asked;
        let pause = match (answered, self.st.weather_error.is_empty()) {
            (true, true) => Duration::from_secs(30 * 60),
            (true, false) => Duration::from_secs(5 * 60),
            (false, _) => Duration::from_secs(20),
        };
        if question != self.weather_question || self.weather_asked.elapsed() > pause {
            self.net.daemon(&question);
            self.weather_question = question;
            self.weather_asked = Instant::now();
        }
    }

    // ---- screensaver ------------------------------------------------------------------------------

    fn start_saver(&mut self) {
        if self.camera.is_none() && !self.saver {
            self.saver = true;
            self.saver_mix.to = 1.0;
            self.pointer = None;
            self.caption = Instant::now();
            self.wall.start();
        }
    }

    fn stop_saver(&mut self) {
        if std::mem::take(&mut self.saver) {
            self.saver_mix.to = 0.0;
            if !self.st.flag("liveWallpaper", true) {
                self.wall.stop();
            }
        }
    }

    // ---- camera -----------------------------------------------------------------------------------

    fn open_camera(&mut self, id: String) {
        let Some(info) = self.st.camera(&id) else {
            return;
        };
        self.begin_opening(&format!("{CAMERA}{id}"));
        self.wall.allow(false);
        // The service may have to connect first and answers once the stream is there.
        if id == home::SCREEN {
            self.ask_screen("/open");
        } else {
            self.net.get(&format!("/cameras/open?id={}", encode(&id)));
        }
        let mut mix = Spring::default();
        mix.to = 1.0;
        self.camera = Some(Camera {
            id,
            name: info.name,
            ptz: info.ptz,
            live: false,
            mix,
            panned: false,
        });
    }

    fn play_camera(&mut self, reply: Option<&Value>) {
        if self.camera.is_none() {
            return;
        }
        match reply.and_then(|r| r.get("stream")?.as_str()) {
            Some(url) => self
                .net
                .daemon(&format!("video live {url} {}", self.wall.window())),
            None => self.camera_failed(),
        }
    }

    fn camera_lives(&mut self) {
        if let Some(c) = &mut self.camera {
            c.live = true;
            if let Some(o) = &mut self.opening {
                o.mix.to = 0.0;
            }
        }
    }

    /// Decoded by ourselves if both sides can, otherwise played like a camera.
    fn play_screen(&mut self, reply: Option<&Value>) {
        let able = reply.filter(|r| r.get("direct").and_then(Value::as_bool) == Some(true));
        match able.and_then(|r| r.get("stream")?.as_str()) {
            Some(url) => {
                self.direct = true;
                let window = self.wall.window();
                self.net.daemon(&format!("video direct {url} {window}"));
            }
            None => self.play_camera(reply),
        }
    }

    fn camera_failed(&mut self) {
        let screen = self.shows_screen();
        self.close_camera();
        let what = if screen {
            "Remote Screen Not Available"
        } else {
            "Camera Not Available"
        };
        self.serve(Some(Request::Toast(what.into())));
    }

    fn close_camera(&mut self) {
        if let Some(c) = self.camera.take() {
            self.opening = None;
            self.direct = false;
            self.net.daemon("video stop");
            if c.id == home::SCREEN {
                self.ask_screen("/close");
            } else {
                self.net
                    .get(&format!("/cameras/close?id={}", encode(&c.id)));
            }
            self.regain();
        }
    }

    fn shows_screen(&self) -> bool {
        self.camera.as_ref().is_some_and(|c| c.id == home::SCREEN)
    }

    fn ask_screen(&self, path: &str) {
        self.net.screen(&self.st.pref("remoteScreen", ""), path);
    }

    /// Ask for the name on its tile. The address may have changed.
    fn look_for_screen(&mut self) {
        // Not before the apps are known, or the screen would be the only tile for a moment.
        if self.st.replies.contains_key("/apps") {
            self.load_apps();
        }
        if self.st.screen().is_some() {
            self.ask_screen("/");
        }
    }

    fn camera_key(&mut self, key: Key, repeat: bool) {
        if self.shows_screen() {
            let name = match key {
                // Before there is a picture nobody there needs to know.
                Key::Back if self.camera.as_ref().is_some_and(|c| !c.live) => {
                    return self.close_camera();
                }
                Key::Back => "back",
                Key::Ok => "ok",
                Key::Up => "up",
                Key::Down => "down",
                Key::Left => "left",
                Key::Right => "right",
            };
            if !repeat || !matches!(key, Key::Ok | Key::Back) {
                if self.direct {
                    self.net.daemon(&format!("video tell key {name}"));
                } else {
                    self.ask_screen(&format!("/key?k={name}"));
                }
            }
            return;
        }
        let Some(c) = &mut self.camera else { return };
        let (x, y) = match key {
            Key::Back => return self.close_camera(),
            _ if !c.ptz => return,
            Key::Left => ("-0.5", "0"),
            Key::Right => ("0.5", "0"),
            Key::Up => ("0", "0.5"),
            Key::Down => ("0", "-0.5"),
            Key::Ok => {
                if !repeat {
                    self.net.get(&format!("/cameras/home?id={}", encode(&c.id)));
                }
                return;
            }
        };
        if !repeat {
            c.panned = true;
            self.net
                .get(&format!("/cameras/move?id={}&x={x}&y={y}", encode(&c.id)));
        }
    }

    // ---- frame ------------------------------------------------------------------------------------

    /// The glass has a pace of its own, much slower than everything else.
    fn step_glass(&mut self, passed: f32) -> bool {
        let seen = self.front && self.focused && self.awake && !self.saver;
        let bare = self.camera.is_none() && self.menu.shown.x < 0.5;
        let live = seen && bare && self.wall.plays() && self.home.blurs();
        self.glass.step(passed, live)
    }

    /// Advance everything by `dt`. True while the picture changes.
    fn step(&mut self, dt: f32) -> bool {
        let now = local_clock();
        if now != self.clock {
            self.clock = now;
            self.dirty = true;
        }
        if self.held.is_some_and(|t| t.elapsed() >= HOLD) {
            self.held = None;
            self.home.set_pressed(false);
            let request = if self.menu.is_open() {
                self.menu.hold()
            } else {
                self.home.hold()
            };
            self.serve(request);
        }
        self.follow_weather();
        // Short gaps are normal, for example after waking up.
        let offline = self
            .offline_since
            .is_some_and(|t| t.elapsed() > OFFLINE_AFTER);
        if offline != self.st.offline {
            self.st.offline = offline;
            self.dirty = true;
        }
        let minutes: f32 = self.st.pref("saverMinutes", "5").parse().unwrap_or(5.0);
        let idle = self.last_input.elapsed().as_secs_f32() >= minutes * 60.0;
        if idle && self.setup.is_none() && self.front && self.awake && self.st.flag("saver", true) {
            self.start_saver();
        }
        if self.toast_mix.to > 0.0 && self.toast.1.elapsed() > Duration::from_millis(2600) {
            self.toast_mix.to = 0.0;
        }
        let mut moving = false;
        if let Some(o) = &mut self.opening {
            moving = o.mix.step(dt, 0.5);
            let away = o.mix.to > 0.5;
            if away && o.mix.x > 0.97 && !o.released {
                // The screen is dark now: hand the decoder over without anyone seeing the video stop.
                o.released = true;
                if self.camera.is_none() {
                    self.wall.allow(false);
                }
            }
            if !away && !moving {
                self.opening = None;
            } else if self.camera.is_none() && o.since.elapsed() > OPEN_TIMEOUT {
                let name = self.apps.iter().find(|a| a.id == o.id);
                let name = name.map_or(tr("The app"), |a| &a.name);
                let text = fill("{} cannot be opened right now", &[name]);
                self.cancel_opening();
                self.serve(Some(Request::Toast(text)));
            }
        }

        self.wall.step(dt);
        if std::mem::take(&mut self.wall.changed) {
            self.caption = Instant::now();
            self.dirty = true;
            if let Some(frost) = self.wall.frost.take() {
                self.glass.show(frost);
            }
        }
        let mut busy = moving | self.wall.animating();
        busy |= self.saver_mix.step(dt, if self.saver { 1.1 } else { 0.45 });
        busy |= self.toast_mix.step(dt, 0.3);
        busy |= self.home.step(dt, &self.st);
        busy |= self.menu.step(dt, &mut self.st);
        busy |= self.saver && self.caption.elapsed() < Duration::from_secs(9);
        busy |= self.camera.as_mut().is_some_and(|c| c.mix.step(dt, 0.4));
        if let Some(s) = &mut self.start {
            busy = true;
            self.ready |= s.since.elapsed() > Duration::from_secs(4);
            let rest = if s.logo { 1.3 } else { 0.0 };
            if s.leave.is_none() && self.ready && s.since.elapsed().as_secs_f32() > rest {
                s.leave = Some(Instant::now());
            }
            if s.leave
                .is_some_and(|t| t.elapsed().as_secs_f32() > START_OUT)
            {
                self.start = None;
            }
        }
        busy
    }

    fn draw(&mut self, g: &Gfx) {
        if let Some(setup) = &self.setup {
            return setup.draw(g, self.art.get("start"));
        }
        let gliding = self.opening.as_ref().filter(|o| o.from.is_some());
        self.home.away = gliding.map(|o| o.id.clone());
        let saver = smooth(self.saver_mix.x);
        if let Some(c) = &self.camera {
            if !c.live {
                g.fill(rect(0.0, 0.0, W, H), BLACK.a(c.mix.x));
            }
            self.draw_opening(g);
            if !c.live {
                return;
            }
            if c.id == home::SCREEN {
                return self.draw_toast(g);
            }
            g.fade_down(rect(0.0, H - 200.0, W, 200.0), BLACK.a(0.55));
            g.text(Style::Headline, 80.0, H - 78.0, Align::Left, &c.name, WHITE);
            g.text(
                Style::Headline,
                W - 80.0,
                H - 78.0,
                Align::Right,
                &self.clock,
                WHITE,
            );
            self.draw_toast(g);
            return;
        }
        if self.wall.is_on() {
            self.wall.draw(g);
        } else {
            self.home.draw_glow(g);
        }
        let menu = self.menu.shown.x;
        g.faded(1.0 - saver, || {
            if menu < 0.998 {
                let behind = if self.wall.is_on() {
                    self.glass.layers()
                } else {
                    Vec::new()
                };
                self.home.draw(g, &self.st, &self.art, &self.clock, &behind);
            }
            // Settings arrive slightly enlarged and settle, as on tvOS.
            let scale = 1.0 + 0.04 * (1.0 - menu);
            g.group(menu, (scale, scale), (W / 2.0, H / 2.0), || {
                let backdrop = self.wall.backdrop.as_ref();
                self.menu
                    .draw(g, &self.st, backdrop, &self.art, &self.clock);
            });
            self.draw_toast(g);
        });
        if saver > 0.0 {
            self.draw_saver(g, saver);
        }
        self.draw_opening(g);
        if let Some(s) = &mut self.start {
            if !std::mem::replace(&mut s.warmed, true) {
                self.home.warm(g, &self.st);
            }
            let (t, out) = (
                s.since.elapsed().as_secs_f32(),
                s.leave.map_or(0.0, |l| l.elapsed().as_secs_f32()),
            );
            g.fill(
                rect(0.0, 0.0, W, H),
                BLACK.a(1.0 - smooth((out - 0.3) / 0.7)),
            );
            if s.logo {
                let alpha = smooth(t / 0.45) * (1.0 - smooth(out / 0.35));
                if let Some(logo) = self.art.get("start") {
                    let (w, h) = (logo.w, logo.h);
                    let centre = rect((W - w) / 2.0, (H - h) / 2.0, w, h);
                    g.image(logo, centre, alpha);
                }
            }
        }
    }

    fn draw_opening(&self, g: &Gfx) {
        let Some(o) = &self.opening else { return };
        let t = o.mix.x;
        // The camera brings its own dark ground and picture.
        if self.camera.is_none() {
            g.fill(rect(0.0, 0.0, W, H), BLACK.a(smooth(t * 1.1)));
        }
        let (Some(from), Some(art)) = (o.from, self.art.get(&format!("open:{}", o.id))) else {
            return;
        };
        let to = rect((W - OPEN_W) / 2.0, (H - OPEN_H) / 2.0, OPEN_W, OPEN_H);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        // Leaving for the live picture, the tile stays where it is and just fades.
        let leaving = o.mix.to < 0.5;
        let r = if leaving {
            to
        } else {
            rect(
                mix(from.x, to.x),
                mix(from.y, to.y),
                mix(from.w, to.w),
                mix(from.h, to.h),
            )
        };
        let frame = r.grow(r.w / (art.w - 2.0));
        // On its way the tile sheds its background; what waits for the app is the logo alone.
        match self.art.get(&format!("logo:{}", o.id)) {
            Some(logo) if !leaving => {
                g.image(art, frame, 1.0 - smooth((t - 0.25) / 0.6));
                g.image(logo, frame, smooth((t - 0.15) / 0.5));
            }
            _ => g.image(art, frame, if leaving { smooth(t) } else { 1.0 }),
        }
    }

    /// Only time and place over the clip. Both rest a few pixels elsewhere on every clip, so nothing
    /// stays in one spot of the OLED panel.
    fn draw_saver(&self, g: &Gfx, mix: f32) {
        if !self.wall.is_on() || self.wall.stands_still() {
            return self.draw_dark_saver(g, mix);
        }
        let n = self
            .wall
            .clip()
            .map_or(0, |c| c.id.len() * 7 + c.name.len() * 3) as f32;
        let (dx, dy) = (n % 23.0, n % 17.0);
        let time = WHITE.a(0.94 * mix);
        g.text_over(
            Style::Title3,
            W - 80.0 - dx,
            92.0 + dy,
            Align::Right,
            &self.clock,
            time,
        );

        let t = self.caption.elapsed().as_secs_f32();
        let shown = smooth((t - 1.0) / 1.0) * smooth((8.5 - t) / 1.2) * mix;
        if let Some(clip) = self.wall.clip().filter(|_| shown > 0.0) {
            let name = WHITE.a(0.94 * shown);
            g.text_over(
                Style::Headline,
                80.0 + dx,
                H - 84.0 - dy,
                Align::Left,
                if source::is_camera_name(&clip.name) {
                    &clip.category
                } else {
                    &clip.name
                },
                name,
            );
        }
    }

    /// Without videos: black, which on this panel is off, and the time somewhere else every minute.
    fn draw_dark_saver(&self, g: &Gfx, mix: f32) {
        g.fill(rect(0.0, 0.0, W, H), BLACK.a(mix));
        let minute = local_time().map_or(0, |t| t.hour * 60 + t.min) as f32;
        let (x, y) = ((minute * 0.618).fract(), (minute * 0.414).fract());
        g.text(
            Style::Title3,
            240.0 + x * (W - 480.0),
            140.0 + y * (H - 280.0),
            Align::Center,
            &self.clock,
            WHITE.a(0.55 * mix),
        );
    }

    fn draw_toast(&self, g: &Gfx) {
        let t = self.toast_mix.x;
        if t > 0.0 {
            let w = g.text_width(Style::Body, &self.toast.0) + 84.0;
            let r = rect((W - w) / 2.0, 64.0 - 30.0 * (1.0 - t), w, 72.0);
            g.faded(t, || {
                g.shadow(r.down(14.0), 36.0, 36, BLACK.a(0.5));
                g.round(r, 36.0, gfx::rgb(0x2a2a2f).a(0.96));
                g.text(
                    Style::Body,
                    W / 2.0,
                    r.mid(),
                    Align::Center,
                    &self.toast.0,
                    WHITE.a(0.95),
                );
            });
        }
    }
}

/// The apps' own icons, kept on disk so they are there at the next start before the service is.
#[derive(Clone)]
struct Icons(std::sync::Arc<(String, std::sync::Mutex<()>)>);

impl Icons {
    fn new(dir: String) -> Icons {
        let _ = std::fs::create_dir_all(&dir);
        Icons(std::sync::Arc::new((dir, std::sync::Mutex::new(()))))
    }

    fn get(&self, id: &str) -> Option<Image> {
        // One at a time: a tile asks for three pictures at once, all made from the same icon.
        let _guard = self.0 .1.lock();
        let path = format!("{}/{id}", self.0 .0);
        if let Some(img) = Image::load(&path) {
            return Some(img);
        }
        for attempt in 0..6 {
            if let Some(bytes) = net::icon(id) {
                std::fs::write(&path, bytes).ok()?;
                return Image::load(&path);
            }
            std::thread::sleep(Duration::from_secs(1 << attempt));
        }
        None
    }
}

/// How long the internet has to be gone before the home screen says so.
const OFFLINE_AFTER: Duration = Duration::from_secs(5);
/// How long the last weather is good for when there is no newer one.
const WEATHER_STALE: Duration = Duration::from_secs(3 * 60 * 60);
/// Logo out, then the home screen in.
const START_OUT: f32 = 1.0;

fn local_time() -> Option<sdl::Tm> {
    unsafe {
        let t = sdl::time(std::ptr::null_mut());
        let mut tm: std::mem::MaybeUninit<sdl::Tm> = std::mem::MaybeUninit::zeroed();
        (!sdl::localtime_r(&t, tm.as_mut_ptr()).is_null()).then(|| tm.assume_init())
    }
}

fn local_clock() -> String {
    local_time().map_or(String::new(), |t| format!("{:02}:{:02}", t.hour, t.min))
}

pub fn utc_offset_minutes() -> i64 {
    #[allow(clippy::unnecessary_cast)] // c_long is 32 bits on the TV
    local_time().map_or(0, |t| t.gmtoff as i64 / 60)
}

/// Serialise a value.
pub fn json(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => n.to_string(),
        Value::Str(s) => net::quote(s),
        Value::Arr(a) => format!("[{}]", a.iter().map(json).collect::<Vec<_>>().join(",")),
        Value::Obj(m) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}:{}", net::quote(k), json(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let text = r#"{"a":[1,"x\"y",true],"b":null}"#;
        assert_eq!(json(&offpixel_json::parse(text).unwrap()), text);
    }

    #[test]
    fn remote_keys_decode_with_lgs_layout() {
        let mut ev = [0u8; 64];
        ev[..4].copy_from_slice(&0x300u32.to_ne_bytes());
        ev[17] = 1;
        ev[20..24].copy_from_slice(&40i32.to_ne_bytes());
        assert!(matches!(decode(&ev), Some(Input::Down(Key::Ok, true))));
    }
}
