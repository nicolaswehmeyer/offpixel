//! The home screen: two shelves of app tiles, the clock pill, the panel that drops out of it, and the
//! context menu of a tile. Measures follow the HIG's six-column tvOS grid (260 pt columns, 40 pt
//! gutters, 80/60 pt safe area).

use crate::gfx::{
    self, rect, rgb, Align, Corner, Gfx, Icon, Spring, Style, Tex, BLACK, H, W, WHITE,
};
use crate::lang::tr;
use crate::menu::{highlight, switch};
use crate::net::Net;
use crate::pages::State;
use crate::sdl::Rect;
use crate::widgets;
use crate::{json, Key, Request};
use offpixel_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Tiles of a row, and the measures that follow from their number. Two rows always end at the same height.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Grid {
    pub cols: usize,
    pub w: f32,
    pub h: f32,
    top: f32,
    pitch: f32,
    pub low: bool,
}

impl Grid {
    /// `low` leaves the picture above to itself and lets the second row only peek in, as tvOS does.
    pub fn new(cols: usize, low: bool) -> Grid {
        let w = ((W - 2.0 * LEFT + GUTTER) / cols as f32 - GUTTER).round();
        let h = (w * 146.0 / 260.0).round();
        let pitch = h + 98.0;
        Grid {
            cols,
            w,
            h,
            top: if low {
                H - 36.0 - pitch
            } else {
                964.0 - h - pitch
            },
            low,
            pitch,
        }
    }

    pub fn slot(&self, i: usize) -> (f32, f32) {
        let (col, row) = (i % self.cols, i / self.cols);
        (
            LEFT + col as f32 * (self.w + GUTTER),
            self.top + row as f32 * self.pitch,
        )
    }
}

/// What the first row stands on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Material {
    None,
    Clear,
    Frosted,
}

/// How the user wants the tiles.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub grid: Grid,
    /// Opacity of a name whose tile does not have the focus, and of one whose tile has.
    pub names: (f32, f32),
    pub glass: Material,
}

/// Weights the lower part a little, so that names stay readable on any picture. Shifted by (x, y).
fn shade(g: &Gfx, x: f32, y: f32, low: bool) {
    let (from, dark) = if low { (640.0, 0.34) } else { (300.0, 0.5) };
    g.fade_down(rect(x, y + from, W, H - from), BLACK.a(dark));
}

/// Dark glass for a list on top of everything else.
fn card(g: &Gfx, r: Rect, radius: f32, behind: &[(&Tex, f32)]) {
    if behind.is_empty() {
        g.round(r, radius, rgb(0x232327).a(0.985));
    } else {
        let dark = |_: f32, _: f32| g.fill(rect(0.0, 0.0, W, H), rgb(0x17171a).a(0.62));
        g.frosted(r, Corner::Round(radius), behind, 0.05, dark);
    }
    g.rim(r, radius, WHITE.a(0.3));
}

impl Look {
    pub fn read(st: &State) -> Look {
        Look {
            grid: Grid::new(
                match st.pref("tileSize", "medium").as_str() {
                    "large" => 5,
                    "small" => 7,
                    _ => 6,
                },
                st.pref("tilePlace", "low") == "low",
            ),
            names: match st.pref("tileNames", "focus").as_str() {
                "always" => (0.72, 1.0),
                "off" => (0.0, 0.0),
                _ => (0.0, 1.0),
            },
            glass: match st.pref("glass", "").as_str() {
                "frosted" => Material::Frosted,
                // Before 0.11.0 there was only a switch.
                "" if !st.flag("shelves", true) => Material::None,
                "off" => Material::None,
                _ => Material::Clear,
            },
        }
    }
}

/// Corners of a tile, for one as wide as those of tvOS.
pub const TILE_R: f32 = 41.0;
/// The glass behind the first row reaches this far beyond its tiles, and its corners take up this much of its sides.
const SHELF: f32 = 39.0;
const SHELF_R: f32 = 94.0;
/// How much a focused tile grows: 250 to 306 pixels on the home screen of tvOS 27.
pub const LIFT: f32 = 0.225;
/// How fast, also as measured there: half of it within 60 ms, all of it after a quarter of a second.
const LIFT_TIME: f32 = 0.23;
const LEFT: f32 = 80.0;
const GUTTER: f32 = 40.0;

/// Whatever a tile opens: an app of the TV or a camera.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    /// Path of the icon the app brought along.
    pub icon: String,
    /// Colour of the tile, and of the glow behind the tiles while no video runs.
    pub tint: u32,
    /// Only shown when asked for.
    pub optional: bool,
}

/// Prefix of the ids of camera tiles.
pub const CAMERA: &str = "camera:";

/// Stands for the screen another computer sends, among the cameras.
pub const SCREEN: &str = "@screen";

/// What most people look for first, wherever they live. Everything else follows by name.
const FIRST: [&str; 8] = [
    "netflix",
    "youtube.leanback.v4",
    "com.disney.disneyplus-prod",
    "amazon",
    "com.apple.appletv",
    "com.wbd.stream",
    "spotify-beehive",
    "cdp-30",
];

/// The id of the remote screen's tile.
pub fn screen_tile() -> String {
    format!("{CAMERA}{SCREEN}")
}

/// The tiles this TV has: its apps, then the user's cameras and the remote screen.
pub fn apps(apps: &Value, cameras: &Value, screen: Option<&str>) -> Vec<App> {
    let list = |v: &Value| match v {
        Value::Arr(a) => a.clone(),
        _ => Vec::new(),
    };
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let mut out: Vec<App> = list(apps)
        .iter()
        .map(|a| App {
            id: text(a, "id"),
            name: text(a, "title"),
            icon: text(a, "icon"),
            tint: u32::from_str_radix(text(a, "color").trim_start_matches('#'), 16)
                .unwrap_or(0x2c2c30),
            optional: a.get("optional").and_then(Value::as_bool) == Some(true),
        })
        .filter(|a| !a.id.is_empty() && a.id != crate::APP_ID)
        .collect();
    let rank = |a: &App| match FIRST.iter().position(|f| *f == a.id) {
        Some(i) => i,
        None => FIRST.len() + usize::from(a.id.starts_with("com.webos.")), // what belongs to the TV goes last
    };
    out.sort_by_cached_key(|a| (rank(a), a.name.to_lowercase()));
    out.extend(list(cameras).iter().map(|c| App {
        id: format!("{CAMERA}{}", text(c, "id")),
        name: text(c, "name"),
        icon: String::new(),
        tint: 0x3a4a5e,
        optional: false,
    }));
    out.extend(screen.map(|name| App {
        id: screen_tile(),
        name: name.into(),
        icon: String::new(),
        tint: 0x4a3fc4,
        optional: false,
    }));
    out
}

struct Tile {
    app: App,
    focus: Spring,
    x: Spring,
    y: Spring,
}

#[derive(Clone, Copy, PartialEq)]
enum Zone {
    Tiles,
    Pill,
    Panel,
    Context,
    Moving,
}

#[derive(Clone, PartialEq)]
enum Entry {
    Input(String, String),
    LiveTv,
    Line,
    Brightness,
    Night,
    ScreenOff,
    Settings,
}

pub struct Home {
    net: Net,
    tiles: Vec<Tile>,
    at: usize,
    zone: Zone,
    pill: Spring,
    panel: Spring,
    entries: Vec<Entry>,
    entry: usize,
    entry_focus: Vec<f32>,
    night_knob: f32,
    pressed: (i32, f32),
    send_light: Option<Instant>,
    context: Spring,
    context_at: usize,
    before_move: Vec<String>,
    /// How far the shelves have moved up to show a row further down.
    scroll: Spring,
    hits: Vec<(Rect, usize)>,
    pill_rect: Rect,
    /// How far the focused tile gives way under the pressed key.
    press: Spring,
    /// App whose tile is on its way to the middle of the screen and must not show up twice.
    pub away: Option<String>,
    /// The camera has been told that it may be opened next.
    camera_ready: bool,
    /// The user has chosen a tile; until then the first one has the focus.
    chosen: bool,
    pub look: Look,
}

/// The id of a camera, if that is what a tile stands for.
fn camera(id: &str) -> Option<&str> {
    id.strip_prefix(CAMERA)
}

impl Home {
    pub fn new(net: Net) -> Self {
        Home {
            net,
            tiles: Vec::new(),
            at: 0,
            zone: Zone::Tiles,
            pill: Spring::default(),
            panel: Spring::default(),
            entries: Vec::new(),
            entry: 0,
            entry_focus: Vec::new(),
            night_knob: 0.0,
            pressed: (0, 0.0),
            send_light: None,
            context: Spring::default(),
            context_at: 0,
            before_move: Vec::new(),
            scroll: Spring::default(),
            hits: Vec::new(),
            pill_rect: rect(0.0, 0.0, 0.0, 0.0),
            press: Spring::default(),
            away: None,
            camera_ready: false,
            chosen: false,
            look: Look::read(&State::default()),
        }
    }

    /// Show these apps in the user's order. Tiles that stay keep their place and glide to the new one.
    pub fn arrange(&mut self, apps: &[App], order: &[String], hidden: &[String]) {
        if self.zone == Zone::Moving {
            return;
        }
        let focused = self.app().filter(|_| self.chosen).map(|a| a.id.clone());
        let mut before = std::mem::take(&mut self.tiles);
        let rank = |a: &App| {
            order
                .iter()
                .position(|id| *id == a.id)
                .unwrap_or(usize::MAX)
        };
        let mut shown: Vec<&App> = apps.iter().filter(|a| !hidden.contains(&a.id)).collect();
        shown.sort_by_key(|a| rank(a));
        for (i, app) in shown.into_iter().enumerate() {
            let tile = match before.iter().position(|t| t.app.id == app.id) {
                Some(old) => Tile {
                    app: app.clone(),
                    ..before.swap_remove(old)
                },
                None => {
                    let (x, y) = self.look.grid.slot(i);
                    Tile {
                        app: app.clone(),
                        focus: Spring::default(),
                        x: Spring::at(x),
                        y: Spring::at(y),
                    }
                }
            };
            self.tiles.push(tile);
        }
        let last = self.tiles.len().saturating_sub(1);
        self.at = focused
            .and_then(|id| self.tiles.iter().position(|t| t.app.id == id))
            .unwrap_or(if self.chosen { self.at.min(last) } else { 0 });
        self.settle();
    }

    fn order(&self) -> Vec<String> {
        self.tiles.iter().map(|t| t.app.id.clone()).collect()
    }

    fn settle(&mut self) {
        let grid = self.look.grid;
        for (i, t) in self.tiles.iter_mut().enumerate() {
            (t.x.to, t.y.to) = grid.slot(i);
        }
    }

    /// How visible things above the tiles are: they make room when the rows move up.
    pub fn headroom(&self) -> f32 {
        1.0 - (self.scroll.x / 120.0).clamp(0.0, 1.0)
    }

    /// Back to the plain home screen, e.g. on the Home key.
    pub fn reset(&mut self) {
        if self.zone == Zone::Moving {
            self.finish_move(false);
        }
        self.zone = Zone::Tiles;
        self.panel.to = 0.0;
        self.context.to = 0.0;
    }

    pub fn focus_pill(&mut self) {
        self.zone = Zone::Pill;
    }

    fn app(&self) -> Option<&App> {
        self.tiles.get(self.at).map(|t| &t.app)
    }

    /// OK is down (or up again): answer at once, long before it acts on release.
    pub fn set_pressed(&mut self, down: bool) {
        self.press.to = f32::from(down && self.zone == Zone::Tiles);
    }

    /// Where the tile of an app is right now, for it to take off from.
    pub fn tile_rect(&self, id: &str) -> Option<Rect> {
        self.tiles
            .iter()
            .find(|t| t.app.id == id)
            .map(|t| self.tile_pose(t))
    }

    fn tile_pose(&self, t: &Tile) -> Rect {
        let f = t.focus.x;
        let Grid { w, h, .. } = self.look.grid;
        let grow = (LIFT - 0.05 * self.press.x) * f / 2.0;
        rect(
            t.x.x - w * grow,
            t.y.x - self.scroll.x - h * grow - 2.0 * f,
            w * (1.0 + 2.0 * grow),
            h * (1.0 + 2.0 * grow),
        )
    }

    pub fn wants_hold(&self) -> bool {
        self.zone == Zone::Tiles
    }

    pub fn hold(&mut self) -> Option<Request> {
        self.app()?;
        self.zone = Zone::Context;
        self.context.to = 1.0;
        self.context_at = 0;
        self.net.get("/apps");
        None
    }

    fn context_labels(&self, st: &State) -> Vec<&'static str> {
        let id = self.app().map_or("", |a| a.id.as_str());
        let running = match st.replies.get("/apps").and_then(|r| r.get("running")) {
            Some(Value::Arr(a)) => a
                .iter()
                .any(|a| a.get("id").and_then(Value::as_str) == Some(id)),
            _ => false,
        };
        let mut labels = vec!["Open", "Move"];
        if running {
            labels.insert(1, "Close");
        }
        if camera(id).is_none() {
            labels.push("Remove from Home Screen");
        }
        labels
    }

    pub fn open_panel(&mut self, st: &State) {
        self.fill_panel(st);
        self.entry = 0;
        self.night_knob = f32::from(night(st));
        self.panel.to = 1.0;
        self.zone = Zone::Panel;
        self.net.get("/status");
        self.net.get("/inputs");
    }

    fn fill_panel(&mut self, st: &State) {
        let inputs = match st.replies.get("/inputs").and_then(|r| r.get("inputs")) {
            Some(Value::Arr(a)) => a.as_slice(),
            _ => &[],
        };
        let text = |i: &Value, k: &str| i.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        self.entries = inputs
            .iter()
            .filter(|i| i.get("connected").and_then(Value::as_bool) == Some(true))
            .map(|i| Entry::Input(text(i, "label"), text(i, "appId")))
            .collect();
        if st.flag("liveTv", false) {
            self.entries.push(Entry::LiveTv);
        }
        if !self.entries.is_empty() {
            self.entries.push(Entry::Line);
        }
        self.entries.extend([
            Entry::Brightness,
            Entry::Night,
            Entry::Line,
            Entry::ScreenOff,
            Entry::Settings,
        ]);
        self.entry_focus = vec![0.0; self.entries.len()];
    }

    /// Draw the panel once, all but invisible, so its shapes and text exist before it is first opened.
    pub fn warm(&mut self, g: &Gfx, st: &State) {
        self.fill_panel(st);
        self.panel.x = 0.004;
        self.draw_panel(g, st, &[]);
        self.panel.x = 0.0;
    }

    fn close_panel(&mut self) {
        self.panel.to = 0.0;
        self.zone = Zone::Pill;
    }

    fn step_entry(&mut self, dir: i32) {
        let mut i = self.entry as i32 + dir;
        while self.entries.get(i.max(0) as usize) == Some(&Entry::Line) {
            i += dir;
        }
        if (0..self.entries.len() as i32).contains(&i) {
            self.entry = i as usize;
        }
    }

    pub fn key(&mut self, key: Key, st: &mut State) -> Option<Request> {
        self.chosen = true;
        match self.zone {
            Zone::Tiles => {
                let (col, n) = (self.at % self.look.grid.cols, self.tiles.len());
                match key {
                    Key::Left if col > 0 => self.at -= 1,
                    Key::Right if col + 1 < self.look.grid.cols && self.at + 1 < n => self.at += 1,
                    Key::Up if self.at < self.look.grid.cols => self.zone = Zone::Pill,
                    Key::Up => self.at -= self.look.grid.cols,
                    Key::Down
                        if n > 0
                            && self.at / self.look.grid.cols < (n - 1) / self.look.grid.cols =>
                    {
                        self.at = (self.at + self.look.grid.cols).min(n - 1)
                    }
                    Key::Ok => return self.open(),
                    _ => {}
                }
            }
            Zone::Pill => match key {
                Key::Down | Key::Back => self.zone = Zone::Tiles,
                Key::Ok => self.open_panel(st),
                _ => {}
            },
            Zone::Panel => match key {
                Key::Up => self.step_entry(-1),
                Key::Down => self.step_entry(1),
                Key::Ok => return self.activate_entry(st),
                Key::Left | Key::Right => {
                    let dir = if key == Key::Left { -1 } else { 1 };
                    match self.entries.get(self.entry) {
                        Some(Entry::Brightness) => self.dim(dir, st),
                        Some(Entry::Night) if night(st) != (dir > 0) => {
                            return self.toggle_night(st)
                        }
                        _ => {}
                    }
                }
                Key::Back => self.close_panel(),
            },
            Zone::Context => {
                let labels = self.context_labels(st);
                match key {
                    Key::Up => self.context_at = self.context_at.saturating_sub(1),
                    Key::Down => self.context_at = (self.context_at + 1).min(labels.len() - 1),
                    Key::Ok => {
                        return self
                            .activate_context(labels[self.context_at.min(labels.len() - 1)], st)
                    }
                    _ => self.reset(),
                }
            }
            Zone::Moving => {
                let n = self.tiles.len();
                let to = match key {
                    Key::Left => self.at.checked_sub(1),
                    Key::Right => Some(self.at + 1),
                    Key::Up => self.at.checked_sub(self.look.grid.cols),
                    Key::Down => Some((self.at + self.look.grid.cols).min(n - 1)),
                    Key::Ok => {
                        self.finish_move(true);
                        let order = Value::Arr(self.order().into_iter().map(Value::Str).collect());
                        self.net
                            .save_prefs(&format!("{{\"tileOrder\":{}}}", json(&order)));
                        st.prefs.insert("tileOrder".into(), order);
                        None
                    }
                    Key::Back => {
                        self.finish_move(false);
                        None
                    }
                };
                if let Some(to) = to.filter(|t| *t < n) {
                    let t = self.tiles.remove(self.at);
                    self.tiles.insert(to, t);
                    self.at = to;
                    self.settle();
                }
            }
        }
        None
    }

    /// Open what the focused tile stands for.
    fn open(&self) -> Option<Request> {
        let id = &self.app()?.id;
        Some(match camera(id) {
            Some(camera) => Request::OpenCamera(camera.into()),
            None => Request::Launch(id.clone()),
        })
    }

    fn activate_context(&mut self, label: &str, st: &mut State) -> Option<Request> {
        let id = self.app()?.id.clone();
        self.reset();
        match label {
            "Open" => self.open(),
            "Close" => {
                self.net.get(&format!("/app/close?id={id}"));
                None
            }
            "Remove from Home Screen" => {
                let (key, list) = st.set_tile(&id, false);
                let list = Value::Arr(list.into_iter().map(Value::Str).collect());
                self.net
                    .save_prefs(&format!("{{\"{key}\":{}}}", json(&list)));
                st.prefs.insert(key.into(), list);
                Some(Request::Toast(
                    "Removed. To add it again: Settings > Home Screen > Apps".into(),
                ))
            }
            _ => {
                self.zone = Zone::Moving;
                self.before_move = self.order();
                Some(Request::Toast(
                    "Arrows to move, OK to drop, Back to cancel".into(),
                ))
            }
        }
    }

    fn finish_move(&mut self, keep: bool) {
        self.zone = Zone::Tiles;
        if !keep {
            let id = self.app().map(|a| a.id.clone()).unwrap_or_default();
            let order = std::mem::take(&mut self.before_move);
            self.tiles
                .sort_by_key(|t| order.iter().position(|a| *a == t.app.id));
            self.at = order.iter().position(|a| *a == id).unwrap_or(0);
            self.settle();
        }
    }

    fn activate_entry(&mut self, st: &mut State) -> Option<Request> {
        match self.entries.get(self.entry)?.clone() {
            Entry::Input(_, id) => {
                self.reset();
                Some(Request::Launch(id))
            }
            Entry::LiveTv => {
                self.reset();
                Some(Request::Launch("com.webos.app.livetv".into()))
            }
            Entry::Line => None,
            Entry::Brightness => {
                self.dim(1, st);
                None
            }
            Entry::Night => self.toggle_night(st),
            Entry::ScreenOff => {
                self.reset();
                Some(Request::ScreenOff)
            }
            Entry::Settings => {
                self.close_panel();
                Some(Request::OpenSettings)
            }
        }
    }

    fn dim(&mut self, dir: i32, st: &mut State) {
        let now = backlight(st).unwrap_or(50);
        let to = ((now + dir * 10) as f32 / 10.0).round() as i32 * 10;
        set_status(st, "backlight", Value::Num(to.clamp(0, 100) as f64));
        self.pressed = (dir, 1.0);
        self.send_light = Some(Instant::now() + Duration::from_millis(350));
    }

    fn toggle_night(&mut self, st: &mut State) -> Option<Request> {
        let on = !night(st);
        set_status(st, "night", Value::Bool(on));
        self.net
            .get(&format!("/set?night={}", if on { "on" } else { "off" }));
        Some(Request::Toast(
            if on {
                "Night Mode On"
            } else {
                "Night Mode Off"
            }
            .into(),
        ))
    }

    pub fn pointer(&mut self, x: f32, y: f32, click: bool, st: &mut State) -> Option<Request> {
        let hit = self.hits.iter().find(|(r, _)| r.has(x, y)).map(|(_, i)| *i);
        match self.zone {
            Zone::Panel => {
                if let Some(i) = hit {
                    self.entry = i;
                    if click {
                        if self.entries[i] == Entry::Brightness {
                            // Left half dims, right half brightens, like the two buttons it shows.
                            let r = self.hits.iter().find(|(_, n)| *n == i)?.0;
                            self.dim(if x < r.right() - 110.0 { -1 } else { 1 }, st);
                            return None;
                        }
                        return self.activate_entry(st);
                    }
                } else if click {
                    self.close_panel();
                }
            }
            Zone::Context => match hit {
                Some(i) => {
                    self.context_at = i;
                    if click {
                        let label = *self.context_labels(st).get(i)?;
                        return self.activate_context(label, st);
                    }
                }
                None if click => self.reset(),
                None => {}
            },
            Zone::Moving => {
                if click {
                    return self.key(Key::Ok, st);
                }
            }
            Zone::Tiles | Zone::Pill => {
                if self.pill_rect.has(x, y) {
                    self.zone = Zone::Pill;
                    if click {
                        self.open_panel(st);
                    }
                } else if let Some(i) = self.tiles.iter().position(|t| {
                    let Grid { w, h, .. } = self.look.grid;
                    rect(t.x.x, t.y.x - self.scroll.x, w, h).has(x, y)
                }) {
                    self.zone = Zone::Tiles;
                    self.at = i;
                    self.chosen = true;
                    if click {
                        return self.open();
                    }
                }
            }
        }
        None
    }

    pub fn step(&mut self, dt: f32, st: &State) -> bool {
        let tiles = matches!(self.zone, Zone::Tiles | Zone::Context | Zone::Moving);
        let mut busy = false;
        for (i, t) in self.tiles.iter_mut().enumerate() {
            t.focus.to = f32::from(tiles && i == self.at);
            busy |= t.focus.step(dt, LIFT_TIME);
            busy |= t.x.step(dt, 0.35) | t.y.step(dt, 0.35);
        }
        // Some cameras take seconds to connect; start as soon as the tile is chosen.
        let chosen = self.app().filter(|_| tiles).and_then(|a| camera(&a.id));
        let slow = chosen.filter(|id| st.camera(id).is_some_and(|c| c.warm));
        if let Some(id) = slow.filter(|_| !self.camera_ready) {
            self.net.get(&format!("/cameras/warm?id={id}"));
        }
        self.camera_ready = slow.is_some();
        // The row above the focused one stays in view.
        let row = self.at / self.look.grid.cols;
        self.scroll.to = match self.look.grid {
            Grid { low: true, .. } if row == 0 => 0.0,
            // The focused row stands a little below the middle, with its neighbours around it.
            Grid {
                low: true,
                top,
                pitch,
                ..
            } => top + row as f32 * pitch - 540.0,
            Grid { pitch, .. } => row.saturating_sub(1) as f32 * pitch,
        };
        busy |= self.scroll.step(dt, 0.35);
        self.pill.to = f32::from(self.zone == Zone::Pill);
        busy |= self.pill.step(dt, 0.25);
        busy |= self.press.step(dt, 0.18);
        busy |= self
            .panel
            .step(dt, if self.panel.to > 0.5 { 0.42 } else { 0.28 });
        busy |= self.context.step(dt, 0.3);
        let ease = 1.0 - (-dt / 0.045).exp();
        let mut go = |v: &mut f32, to: f32| {
            if (*v - to).abs() < 0.004 {
                *v = to;
            } else {
                *v += (to - *v) * ease;
                busy = true;
            }
        };
        for (i, v) in self.entry_focus.iter_mut().enumerate() {
            go(v, f32::from(i == self.entry));
        }
        go(&mut self.night_knob, f32::from(night(st)));
        go(&mut self.pressed.1, 0.0);
        if self.send_light.is_some_and(|t| t <= Instant::now()) {
            self.send_light = None;
            if let Some(v) = backlight(st) {
                self.net.get(&format!("/set?backlight={v}"));
            }
        }
        busy
    }

    /// Glow in the colour of the focused app, for when there is no moving background.
    pub fn draw_glow(&self, g: &Gfx) {
        g.fill(rect(0.0, 0.0, W, H), rgb(0x0b0b0e));
        for t in &self.tiles {
            if t.focus.x > 0.0 {
                g.glow(
                    rect(-200.0, -700.0, 2320.0, 1700.0),
                    glow(t.app.tint).a(0.55 * t.focus.x),
                );
            }
        }
    }

    /// Whether anything on the screen needs a blurred picture of what is behind it.
    pub fn blurs(&self) -> bool {
        self.look.glass == Material::Frosted
            || self.scroll.to > 0.0 && self.look.grid.low
            || self.panel.to > 0.0
            || self.context.to > 0.0
    }

    /// `behind` is what lies behind glass, see `Gfx::frosted`; nothing if that is not known.
    pub fn draw(
        &mut self,
        g: &Gfx,
        st: &State,
        art: &HashMap<String, Tex>,
        clock: &str,
        behind: &[(&Tex, f32)],
    ) {
        self.hits.clear();
        let low = self.look.grid.low;
        shade(g, 0.0, 0.0, low);
        if low {
            // Further rows take the whole screen; the picture steps back behind them.
            let back = (self.scroll.x / 400.0).clamp(0.0, 1.0);
            for (picture, a) in behind {
                g.image(picture, rect(0.0, 0.0, W, H), a * back);
            }
            g.fill(rect(0.0, 0.0, W, H), BLACK.a(0.25 * back));
        }

        // Before the tiles, which its shade must not dim.
        widgets::draw(g, st, crate::local_time(), clock, self.headroom());

        // Rows on their way out at the top make room for the clock.
        let shown = |y: f32| ((y - 130.0) / 150.0).clamp(0.0, 1.0);
        let Look { grid, names, glass } = self.look;
        let y = grid.top - self.scroll.x;
        let shelf = rect(LEFT, y, W - 2.0 * LEFT, grid.h).grow(SHELF);
        if glass != Material::None && !self.tiles.is_empty() {
            g.faded(shown(y), || {
                match glass {
                    Material::Frosted if !behind.is_empty() => {
                        g.continuous(shelf.grow(1.0), SHELF_R, BLACK.a(0.2));
                        let corner = Corner::Continuous(SHELF_R);
                        g.frosted(shelf, corner, behind, 0.12, |x, y| shade(g, x, y, low));
                    }
                    Material::Frosted => g.continuous(shelf, SHELF_R, rgb(0x3a3a40).a(0.5)),
                    _ => {
                        // The video itself shows through. Only the edge bends the light: dark where it turns away,
                        // bright where it gathers.
                        g.continuous(shelf, SHELF_R, WHITE.a(0.07));
                        g.lens(shelf, SHELF_R, 0.34, 0.5);
                    }
                }
                g.edge(shelf, SHELF_R, WHITE.a(0.42));
            });
        }
        // Ascending focus, so the lifting tile lies on top of its neighbours.
        let mut order: Vec<&Tile> = self.tiles.iter().collect();
        order.sort_by(|a, b| a.focus.x.total_cmp(&b.focus.x));
        for t in order {
            let f = t.focus.x;
            let app = &t.app;
            let alpha = shown(t.y.x - self.scroll.x);
            if self.away.as_deref() == Some(app.id.as_str()) || alpha <= 0.0 {
                continue;
            }
            let r = self.tile_pose(t);
            let corner = TILE_R * r.w / 250.0;
            if f > 0.0 {
                g.shadow(
                    r.down(6.0 + 14.0 * f),
                    corner * 0.7,
                    34,
                    BLACK.a(0.62 * f * alpha),
                );
            }
            match art.get(&app.id) {
                // The picture carries a transparent pixel on each side; see `Image::round`.
                Some(a) => g.image(a, r.grow(r.w / (a.w - 2.0)), alpha),
                None => {
                    g.continuous(r, corner, rgb(app.tint).a(alpha));
                    g.text_fit(
                        Style::BodyEm,
                        r.x + r.w / 2.0,
                        r.mid(),
                        Align::Center,
                        r.w - 30.0,
                        &app.name,
                        ink_on(app.tint).a(alpha),
                    );
                }
            }
            // Light from above, stronger on the one in front.
            g.edge(r, corner, WHITE.a((0.2 + 0.16 * f) * alpha));
            let name = names.0 + (names.1 - names.0) * f;
            // Below the glass, not on its edge. Unless all names are wanted, the apps on the glass go without, as in tvOS.
            let row = ((t.y.x - grid.top) / grid.pitch).clamp(0.0, 1.0);
            let on_glass = (1.0 - row) * f32::from(glass != Material::None);
            let below = 45.0 + 18.0 * on_glass;
            let ink = name * alpha * if names.0 > 0.0 { 1.0 } else { 1.0 - on_glass };
            for (down, c) in [(1.5, BLACK.a(0.45 * ink)), (0.0, WHITE.a(ink))] {
                g.text_fit(
                    Style::Body,
                    t.x.x + grid.w / 2.0,
                    t.y.x - self.scroll.x + grid.h + below + down,
                    Align::Center,
                    // Only a name that stands alone may be wider than its tile.
                    if names.0 > 0.0 {
                        grid.w + 24.0
                    } else {
                        2.0 * grid.w
                    },
                    &app.name,
                    c,
                );
            }
        }
        // One clock is enough.
        let clock = if st.flag("widgetClock", false) {
            ""
        } else {
            clock
        };
        self.draw_pill(g, clock, behind);
        if st.offline {
            self.draw_offline(g);
        }
        self.draw_panel(g, st, behind);
        self.draw_context(g, st, behind);
    }

    fn draw_pill(&mut self, g: &Gfx, clock: &str, behind: &[(&Tex, f32)]) {
        let f = self.pill.x;
        let time = g.text_width(Style::BodyEm, clock);
        let gap = if clock.is_empty() { 0.0 } else { 18.0 };
        let before = if clock.is_empty() { 16.0 } else { 28.0 };
        let w = before + time + gap + 36.0 + if clock.is_empty() { 16.0 } else { 22.0 };
        let r = rect(W - LEFT - w, 56.0, w, 68.0);
        self.pill_rect = r;
        let r = r.grow(2.0 * f);
        g.shadow(r.down(8.0 + 6.0 * f), 34.0, 26, BLACK.a(0.30 + 0.15 * f));
        if self.look.glass == Material::Clear {
            g.round(r, r.h / 2.0, WHITE.a(0.13));
        } else if behind.is_empty() {
            g.round(r, r.h / 2.0, rgb(0x2a2a30).a(0.55));
        } else {
            let corner = Corner::Round(r.h / 2.0);
            g.frosted(r, corner, behind, 0.08, |_, _| ());
        }
        g.rim(r, r.h / 2.0, WHITE.a(0.5));
        g.round(r, r.h / 2.0, WHITE.a(0.96 * f));
        let ink = WHITE.mix(BLACK, f);
        g.text(
            Style::BodyEm,
            r.x + before,
            r.mid(),
            Align::Left,
            clock,
            ink,
        );
        let gear = r.x + before + time + gap + 18.0;
        g.icon(Icon::Gear, 36, gear, r.mid(), ink.a(0.92));
    }

    /// Says so beside the clock, for as long as the internet cannot be reached.
    fn draw_offline(&self, g: &Gfx) {
        let text = tr("No Internet Connection");
        let w = 24.0 + 32.0 + 14.0 + g.text_width(Style::Body, text) + 28.0;
        let r = rect(self.pill_rect.x - 16.0 - w, self.pill_rect.y, w, 68.0);
        g.shadow(r.down(8.0), 34.0, 26, BLACK.a(0.3));
        g.round(r, 34.0, rgb(0x2a2a30).a(0.72));
        g.icon(Icon::Offline, 32, r.x + 40.0, r.mid(), WHITE.a(0.92));
        g.text(Style::Body, r.x + 70.0, r.mid(), Align::Left, text, WHITE);
    }

    fn draw_panel(&mut self, g: &Gfx, st: &State, behind: &[(&Tex, f32)]) {
        let t = self.panel.x;
        if t <= 0.002 {
            return;
        }
        const ROW: f32 = 74.0;
        const LINE: f32 = 21.0;
        let height = |e: &Entry| if *e == Entry::Line { LINE } else { ROW };
        let h = 28.0 + self.entries.iter().map(height).sum::<f32>();
        let labels = self.entries.iter().map(|e| match e {
            Entry::Input(label, _) => g.text_width(Style::Body, label) + 110.0,
            _ => 0.0,
        });
        let w = labels.fold(480.0, f32::max).min(760.0);
        let r = rect(
            self.pill_rect.right() - w,
            self.pill_rect.y + self.pill_rect.h + 18.0,
            w,
            h,
        );
        let mut hits = Vec::new();
        // It grows out of the gear: small and clear at first, then settling to full size.
        let origin = (self.pill_rect.right() - 40.0, self.pill_rect.mid());
        let scale = (0.55 + 0.45 * t, 0.35 + 0.65 * t);
        g.group((t * 1.6).min(1.0), scale, origin, || {
            g.shadow(r.down(24.0), 36.0, 52, BLACK.a(0.5));
            card(g, r, 36.0, behind);
            let mut y = r.y + 14.0;
            for (i, e) in self.entries.iter().enumerate() {
                if *e == Entry::Line {
                    g.fill(rect(r.x + 34.0, y + 10.0, r.w - 68.0, 1.0), WHITE.a(0.13));
                    y += LINE;
                    continue;
                }
                let row = rect(r.x + 14.0, y, r.w - 28.0, ROW);
                y += ROW;
                let f = self.entry_focus[i];
                if f > 0.0 {
                    g.round(row, 23.0, WHITE.a(0.95 * f));
                }
                let ink = WHITE.a(0.95).mix(BLACK, f);
                let (icon, label) = match e {
                    Entry::Input(label, _) => (Icon::Input, label.as_str()),
                    Entry::LiveTv => (Icon::LiveTv, "Live TV"),
                    Entry::Brightness => (Icon::Sun, "Brightness"),
                    Entry::Night => (Icon::Moon, "Night Mode"),
                    Entry::ScreenOff => (Icon::Power, "Screen Off"),
                    _ => (Icon::Gear, "Settings"),
                };
                g.icon(icon, 36, row.x + 42.0, row.mid(), ink.a(0.92));
                g.text_fit(
                    Style::Body,
                    row.x + 78.0,
                    row.mid(),
                    Align::Left,
                    row.w - 98.0,
                    tr(label),
                    ink,
                );
                let right = row.right() - 18.0;
                if *e == Entry::Night {
                    switch(g, right, row.mid(), self.night_knob, f);
                }
                if *e == Entry::Brightness {
                    let value = backlight(st).map_or("…".into(), |v| format!("{v} %"));
                    for (dir, cx, icon) in [
                        (-1, right - 180.0, Icon::Minus),
                        (1, right - 24.0, Icon::Plus),
                    ] {
                        let hit = if self.pressed.0 == dir {
                            self.pressed.1
                        } else {
                            0.0
                        };
                        let d = rect(cx - 24.0, row.mid() - 24.0, 48.0, 48.0).grow(6.0 * hit);
                        g.round(
                            d,
                            d.w / 2.0,
                            WHITE.a(0.12).mix(BLACK.a(0.08 + 0.12 * hit), f),
                        );
                        g.icon(icon, 34, cx, row.mid(), ink);
                    }
                    g.text(
                        Style::Body,
                        right - 102.0,
                        row.mid(),
                        Align::Center,
                        &value,
                        ink,
                    );
                }
                hits.push((row, i));
            }
        });
        if self.zone == Zone::Panel {
            self.hits = hits;
        }
    }

    fn draw_context(&mut self, g: &Gfx, st: &State, behind: &[(&Tex, f32)]) {
        let t = self.context.x;
        if t <= 0.002 {
            return;
        }
        let labels = self.context_labels(st);
        let tile = &self.tiles[self.at];
        let (w, h) = (470.0, 24.0 + labels.len() as f32 * 72.0);
        let (cx, bottom) = (
            tile.x.x + self.look.grid.w / 2.0,
            tile.y.x - self.scroll.x - 26.0,
        );
        let r = rect((cx - w / 2.0).clamp(40.0, W - 40.0 - w), bottom - h, w, h);
        let mut hits = Vec::new();
        g.group(
            (t * 1.5).min(1.0),
            (0.7 + 0.3 * t, 0.7 + 0.3 * t),
            (cx, bottom),
            || {
                g.shadow(r.down(20.0), 32.0, 44, BLACK.a(0.5));
                card(g, r, 32.0, behind);
                for (i, label) in labels.iter().enumerate() {
                    let row = rect(r.x + 12.0, r.y + 12.0 + i as f32 * 72.0, r.w - 24.0, 72.0);
                    let on = f32::from(i == self.context_at);
                    highlight(g, row, 21.0, on);
                    g.text(
                        Style::Body,
                        row.x + 28.0,
                        row.mid(),
                        Align::Left,
                        tr(label),
                        WHITE.mix(BLACK, on),
                    );
                    hits.push((row, i));
                }
            },
        );
        if self.zone == Zone::Context {
            self.hits = hits;
        }
    }
}

fn is_light(tint: u32) -> bool {
    let part = |shift: u32| ((tint >> shift) & 0xff) as f32;
    0.30 * part(16) + 0.59 * part(8) + 0.11 * part(0) > 150.0
}

/// Black or white, whichever can be read on this colour.
fn ink_on(tint: u32) -> gfx::Color {
    if is_light(tint) {
        BLACK
    } else {
        WHITE
    }
}

/// Light behind the shelves. White tiles would fill the room with fog.
fn glow(tint: u32) -> gfx::Color {
    rgb(if is_light(tint) { 0x39404c } else { tint })
}

fn night(st: &State) -> bool {
    st.replies
        .get("/status")
        .and_then(|r| r.get("night"))
        .and_then(Value::as_bool)
        == Some(true)
}

fn backlight(st: &State) -> Option<i32> {
    Some(st.replies.get("/status")?.get("backlight")?.as_f64()? as i32)
}

fn set_status(st: &mut State, key: &str, value: Value) {
    let status = st
        .replies
        .entry("/status".into())
        .or_insert_with(|| Value::Obj(Default::default()));
    if let Value::Obj(m) = status {
        m.insert(key.into(), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(json: &str) -> Vec<App> {
        apps(&offpixel_json::parse(json).unwrap(), &Value::Null, None)
    }

    fn ids(home: &Home) -> Vec<String> {
        home.order()
    }

    #[test]
    fn popular_apps_first_then_by_name() {
        let apps = list(
            r##"[{"id":"z","title":"Alpha"},{"id":"a","title":"beta","color":"#102030"},
                {"id":"org.webosbrew.offpixel","title":"Offpixel"},{"id":"netflix","title":"Netflix"}]"##,
        );
        let ids: Vec<&str> = apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["netflix", "z", "a"]);
        assert_eq!(apps[2].tint, 0x102030);
    }

    #[test]
    fn names_can_be_read_on_every_tile() {
        assert_eq!(ink_on(0xffffff), BLACK);
        assert_eq!(ink_on(0x113ccf), WHITE);
    }

    /// Or the home screen would keep the tiles it has.
    #[test]
    fn an_app_that_is_no_longer_optional_is_a_change() {
        let store = |optional| list(&format!(r#"[{{"id":"store","optional":{optional}}}]"#));
        assert!(store(true) != store(false));
    }

    #[test]
    fn the_screen_of_another_computer_gets_a_tile_when_there_is_one() {
        let tiles = apps(&Value::Null, &Value::Null, Some("Games"));
        assert_eq!(
            (camera(&tiles[0].id), &*tiles[0].name),
            (Some(SCREEN), "Games")
        );
        assert!(apps(&Value::Null, &Value::Null, None).is_empty());
    }

    #[test]
    fn cameras_come_last_and_say_so() {
        let cameras = offpixel_json::parse(r#"[{"id":"door","name":"Front door"}]"#).unwrap();
        let tiles = apps(&Value::Null, &cameras, None);
        assert_eq!(camera(&tiles[0].id), Some("door"));
        assert_eq!(camera("netflix"), None);
    }

    #[test]
    fn order_and_hidden_tiles_survive_an_update_of_the_list() {
        let mut home = Home::new(Net::silent());
        let all = list(r#"[{"id":"a","title":"A"},{"id":"b","title":"B"},{"id":"c","title":"C"}]"#);
        home.arrange(&all, &["c".into()], &["b".into()]);
        assert_eq!(ids(&home), ["c", "a"]);
        home.key(Key::Right, &mut State::default());
        home.arrange(&all, &[], &[]);
        assert_eq!(ids(&home), ["a", "b", "c"]);
        assert_eq!(home.app().unwrap().id, "a", "focus stays on the app");
    }

    #[test]
    fn an_empty_home_screen_takes_every_key() {
        let mut home = Home::new(Net::silent());
        let mut st = State::default();
        for key in [Key::Left, Key::Right, Key::Down, Key::Ok, Key::Back] {
            assert!(home.key(key, &mut st).is_none());
        }
        assert!(home.hold().is_none());
    }
}
