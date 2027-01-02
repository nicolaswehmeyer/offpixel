//! The settings menu: a large tile that says what the page is about, and one list that is navigated into.
//! Measures and behaviour are those of Settings in tvOS 27; what the rows are is decided in `pages`.

use crate::gfx::{rect, rgb, Align, Color, Gfx, Icon, Spring, Style, Tex, BLACK, H, W, WHITE};
use crate::home::{Look, Material};
use crate::keyboard::Keyboard;
use crate::lang::tr;
use crate::net::{encode, Net};
use crate::pages::{guest_code, pick_rows, Do, Page, Places, Row, Show, State, Update};
use crate::sdl::Rect;
use crate::{json, Key, Request};
use offpixel_json::Value;
use qrcodegen::{QrCode, QrCodeEcc};
use std::cell::Cell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const GREEN: Color = rgb(0x30d158);
const ORANGE: Color = rgb(0xff9230);
const RED: Color = rgb(0xff4245);

// Measured in tvOS 27 at 1920 x 1080.
const LIST_X: f32 = 1060.0;
const LIST_W: f32 = 780.0;
const LIST_TOP: f32 = 189.0;
const ROW_H: f32 = 66.0;
const PITCH: f32 = 80.0;
/// Distance of text from the end of a row.
const INSET: f32 = 30.0;
/// How far the focused row reaches out at each side.
const REACH: f32 = 4.0;
/// A heading takes the place of a row, or less at the top of the list.
const HEADING: f32 = 80.0;
const FIRST_HEADING: f32 = 45.0;
/// From the heading down to the middle of the row below it.
const HEADING_UP: f32 = 63.0;
const VIEW_H: f32 = H - LIST_TOP - 40.0;
const TILE: Rect = Rect {
    x: 255.0,
    y: 237.0,
    w: 540.0,
    h: 540.0,
};
const TILE_CORNER: f32 = 142.0;
/// How far lists travel when one takes the place of the other.
const TRAVEL: f32 = 200.0;

/// A label too long for its row passes by once: pause, speed in pixels per second, pause.
const PASS: (f32, f32, f32) = (1.0, 110.0, 1.2);

/// Wait for more presses before a value is sent to the TV.
const SETTLE: Duration = Duration::from_millis(350);
/// Ignore polled values this long after the user changed one.
const FRESH: Duration = Duration::from_secs(6);

/// The list that is on its way out.
struct Leaving {
    title: String,
    rows: Vec<Row>,
    row_focus: Vec<f32>,
    scroll: f32,
    /// 1 on the way into a page, -1 on the way back.
    towards: f32,
}

struct Level {
    page: Page,
    row: usize,
    scroll: Spring,
}

#[derive(Clone, Copy)]
enum Hit {
    Row(usize),
    Minus(usize),
    Plus(usize),
}

/// A QR code, black on white with the quiet margin of four modules that readers expect.
fn draw_code(g: &Gfx, r: Rect, text: &str) {
    let Ok(code) = QrCode::encode_text(text, QrCodeEcc::Medium) else {
        return;
    };
    g.round(r, 40.0, WHITE);
    // Whole pixels, or thin lines would show between the modules.
    let module = (r.w / (code.size() + 8) as f32).floor();
    let start = ((r.w - module * code.size() as f32) / 2.0).round();
    for y in 0..code.size() {
        let mut x = 0;
        while x < code.size() {
            let run = (x..code.size())
                .take_while(|x| code.get_module(*x, y))
                .count() as i32;
            if run > 0 {
                let (dx, dy) = (x as f32 * module, y as f32 * module);
                g.fill(
                    rect(
                        r.x + start + dx,
                        r.y + start + dy,
                        run as f32 * module,
                        module,
                    ),
                    BLACK,
                );
            }
            x += run.max(1);
        }
    }
}

/// How to set up a server for photos and videos, for the phone.
const GUIDE: &str = "https://github.com/nicolaswehmeyer/offpixel/blob/main/docs/backgrounds.md";

/// The fields of the keyboard that are neither a preference nor part of a form.
const TV_NAME: &str = "tvName";
const PLACE: &str = "place";

pub struct Menu {
    pub shown: Spring,
    net: Net,
    stack: Vec<Level>,
    rows: Vec<Row>,
    row_focus: Vec<f32>,
    /// The focused row, for how long, and how much of its label does not fit.
    resting: ((usize, usize), f32),
    overflow: Cell<f32>,
    swap: Spring,
    leaving: Option<Leaving>,
    pressed: Option<(usize, i32, f32)>,
    touched: HashMap<String, Instant>,
    pending: HashMap<String, (String, String, Instant)>,
    confirm: Option<(String, Instant)>,
    next_poll: Option<Instant>,
    keyboard: Option<Keyboard>,
    moving: bool,
    hits: Vec<(Rect, Hit)>,
}

impl Menu {
    pub fn new(net: Net) -> Self {
        Menu {
            shown: Spring::default(),
            net,
            stack: Vec::new(),
            rows: Vec::new(),
            row_focus: Vec::new(),
            resting: ((0, 0), 0.0),
            overflow: Cell::new(0.0),
            swap: Spring::at(1.0),
            leaving: None,
            pressed: None,
            touched: HashMap::new(),
            pending: HashMap::new(),
            confirm: None,
            next_poll: None,
            keyboard: None,
            moving: false,
            hits: Vec::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.shown.to > 0.5
    }

    pub fn open(&mut self, st: &mut State) {
        self.shown.to = 1.0;
        self.stack.clear();
        self.push(Page::Root, 0, st);
        self.swap = Spring::at(1.0);
        self.leaving = None;
    }

    pub fn close(&mut self) {
        self.shown.to = 0.0;
        self.keyboard = None;
        self.moving = false;
        self.next_poll = None;
        self.flush(true);
    }

    fn level(&mut self) -> &mut Level {
        self.stack.last_mut().expect("menu has a page")
    }

    fn page(&self) -> Option<&Page> {
        self.stack.last().map(|l| &l.page)
    }

    fn push(&mut self, page: Page, row: usize, st: &mut State) {
        st.notes.clear();
        self.leave(1.0, st);
        self.stack.push(Level {
            page,
            row,
            scroll: Spring::default(),
        });
        self.enter(st);
        let scroll = &mut self.level().scroll;
        scroll.x = scroll.to;
    }

    /// True if there was a sub-page to leave.
    fn pop(&mut self, st: &mut State) -> bool {
        if self.stack.len() < 2 {
            return false;
        }
        self.leave(-1.0, st);
        self.stack.pop();
        self.enter(st);
        true
    }

    /// Keep the present list for the way out and start the change.
    fn leave(&mut self, towards: f32, st: &State) {
        self.leaving = self.stack.last().map(|l| Leaving {
            title: l.page.title(st),
            rows: std::mem::take(&mut self.rows),
            row_focus: std::mem::take(&mut self.row_focus),
            scroll: l.scroll.x,
            towards,
        });
        self.swap = Spring::at(0.0);
        self.swap.to = 1.0;
    }

    fn enter(&mut self, st: &mut State) {
        self.row_focus.clear();
        self.confirm = None;
        self.rebuild(st);
        self.load(st);
    }

    pub fn rebuild(&mut self, st: &State) {
        let Some(level) = self.stack.last() else {
            return;
        };
        self.rows = match &level.page {
            Page::Pick(_, below) => {
                let parent = &self.stack[self.stack.len() - 2].page;
                parent
                    .rows(st)
                    .get(*below)
                    .map(pick_rows)
                    .unwrap_or_default()
            }
            page => page.rows(st),
        };
        let n = self.rows.len();
        self.row_focus.resize(n, 0.0);
        let level = self.level();
        level.row = level.row.min(n.saturating_sub(1));
        self.scroll();
    }

    /// Ask the TV for everything the current page shows.
    fn load(&mut self, st: &mut State) {
        let Some(page) = self.page().cloned() else {
            return;
        };
        if page == Page::Wifi {
            st.replies.remove("/wifi/scan");
        }
        for path in page.sources() {
            self.net.get(path);
        }
        let mut by_category: HashMap<&str, Vec<&str>> = HashMap::new();
        for row in &self.rows {
            let (Do::Slide { key, .. } | Do::Select { key, .. } | Do::Toggle(key)) = &row.act
            else {
                continue;
            };
            if let Some((category, key)) = key.split_once('/') {
                if !matches!(category, "local" | "sched" | "input" | "panel" | "voice") {
                    by_category.entry(category).or_default().push(key);
                }
            }
        }
        for (category, keys) in by_category {
            self.net.get(&format!(
                "/settings?category={category}&keys={}",
                keys.join(",")
            ));
        }
        self.next_poll = page.live().then(|| Instant::now() + Duration::from_secs(2));
    }

    /// Digest a service reply that is about settings. Returns what the app has to do about it.
    pub fn reply(&mut self, path: &str, reply: Option<&Value>, st: &mut State) -> Option<Request> {
        let toast = |s: &str| Some(Request::Toast(s.into()));
        let ok = reply.and_then(|r| r.get("ok")).and_then(Value::as_bool);
        let failed = reply.is_none_or(|r| r.get("error").is_some()) || ok == Some(false);
        let fresh: Vec<String> = self
            .touched
            .iter()
            .filter(|(_, t)| t.elapsed() < FRESH)
            .map(|(k, _)| k.clone())
            .collect();
        let store = |category: &str, values: &Value, st: &mut State| {
            let Value::Obj(values) = values else { return };
            for (k, v) in values {
                let key = format!("{category}/{k}");
                let text = match v {
                    Value::Str(s) => s.clone(),
                    Value::Num(n) => n.to_string(),
                    Value::Bool(b) => if *b { "on" } else { "off" }.into(),
                    _ => continue,
                };
                if !fresh.contains(&key) {
                    st.values.insert(key, text);
                }
            }
        };
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let mut out = None;
        match route {
            "/settings" => {
                let category = query
                    .strip_prefix("category=")
                    .and_then(|q| q.split('&').next())
                    .unwrap_or("");
                if let Some(values) = reply.and_then(|r| r.get("values")) {
                    store(category, values, st);
                }
            }
            "/settings/set" if ok != Some(true) => out = toast("Could not change the setting"),
            "/schedule" | "/schedule/set" => match reply {
                Some(r) if !failed => {
                    store("sched", r, st);
                    st.replies.insert("/schedule".into(), r.clone());
                }
                _ if route == "/schedule/set" => out = toast("Could not save the schedule"),
                _ => {}
            },
            "/panel" | "/panel/set" => {
                if let Some(r) = reply.filter(|_| !failed) {
                    store("panel", r, st);
                    st.replies.insert("/panel".into(), r.clone());
                }
            }
            "/system/set" => match reply {
                Some(r) if !failed => {
                    st.replies.insert("/system".into(), r.clone());
                }
                _ => {
                    self.net.get("/system");
                    out = toast("Could not change the setting");
                }
            },
            "/inputs/set" => {
                self.net.get("/inputs");
                out = toast(if failed {
                    "Could not change the input"
                } else {
                    "Input saved"
                });
            }
            "/app/close" => {
                self.net.get("/apps");
                if !query.contains("quiet") {
                    out = toast("App closed");
                }
            }
            "/cameras/set" | "/cameras/delete" => {
                if failed {
                    out = toast("Not saved");
                } else {
                    out = toast(if route == "/cameras/set" {
                        "Saved"
                    } else {
                        "Deleted"
                    });
                    if matches!(self.page(), Some(Page::Camera(_))) {
                        self.pop(st);
                    }
                }
            }
            _ => {}
        }
        if self.is_open() {
            self.rebuild(st);
        }
        out
    }

    /// Something changed that did not come from the service.
    pub fn refresh(&mut self, st: &State) {
        if self.is_open() {
            self.rebuild(st);
        }
    }

    fn tops(&self) -> Vec<f32> {
        tops(&self.rows)
    }

    fn scroll(&mut self) {
        let tops = self.tops();
        let row = self.level().row;
        let (Some(y), Some(last)) = (tops.get(row), tops.last()) else {
            return;
        };
        let above = if row > 0 { y - tops[row - 1] } else { *y };
        // Keep a neighbour visible above and below so the list never looks as if it ended there.
        let max = (last + PITCH - VIEW_H).max(0.0);
        let scroll = &mut self.level().scroll;
        scroll.to = scroll
            .to
            .clamp(y + 2.0 * PITCH - VIEW_H, (y - above).max(0.0))
            .clamp(0.0, max);
    }

    fn focused(&self) -> Option<&Row> {
        self.rows.get(self.stack.last()?.row)
    }

    /// The focused row reacts to holding OK.
    pub fn wants_hold(&self) -> bool {
        self.keyboard.is_none()
            && !self.moving
            && matches!(
                self.focused(),
                Some(Row {
                    act: Do::Clip(_),
                    ..
                })
            )
    }

    pub fn hold(&mut self) -> Option<Request> {
        self.moving = true;
        Some(Request::Toast("Up and down to move, OK to drop".into()))
    }

    pub fn key(&mut self, key: Key, st: &mut State) -> Option<Request> {
        if let Some(k) = &mut self.keyboard {
            if k.key(key) {
                self.finish_typing(st);
            }
            return None;
        }
        if self.moving {
            return self.move_clip(key, st);
        }
        let row = self.level().row;
        match key {
            Key::Up => self.focus(row.saturating_sub(1)),
            Key::Down => self.focus(row + 1),
            Key::Left => {
                if !self.adjust(-1, st) {
                    self.pop(st);
                }
            }
            Key::Right => {
                if !self.adjust(1, st) && self.focused().is_some_and(Row::leads_on) {
                    return self.activate(st);
                }
            }
            Key::Ok => return self.activate(st),
            Key::Back => {
                if !self.pop(st) {
                    self.close();
                }
            }
        }
        None
    }

    fn focus(&mut self, row: usize) {
        self.level().row = row.min(self.rows.len().saturating_sub(1));
        self.confirm = None;
        self.scroll();
    }

    /// Left/right on the focused row. True if the row used it.
    fn adjust(&mut self, dir: i32, st: &mut State) -> bool {
        let i = self.level().row;
        let Some(row) = self.rows.get(i).cloned() else {
            return false;
        };
        let Do::Slide {
            key,
            min,
            max,
            step,
        } = &row.act
        else {
            return false;
        };
        if let Some(now) = st.values.get(key).and_then(|v| v.parse::<f32>().ok()) {
            let to = (now as i32 + dir * step).clamp(*min, *max);
            self.pressed = Some((i, dir, 1.0));
            self.set(key, &to.to_string(), &row, st);
        }
        true
    }

    /// Show a new value at once and send it when the user has settled.
    fn set(&mut self, key: &str, value: &str, row: &Row, st: &mut State) {
        if let Some(pref) = key.strip_prefix("local/") {
            st.prefs.insert(pref.into(), Value::Str(value.into()));
            if pref == "language" {
                crate::lang::choose(value); // before the page is drawn again
            }
            self.net.save_prefs(&format!("{{\"{pref}\":\"{value}\"}}"));
        } else {
            st.values.insert(key.into(), value.into());
            self.touched.insert(key.into(), Instant::now());
            let label = match &row.act {
                Do::Select { choices, .. } => choices
                    .iter()
                    .find(|(id, _)| id == value)
                    .map_or(String::new(), |(_, n)| n.clone()),
                _ => String::new(),
            };
            self.pending
                .insert(key.into(), (value.into(), label, Instant::now() + SETTLE));
        }
        self.rebuild(st);
    }

    fn flush(&mut self, all: bool) {
        let now = Instant::now();
        let due: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, (.., at))| all || *at <= now)
            .map(|(k, _)| k.clone())
            .collect();
        for key in due {
            let Some((value, label, _)) = self.pending.remove(&key) else {
                continue;
            };
            let Some((category, name)) = key.split_once('/') else {
                continue;
            };
            if category == "voice" {
                self.net.daemon(&format!("voice {name} {value}"));
                continue;
            }
            let value = encode(&value);
            self.net.get(&match category {
                "sched" => format!("/schedule/set?key={name}&value={value}"),
                "panel" => format!("/panel/set?profile={value}"),
                "input" => format!(
                    "/inputs/set?id={name}&icon={value}&label={}",
                    encode(&label)
                ),
                _ => format!("/settings/set?category={category}&key={name}&value={value}"),
            });
            if key == "picture/backlight" {
                self.next_poll = Some(now + Duration::from_millis(1500));
            }
            if key == "picture/pictureMode" {
                // Every picture mode has its own values: read them all again.
                self.touched.clear();
                self.next_poll = Some(now + Duration::from_millis(1200));
            }
        }
    }

    pub fn activate(&mut self, st: &mut State) -> Option<Request> {
        let i = self.level().row;
        let row = self.rows.get(i)?.clone();
        let toast = |s: &str| Some(Request::Toast(s.into()));
        match row.act.clone() {
            Do::Nothing => {}
            Do::Slide { .. } => {
                self.adjust(1, st);
            }
            Do::Select { choices, .. } => {
                let at = choices
                    .iter()
                    .position(|(_, n)| row.show == Show::Stepper(n.clone()))
                    .unwrap_or(0);
                self.push(Page::Pick(row.label.clone(), i), at, st);
            }
            Do::Choose(id) => {
                if let Some(Page::Pick(_, below)) = self.page().cloned() {
                    self.pop(st);
                    if let Some(parent) = self.rows.get(below).cloned() {
                        if let Do::Select { key, .. } = &parent.act {
                            let key = key.clone();
                            self.set(&key, &id, &parent, st);
                        }
                    }
                }
            }
            Do::Toggle(key) => {
                let on = st.values.get(&key).map(String::as_str) == Some("on");
                self.set(&key, if on { "off" } else { "on" }, &row, st);
            }
            Do::Pref(key, default) => {
                let on = !st.flag(key, default);
                st.prefs.insert(key.into(), Value::Bool(on));
                self.net.save_prefs(&format!("{{\"{key}\":{on}}}"));
                self.rebuild(st);
            }
            Do::Early(on) => {
                // The daemon says how it went.
                self.net.daemon(if on { "early on" } else { "early off" });
                st.early = Some(on);
                self.rebuild(st);
            }
            Do::Voice(on) => {
                self.net.daemon(if on { "voice on" } else { "voice off" });
                if let Some(voice) = &mut st.voice {
                    voice.working(on);
                }
                self.rebuild(st);
            }
            Do::System(key) => {
                let on = if st.system(key) { "off" } else { "on" };
                self.net.get(&format!("/system/set?key={key}&value={on}"));
            }
            Do::Open(page) => {
                if let Page::Camera(id) = &page {
                    st.form = camera_form(st, id.as_deref());
                }
                self.push(page, 0, st);
            }
            Do::Night(on) => {
                if let Some(Value::Obj(m)) = st.replies.get_mut("/status") {
                    m.insert("night".into(), Value::Bool(on));
                }
                self.net
                    .get(&format!("/set?night={}", if on { "on" } else { "off" }));
                // The TV needs a moment; then show what it made of it.
                self.next_poll = Some(Instant::now() + Duration::from_secs(4));
                self.touched.clear();
                self.rebuild(st);
            }
            Do::Clip(id) => {
                let mut off = st.list("aerialsOff");
                if off.contains(&id) {
                    off.retain(|o| *o != id);
                } else if st.clips.iter().filter(|c| !off.contains(&c.id)).count() <= 1 {
                    return toast("At least one video has to stay on");
                } else {
                    off.push(id);
                }
                self.save_list("aerialsOff", off, st);
            }
            Do::Tile(id) => {
                let (key, list) = st.set_tile(&id, !st.has_tile(&id));
                self.save_list(key, list, st);
            }
            Do::Edit(field) => {
                let text = st.form.get(field).cloned().unwrap_or_default();
                self.keyboard = Some(Keyboard::new(field, &row.label, text));
            }
            Do::EditPref(key) => {
                let mut keyboard = Keyboard::new(key, &row.label, st.pref(key, ""));
                keyboard.pref = true;
                self.keyboard = Some(keyboard);
            }
            Do::FindPlace => {
                self.keyboard = Some(Keyboard::new(PLACE, &row.label, String::new()));
            }
            Do::TakePlace(place) => {
                let place = Value::Str(place);
                self.net
                    .save_prefs(&format!("{{\"weatherPlace\":{}}}", json(&place)));
                st.prefs.insert("weatherPlace".into(), place);
                st.places = Places::Nothing;
                self.rebuild(st);
            }
            Do::Rename => {
                let name = st.text("/system", &["name"]).unwrap_or_default();
                self.keyboard = Some(Keyboard::new(TV_NAME, &row.label, name));
            }
            Do::Call(path) => {
                self.net.get(&path);
                if path.contains("openLg") {
                    self.close();
                }
            }
            Do::Confirm(path) => {
                if self
                    .confirm
                    .take()
                    .is_some_and(|(p, t)| p == path && t.elapsed() < Duration::from_secs(5))
                {
                    self.net.get(&path);
                    return toast("Restarting …");
                }
                self.confirm = Some((path, Instant::now()));
                return toast("Press OK again to confirm");
            }
            Do::Leave(id) => {
                self.close();
                return Some(Request::Launch(id));
            }
            Do::Reload => self.load(st),
            Do::Update(install) => {
                self.net.daemon(if install {
                    "update install"
                } else {
                    "update check"
                });
                if !install {
                    st.update = Update::Checking;
                }
                self.rebuild(st);
            }
            Do::StartSaver => {
                self.close();
                return Some(Request::StartSaver);
            }
            Do::Restart => return Some(Request::Restart),
            Do::ReadServer => return Some(Request::ReadServer),
            Do::ClearPref(key) => {
                self.net.save_prefs(&format!("{{\"{key}\":\"\"}}"));
                st.prefs.insert(key.into(), Value::Str(String::new()));
                self.focus(0);
                self.rebuild(st);
            }
            Do::OpenCamera(id) => {
                self.close();
                return Some(Request::OpenCamera(id));
            }
            Do::SaveCamera(id) => {
                let mut query: Vec<String> =
                    id.iter().map(|id| format!("id={}", encode(id))).collect();
                query.extend(st.form.iter().map(|(k, v)| format!("{k}={}", encode(v))));
                self.net.get(&format!("/cameras/set?{}", query.join("&")));
            }
            Do::DeleteCamera(id) => {
                let path = format!("/cameras/delete?id={}", encode(&id));
                if self.confirm.take().is_some_and(|(p, _)| p == path) {
                    self.net.get(&path);
                } else {
                    self.confirm = Some((path, Instant::now()));
                    return toast("Press OK again to delete");
                }
            }
        }
        None
    }

    fn finish_typing(&mut self, st: &mut State) {
        if let Some(k) = self.keyboard.take() {
            if k.pref {
                let text = Value::Str(k.text.trim().into());
                self.net
                    .save_prefs(&format!("{{\"{}\":{}}}", k.field, json(&text)));
                st.prefs.insert(k.field.into(), text);
            } else if k.field == PLACE {
                let text = k.text.trim();
                if !text.is_empty() {
                    self.net
                        .daemon(&format!("places {} {text}", crate::lang::code()));
                    st.places = Places::Searching;
                }
            } else if k.field == TV_NAME {
                let name = k.text.trim();
                if !name.is_empty() {
                    self.net
                        .get(&format!("/system/set?key=name&value={}", encode(name)));
                }
            } else {
                st.form.insert(k.field, k.text);
            }
            self.rebuild(st);
        }
    }

    fn save_list(&mut self, key: &str, list: Vec<String>, st: &mut State) {
        let v = Value::Arr(list.into_iter().map(Value::Str).collect());
        self.net.save_prefs(&format!("{{\"{key}\":{}}}", json(&v)));
        st.prefs.insert(key.into(), v);
        self.rebuild(st);
    }

    fn move_clip(&mut self, key: Key, st: &mut State) -> Option<Request> {
        let i = self.level().row;
        let to = match key {
            Key::Up if i > 0 => i - 1,
            Key::Down if i + 1 < st.clips.len() => i + 1,
            Key::Ok | Key::Back => {
                self.moving = false;
                let order = st.clips.iter().map(|c| c.id.clone()).collect();
                self.save_list("screensaverOrder", order, st);
                return None;
            }
            _ => return None,
        };
        st.clips.swap(i, to);
        self.rebuild(st);
        self.row_focus.swap(i, to);
        self.focus(to);
        None
    }

    pub fn pointer(&mut self, x: f32, y: f32, click: bool, st: &mut State) -> Option<Request> {
        if let Some(k) = &mut self.keyboard {
            if k.pointer(x, y, click) {
                self.finish_typing(st);
            }
            return None;
        }
        // The last hit wins: controls are registered after the row they sit on.
        let (_, hit) = *self.hits.iter().rev().find(|(r, _)| r.has(x, y))?;
        match hit {
            Hit::Row(i) | Hit::Minus(i) | Hit::Plus(i) => {
                self.level().row = i;
                if click {
                    match hit {
                        Hit::Minus(_) => drop(self.adjust(-1, st)),
                        Hit::Plus(_) => drop(self.adjust(1, st)),
                        _ => return self.activate(st),
                    }
                }
            }
        }
        None
    }

    /// Advance animations and timers. True while something moves.
    pub fn step(&mut self, dt: f32, st: &mut State) -> bool {
        self.flush(false);
        if self.is_open() && self.next_poll.is_some_and(|t| t <= Instant::now()) {
            self.load(st);
        }
        let mut busy = self.shown.step(dt, 0.35);
        if self.stack.is_empty() || !busy && self.shown.x == 0.0 {
            return busy;
        }
        busy |= self.swap.step(dt, 0.42);
        if self.swap.x > 0.97 {
            self.leaving = None;
        }
        // The new list has to arrive before a row lights up.
        let arrived = self.leaving.is_none() || self.swap.x > 0.8;
        let row = self.level().row;
        busy |= self.level().scroll.step(dt, 0.3);
        let ease = 1.0 - (-dt / 0.045).exp();
        let mut go = |v: &mut f32, to: f32| {
            if (*v - to).abs() < 0.004 {
                *v = to;
            } else {
                *v += (to - *v) * ease;
                busy = true;
            }
        };
        for (i, v) in self.row_focus.iter_mut().enumerate() {
            go(v, f32::from(i == row && arrived));
        }
        if let Some((.., v)) = &mut self.pressed {
            go(v, 0.0);
            if *v == 0.0 {
                self.pressed = None;
            }
        }
        let at = (self.stack.len(), row);
        if self.resting.0 != at {
            self.resting = (at, 0.0);
        } else if self.passing().is_some() {
            self.resting.1 += dt;
            busy = true;
        }
        busy
    }

    /// How far the focused label has moved to show its end; `None` once it has.
    fn passing(&self) -> Option<f32> {
        let (before, speed, after) = PASS;
        let way = self.overflow.get();
        let t = self.resting.1 - before;
        (way > 0.0 && t < way / speed + after).then(|| (t * speed).clamp(0.0, way))
    }

    pub fn draw(
        &mut self,
        g: &Gfx,
        st: &State,
        backdrop: Option<&Tex>,
        thumbs: &HashMap<String, Tex>,
        clock: &str,
    ) {
        if self.stack.is_empty() {
            return;
        }
        self.hits.clear();
        self.overflow.set(0.0);
        let full = rect(0.0, 0.0, W, H);
        match backdrop {
            Some(b) => g.image(b, full, 1.0),
            None => {
                g.fill(full, rgb(0x2c2d30));
                g.fade_down(full, BLACK.a(0.25));
            }
        }
        let t = self.swap.x;
        let quiet = WHITE.a(0.3);
        let title = |text: &str, alpha: f32| {
            g.text(
                Style::Title2,
                W / 2.0,
                91.0,
                Align::Center,
                text,
                quiet.a(alpha),
            );
        };
        let right = LIST_X + LIST_W - INSET;
        g.text(Style::Row, right, 91.0, Align::Right, clock, quiet);
        self.draw_tile(g, st, thumbs);

        let mut hits = Vec::new();
        let towards = self.leaving.as_ref().map_or(0.0, |l| l.towards);
        if let Some(l) = &self.leaving {
            let alpha = 1.0 - (t * 1.5).min(1.0);
            title(&l.title, alpha);
            let list = (&l.rows[..], &l.row_focus[..], l.scroll);
            self.draw_list(g, list, (-TRAVEL * t * towards, alpha), thumbs, None);
        }
        let name = self.page().map(|p| p.title(st)).unwrap_or_default();
        title(&name, t);
        let scroll = self.stack.last().map_or(0.0, |l| l.scroll.x);
        let list = (&self.rows[..], &self.row_focus[..], scroll);
        let place = (TRAVEL * (1.0 - t) * towards, t);
        self.draw_list(g, list, place, thumbs, Some(&mut hits));
        self.hits.append(&mut hits);
        if let Some(k) = &mut self.keyboard {
            k.draw(g);
        }
    }

    /// `list` is rows, their focus and how far they are scrolled; `place` how far aside they are, and their opacity. Only
    /// the current list takes clicks.
    fn draw_list(
        &self,
        g: &Gfx,
        (rows, focus, scroll): (&[Row], &[f32], f32),
        (aside, alpha): (f32, f32),
        thumbs: &HashMap<String, Tex>,
        mut hits: Option<&mut Vec<(Rect, Hit)>>,
    ) {
        // Rows fade out towards both ends instead of being cut.
        let fade = |cy: f32| {
            let top = ((cy - LIST_TOP + ROW_H / 2.0) / ROW_H).clamp(0.0, 1.0);
            let bottom = ((H + 10.0 - cy) / 90.0).clamp(0.0, 1.0);
            top * bottom * alpha
        };
        let chosen = self.stack.last().map(|l| l.row).filter(|_| hits.is_some());
        for (i, (row, top)) in rows.iter().zip(tops(rows)).enumerate() {
            let r = rect(LIST_X + aside, LIST_TOP + top - scroll, LIST_W, ROW_H);
            if r.y > H + HEADING {
                break;
            }
            if r.y < LIST_TOP - PITCH {
                continue;
            }
            if !row.section.is_empty() {
                let cy = r.mid() - HEADING_UP;
                g.faded(fade(cy), || {
                    let title = row.section.to_uppercase();
                    let ink = WHITE.a(0.42);
                    g.text(Style::Section, r.x + INSET, cy, Align::Left, &title, ink);
                });
            }
            let f = focus.get(i).copied().unwrap_or(0.0);
            g.faded(fade(r.mid()), || {
                let hit = self.draw_row(g, i, row, r, (f, chosen == Some(i)), thumbs);
                if let Some(hits) = &mut hits {
                    hits.extend(hit);
                }
            });
        }
    }

    /// The large tile: what the page is about, or a preview, with the focused row explained below it.
    fn draw_tile(&self, g: &Gfx, st: &State, thumbs: &HashMap<String, Tex>) {
        let Some(level) = self.stack.last() else {
            return;
        };
        let row = self.focused();
        // In the first list the tile announces where OK leads; deeper down it stays with the page.
        let icon = match (&level.page, row.map(|r| &r.act)) {
            (Page::Root, Some(Do::Open(page))) => page.icon(),
            (Page::Pick(..), _) => self.stack[self.stack.len() - 2].page.icon(),
            (page, _) => page.icon(),
        };
        let middle = TILE.x + TILE.w / 2.0;
        if let Some(t) = row
            .and_then(|r| r.thumb.as_ref())
            .and_then(|id| thumbs.get(id))
        {
            let h = TILE.w * t.h / t.w;
            let r = rect(TILE.x, TILE.mid() - h / 2.0, TILE.w, h);
            g.shadow(r.down(20.0), 40.0, 48, BLACK.a(0.5));
            g.image(t, r, 1.0);
        } else if let Some(code) = guest_code(st).filter(|_| level.page == Page::ShareWifi) {
            draw_code(g, TILE, &code);
        } else if level.page == Page::Server {
            draw_code(g, TILE, GUIDE);
        } else if self.stack.iter().any(|l| l.page == Page::Layout) {
            draw_layout(g, Look::read(&self.chosen(st)));
        } else {
            g.continuous(TILE, TILE_CORNER, WHITE.a(0.25));
            g.icon(icon, 224, middle, TILE.mid(), BLACK.a(0.6));
        }
        if let Some(row) = row {
            g.paragraph(
                Style::Body,
                middle,
                TILE.y + TILE.h + 57.0,
                860.0,
                36.0,
                &row.hint,
                WHITE.a(0.5),
            );
        }
    }

    /// The preferences as if the focused choice had been made, for a preview of it.
    fn chosen(&self, st: &State) -> State {
        let mut prefs = st.prefs.clone();
        if let [.., below, Level {
            page: Page::Pick(_, row),
            ..
        }] = &self.stack[..]
        {
            let row = below.page.rows(st).into_iter().nth(*row).map(|r| r.act);
            if let (Some(Do::Select { key, .. }), Some(Do::Choose(id))) =
                (row, self.focused().map(|r| &r.act))
            {
                let key = key.trim_start_matches("local/");
                prefs.insert(key.into(), Value::Str(id.clone()));
            }
        }
        State {
            prefs,
            ..State::default()
        }
    }

    fn draw_row(
        &self,
        g: &Gfx,
        i: usize,
        row: &Row,
        r: Rect,
        (f, focused): (f32, bool),
        thumbs: &HashMap<String, Tex>,
    ) -> Vec<(Rect, Hit)> {
        let cell = r;
        let r = r.grow(REACH * f);
        let r = if self.moving && focused {
            r.grow(5.0)
        } else {
            r
        };
        let radius = r.h / 2.0;
        // What cannot be changed has no surface, only its place in the list.
        if !row.is_info() {
            g.round(r, radius, WHITE.a(0.1 * (1.0 - f)));
        }
        highlight(g, r, radius, f);
        let mut hits = vec![(r, Hit::Row(i))];

        let ink = WHITE.mix(BLACK, f);
        let soft = WHITE.a(0.4).mix(BLACK.a(0.42), f);
        let cy = r.mid();
        let mut x = cell.x + INSET;
        if let Some(t) = row.thumb.as_ref().and_then(|id| thumbs.get(id)) {
            g.image(t, rect(x, cy - 23.0, 82.0, 46.0), 1.0);
            x += 82.0 + 20.0;
        }
        let mut right = cell.right() - INSET;
        if row.leads_on() || matches!(row.show, Show::Field(_)) {
            g.icon(Icon::Chevron, 68, right - 13.0, cy, soft);
            right -= 52.0;
        }
        let half = (right - x) * 0.5;
        // The label gets what the value leaves, the value at least half of the row.
        let label = |used: f32| {
            let max = right - x - if used > 0.0 { used + 24.0 } else { 0.0 };
            let over = g.text_width(Style::Row, &row.label) - max;
            if focused && over > 0.0 {
                self.overflow.set(over);
            }
            match self.passing().filter(|_| focused && over > 0.0) {
                Some(way) => g.clipped(rect(x, cell.y, max, ROW_H), || {
                    g.text(Style::Row, x - way, cy, Align::Left, &row.label, ink);
                }),
                None => g.text_fit(Style::Row, x, cy, Align::Left, max, &row.label, ink),
            }
        };
        let value = |text: &str, right: f32| {
            let free = right - x - g.text_width(Style::Row, &row.label) - 24.0;
            let max = free.max(half);
            g.text_fit(Style::Row, right, cy, Align::Right, max, text, soft);
            g.text_width(Style::Row, text).min(max)
        };

        match &row.show {
            Show::Stepper(text) if matches!(row.act, Do::Slide { .. }) => {
                // The buttons for the pointer appear with the focus and push the value inwards.
                const BUTTON: f32 = 46.0;
                const ROOM: f32 = 130.0;
                let w = g.text_width(Style::Row, text);
                let (minus, plus) = (
                    right - ROOM - 1.5 * BUTTON + 8.0,
                    right - BUTTON / 2.0 + 8.0,
                );
                let centre = right - w / 2.0;
                let centre = centre + ((minus + plus) / 2.0 - centre) * f;
                label(w.max((ROOM + 2.0 * BUTTON) * f));
                g.text(
                    Style::Row,
                    centre,
                    cy,
                    Align::Center,
                    text,
                    soft.mix(ink, f),
                );
                if f < 0.01 {
                    return hits;
                }
                for (dir, cx, icon) in [(-1, minus, Icon::Minus), (1, plus, Icon::Plus)] {
                    let hit = self
                        .pressed
                        .filter(|(p, d, _)| *p == i && *d == dir)
                        .map_or(0.0, |(.., v)| v);
                    let d = rect(cx - BUTTON / 2.0, cy - BUTTON / 2.0, BUTTON, BUTTON);
                    let d = d.grow(4.0 * hit);
                    g.round(d, d.w / 2.0, BLACK.a((0.08 + 0.14 * hit) * f));
                    g.icon(icon, 34, cx, cy, BLACK.a(0.8 * f));
                    hits.push((
                        d.grow(8.0),
                        if dir < 0 { Hit::Minus(i) } else { Hit::Plus(i) },
                    ));
                }
            }
            Show::Stepper(text) | Show::Info(text) | Show::More(text) | Show::Field(text) => {
                label(value(text, right));
            }
            Show::Switch(on) => label(value(tr(if *on { "On" } else { "Off" }), right)),
            Show::Check(on) => {
                label(50.0);
                if *on {
                    g.icon(Icon::Check, 44, right - 14.0, cy, soft);
                }
            }
            Show::Status(text, level) => {
                let w = value(text, right);
                label(w + 34.0);
                let dot = rect(right - w - 34.0, cy - 7.0, 14.0, 14.0);
                g.round(dot, 7.0, LEVELS[*level]);
            }
            Show::Meter(pct, text, level) => {
                const BAR: f32 = 110.0;
                let w = value(text, right);
                label(w + BAR + 24.0);
                let bar = rect(right - w - 24.0 - BAR, cy - 4.0, BAR, 8.0);
                g.round(bar, 4.0, WHITE.a(0.16).mix(BLACK.a(0.14), f));
                let fill = Rect {
                    w: (bar.w * pct.clamp(0.0, 100.0) / 100.0).max(8.0),
                    ..bar
                };
                // Colour is for what needs attention.
                let ink = if *level == 0 {
                    WHITE.a(0.6).mix(BLACK.a(0.6), f)
                } else {
                    LEVELS[*level]
                };
                g.round(fill, 4.0, ink);
            }
        }
        hits
    }
}

/// Where each row starts, from the top of the list.
fn tops(rows: &[Row]) -> Vec<f32> {
    let mut y = 0.0;
    let place = |(i, row): (usize, &Row)| {
        if !row.section.is_empty() {
            y += if i == 0 { FIRST_HEADING } else { HEADING };
        }
        let top = y;
        y += PITCH;
        top
    };
    rows.iter().enumerate().map(place).collect()
}

/// The home screen in small, the way the choices on the page Layout make it look.
fn draw_layout(g: &Gfx, look: Look) {
    let k = TILE.w / W;
    let screen = rect(TILE.x, TILE.mid() - H * k / 2.0, TILE.w, H * k);
    g.shadow(screen.down(20.0), 30.0, 48, BLACK.a(0.4));
    g.round(screen, 30.0, rgb(0x3b4c68));
    g.clipped(screen, || {
        for i in 0..2 * look.grid.cols {
            let (x, y) = look.grid.slot(i);
            let r = rect(
                screen.x + x * k,
                screen.y + y * k,
                look.grid.w * k,
                look.grid.h * k,
            );
            if look.glass != Material::None && i == 0 {
                let shelf = rect(
                    r.x,
                    r.y,
                    screen.right() - 2.0 * (r.x - screen.x) - screen.x,
                    r.h,
                );
                g.continuous(shelf.grow(11.0), 26.0, WHITE.a(0.2));
            }
            let first = i == 0;
            let r = r.grow(if first { 3.0 } else { 0.0 });
            g.round(r, 7.0, WHITE.a(if first { 0.95 } else { 0.4 }));
            let name = rect(r.x + r.w * 0.25, r.y + r.h + 9.0, r.w * 0.5, 4.0);
            let shown = if first { look.names.1 } else { look.names.0 };
            g.round(name, 2.0, WHITE.a(0.7 * shown));
        }
    });
}

const LEVELS: [Color; 3] = [GREEN, ORANGE, RED];

/// The white focus platter of tvOS lists.
pub fn highlight(g: &Gfx, r: Rect, radius: f32, amount: f32) {
    if amount > 0.0 {
        g.shadow(r.down(10.0), radius, 24, BLACK.a(0.4 * amount));
        g.round(r, radius, WHITE.a(amount));
    }
}

/// tvOS switch, right-aligned at `right`; `on` and `focus` are eased 0..1.
pub fn switch(g: &Gfx, right: f32, cy: f32, on: f32, focus: f32) {
    let r = rect(right - 78.0, cy - 22.0, 78.0, 44.0);
    g.round(
        r,
        22.0,
        WHITE.a(0.22).mix(BLACK.a(0.18), focus).mix(GREEN, on),
    );
    let knob = rect(r.x + 3.0 + 34.0 * on, r.y + 3.0, 38.0, 38.0);
    g.shadow(knob.down(2.0), 19.0, 6, BLACK.a(0.35));
    g.round(knob, 19.0, WHITE);
}

fn camera_form(st: &State, id: Option<&str>) -> HashMap<&'static str, String> {
    let name = match st.replies.get("/cameras").and_then(|r| r.get("cameras")) {
        Some(Value::Arr(a)) => a
            .iter()
            .find(|c| id.is_some() && c.get("id").and_then(Value::as_str) == id)
            .and_then(|c| c.get("name")?.as_str()),
        _ => None,
    };
    // The stored address may hold a password and is never sent back to the screen.
    HashMap::from([
        ("name", name.unwrap_or_default().to_owned()),
        ("url", String::new()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(values: &[(&str, &str)]) -> (Menu, State) {
        let mut st = State::default();
        let known = values.iter().map(|(k, v)| ((*k).into(), (*v).into()));
        st.values.extend(known);
        let mut menu = Menu::new(Net::silent());
        menu.open(&mut st);
        (menu, st)
    }

    #[test]
    fn right_leads_on_and_left_leads_back() {
        let (mut menu, mut st) = open(&[("picture/pictureMode", "cinema")]);
        menu.key(Key::Right, &mut st);
        assert_eq!(menu.page(), Some(&Page::Picture));
        let mode =
            |r: &Row| matches!(r.act, Do::Select { ref key, .. } if key.ends_with("pictureMode"));
        let row = menu.rows.iter().position(mode).unwrap();
        menu.focus(row);
        menu.key(Key::Right, &mut st);
        assert!(matches!(menu.page(), Some(Page::Pick(..))));
        assert_eq!(menu.focused().unwrap().show, Show::Check(true));
        menu.key(Key::Left, &mut st);
        menu.key(Key::Left, &mut st);
        assert_eq!(menu.page(), Some(&Page::Root));
    }

    #[test]
    fn left_and_right_move_a_value_and_stay() {
        let (mut menu, mut st) = open(&[("picture/backlight", "40")]);
        menu.key(Key::Ok, &mut st);
        menu.key(Key::Right, &mut st);
        assert_eq!(st.values["picture/backlight"], "45");
        menu.key(Key::Left, &mut st);
        menu.key(Key::Left, &mut st);
        assert_eq!(st.values["picture/backlight"], "35");
        assert_eq!(menu.page(), Some(&Page::Picture));
    }

    #[test]
    fn headings_push_rows_down() {
        let (mut menu, _) = open(&[]);
        let row = |section: &str| Row {
            section: section.into(),
            ..menu_row()
        };
        menu.rows = vec![row("A"), row(""), row("B")];
        assert_eq!(menu.tops(), [45.0, 125.0, 285.0]);
        menu.rows[0].section.clear();
        assert_eq!(menu.tops(), [0.0, 80.0, 240.0]);
    }

    fn menu_row() -> Row {
        Page::Root.rows(&State::default()).remove(0)
    }

    #[test]
    fn a_long_label_passes_by_once() {
        let (mut menu, mut st) = open(&[]);
        assert_eq!(menu.passing(), None);
        menu.overflow.set(110.0);
        let mut furthest = 0.0f32;
        for _ in 0..400 {
            menu.step(0.016, &mut st);
            furthest = furthest.max(menu.passing().unwrap_or(0.0));
        }
        assert_eq!((furthest, menu.passing()), (110.0, None));
    }
}
