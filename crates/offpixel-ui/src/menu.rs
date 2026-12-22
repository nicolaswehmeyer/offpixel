//! The settings menu: sections on a floating glass card at the left, rows of the open page at the right.
//! Layout and behaviour follow tvOS Settings; what the rows are is decided in `pages`.

use crate::gfx::{rect, rgb, Align, Color, Gfx, Icon, Spring, Style, Tex, BLACK, H, W, WHITE};
use crate::keyboard::Keyboard;
use crate::net::{encode, Net};
use crate::pages::{guest_code, pick_rows, Do, Page, Places, Row, Show, State, Update, SECTIONS};
use crate::sdl::Rect;
use crate::{json, Key, Request};
use offpixel_json::Value;
use qrcodegen::{QrCode, QrCodeEcc};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const GREEN: Color = rgb(0x30d158);
const ORANGE: Color = rgb(0xff9230);
const RED: Color = rgb(0xff4245);

// Measured from tvOS Settings: centred title, a large tile with the description below it at the left, one
// list at the right that is navigated into.
const LIST_X: f32 = 1014.0;
const LIST_W: f32 = 810.0;
const LIST_TOP: f32 = 190.0;
const ROW_H: f32 = 74.0;
const PITCH: f32 = 84.0;
const RADIUS: f32 = 20.0;
/// How far the focused row reaches out at each side.
const REACH: f32 = 14.0;
const VIEW_H: f32 = H - LIST_TOP - 60.0;
const TILE: Rect = Rect {
    x: 165.0,
    y: 236.0,
    w: 570.0,
    h: 570.0,
};
/// Width of the control at the right of a row.
const CONTROL: f32 = 340.0;

/// Wait for more presses before a value is sent to the TV.
const SETTLE: Duration = Duration::from_millis(350);
/// Ignore polled values this long after the user changed one.
const FRESH: Duration = Duration::from_secs(6);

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

/// The fields of the keyboard that are neither a preference nor part of a form.
const TV_NAME: &str = "tvName";
const PLACE: &str = "place";

pub struct Menu {
    pub shown: Spring,
    net: Net,
    stack: Vec<Level>,
    rows: Vec<Row>,
    row_focus: Vec<f32>,
    knobs: Vec<f32>,
    swap: Spring,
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
            knobs: Vec::new(),
            swap: Spring::at(1.0),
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
        self.stack.push(Level {
            page,
            row,
            scroll: Spring::default(),
        });
        self.swap = Spring::at(0.0);
        self.swap.to = 1.0;
        self.enter(st);
        let scroll = &mut self.level().scroll;
        scroll.x = scroll.to;
    }

    /// True if there was a sub-page to leave.
    fn pop(&mut self, st: &mut State) -> bool {
        if self.stack.len() < 2 {
            return false;
        }
        self.stack.pop();
        self.swap = Spring::at(0.0);
        self.swap.to = 1.0;
        self.enter(st);
        true
    }

    fn enter(&mut self, st: &mut State) {
        self.row_focus.clear();
        self.knobs.clear();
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
        for (i, row) in self.rows.iter().enumerate() {
            // A switch seen for the first time appears in place instead of sliding there.
            if i >= self.knobs.len() {
                self.knobs.push(if row.show == Show::Switch(true) {
                    1.0
                } else {
                    0.0
                });
            }
        }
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
                if !matches!(category, "local" | "sched" | "input" | "panel") {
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

    fn scroll(&mut self) {
        let n = self.rows.len() as f32;
        let level = self.level();
        let y = level.row as f32 * PITCH;
        // Keep a neighbour visible above and below so the list never looks as if it ended there.
        let max = (n * PITCH - VIEW_H).max(0.0);
        let to = level
            .scroll
            .to
            .clamp(y + 2.0 * PITCH - VIEW_H, (y - PITCH).max(0.0))
            .clamp(0.0, max);
        level.scroll.to = to;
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
                self.adjust(1, st);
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
        match &row.act {
            Do::Slide {
                key,
                min,
                max,
                step,
            } => {
                let Some(now) = st.values.get(key).and_then(|v| v.parse::<f32>().ok()) else {
                    return true;
                };
                let to = (now as i32 + dir * step).clamp(*min, *max);
                self.pressed = Some((i, dir, 1.0));
                self.set(key, &to.to_string(), &row, st);
            }
            Do::Select { key, choices, .. } => {
                let Show::Stepper(shown) = &row.show else {
                    return true;
                };
                let Some(at) = choices.iter().position(|(_, name)| name == shown) else {
                    return true;
                };
                let to = (at as i32 + dir).rem_euclid(choices.len() as i32) as usize;
                self.pressed = Some((i, dir, 1.0));
                self.set(key, &choices[to].0, &row, st);
            }
            Do::Toggle(_) | Do::Pref(..) | Do::System(..) | Do::Clip(_) | Do::Night(_) => {
                if row.show != Show::Switch(dir > 0) {
                    self.activate(st);
                }
            }
            _ => return false,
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
        self.knobs.swap(i, to);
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
        busy |= self.swap.step(dt, 0.3);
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
            go(v, f32::from(i == row));
        }
        for (v, r) in self.knobs.iter_mut().zip(&self.rows) {
            go(v, f32::from(r.show == Show::Switch(true)));
        }
        if let Some((.., v)) = &mut self.pressed {
            go(v, 0.0);
            if *v == 0.0 {
                self.pressed = None;
            }
        }
        busy
    }

    pub fn draw(
        &mut self,
        g: &Gfx,
        st: &State,
        backdrop: Option<&Tex>,
        thumbs: &HashMap<String, Tex>,
    ) {
        if self.stack.is_empty() {
            return;
        }
        self.hits.clear();
        let full = rect(0.0, 0.0, W, H);
        g.fill(full, rgb(0x1c1d22));
        if let Some(b) = backdrop {
            g.image(b, full, 1.0);
        }
        g.fill(full, rgb(0x101014).a(0.62));
        g.fade_down(full, BLACK.a(0.25));

        let title = self.page().map(|p| p.title(st)).unwrap_or_default();
        g.text(
            Style::Title3,
            W / 2.0,
            96.0,
            Align::Center,
            &title,
            WHITE.a(0.62 * self.swap.x),
        );
        self.draw_tile(g, st, thumbs);

        let slide = 40.0 * (1.0 - self.swap.x);
        let scroll = self.stack.last().map_or(0.0, |l| l.scroll.x);
        let mut hits = Vec::new();
        // The clip leaves room for shadows; rows fade out towards both ends instead of being cut.
        g.clipped(
            rect(LIST_X - 60.0, LIST_TOP - 40.0, LIST_W + 120.0, H),
            || {
                for i in 0..self.rows.len() {
                    let r = rect(
                        LIST_X + slide,
                        LIST_TOP + i as f32 * PITCH - scroll,
                        LIST_W,
                        ROW_H,
                    );
                    if r.y < LIST_TOP - PITCH || r.y > H {
                        continue;
                    }
                    let top = ((r.y - LIST_TOP + ROW_H) / ROW_H).clamp(0.0, 1.0);
                    let bottom = ((H - 20.0 - r.y) / 100.0).clamp(0.0, 1.0);
                    g.faded(top * bottom * self.swap.x, || {
                        self.draw_row(g, i, r, thumbs, &mut hits)
                    });
                }
            },
        );
        self.hits.append(&mut hits);
        if let Some(k) = &mut self.keyboard {
            k.draw(g);
        }
    }

    /// The large tile: what the page is about, or a preview, with the focused row explained below it.
    fn draw_tile(&self, g: &Gfx, st: &State, thumbs: &HashMap<String, Tex>) {
        let Some(level) = self.stack.last() else {
            return;
        };
        // In the first list the tile announces where OK leads; deeper down it stays with the page.
        let icon = match &level.page {
            Page::Root => SECTIONS
                .get(level.row)
                .map_or(Icon::Gear, |(.., icon)| *icon),
            Page::Pick(..) => self.stack[self.stack.len() - 2].page.icon(),
            page => page.icon(),
        };
        let row = self.focused();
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
        } else {
            g.round(TILE, 128.0, WHITE.a(0.15));
            g.icon(icon, 240, middle, TILE.mid(), WHITE.a(0.88));
        }
        if let Some(row) = row {
            g.paragraph(
                Style::Caption1,
                middle,
                TILE.y + TILE.h + 44.0,
                TILE.w + 60.0,
                34.0,
                &row.hint,
                WHITE.a(0.62),
            );
        }
    }

    fn draw_row(
        &self,
        g: &Gfx,
        i: usize,
        r: Rect,
        thumbs: &HashMap<String, Tex>,
        hits: &mut Vec<(Rect, Hit)>,
    ) {
        let row = &self.rows[i];
        let f = self.row_focus.get(i).copied().unwrap_or(0.0);
        let lifted = self.moving && self.stack.last().is_some_and(|l| l.row == i);
        let cell = r;
        let r = rect(
            r.x - REACH * f,
            r.y - 3.0 * f,
            r.w + 2.0 * REACH * f,
            r.h + 6.0 * f,
        );
        let r = if lifted { r.grow(6.0) } else { r };
        g.round(r, RADIUS, WHITE.a(0.09 * (1.0 - f)));
        highlight(g, r, RADIUS, f);
        hits.push((r, Hit::Row(i)));

        let ink = WHITE.a(0.95).mix(BLACK, f);
        let soft = WHITE.a(0.55).mix(BLACK.a(0.55), f);
        let cy = r.mid();
        let mut x = cell.x + 26.0;
        if let Some(t) = row.thumb.as_ref().and_then(|id| thumbs.get(id)) {
            g.image(t, rect(cell.x + 14.0, cy - 26.0, 92.0, 52.0), 1.0);
            x = cell.x + 126.0;
        }
        let right = cell.right() - 18.0;
        let control = right - CONTROL;
        let label_max = |used: f32| (right - used - x - 24.0).max(160.0);
        let label = |max: f32| g.text_fit(Style::Body, x, cy, Align::Left, max, &row.label, ink);

        match &row.show {
            Show::Stepper(value) => {
                label(control - x - 24.0);
                for (dir, cx, icon) in [
                    (-1, control + 24.0, Icon::Minus),
                    (1, right - 24.0, Icon::Plus),
                ] {
                    let hit = self
                        .pressed
                        .filter(|(p, d, _)| *p == i && *d == dir)
                        .map_or(0.0, |(.., v)| v);
                    let d = rect(cx - 23.0, cy - 23.0, 46.0, 46.0).grow(6.0 * hit);
                    g.round(
                        d,
                        d.w / 2.0,
                        WHITE.a(0.10).mix(BLACK.a(0.08 + 0.12 * hit), f),
                    );
                    g.icon(icon, 34, cx, cy, ink);
                    hits.push((
                        d.grow(8.0),
                        if dir < 0 { Hit::Minus(i) } else { Hit::Plus(i) },
                    ));
                }
                g.text_fit(
                    Style::Body,
                    (control + right) / 2.0,
                    cy,
                    Align::Center,
                    CONTROL - 104.0,
                    value,
                    ink,
                );
            }
            Show::Switch(_) => {
                label(label_max(90.0));
                switch(g, right, cy, self.knobs.get(i).copied().unwrap_or(0.0), f);
            }
            Show::Info(text) => {
                let w = g.text_width(Style::Body, text).min(520.0);
                label(label_max(w));
                g.text_fit(
                    Style::Body,
                    right - 12.0,
                    cy,
                    Align::Right,
                    760.0,
                    text,
                    soft,
                );
            }
            Show::More(text) => {
                let w = g.text_width(Style::Body, text);
                label(label_max(w + 50.0));
                g.text_fit(
                    Style::Body,
                    right - 46.0,
                    cy,
                    Align::Right,
                    600.0,
                    text,
                    soft,
                );
                g.icon(Icon::Chevron, 40, right - 20.0, cy, ink.a(0.6));
            }
            Show::Check(on) => {
                label(label_max(50.0));
                if *on {
                    g.icon(Icon::Check, 36, right - 24.0, cy, GREEN.mix(BLACK, f));
                }
            }
            Show::Field(text) => {
                label(control - x - 24.0);
                g.round(
                    rect(control, cy - 27.0, CONTROL, 54.0),
                    16.0,
                    WHITE.a(0.08).mix(BLACK.a(0.08), f),
                );
                g.text_fit(
                    Style::Body,
                    control + 20.0,
                    cy,
                    Align::Left,
                    CONTROL - 36.0,
                    text,
                    ink,
                );
            }
            Show::Status(text, level) => {
                label(control - x);
                let w = g.text_width(Style::Body, text);
                g.text(Style::Body, right - 12.0, cy, Align::Right, text, ink);
                dot(g, right - w - 34.0, cy, *level);
            }
            Show::Meter(pct, text, level) => {
                label(control - x - 40.0);
                let bar = rect(control - 10.0, cy - 6.0, 130.0, 12.0);
                g.round(bar, 6.0, WHITE.a(0.16).mix(BLACK.a(0.12), f));
                let fill = Rect {
                    w: (bar.w * pct.clamp(0.0, 100.0) / 100.0).max(12.0),
                    ..bar
                };
                g.round(fill, 6.0, LEVELS[*level]);
                g.text_fit(Style::Body, right - 6.0, cy, Align::Right, 206.0, text, ink);
            }
        }
    }
}

const LEVELS: [Color; 3] = [GREEN, ORANGE, RED];

fn dot(g: &Gfx, cx: f32, cy: f32, level: usize) {
    g.round(rect(cx - 7.0, cy - 7.0, 14.0, 14.0), 7.0, LEVELS[level]);
}

/// The white focus platter of tvOS lists.
pub fn highlight(g: &Gfx, r: Rect, radius: f32, amount: f32) {
    if amount > 0.0 {
        g.shadow(r.down(12.0), radius, 28, BLACK.a(0.45 * amount));
        g.round(r, radius, WHITE.a(0.96 * amount));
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
