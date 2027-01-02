//! What the settings menu contains. Every page is a pure function from the last known state to a list of
//! rows, so a page is always redrawn from data and never patched. Text is written in English here and
//! translated by `lang` where a row is built.

use crate::gfx::Icon;
use crate::lang::{fill, tr};
use crate::source::Source;
use crate::wall::Clip;
use crate::widgets::Weather;
use offpixel_json::Value;
use std::collections::HashMap;

pub type Choices = Vec<(String, String)>;

/// How far an update of Offpixel is, as the daemon reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Update {
    #[default]
    Unknown,
    Checking,
    None,
    Available(String),
    Downloading(f32),
    Installing,
    Failed(&'static str),
}

impl Update {
    /// From a line of the daemon, without the leading `update`.
    pub fn read(line: &str) -> Option<Update> {
        let (what, arg) = line.split_once(' ').unwrap_or((line, ""));
        Some(match what {
            "none" => Update::None,
            "available" => Update::Available(arg.into()),
            "progress" => Update::Downloading(arg.parse().unwrap_or(0.0)),
            "installing" => Update::Installing,
            "error" => Update::Failed(match arg {
                "offline" => "No internet connection.",
                "signature" => "The download could not be verified and was discarded.",
                "storage" => "Not enough storage.",
                _ => "The download failed. Try again later.",
            }),
            _ => return None,
        })
    }
}

/// Everything the pages show.
/// Answer to a search for a place.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Places {
    #[default]
    Nothing,
    Searching,
    Failed,
    Found(Vec<Place>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub label: String,
    /// How the settings and the daemon write it: `name|latitude|longitude`.
    pub value: String,
}

impl Places {
    /// From a line of the daemon, without the leading `places`.
    pub fn read(line: &str) -> Places {
        let Ok(Value::Arr(all)) = offpixel_json::parse(line) else {
            return Places::Failed;
        };
        let place = |p: &Value| {
            let (name, region) = (p.get("name")?.as_str()?, p.get("region")?.as_str()?);
            let at = |k: &str| p.get(k).and_then(Value::as_f64);
            Some(Place {
                label: if region.is_empty() {
                    name.into()
                } else {
                    format!("{name}, {region}")
                },
                value: format!("{name}|{}|{}", at("latitude")?, at("longitude")?),
            })
        };
        Places::Found(all.iter().filter_map(place).collect())
    }
}

/// Voice control, as the daemon reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Voice {
    pub on: bool,
    /// What is going on: the download, or why it failed.
    pub note: Option<String>,
}

impl Voice {
    /// From a line of the daemon, without the leading `voice`.
    pub fn read(st: &mut State, line: &str) {
        let mut voice = st.voice.take().unwrap_or_default();
        match line.split_once(' ') {
            Some((on @ ("on" | "off"), language)) => {
                voice.on = on == "on";
                // An error stays to be read.
                voice.note = voice.note.filter(|n| !n.ends_with('%') && n != tr(WORKING));
                st.values.insert("voice/language".into(), language.into());
            }
            Some(("progress", percent)) => voice.note = Some(format!("{percent} %")),
            Some(("error", why)) => {
                let why = match why {
                    "signature" => "The download could not be verified and was discarded.",
                    "storage" => "Not enough storage.",
                    _ => "The download failed. Try again later.",
                };
                voice.note = Some(tr(why).into());
            }
            _ => {}
        }
        st.voice = Some(voice);
    }

    pub fn working(&mut self, on: bool) {
        self.on = on;
        self.note = on.then(|| tr(WORKING).into());
    }
}

const WORKING: &str = "One moment";

#[derive(Default)]
pub struct State {
    /// Last reply per service path.
    pub replies: HashMap<String, Value>,
    /// TV settings as `category/key`.
    pub values: HashMap<String, String>,
    /// Launcher preferences.
    pub prefs: HashMap<String, Value>,
    pub clips: Vec<Clip>,
    /// The user's own server with photos and videos.
    pub source: Source,
    pub update: Update,
    pub weather: Option<Weather>,
    /// Why there is no weather: `place`, `here` or `offline`.
    pub weather_error: String,
    pub places: Places,
    /// The early start: on or off, `None` where the TV has none.
    pub early: Option<bool>,
    /// Voice control, `None` where the TV cannot do it.
    pub voice: Option<Voice>,
    /// The internet has been out of reach for a while.
    pub offline: bool,
    /// Text typed into a form, by field key.
    pub form: HashMap<&'static str, String>,
    /// One-off results shown in a row, by row label.
    pub notes: HashMap<&'static str, String>,
}

/// What the service says about a camera.
pub struct Camera {
    pub name: String,
    /// It can be turned with the arrow keys.
    pub ptz: bool,
    /// It connects faster when told in advance.
    pub warm: bool,
}

impl State {
    pub fn flag(&self, key: &str, default: bool) -> bool {
        self.prefs
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    pub fn pref(&self, key: &str, default: &str) -> String {
        match self.prefs.get(key) {
            Some(Value::Str(s)) => s.clone(),
            Some(Value::Num(n)) => n.to_string(),
            _ => default.into(),
        }
    }

    pub fn list(&self, key: &str) -> Vec<String> {
        match self.prefs.get(key) {
            Some(Value::Arr(a)) => a
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn at(&self, path: &str, keys: &[&str]) -> Option<&Value> {
        self.replies.get(path)?.path(keys)
    }

    pub fn text(&self, path: &str, keys: &[&str]) -> Option<String> {
        match self.at(path, keys)? {
            Value::Str(s) if !s.is_empty() => Some(s.clone()),
            Value::Num(n) => Some(n.to_string()),
            _ => None,
        }
    }

    fn num(&self, path: &str, keys: &[&str]) -> f64 {
        self.at(path, keys).and_then(Value::as_f64).unwrap_or(0.0)
    }

    fn rows(&self, path: &str, key: &str) -> &[Value] {
        match self.at(path, &[key]) {
            Some(Value::Arr(a)) => a,
            _ => &[],
        }
    }

    /// One of LG's own apps, which only appear when asked for.
    fn is_optional(&self, id: &str) -> bool {
        self.rows("/apps", "apps").iter().any(|a| {
            a.get("id").and_then(Value::as_str) == Some(id)
                && a.get("optional").and_then(Value::as_bool) == Some(true)
        })
    }

    /// Whether an app has a tile. What differs from the default is kept in one of two lists.
    pub fn has_tile(&self, id: &str) -> bool {
        let named = |key: &str| self.list(key).iter().any(|i| i == id);
        if self.is_optional(id) {
            named("tilesShown")
        } else {
            !named("tilesHidden")
        }
    }

    /// Show or hide an app; returns the preference that changed.
    pub fn set_tile(&mut self, id: &str, show: bool) -> (&'static str, Vec<String>) {
        let optional = self.is_optional(id);
        let key = if optional {
            "tilesShown"
        } else {
            "tilesHidden"
        };
        let mut list = self.list(key);
        list.retain(|i| i != id);
        if show == optional {
            list.push(id.to_owned());
        }
        (key, list)
    }

    /// The name of the screen another computer sends, if the user has set one up.
    pub fn screen(&self) -> Option<String> {
        if self.pref("remoteScreen", "").trim().is_empty() {
            return None;
        }
        let name = self.text("screen:/", &["name"]);
        Some(name.unwrap_or_else(|| tr("Remote Screen").into()))
    }

    pub fn camera(&self, id: &str) -> Option<Camera> {
        if id == crate::home::SCREEN {
            return self.screen().map(|name| Camera {
                name,
                ptz: false,
                warm: false,
            });
        }
        let c = self
            .rows("/cameras", "cameras")
            .iter()
            .find(|c| c.get("id").and_then(Value::as_str) == Some(id))?;
        let flag = |k: &str| c.get(k).and_then(Value::as_bool) == Some(true);
        Some(Camera {
            name: c.get("name").and_then(Value::as_str).unwrap_or(id).into(),
            ptz: flag("ptz"),
            warm: flag("warm"),
        })
    }

    pub fn system(&self, key: &str) -> bool {
        self.system_value(key).unwrap_or(false)
    }

    /// `None` for a switch this TV does not have.
    fn system_value(&self, key: &str) -> Option<bool> {
        let value = match key.split_once('.') {
            Some((group, key)) => self.at("/system", &[group, key]),
            None => self.at("/system", &[key]),
        };
        value.and_then(Value::as_bool)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Page {
    Root,
    Picture,
    Sound,
    General,
    Network,
    Perf,
    Launcher,
    Homebrew,
    System,
    // sub-pages
    Night,
    Advanced,
    Ai,
    Care,
    Sharing,
    ShareWifi,
    Layout,
    Widgets,
    Place,
    Voice,
    Inputs,
    Input(String),
    Energy,
    Remote,
    Wifi,
    Processes,
    Clips,
    Server,
    Tiles,
    ManageCameras,
    Camera(Option<String>),
    Services,
    Update,
    Apps,
    /// Check-marked list for the select row with this index on the page below.
    Pick(String, usize),
}

pub const SECTIONS: [(Page, &str, Icon); 8] = [
    (Page::Picture, "Picture", Icon::Picture),
    (Page::Sound, "Sound", Icon::Sound),
    (Page::General, "General", Icon::General),
    (Page::Network, "Network", Icon::Network),
    (Page::Perf, "Performance", Icon::Perf),
    (Page::Launcher, "Home Screen", Icon::Launcher),
    (Page::Homebrew, "Homebrew", Icon::Homebrew),
    (Page::System, "System", Icon::System),
];

/// What a row shows on its right side.
#[derive(Clone, PartialEq, Debug)]
pub enum Show {
    Stepper(String),
    Switch(bool),
    Info(String),
    /// Percent, text, level (0 good, 1 high, 2 critical).
    Meter(f32, String, usize),
    Status(String, usize),
    More(String),
    Check(bool),
    Field(String),
}

/// What a row does.
#[derive(Clone, PartialEq, Debug)]
pub enum Do {
    Nothing,
    /// A TV setting (`category/key`) moved in steps.
    Slide {
        key: String,
        min: i32,
        max: i32,
        step: i32,
    },
    Select {
        key: String,
        choices: Choices,
        reload: bool,
    },
    Toggle(String),
    /// Launcher preference, on/off.
    Pref(&'static str, bool),
    System(&'static str),
    /// Offpixel before LG's home at power-on.
    Early(bool),
    Voice(bool),
    Open(Page),
    Choose(String),
    Clip(String),
    /// Show or hide the tile of an app.
    Tile(String),
    Edit(&'static str),
    /// The same for a preference.
    EditPref(&'static str),
    ClearPref(&'static str),
    /// Look at the user's server again.
    ReadServer,
    /// The name of the TV.
    Rename,
    /// Type the name of a place to look for, and take one of those found.
    FindPlace,
    TakePlace(String),
    /// Ask the service and forget the answer.
    Call(String),
    /// The same, but only on the second OK.
    Confirm(String),
    Leave(String),
    Reload,
    /// Look for a new version of Offpixel, or install it.
    Update(bool),
    StartSaver,
    Restart,
    Night(bool),
    OpenCamera(String),
    SaveCamera(Option<String>),
    DeleteCamera(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    /// Heading above this row, where a new group begins.
    pub section: String,
    pub label: String,
    pub hint: String,
    pub show: Show,
    pub act: Do,
    pub thumb: Option<String>,
}

impl Row {
    fn new(label: impl Into<String>, show: Show, act: Do) -> Row {
        Row {
            section: String::new(),
            label: tr(&label.into()).into(),
            hint: String::new(),
            show,
            act,
            thumb: None,
        }
    }

    fn hint(mut self, hint: impl Into<String>) -> Row {
        self.hint = tr(&hint.into()).into();
        self
    }

    fn section(mut self, title: &str) -> Row {
        self.section = tr(title).into();
        self
    }

    /// Something to read, not to change.
    pub fn is_info(&self) -> bool {
        self.act == Do::Nothing
    }

    /// OK leads to another list.
    pub fn leads_on(&self) -> bool {
        matches!(self.act, Do::Open(_) | Do::Select { .. })
    }
}

fn choices(list: &[(&str, &str)]) -> Choices {
    list.iter()
        .map(|(a, b)| ((*a).into(), tr(b).into()))
        .collect()
}

const LEVELS: &[(&str, &str)] = &[
    ("off", "Off"),
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
];

const INPUT_TYPES: &[(&str, &str)] = &[
    ("gameconsole.png", "Game Console"),
    ("ps3.png", "PlayStation"),
    ("xbox.png", "Xbox"),
    ("wii.png", "Nintendo"),
    ("appletv.png", "Apple TV"),
    ("streamingbox.png", "Streaming Box"),
    ("settopbox.png", "Set-Top Box"),
    ("satellite.png", "Satellite"),
    ("hometheater.png", "Home Theater / Soundbar"),
    ("sound.png", "Audio"),
    ("bluray.png", "Blu-ray"),
    ("dvd.png", "DVD"),
    ("pc.png", "PC / Mac"),
    ("camera.png", "Camera"),
    ("mobile.png", "Smartphone"),
    ("hdmigeneric.png", "HDMI Device"),
];

/// Good, high or critical.
fn grade(v: f64, high: f64, critical: f64) -> usize {
    usize::from(v >= high) + usize::from(v >= critical)
}

fn gb(mb: f64) -> String {
    format!("{:.1}", mb / 1024.0).replace('.', tr("."))
}

fn process_name(n: &str) -> &str {
    match n {
        "WebAppMgr" => "Browser (WebAppMgr)",
        "surface-manager" => "Window manager",
        "cobalt" => "YouTube (Cobalt)",
        "legacy-broadcas" => "TV reception",
        "micomservice" => "Remote and power",
        "lginput2" => "Input",
        "ss.apiadapter.p" => "LG system service",
        "pqcontroller" => "Picture processor",
        "com.webos.servi" => "webOS service",
        "offpixel-ui" => "Offpixel",
        n => n,
    }
}

/// `2026-12-22T15:28:28.3+00:00` (UTC) as local `16:28`.
fn local_time(iso: Option<String>) -> String {
    let parse = |s: &str| {
        Some((
            s.get(11..13)?.parse::<i64>().ok()?,
            s.get(14..16)?.parse::<i64>().ok()?,
        ))
    };
    match iso.as_deref().and_then(parse) {
        Some((h, m)) => {
            let min = (h * 60 + m + crate::utc_offset_minutes()).rem_euclid(1440);
            format!("{:02}:{:02}", min / 60, min % 60)
        }
        None => "–".into(),
    }
}

impl Page {
    pub fn title(&self, st: &State) -> String {
        if let Some((_, title, _)) = SECTIONS.iter().find(|(p, ..)| p == self) {
            return tr(title).into();
        }
        let fixed = match self {
            Page::Root => "Settings",
            Page::Night => "Night Mode",
            Page::Advanced => "Advanced Settings",
            Page::Ai => "AI Picture",
            Page::Care => "OLED Care",
            Page::Sharing => "Sharing",
            Page::ShareWifi => "Share Wi-Fi",
            Page::Layout => "Layout",
            Page::Widgets => "Widgets",
            Page::Voice => "Voice Control",
            Page::Place => "Location",
            Page::Inputs => "Inputs",
            Page::Input(id) => {
                return input(st, id)
                    .and_then(|i| i.get("label")?.as_str().map(str::to_owned))
                    .unwrap_or_else(|| id.replace('_', " "))
            }
            Page::Energy => "Power",
            Page::Remote => "Remote",
            Page::Wifi => "Wi-Fi Networks",
            Page::Processes => "Processes",
            Page::Clips => "Videos",
            Page::Server => "Your Own Server",
            Page::Tiles => "Apps",
            Page::ManageCameras => "Cameras",
            Page::Camera(None) => "New Camera",
            Page::Camera(Some(id)) => return st.form.get("name").unwrap_or(id).clone(),
            Page::Services => "LG Services",
            Page::Update => "Software Update",
            Page::Apps => "Running Apps",
            Page::Pick(label, _) => return label.clone(),
            _ => "",
        };
        tr(fixed).into()
    }

    /// Service paths the page needs, besides the TV settings its rows name.
    pub fn sources(&self) -> &'static [&'static str] {
        match self {
            Page::Network | Page::ShareWifi => &["/network"],
            Page::Perf | Page::Processes => &["/sysinfo"],
            Page::Night => &["/schedule"],
            Page::Launcher | Page::Homebrew | Page::Services | Page::Sharing | Page::Remote => {
                &["/system"]
            }
            Page::Inputs | Page::Input(_) => &["/inputs"],
            Page::Wifi => &["/wifi/scan"],
            Page::ManageCameras | Page::Camera(_) => &["/cameras"],
            Page::Picture => &["/status", "/panel"],
            Page::Care => &["/panel", "/action?name=panelInfo"],
            Page::System => &["/action?name=systemInfo"],
            Page::Apps | Page::Tiles => &["/apps"],
            _ => &[],
        }
    }

    /// What the large tile beside the list shows.
    pub fn icon(&self) -> Icon {
        if let Some((.., icon)) = SECTIONS.iter().find(|(p, ..)| p == self) {
            return *icon;
        }
        match self {
            Page::Night => Icon::Moon,
            Page::Care => Icon::Sun,
            Page::Advanced | Page::Ai => Icon::Picture,
            Page::Sharing => Icon::Network,
            Page::Inputs | Page::Input(_) => Icon::Input,
            Page::Energy => Icon::Power,
            Page::Wifi | Page::ShareWifi => Icon::Network,
            Page::Processes => Icon::Perf,
            Page::Clips | Page::Server | Page::Tiles | Page::Layout => Icon::Launcher,
            Page::Widgets | Page::Place => Icon::Sun,
            Page::Voice => Icon::Microphone,
            Page::ManageCameras | Page::Camera(_) => Icon::Cameras,
            Page::Services => Icon::Homebrew,
            Page::Update => Icon::System,
            Page::Apps => Icon::System,
            _ => Icon::Gear,
        }
    }

    /// Refresh every two seconds while open.
    pub fn live(&self) -> bool {
        matches!(self, Page::Network | Page::Perf | Page::Processes)
    }

    pub fn rows(&self, st: &State) -> Vec<Row> {
        let mut rows = self.build(st);
        if st.replies.contains_key("/system") {
            rows.retain(|r| !matches!(r.act, Do::System(key) if st.system_value(key).is_none()));
        }
        rows
    }

    fn build(&self, st: &State) -> Vec<Row> {
        let value = |key: &str| st.values.get(key).cloned();
        let slide = |key: &str, label: &str, min, max, step, unit: &str| {
            let shown = value(key).map_or("…".into(), |v| format!("{v}{unit}"));
            Row::new(
                label,
                Show::Stepper(shown),
                Do::Slide {
                    key: key.into(),
                    min,
                    max,
                    step,
                },
            )
        };
        let select_from = |key: &str, label: &str, list: Choices| {
            let shown = match value(key) {
                None => "…".into(),
                Some(v) => list
                    .iter()
                    .find(|(id, _)| *id == v)
                    .map_or(v, |(_, name)| name.clone()),
            };
            Row::new(
                label,
                Show::Stepper(shown),
                Do::Select {
                    key: key.into(),
                    choices: list,
                    reload: false,
                },
            )
        };
        let select =
            |key: &str, label: &str, list: &[(&str, &str)]| select_from(key, label, choices(list));
        // A preference of the home screen with a few choices.
        let local = |key: &str, default: &str, label: &str, list: &[(&str, &str)]| {
            let v = st.pref(key, default);
            let shown = list
                .iter()
                .find(|(id, _)| *id == v)
                .map_or(v.clone(), |(_, n)| tr(n).into());
            Row::new(
                label,
                Show::Stepper(shown),
                Do::Select {
                    key: format!("local/{key}"),
                    choices: choices(list),
                    reload: false,
                },
            )
        };
        let toggle = |key: &str, label: &str| {
            Row::new(
                label,
                Show::Switch(value(key).as_deref() == Some("on")),
                Do::Toggle(key.into()),
            )
        };
        let pref = |key: &'static str, default: bool, label: &str| {
            Row::new(
                label,
                Show::Switch(st.flag(key, default)),
                Do::Pref(key, default),
            )
        };
        let system = |key: &'static str, label: &str| {
            Row::new(label, Show::Switch(st.system(key)), Do::System(key))
        };
        // Stored as "switched off", shown as what it does.
        let service = |key: &'static str, label: &str| {
            Row::new(label, Show::Switch(!st.system(key)), Do::System(key))
        };
        let open =
            |label: &str, page: Page| Row::new(label, Show::More(String::new()), Do::Open(page));
        let act = |label: &'static str, act: Do| {
            Row::new(
                label,
                Show::More(st.notes.get(label).cloned().unwrap_or_default()),
                act,
            )
        };
        let info = |label: &str, text: Option<String>| {
            Row::new(
                label,
                Show::Info(text.map_or_else(|| "–".into(), |t| tr(&t).into())),
                Do::Nothing,
            )
        };
        let meter = |label: String, pct: f64, text: String, level: usize| {
            Row::new(label, Show::Meter(pct as f32, text, level), Do::Nothing)
        };

        match self {
            Page::Root => SECTIONS
                .iter()
                .map(|(page, title, _)| open(title, page.clone()).hint(page.summary()))
                .collect(),
            Page::Picture => {
                let mut mode = select("picture/pictureMode", "Picture Mode", &[
                    ("vivid", "Vivid"), ("normal", "Standard"), ("eco", "Eco"), ("cinema", "Cinema"),
                    ("sports", "Sports"), ("game", "Game Optimizer"), ("filmMaker", "FILMMAKER MODE"),
                    ("expert1", "Expert (Bright Room)"), ("expert2", "Expert (Dark Room)"),
                ]).hint("Each mode keeps its own picture settings.");
                if let Do::Select { reload, .. } = &mut mode.act {
                    *reload = true;
                }
                let night = st.at("/status", &["night"]).and_then(Value::as_bool) == Some(true);
                let real = st.at("/status", &["panel"]).and_then(Value::as_f64);
                let light = real.map_or(String::new(), |v| fill("Current panel brightness: {} %. ", &[&format!("{v:.0}")]));
                vec![
                    slide("picture/backlight", "Brightness", 0, 100, 5, " %").hint(format!("{light}{}", tr("Applies to all inputs and picture modes."))),
                    Row::new("Night Mode", Show::Switch(night), Do::Night(!night)).hint("Dims the screen and reduces blue light."),
                    open("Night Mode Schedule", Page::Night).hint("Turn Night Mode on and off automatically and set its brightness."),
                    select("panel/profile", "Panel Brightness", &[("balanced", "Standard"), ("max", "Maximum")]).hint("Maximum uses full peak brightness for SDR and 100 % for HDR. Burn-in protection stays on."),
                    mode.section("Picture Mode Settings"),
                    slide("picture/contrast", "Contrast", 0, 100, 5, ""),
                    slide("picture/brightness", "Black Level", 0, 100, 1, "").hint("50 is the reference value. Higher values make blacks gray, lower values hide shadow detail."),
                    slide("picture/color", "Color Depth", 0, 100, 5, ""),
                    slide("picture/sharpness", "Sharpness", 0, 50, 2, "").hint("0 to 10 is neutral. Higher values add artificial edges."),
                    slide("picture/colorTemperature", "Color Temperature", -50, 50, 5, "").hint("-50 (warm) is the most accurate setting for movies."),
                    toggle("picture/eyeComfortMode", "Reduce Blue Light").hint("Night Mode controls this automatically."),
                    open("Advanced Settings", Page::Advanced).hint("Gamma, contrast, noise reduction, color gamut and aspect ratio.").section("More"),
                    open("AI Picture", Page::Ai).hint("Automatic picture and brightness adjustment, energy saving."),
                    open("OLED Care", Page::Care).hint("Pixel cleaning, burn-in protection and usage time."),
                ]
            }
            Page::Night => {
                let times: Choices = (0..48)
                    .map(|i| format!("{:02}:{:02}", i / 2, i % 2 * 30))
                    .map(|t| (t.clone(), t))
                    .collect();
                vec![
                    select("sched/plan", "Schedule", &[("off", "Off"), ("sun", "Sunset"), ("fixed", "Custom Schedule")]).hint("Sunset and sunrise are estimated from your time zone."),
                    select_from("sched/start", "Turn On At", times.clone()),
                    select_from("sched/end", "Turn Off At", times),
                    slide("sched/nightLevel", "Brightness at Night", 0, 100, 5, " %").section("Brightness"),
                    slide("sched/dayLevel", "Brightness by Day", 0, 100, 5, " %"),
                    info("Next Sunset", Some(local_time(st.text("/schedule", &["nextSunset"])))).section("Status"),
                    info("Next Sunrise", Some(local_time(st.text("/schedule", &["nextSunrise"])))),
                    info("Night Mode Now", st.at("/schedule", &["night"]).and_then(Value::as_bool).map(|n| if n { "On" } else { "Off" }.into())).hint("You can also turn it on or off from the menu next to the clock."),
                ]
            }
            Page::Advanced => vec![
                select("picture/gamma", "Gamma", &[("low", "1.9"), ("medium", "2.2"), ("high1", "2.4"), ("high2", "BT.1886")]),
                select("picture/peakBrightness", "Peak Brightness", LEVELS),
                select("picture/dynamicContrast", "Auto Dynamic Contrast", LEVELS),
                toggle("picture/realCinema", "Real Cinema"),
                toggle("picture/motionEyeCare", "Motion Eye Care"),
                toggle("picture/filmMakerMode", "FILMMAKER MODE Auto Start"),
                select("picture/noiseReduction", "Noise Reduction", &[("off", "Off"), ("low", "Low"), ("medium", "Medium"), ("high", "High"), ("auto", "Auto")]),
                select("picture/superResolution", "Super Resolution", LEVELS),
                select("picture/colorGamut", "Color Gamut", &[("auto", "Auto"), ("native", "Native"), ("wide", "Advanced Settings"), ("extended", "Extended")]),
                select("picture/aspectRatio", "Aspect Ratio", &[("16x9", "16:9"), ("original", "Original"), ("just_scan", "Just Scan"), ("4x3", "4:3"), ("zoom", "Zoom"), ("cinema_zoom", "Cinema Zoom")]),
            ],
            Page::Ai => vec![
                toggle("aiPicture/ai_Picture", "AI Picture Pro").hint("Analyzes each scene and overrides your picture settings."),
                toggle("aiPicture/ai_Brightness", "AI Brightness").hint("Adjusts the brightness to the ambient light and overrides your setting."),
                toggle("aiPicture/ai_Genre", "Auto Genre Selection"),
                select("picture/energySaving", "Energy Saving Step", &[("off", "Off"), ("auto", "Auto"), ("min", "Minimum"), ("med", "Medium"), ("max", "Maximum")]).hint("Auto can cut the brightness in half, whatever you set. Recommended: Off."),
            ],
            Page::Care => {
                let p = "/action?name=panelInfo";
                let refresher = st.text(p, &["pixelRefresher", "mode"]).map(|m| {
                    let mode = if m == "auto" { tr("Auto").into() } else { m };
                    let status = st.text(p, &["pixelRefresher", "status"]).unwrap_or_default();
 let status = if status == "schedule" { tr("scheduled").into() } else { status };
                    format!("{mode} ({status})")
                });
                let panel = |k: &str| st.at("/panel", &[k]).and_then(Value::as_f64);
                let guard = |k: &str| {
                    st.at("/panel", &[k]).and_then(Value::as_bool).map(|on| if on { "On" } else { "Off" }.into())
                };
                let next = panel("nextRefresh").zip(panel("hours")).map(|(n, h)| fill("in about {} h", &[&format!("{:.0}", (n - h).max(0.0))]));
                vec![
                    info("Current Panel Brightness", panel("panel").map(|p| format!("{p:.0} %"))).hint("The brightness the panel is driven with right now."),
                    info("Total Power On Time", panel("hours").map(|h| format!("{h:.0} h"))).hint("Hours the panel has been on."),
                    info("Pixel Cleaning", refresher).hint("Runs automatically in standby after about 4 hours of use."),
                    info("Next Long Pixel Cleaning", next).hint("Every 2000 hours. Takes about an hour in standby, so keep the TV plugged in."),
                    info("Static Image Dimming (TPC)", guard("tpc")).section("Burn-In Protection").hint("Gradually dims the screen when the picture does not change. Protects against burn-in."),
                    info("Bright Area Dimming (GSR)", guard("gsr")).hint("Dims bright static areas. Protects against burn-in."),
                    select("picture/logoLuminanceAdjust", "Adjust Logo Brightness", &[("off", "Off"), ("light", "Low"), ("strong", "High")]),
                    select("other/oledCareMode", "Care Mode", &[("off", "Off"), ("comfortCare", "Comfort"), ("cinemaCare", "Cinema"), ("kidsCare", "Children")]).hint("While a care mode is active, all picture settings are locked. Recommended: Off."),
                    toggle("other/oledCareRecommendation", "Care Recommendations"),
                ]
            }
            Page::Sound => vec![
                select("sound/soundOutput", "Sound Out", &[("external_arc", "HDMI (ARC) Device"), ("tv_speaker", "TV Speaker"), ("external_optical", "Optical Out Device"), ("tv_speaker_optical_arc", "TV Speaker + Optical / ARC"), ("bt_soundbar", "Bluetooth Soundbar"), ("bt_audio", "Bluetooth Device")]),
                select("sound/soundMode", "Sound Mode", &[("aiSoundPlus", "AI Sound Pro"), ("standard", "Standard"), ("movie", "Cinema"), ("news", "News"), ("sports", "Sports"), ("music", "Music"), ("game", "Game Optimizer")]),
                toggle("sound/aiSound", "AI Sound"),
                toggle("sound/eArcSupport", "eARC"),
                toggle("sound/avSync", "AV Sync Adjustment"),
                toggle("sound/autoVolume", "Automatic Volume Adjustment"),
                toggle("sound/lgSoundSync", "LG Sound Sync"),
            ],
            Page::General => {
                let mut rows = vec![
                local("language", "auto", "Language", &[("auto", "Same as TV"), ("en", "English"), ("de", "Deutsch"), ("es", "Español"), ("fr", "Français")]).hint("Language of Offpixel. LG menus and apps keep their own."),
                open("Sharing", Page::Sharing).hint("Name of the TV, AirPlay and screen sharing from Android and Windows."),
                open("Inputs", Page::Inputs).hint("Name and icon of each HDMI input."),
                open("Power", Page::Energy).hint("Quick Start+, standby light and LG logo."),
                open("Remote", Page::Remote).hint("Pointer, settings button and audio guidance."),
                toggle("option/livePlus", "Live Plus").section("Privacy").hint("Lets LG recognize what you watch, for advertising. Recommended: Off."),
            ];
                if st.voice.is_some() {
                    let on = |v: &Voice| tr(if v.on { "On" } else { "Off" }).to_owned();
                    let shown = Show::More(st.voice.as_ref().map(on).unwrap_or_default());
                    let voice = Row::new("Voice Control", shown, Do::Open(Page::Voice))
                        .hint("Speak to the TV with the microphone button of the remote.");
                    rows.insert(1, voice);
                }
                rows
            }
            Page::Sharing => vec![
                Row::new("TV Name", Show::Field(st.text("/system", &["name"]).unwrap_or_default()), Do::Rename)
                    .hint("What phones and computers show for this TV."),
                service("lean.airplay", "AirPlay").hint("Video, music and screen mirroring from iPhone, iPad and Mac."),
                service("lean.sharing", "Screen Share (Miracast)").hint("Mirrors the screen of Android phones and Windows PCs. Google Pixel phones cannot do this. Also turns on DLNA."),
                service("lean.homekit", "Apple Home").hint("Controls the TV from Apple's Home app."),
            ],
            Page::Inputs => {
                let mut rows: Vec<Row> = st
                    .rows("/inputs", "inputs")
                    .iter()
                    .filter_map(|i| {
                        let id = i.get("id")?.as_str()?;
                        let used = i.get("connected").and_then(Value::as_bool) == Some(true);
                        let port = format!("{}{}", id.replace('_', " "), if used { String::new() } else { format!(" · {}", tr("empty")) });
                        Some(Row::new(i.get("label")?.as_str()?, Show::More(port), Do::Open(Page::Input(id.into()))))
                    })
                    .collect();
                rows.push(act("Refresh", Do::Reload));
                rows
            }
            Page::Input(id) => {
                let i = input(st, id);
                let get = |k: &str| i.and_then(|i| i.get(k)?.as_str().map(str::to_owned)).filter(|s| !s.is_empty());
                let used = i.and_then(|i| i.get("connected")?.as_bool()) == Some(true);
                let port = id.replace('_', " ");
                let mut list = choices(INPUT_TYPES);
                let icon = value(&format!("input/{id}")).or_else(|| get("icon")).unwrap_or_default();
                if !list.iter().any(|(k, _)| *k == icon) {
                    list.insert(0, (icon.clone(), format!("{} ({port})", tr("Default"))));
                }
                let shown = list.iter().find(|(k, _)| *k == icon).map_or(String::new(), |(_, n)| n.clone());
                vec![
                    Row::new("Device Type", Show::Stepper(shown), Do::Select { key: format!("input/{id}"), choices: list, reload: false }).hint("Sets the name and icon of this input."),
                    act("Open Input", Do::Leave(get("appId").unwrap_or_default())),
                    info("Name", get("label")).section("Status"),
                    info("Port", Some(format!("{port} · {}", tr(if used { "connected" } else { "nothing connected" })))),
                    info("Detected Device", get("device")).hint("The name reported by the device over HDMI-CEC."),
                ]
            }
            Page::Energy => vec![
                toggle("option/quickStartMode", "Quick Start+").hint("Turns the TV on faster. Required for Wake-on-LAN."),
                select("option/screenOffTime", "LG Screen Saver Starts After", &[("5", "5 min"), ("10", "10 min"), ("15", "15 min"), ("30", "30 min"), ("60", "60 min")]),
                toggle("option/standByLight", "Standby Light").section("Lights"),
                select("option/logoLight", "Logo Light", LEVELS),
                toggle("other/lgLogoDisplay", "LG Logo at Power Off").hint("Shows the LG logo when the TV turns off."),
            ],
            Page::Remote => vec![
                select("option/pointerSize", "Pointer Size", &[("small", "Small"), ("medium", "Medium"), ("large", "Large")]),
                select("option/pointerSpeed", "Pointer Speed", &[("slow", "Slow"), ("normal", "Normal"), ("fast", "Fast")]),
                system("settingsKey", "Settings Button Opens This Menu").hint("On the Home Screen, the settings button on the remote opens this menu. In apps it opens LG's quick settings."),
                toggle("option/audioGuidance", "Audio Guidance").hint("Reads LG menus aloud for people with low vision."),
            ],
            Page::Network => {
                let n = |keys: &[&str]| st.text("/network", keys);
                let loaded = st.replies.contains_key("/network");
                let wifi = match n(&["wifi", "state"]).as_deref() {
                    Some("connected") => fill("{} · channel {}", &[&n(&["wifi", "ssid"]).unwrap_or_default(), &n(&["wifi", "channel"]).unwrap_or_default()]),
                    Some(other) => other.into(),
                    None => if loaded { "Off" } else { "…" }.into(),
                };
                let level = st.num("/network", &["wifi", "signalLevel"]);
                let yes = |keys: &[&str]| st.at("/network", keys).and_then(Value::as_bool) == Some(true);
                vec![
                    open("Share Wi-Fi", Page::ShareWifi).hint("Shows a QR code that lets guests join."),
                    open("Available Networks", Page::Wifi).hint("Shows nearby Wi-Fi networks with signal strength and security."),
                    act("Open LG Network Settings", Do::Call("/action?name=openLgNetwork".into())).hint("To join a different Wi-Fi network."),
                    info("Wi-Fi", Some(wifi)).section("Status"),
                    meter("Signal Strength".into(), level, format!("{level:.0} %"), 2 - grade(level, 40.0, 60.0)).hint("Above 60 % is good. Below 40 %, streaming may stutter."),
                    info("Ethernet", Some(match (yes(&["wired", "plugged"]), n(&["wired", "state"]).as_deref()) {
                        (true, Some("connected")) => "Connected",
                        (true, _) => "Cable Plugged In, Not Connected",
                        _ => "Not Connected",
                    }.into())),
                    info("Internet", loaded.then(|| if yes(&["internet"]) { "Connected" } else { "Not Connected" }.into())),
                    info("IP Address", n(&["wifi", "ip"]).or_else(|| n(&["wired", "ip"]))),
                    info("Gateway", n(&["wifi", "gateway"])),
                    info("DNS", n(&["wifi", "dns"])),
                    info("IP Assignment", n(&["wifi", "method"]).map(|m| if m == "dhcp" { "DHCP".into() } else { m })),
                ]
            }
            Page::ShareWifi => vec![
                Row::new("Network Name", Show::Field(guest_network(st).0), Do::EditPref("guestWifiName"))
                    .hint("Point the camera of a phone at the code to join. Leave the name empty for the network this TV uses."),
                Row::new("Password", Show::Field(guest_network(st).1), Do::EditPref("guestWifiPassword"))
                    .hint("Stored on this TV only. Point the camera of a phone at the code to join."),
            ],
            Page::Wifi => {
                if !st.replies.contains_key("/wifi/scan") {
                    return vec![info("Searching …", Some(String::new()))];
                }
                let mut rows: Vec<Row> = st
                    .rows("/wifi/scan", "networks")
                    .iter()
                    .map(|n| {
                        let p = n.get("signalLevel").and_then(Value::as_f64).unwrap_or(0.0);
                        let own = n.get("connected").and_then(Value::as_bool) == Some(true);
                        let ssid = n.get("ssid").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(tr("(Hidden Network)"));
                        let security: Vec<String> = match n.get("security") {
                            Some(Value::Arr(a)) => a.iter().filter_map(|s| Some(s.as_str()?.to_uppercase())).collect(),
                            _ => Vec::new(),
                        };
                        let lock = if security.is_empty() { tr("Unsecured").into() } else { security.join("/") };
                        meter(format!("{}{ssid}", if own { "✓ " } else { "" }), p, format!("{p:.0} % · {lock}"), 2 - grade(p, 40.0, 60.0))
                            .hint(if own { "Connected." } else { "To join, use LG Network Settings." })
                    })
                    .collect();
                if rows.is_empty() {
                    rows.push(info("No networks found", Some(String::new())));
                }
                rows.push(act("Search Again", Do::Reload));
                rows.push(act("Open LG Network Settings", Do::Call("/action?name=openLgNetwork".into())));
                rows
            }
            Page::Perf => {
                let n = |k: &str| st.num("/sysinfo", &[k]);
                let (cpu, mem, total) = (n("cpuPercent"), n("memUsedPercent"), n("memTotalMB"));
                let swap = if n("swapTotalMB") > 0.0 { 100.0 * n("swapUsedMB") / n("swapTotalMB") } else { 0.0 };
                let (gc, gm, gs) = (grade(cpu, 60.0, 85.0), grade(mem, 80.0, 92.0), grade(swap, 50.0, 80.0));
                let worst = gc.max(gm).max(gs);
                let load = st.rows("/sysinfo", "load").iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" / ");
                vec![
                    Row::new("Status", Show::Status(tr(["Normal", "High Load", "Critical"][worst]).into(), worst), Do::Nothing).hint("Based on CPU, memory and swap memory."),
                    meter("CPU".into(), cpu, format!("{cpu:.0} %"), gc).hint("Average of all cores. Usually below 20 % when idle."),
                    meter("Memory".into(), mem, format!("{} / {} GB", gb(total - n("memAvailableMB")), gb(total)), gm).hint("Used memory without cache. Above 92 %, webOS may close apps."),
                    meter("Swap Memory".into(), swap, format!("{:.0} / {:.0} MB", n("swapUsedMB"), n("swapTotalMB")), gs).hint("Memory moved to compressed storage. High usage can slow down apps."),
                    meter("Web Apps".into(), 100.0 * n("wamMB") / total.max(1.0), format!("{:.0} MB", n("wamMB")), grade(n("wamMB"), 600.0, 900.0)).hint("Memory used by all web-based apps."),
                    open("Processes", Page::Processes).section("Load").hint("CPU and memory usage by process."),
                    info("Running Processes", Some(fill("{} of {}", &[&n("procsRunning").to_string(), &n("procsTotal").to_string()]))).hint("Processes using the CPU right now."),
                    info("Load Average", Some(load)).hint("Over 1, 5 and 15 minutes. LG's software keeps it above 10 even when the TV is idle."),
                    info("Uptime", Some(format!("{} h", n("uptimeHours")))),
                ]
            }
            Page::Processes => {
                let get = |p: &Value, k: &str| p.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                let name = |p: &Value| process_name(p.get("name").and_then(Value::as_str).unwrap_or("?")).to_owned();
                let pid = |p: &Value| p.get("pid").and_then(Value::as_str).unwrap_or("?").to_owned();
                let (cpu, mem) = (st.rows("/sysinfo", "topCpu"), st.rows("/sysinfo", "top"));
                let most = mem.first().map_or(1.0, |p| get(p, "rssMB")).max(1.0);
                let mut cpu: Vec<Row> = cpu
                    .iter()
                    .map(|p| {
                        let c = get(p, "cpu");
                        meter(name(p), c.min(100.0), format!("{c:.0} %"), grade(c, 50.0, 85.0)).hint(fill("Share of one CPU core. Process ID {}.", &[&pid(p)]))
                    })
                    .collect();
                let mut memory: Vec<Row> = mem
                    .iter()
                    .map(|p| {
                        let m = get(p, "rssMB");
                        meter(name(p), 100.0 * m / most, format!("{m:.0} MB"), grade(m, 300.0, 600.0)).hint(format!("PID {}", pid(p)))
                    })
                    .collect();
                for (title, rows) in [("CPU", &mut cpu), ("Memory", &mut memory)] {
                    if let Some(first) = rows.first_mut() {
                        first.section = tr(title).into();
                    }
                }
                cpu.append(&mut memory);
                cpu
            }
            Page::Launcher => {
                let minutes = [("2", "2 min"), ("5", "5 min"), ("10", "10 min"), ("15", "15 min"), ("30", "30 min")];
                let speeds = [("1", "Normal"), ("0.75", "Slow"), ("0.5", "Very Slow"), ("0.35", "Slow Motion")];
                let mut rows = vec![
                    open("Apps", Page::Tiles).hint("Choose which apps appear on the Home Screen."),
                    open("Layout", Page::Layout).hint("Size, names and background of the tiles."),
                    open("Widgets", Page::Widgets).hint("Clock, date and weather above the apps."),
                    open("Cameras", Page::ManageCameras).hint("Watch network cameras from the Home Screen."),
                    act("Restart Home Screen", Do::Restart).hint("Apps keep running."),
                    local("startLogo", "offpixel", "Startup Logo", &[("offpixel", "Offpixel"), ("own", "Custom"), ("off", "Off")]).section("Startup").hint("Custom shows the picture you sent to the TV with the Offpixel app for Mac."),
                    system("bootHome", "Home Screen at Power On").hint("Turns on to the Home Screen instead of the last input. An input with a signal stays on screen."),
                    pref("saver", true, "Screen Saver").section("Screen Saver").hint("Starts when the Home Screen is idle. Press any button to exit."),
                    local("saverMinutes", "5", "Start After", &minutes),
                    act("Start Screen Saver Now", Do::StartSaver),
                    pref("liveWallpaper", true, "Video Wallpaper").section("Videos").hint("Plays screen saver videos behind your apps."),
                    open("Selection", Page::Clips).hint("Choose which videos play and in which order."),
                    pref("shuffle", false, "Shuffle").hint("Plays videos in random order."),
                    local("speed", "1", "Playback Speed", &speeds).hint("If videos stutter, choose Normal."),
                    Row::new("Your Own Server", Show::More(server_status(st)), Do::Open(Page::Server))
                        .hint("Photos and videos from a folder on a computer or NAS in your network."),
                    Row::new("Remote Screen", Show::Field(st.pref("remoteScreen", "")), Do::EditPref("remoteScreen"))
                        .hint("Address of a computer in your network that sends its screen, such as 192.168.0.20:8790. It gets a tile of its own."),
                ];
                if let Some(on) = st.early {
                    let early = Row::new("Start Early", Show::Switch(on), Do::Early(!on))
                        .hint("After a restart, Offpixel replaces LG's home screen sooner. Adds an entry to a list in webOS; switching off removes it.");
                    let after = rows.iter().position(|r| r.act == Do::System("bootHome")).map_or(rows.len(), |i| i + 1);
                    rows.insert(after, early);
                }
                rows
            }
            Page::Voice => {
                let voice = st.voice.clone().unwrap_or_default();
                let mut rows = vec![
                    Row::new("Voice Control", Show::Switch(voice.on), Do::Voice(!voice.on))
                        .hint("Hold the microphone button and speak. Everything you say is understood on the TV and stays there. Downloads a speech model of about 35 MB and turns off LG's voice assistant."),
                    select("voice/language", "Language", &[("auto", "Same as TV"), ("en", "English"), ("de", "Deutsch"), ("es", "Español"), ("fr", "Français")])
                        .hint("The language you speak. Changing it downloads another speech model."),
                ];
                if let Some(note) = voice.note {
                    rows.insert(1, info("Status", Some(note)));
                }
                rows
            }
            Page::Layout => vec![
                local("tileSize", "medium", "Tile Size", &[("small", "Small"), ("medium", "Medium"), ("large", "Large")])
                    .hint("Seven, six or five apps in a row."),
                local("tileNames", "focus", "App Names", &[("focus", "When Selected"), ("always", "All Apps"), ("off", "Off")])
                    .hint("When Selected shows names from the second row on."),
                local("tilePlace", "low", "Position", &[("low", "Bottom"), ("middle", "Middle")])
                    .hint("Bottom leaves most of the picture free. More rows follow when you press Down."),
                local("glass", if st.flag("shelves", true) { "clear" } else { "off" }, "Glass", &[("clear", "Transparent"), ("frosted", "Frosted"), ("off", "Off")])
                    .hint("What the first row of apps stands on."),
            ],
            Page::Widgets => vec![
                pref("widgetClock", false, "Clock").hint("A large clock beside date and weather."),
                pref("widgetDate", false, "Date"),
                local("widgetWeather", "off", "Weather", &[("off", "Off"), ("now", "Current"), ("week", "Forecast")]).hint(
                    match st.weather_error.as_str() {
                        "here" => "Your city could not be found automatically. Choose one under Location.",
                        "place" => "There is no place with this name.",
                        "offline" => "The weather is not available right now.",
                        _ => "Weather data by Open-Meteo.com.",
                    },
                ),
                Row::new("Location", Show::More(place_name(st)), Do::Open(Page::Place)).hint("The city for the weather."),
                local("weatherUnit", "c", "Temperature", &[("c", "Celsius"), ("f", "Fahrenheit")]),
            ],
            Page::Place => {
                let chosen = st.pref("weatherPlace", "");
                let mut rows = vec![
                    Row::new("Automatic", Show::Check(chosen.is_empty()), Do::TakePlace(String::new())).hint(match &st.weather {
                        Some(w) if chosen.is_empty() => fill("Your internet address suggests {}. GeoJS.io looks it up.", &[&w.place]),
                        _ => tr("Finds the city of your internet address with GeoJS.io.").into(),
                    }),
                    Row::new("Search", Show::More(String::new()), Do::FindPlace).hint("Type a city or postcode."),
                ];
                if !chosen.is_empty() {
                    rows.push(Row::new(place_name(st), Show::Check(true), Do::TakePlace(chosen.clone())));
                }
                match &st.places {
                    Places::Nothing => {}
                    Places::Searching => rows.push(info("Searching …", Some(String::new()))),
                    Places::Failed => rows.push(info("No Internet Connection", Some(String::new()))),
                    Places::Found(all) if all.is_empty() => rows.push(info("No Places Found", Some(String::new()))),
                    Places::Found(all) => {
                        let found = all.iter().filter(|p| p.value != chosen);
                        let mut found: Vec<Row> = found
                            .map(|p| Row::new(p.label.clone(), Show::Check(false), Do::TakePlace(p.value.clone())))
                            .collect();
                        if let Some(first) = found.first_mut() {
                            first.section = tr("Results").into();
                        }
                        rows.append(&mut found);
                    }
                }
                rows
            }
            Page::Server => {
                let address = st.pref("catalog", "");
                let hint = match &st.source {
                    Source::Failed(problem) if !address.is_empty() => problem.text().1,
                    Source::Found { .. } => "Plays in place of what is stored on the TV.",
                    _ => "Address of the folder, for example 192.168.0.20:8080/pictures. Scan the code for a guide.",
                };
                let mut rows = vec![Row::new("Address", Show::Field(address.clone()), Do::EditPref("catalog")).hint(hint)];
                if !address.is_empty() {
                    rows.push(Row::new("Status", Show::Info(server_status(st)), Do::Nothing).hint(hint));
                    rows.push(act("Check Again", Do::ReadServer).hint("Also finds files you have added."));
                    rows.push(act("Remove Server", Do::ClearPref("catalog")).hint("Goes back to what is stored on the TV."));
                }
                rows
            }
            Page::Clips => {
                let off = st.list("aerialsOff");
                st.clips
                    .iter()
                    .map(|c| {
                        let mut row = Row::new(c.name.clone(), Show::Switch(!off.contains(&c.id)), Do::Clip(c.id.clone()))
                            .hint(format!("{}{}{}", c.category, if c.category.is_empty() { "" } else { ". " }, tr("Press OK to turn on or off. Hold OK to move.")));
                        row.thumb = Some(c.id.clone());
                        row
                    })
                    .collect()
            }
            Page::Tiles => {
                let mut rows: Vec<Row> = st
                    .rows("/apps", "apps")
                    .iter()
                    .filter_map(|a| Some((a.get("id")?.as_str()?, a.get("title")?.as_str()?)))
                    .map(|(id, title)| Row::new(title, Show::Switch(st.has_tile(id)), Do::Tile(id.into())))
                    .collect();
                if rows.is_empty() {
                    rows.push(info("Loading …", Some(String::new())));
                }
                rows
            }
            Page::ManageCameras => {
                let mut rows: Vec<Row> = st
                    .rows("/cameras", "cameras")
                    .iter()
                    .filter_map(|c| {
                        let id = c.get("id")?.as_str()?;
                        let get = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
                        Some(Row::new(get("name"), Show::More(get("url")), Do::Open(Page::Camera(Some(id.into())))))
                    })
                    .collect();
                if rows.is_empty() {
                    rows.push(info("No Cameras", Some(String::new())));
                }
                rows.push(open("Add Camera", Page::Camera(None)));
                rows
            }
            Page::Camera(id) => {
                let field = |key: &'static str, label: &str| {
                    Row::new(label, Show::Field(st.form.get(key).cloned().unwrap_or_default()), Do::Edit(key))
                };
                let mut rows = vec![
                    field("name", "Name"),
                    field("url", "Address").hint(if id.is_some() {
                        "Leave empty to keep the current address."
                    } else {
                        "RTSP address of the camera, for example rtsp://user:password@camera/stream1"
                    }),
                    act("Save", Do::SaveCamera(id.clone())),
                ];
                if let Some(id) = id {
                    rows.push(act("Open", Do::OpenCamera(id.clone())));
                    rows.push(act("Delete Camera", Do::DeleteCamera(id.clone())));
                }
                rows
            }
            Page::Homebrew => vec![
                system("ssh", "SSH Server").hint("Lets a computer with the right key access this TV. Turning it off ends open sessions."),
                system("blockUpdates", "Block LG Software Updates").hint("LG updates remove Offpixel and root access."),
                open("LG Services", Page::Services).hint("Turn off LG services you do not use. You can turn them on again at any time."),
                act("Restart TV", Do::Confirm("/action?name=rebootTv".into())).section("Maintenance").hint("Takes about a minute."),
            ],
            Page::Services => vec![
                service("lean.cloud", "LG Cloud and ThinQ").hint("Includes ThinQ, Home Dashboard, Alexa and LG's remote logging. Streaming apps are not affected."),
                service("lean.ai", "AI Analysis").hint("Background analysis for AI Picture and AI Sound."),
                service("lean.camera", "USB Cameras").hint("For video calls in LG apps."),
                service("lean.voice", "LG Voice").hint("LG's assistant, voice search in apps and USB microphones. Needs to be off for Offpixel's own voice control."),
                service("lean.btaudio", "Bluetooth Audio").hint("Bluetooth headphones and speakers. The remote is not affected."),
            ],
            Page::System => {
                let p = "/action?name=systemInfo";
                let firmware = st.text(p, &["firmwareVersion"]).map(|v| format!("{v} (webOS {})", st.text(p, &["sdkVersion"]).unwrap_or_default()));
                vec![
                    open("Software Update", Page::Update).hint("Update Offpixel."),
                    open("Running Apps", Page::Apps).hint("Shows apps running in the background. Press OK to close one."),
                    act("Open LG Settings", Do::Call("/action?name=openLgSettings".into())).hint("All other TV settings."),
                    info("Offpixel", Some(env!("CARGO_PKG_VERSION").into())).section("Status"),
                    info("Model", st.text(p, &["modelName"])),
                    info("Firmware", firmware),
                    info("Serial Number", st.text(p, &["serialNumber"])),
                ]
            }
            Page::Update => {
                let next = match &st.update {
                    Update::Unknown | Update::None => act("Check for Updates", Do::Update(false)).hint(if st.update == Update::None {
                        "Offpixel is up to date."
                    } else {
                        "Asks GitHub for the latest version."
                    }),
                    Update::Checking => info("Checking for Updates …", Some(String::new())),
                    Update::Available(v) => Row::new(
                        fill("Install Version {}", &[v]),
                        Show::More(String::new()),
                        Do::Update(true),
                    )
                    .hint("Downloads the update and restarts Offpixel. This takes a few seconds, and your settings are kept."),
                    Update::Downloading(p) => meter(tr("Downloading").into(), f64::from(*p), format!("{p:.0} %"), 0),
                    Update::Installing => info("Installing …", Some(String::new())).hint("Offpixel restarts in a moment. Do not turn off the TV."),
                    Update::Failed(why) => act("Try Again", Do::Update(false)).hint(*why),
                };
                let now = info("Current Version", Some(env!("CARGO_PKG_VERSION").into()));
                vec![next, now.section("Status")]
            }
            Page::Apps => {
                let mut rows: Vec<Row> = st
                    .rows("/apps", "running")
                    .iter()
                    .filter_map(|a| Some((a.get("id")?.as_str()?, a.get("title")?.as_str()?)))
                    .filter(|(id, _)| !["com.webos.app.home", crate::APP_ID].contains(id))
                    .map(|(id, title)| Row::new(title, Show::More(tr("Close").into()), Do::Call(format!("/app/close?id={id}"))).hint(id))
                    .collect();
                if rows.is_empty() {
                    let text = if st.replies.contains_key("/apps") { "No Running Apps" } else { "Loading …" };
                    rows.push(info(text, Some(String::new())));
                }
                rows.push(act("Refresh", Do::Reload));
                rows
            }
            Page::Pick(..) => Vec::new(), // filled in by the menu, which knows the row it belongs to
        }
    }
}

impl Page {
    fn summary(&self) -> &'static str {
        match self {
            Page::Picture => "Brightness, picture mode and Night Mode.",
            Page::Sound => "Sound output and sound mode.",
            Page::General => "Language, sharing, inputs, power and remote.",
            Page::Network => "Wi-Fi, wired connection and IP address.",
            Page::Perf => "CPU, memory and processes.",
            Page::Launcher => "Apps, wallpaper, screen saver and cameras.",
            Page::Homebrew => "SSH, software updates and LG services.",
            Page::System => "Model, firmware and running apps.",
            _ => "",
        }
    }
}

/// What the user's server has to offer, or what is wrong with it.
fn server_status(st: &State) -> String {
    let some = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(tr(one).to_owned()),
        n => Some(fill(many, &[&n.to_string()])),
    };
    match &st.source {
        _ if st.pref("catalog", "").is_empty() => tr("Off").into(),
        Source::None | Source::Reading => tr("Searching …").into(),
        Source::Failed(problem) => tr(problem.text().0).into(),
        Source::Found { videos, photos } => {
            let found = [
                some(*videos, "1 video", "{} videos"),
                some(*photos, "1 photo", "{} photos"),
            ];
            found.into_iter().flatten().collect::<Vec<_>>().join(", ")
        }
    }
}

/// The place chosen for the weather.
fn place_name(st: &State) -> String {
    match st.pref("weatherPlace", "") {
        p if p.is_empty() => tr("Automatic").into(),
        p => p.split('|').next().unwrap_or_default().into(),
    }
}

/// Name and password of the network guests may join.
fn guest_network(st: &State) -> (String, String) {
    let name = match st.pref("guestWifiName", "") {
        name if name.is_empty() => st.text("/network", &["wifi", "ssid"]).unwrap_or_default(),
        name => name,
    };
    (name, st.pref("guestWifiPassword", ""))
}

/// What a phone's camera has to read to join; nothing until name and password are known.
pub fn guest_code(st: &State) -> Option<String> {
    let escape = |s: String| {
        s.chars().fold(String::new(), |mut out, c| {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                out.push('\\');
            }
            out.push(c);
            out
        })
    };
    let (name, password) = guest_network(st);
    (!name.is_empty() && !password.is_empty())
        .then(|| format!("WIFI:T:WPA;S:{};P:{};;", escape(name), escape(password)))
}

fn input<'a>(st: &'a State, id: &str) -> Option<&'a Value> {
    st.rows("/inputs", "inputs")
        .iter()
        .find(|i| i.get("id").and_then(Value::as_str) == Some(id))
}

/// The check-marked list for a select row.
pub fn pick_rows(row: &Row) -> Vec<Row> {
    let Do::Select { choices, .. } = &row.act else {
        return Vec::new();
    };
    let Show::Stepper(shown) = &row.show else {
        return Vec::new();
    };
    choices
        .iter()
        .map(|(id, name)| {
            Row::new(
                name.clone(),
                Show::Check(name == shown),
                Do::Choose(id.clone()),
            )
        })
        .collect()
}

/// Every page that needs no further argument.
#[cfg(test)]
pub fn all() -> Vec<Page> {
    use Page::*;
    vec![
        Root,
        Picture,
        Sound,
        General,
        Network,
        Perf,
        Launcher,
        Homebrew,
        System,
        Night,
        Advanced,
        Ai,
        Care,
        Sharing,
        ShareWifi,
        Layout,
        Widgets,
        Page::Place,
        Page::Voice,
        Inputs,
        Energy,
        Remote,
        Wifi,
        Processes,
        Server,
        Tiles,
        ManageCameras,
        Camera(None),
        Services,
        Page::Update,
        Apps,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(path: &str, json: &str) -> State {
        let mut st = State::default();
        st.replies
            .insert(path.into(), offpixel_json::parse(json).unwrap());
        st
    }

    #[test]
    fn every_section_has_rows_without_any_data() {
        let st = State::default();
        for (page, title, _) in SECTIONS {
            assert!(!page.rows(&st).is_empty(), "{title}");
        }
    }

    #[test]
    fn unloaded_values_show_as_pending_not_as_a_value() {
        let rows = Page::Picture.rows(&State::default());
        assert_eq!(rows[0].show, Show::Stepper("…".into()));
    }

    #[test]
    fn system_flags_are_found_at_every_level() {
        let st = state(
            "/system",
            r#"{"ssh":true,"lean":{"cloud":true,"ai":false}}"#,
        );
        assert!(st.system("ssh") && st.system("lean.cloud") && !st.system("lean.ai"));
        // Switches the TV does not have are not offered.
        assert_eq!(Page::Services.rows(&st).len(), 2);
    }

    #[test]
    fn found_places_can_be_chosen() {
        let line = r#"[{"name":"Paris","region":"Texas, USA","latitude":33.6,"longitude":-95.5},{"name":"x"}]"#;
        let Places::Found(found) = Places::read(line) else {
            panic!()
        };
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].label.as_str(), found[0].value.as_str()),
            ("Paris, Texas, USA", "Paris|33.6|-95.5")
        );
        assert_eq!(Places::read("error offline"), Places::Failed);
        let mut st = State::default();
        assert_eq!(Page::Place.rows(&st).len(), 2);
        st.prefs
            .insert("weatherPlace".into(), Value::Str(found[0].value.clone()));
        st.places = Places::Found(found);
        assert_eq!(
            Page::Place.rows(&st).len(),
            3,
            "the chosen one is there only once"
        );
        assert_eq!(place_name(&st), "Paris");
    }

    #[test]
    fn the_server_page_says_how_it_went() {
        let mut st = State::default();
        assert_eq!(Page::Server.rows(&st).len(), 1);
        st.prefs
            .insert("catalog".into(), Value::Str("nas/tv".into()));
        let mut status = |source| {
            st.source = source;
            Page::Server.rows(&st)[1].show.clone()
        };
        let found = Source::Found {
            videos: 1,
            photos: 30,
        };
        assert_eq!(status(found), Show::Info("1 video, 30 photos".into()));
        let missing = Source::Failed(crate::source::Problem::Missing);
        assert_eq!(status(missing), Show::Info("Folder Not Found".into()));
    }

    #[test]
    fn the_code_for_guests_is_escaped() {
        let mut st = state("/network", r#"{"wifi":{"ssid":"Home"}}"#);
        assert_eq!(guest_code(&st), None);
        let set =
            |st: &mut State, k: &str, v: &str| st.prefs.insert(k.into(), Value::Str(v.into()));
        set(&mut st, "guestWifiPassword", r#"a;b\c"#);
        assert_eq!(guest_code(&st).unwrap(), r"WIFI:T:WPA;S:Home;P:a\;b\\c;;");
        set(&mut st, "guestWifiName", "Guests");
        assert!(guest_code(&st).unwrap().contains("S:Guests;"));
    }

    #[test]
    fn apps_of_the_tv_only_appear_when_asked_for() {
        let mut st = state(
            "/apps",
            r#"{"apps":[{"id":"netflix","title":"Netflix"},{"id":"browser","title":"Web","optional":true}]}"#,
        );
        assert!(st.has_tile("netflix") && !st.has_tile("browser"));
        assert_eq!(
            st.set_tile("netflix", false),
            ("tilesHidden", vec!["netflix".into()])
        );
        assert_eq!(
            st.set_tile("browser", true),
            ("tilesShown", vec!["browser".into()])
        );
        let shown = Value::Arr(vec![Value::Str("browser".into())]);
        st.prefs.insert("tilesShown".into(), shown);
        assert!(st.has_tile("browser"));
        assert_eq!(st.set_tile("browser", false), ("tilesShown", vec![]));
    }

    #[test]
    fn signal_levels() {
        let level = |p: u32| {
            let st = state("/network", &format!(r#"{{"wifi":{{"signalLevel":{p}}}}}"#));
            let rows = Page::Network.rows(&st);
            let meter = rows.iter().find_map(|r| match r.show {
                Show::Meter(_, _, level) => Some(level),
                _ => None,
            });
            meter.unwrap()
        };
        assert_eq!((level(72), level(50), level(20)), (0, 1, 2));
    }
}
