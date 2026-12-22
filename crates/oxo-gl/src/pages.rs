//! What the settings menu contains. Every page is a pure function from the last known state to a list of
//! rows, so a page is always redrawn from data and never patched. Text is written in English here and
//! translated by `lang` where a row is built.

use crate::gfx::Icon;
use crate::lang::{fill, tr};
use crate::wall::Clip;
use oxo_json::Value;
use std::collections::HashMap;

pub type Choices = Vec<(String, String)>;

/// Everything the pages show.
#[derive(Default)]
pub struct State {
    /// Last reply per service path.
    pub replies: HashMap<String, Value>,
    /// TV settings as `category/key`.
    pub values: HashMap<String, String>,
    /// Launcher preferences.
    pub prefs: HashMap<String, Value>,
    pub clips: Vec<Clip>,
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

    fn text(&self, path: &str, keys: &[&str]) -> Option<String> {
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

    pub fn camera(&self, id: &str) -> Option<Camera> {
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
    Inputs,
    Input(String),
    Energy,
    Remote,
    Wifi,
    Processes,
    Clips,
    Tiles,
    ManageCameras,
    Camera(Option<String>),
    Services,
    Apps,
    /// Check-marked list for the select row with this index on the page below.
    Pick(String, usize),
}

pub const SECTIONS: [(Page, &str, Icon); 8] = [
    (Page::Picture, "Picture and display", Icon::Picture),
    (Page::Sound, "Sound", Icon::Sound),
    (Page::General, "General", Icon::General),
    (Page::Network, "Network", Icon::Network),
    (Page::Perf, "Performance", Icon::Perf),
    (Page::Launcher, "Home screen", Icon::Launcher),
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
    Open(Page),
    Choose(String),
    Clip(String),
    /// Show or hide the tile of an app.
    Tile(String),
    Edit(&'static str),
    /// The same for a preference.
    EditPref(&'static str),
    /// Ask the service and forget the answer.
    Call(String),
    /// The same, but only on the second OK.
    Confirm(String),
    Leave(String),
    Reload,
    StartSaver,
    Restart,
    Night(bool),
    OpenCamera(String),
    SaveCamera(Option<String>),
    DeleteCamera(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub label: String,
    pub hint: String,
    pub show: Show,
    pub act: Do,
    pub thumb: Option<String>,
}

impl Row {
    fn new(label: impl Into<String>, show: Show, act: Do) -> Row {
        Row {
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
    ("gameconsole.png", "Game console"),
    ("ps3.png", "PlayStation"),
    ("xbox.png", "Xbox"),
    ("wii.png", "Nintendo"),
    ("appletv.png", "Apple TV"),
    ("streamingbox.png", "Streaming box"),
    ("settopbox.png", "Receiver / set-top box"),
    ("satellite.png", "Satellite"),
    ("hometheater.png", "Home theatre / soundbar"),
    ("sound.png", "Audio"),
    ("bluray.png", "Blu-ray"),
    ("dvd.png", "DVD"),
    ("pc.png", "PC / Mac"),
    ("camera.png", "Camera"),
    ("mobile.png", "Smartphone"),
    ("hdmigeneric.png", "HDMI device"),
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
        "oxo-gl" => "Oxolight",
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
            Page::Night => "Night mode",
            Page::Advanced => "Advanced",
            Page::Ai => "AI picture features",
            Page::Care => "OLED care",
            Page::Inputs => "Inputs",
            Page::Input(id) => {
                return input(st, id)
                    .and_then(|i| i.get("label")?.as_str().map(str::to_owned))
                    .unwrap_or_else(|| id.replace('_', " "))
            }
            Page::Energy => "Energy and standby",
            Page::Remote => "Remote",
            Page::Wifi => "Wi-Fi networks",
            Page::Processes => "Processes",
            Page::Clips => "Screensaver",
            Page::Tiles => "Apps",
            Page::ManageCameras => "Cameras",
            Page::Camera(None) => "New camera",
            Page::Camera(Some(id)) => return st.form.get("name").unwrap_or(id).clone(),
            Page::Services => "LG services",
            Page::Apps => "Running apps",
            Page::Pick(label, _) => return label.clone(),
            _ => "",
        };
        tr(fixed).into()
    }

    /// Service paths the page needs, besides the TV settings its rows name.
    pub fn sources(&self) -> &'static [&'static str] {
        match self {
            Page::Network => &["/network"],
            Page::Perf | Page::Processes => &["/sysinfo"],
            Page::Night => &["/schedule"],
            Page::Launcher | Page::Homebrew | Page::Services | Page::Remote => &["/system"],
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
            Page::Inputs | Page::Input(_) => Icon::Input,
            Page::Energy => Icon::Power,
            Page::Wifi => Icon::Network,
            Page::Processes => Icon::Perf,
            Page::Clips | Page::Tiles => Icon::Launcher,
            Page::ManageCameras | Page::Camera(_) => Icon::Cameras,
            Page::Services => Icon::Homebrew,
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
                let mut mode = select("picture/pictureMode", "Picture mode", &[
                    ("vivid", "Vivid"), ("normal", "Standard"), ("eco", "Energy saving"), ("cinema", "Cinema"),
                    ("sports", "Sports"), ("game", "Game"), ("filmMaker", "FILMMAKER MODE"),
                    ("expert1", "Expert (bright room)"), ("expert2", "Expert (dark room)"),
                ]).hint("Every mode has its own values. After a change all rows show those of the new mode.");
                if let Do::Select { reload, .. } = &mut mode.act {
                    *reload = true;
                }
                let night = st.at("/status", &["night"]).and_then(Value::as_bool) == Some(true);
                let real = st.at("/status", &["panel"]).and_then(Value::as_f64);
                let light = real.map_or(String::new(), |v| fill("Measured at the panel right now: {} %. ", &[&format!("{v:.0}")]));
                vec![
                    slide("picture/backlight", "Brightness", 0, 100, 5, " %").hint(format!("{light}{}", tr("Takes effect at once, on every input and in every picture mode."))),
                    Row::new("Night mode", Show::Switch(night), Do::Night(!night)).hint("Dimmed and with less blue. Daytime brightness returns when you turn it off."),
                    open("Night mode schedule", Page::Night).hint("When night mode comes and goes by itself, and how bright it is."),
                    select("panel/profile", "Panel output", &[("balanced", "Balanced"), ("max", "Maximum")]).hint("Maximum: full peak brightness for normal TV as well, HDR always at 100 %. Burn-in protection stays on."),
                    mode,
                    slide("picture/contrast", "Contrast", 0, 100, 5, ""),
                    slide("picture/brightness", "Black level", 0, 100, 1, "").hint("50 is correct. Higher lifts black, lower swallows dark detail."),
                    slide("picture/color", "Colour", 0, 100, 5, ""),
                    slide("picture/sharpness", "Sharpness", 0, 50, 2, "").hint("0 to 10 is neutral. More draws artificial edges."),
                    slide("picture/colorTemperature", "Colour temperature", -50, 50, 5, "").hint("-50 is warm and the accurate setting in the cinema modes."),
                    toggle("picture/eyeComfortMode", "Less blue light").hint("Night mode switches this by itself."),
                    open("Advanced", Page::Advanced).hint("Gamma, dynamics, noise reduction, colour gamut, aspect ratio."),
                    open("AI picture features", Page::Ai).hint("AI Picture Pro, AI brightness, energy saving. They dim on their own; off is usually right."),
                    open("OLED care", Page::Care).hint("Panel hours, pixel cleaning and burn-in protection."),
                ]
            }
            Page::Night => {
                let times: Choices = (0..48)
                    .map(|i| format!("{:02}:{:02}", i / 2, i % 2 * 30))
                    .map(|t| (t.clone(), t))
                    .collect();
                vec![
                    select("sched/plan", "Schedule", &[("off", "Off"), ("sun", "Sunset"), ("fixed", "Fixed times")]).hint("Sunset is calculated on the TV from its time zone."),
                    select_from("sched/start", "On at (fixed times)", times.clone()),
                    select_from("sched/end", "Off at (fixed times)", times),
                    slide("sched/nightLevel", "OLED light at night", 0, 100, 5, " %"),
                    slide("sched/dayLevel", "OLED light by day", 0, 100, 5, " %"),
                    info("Next sunset", Some(local_time(st.text("/schedule", &["nextSunset"])))),
                    info("Next sunrise", Some(local_time(st.text("/schedule", &["nextSunrise"])))),
                    info("Night mode now", st.at("/schedule", &["night"]).and_then(Value::as_bool).map(|n| if n { "On" } else { "Off" }.into())).hint("Switch it by hand from the menu next to the clock."),
                ]
            }
            Page::Advanced => vec![
                select("picture/gamma", "Gamma", &[("low", "1.9"), ("medium", "2.2"), ("high1", "2.4"), ("high2", "BT.1886")]),
                select("picture/peakBrightness", "Peak brightness", LEVELS),
                select("picture/dynamicContrast", "Dynamic contrast", LEVELS),
                toggle("picture/realCinema", "Real Cinema"),
                toggle("picture/motionEyeCare", "Motion Eye Care"),
                toggle("picture/filmMakerMode", "FILMMAKER mode automatically"),
                select("picture/noiseReduction", "Noise reduction", &[("off", "Off"), ("low", "Low"), ("medium", "Medium"), ("high", "High"), ("auto", "Automatic")]),
                select("picture/superResolution", "Super Resolution", LEVELS),
                select("picture/colorGamut", "Colour gamut", &[("auto", "Automatic"), ("native", "Native"), ("wide", "Advanced"), ("extended", "Extended")]),
                select("picture/aspectRatio", "Aspect ratio", &[("16x9", "16:9"), ("original", "Original"), ("just_scan", "Just Scan"), ("4x3", "4:3"), ("zoom", "Zoom"), ("cinema_zoom", "Cinema zoom")]),
            ],
            Page::Ai => vec![
                toggle("aiPicture/ai_Picture", "AI Picture Pro").hint("A picture mode of its own with scene detection. Overrides your picture values."),
                toggle("aiPicture/ai_Brightness", "AI brightness").hint("The light sensor sets the brightness and overrides the OLED light."),
                toggle("aiPicture/ai_Genre", "AI genre selection"),
                select("picture/energySaving", "Energy saving", &[("off", "Off"), ("auto", "Automatic"), ("min", "Minimum"), ("med", "Medium"), ("max", "Maximum")]).hint("Leave it off: on Automatic the TV halves the brightness whatever you set (measured: 38 instead of 80 %)."),
            ],
            Page::Care => {
                let p = "/action?name=panelInfo";
                let refresher = st.text(p, &["pixelRefresher", "mode"]).map(|m| {
                    let mode = if m == "auto" { tr("Automatic").into() } else { m };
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
                    info("Brightness at the panel", panel("panel").map(|p| format!("{p:.0} %"))).hint("What the picture processor really drives the panel with, not what is set."),
                    info("Panel hours", panel("hours").map(|h| format!("{h:.0} h"))).hint("Hours the panel has been lit."),
                    info("Pixel cleaning", refresher).hint("Runs by itself in standby, about every 4 hours of use."),
                    info("Next long pixel cleaning", next).hint("Every 2000 hours, takes about an hour in standby. Keep the TV plugged in."),
                    info("Protective dimming (TPC)", guard("tpc")).hint("Dims slowly when the picture stands still for long. Protects against burn-in."),
                    info("Stress reduction (GSR)", guard("gsr")).hint("Dims bright areas that do not move. Protects against burn-in."),
                    select("picture/logoLuminanceAdjust", "Dim channel logos", &[("off", "Off"), ("light", "Low"), ("strong", "High")]),
                    select("other/oledCareMode", "Care profile", &[("off", "Off"), ("comfortCare", "Comfort"), ("cinemaCare", "Cinema"), ("kidsCare", "Children")]).hint("Leave it off: an active profile locks all picture values, in LG's menu too."),
                    toggle("other/oledCareRecommendation", "Show care recommendations"),
                ]
            }
            Page::Sound => vec![
                select("sound/soundOutput", "Sound output", &[("external_arc", "HDMI ARC / eARC"), ("tv_speaker", "TV speakers"), ("external_optical", "Optical"), ("tv_speaker_optical_arc", "TV + optical / ARC"), ("bt_soundbar", "Bluetooth soundbar"), ("bt_audio", "Bluetooth device")]),
                select("sound/soundMode", "Sound mode", &[("aiSoundPlus", "AI Sound Pro"), ("standard", "Standard"), ("movie", "Cinema"), ("news", "News"), ("sports", "Sports"), ("music", "Music"), ("game", "Game")]),
                toggle("sound/aiSound", "AI sound"),
                toggle("sound/eArcSupport", "eARC"),
                toggle("sound/avSync", "AV sync"),
                toggle("sound/autoVolume", "Automatic volume"),
                toggle("sound/lgSoundSync", "LG Sound Sync"),
            ],
            Page::General => vec![
                open("Inputs", Page::Inputs).hint("Name and symbol of every HDMI input."),
                open("Energy and standby", Page::Energy).hint("Quick Start+, standby light, logo light, LG logo at power-off."),
                open("Remote", Page::Remote).hint("Pointer and audio guidance."),
                toggle("option/livePlus", "Live Plus (content recognition)").hint("Leave it off: otherwise LG analyses the picture for advertising."),
                toggle("general/homeAutoLaunch", "Start with the home screen"),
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
                    info("Port", Some(format!("{port} · {}", tr(if used { "connected" } else { "nothing connected" })))),
                    info("Detected device", get("device")).hint("The name the device reports over HDMI-CEC."),
                    info("Name", get("label")),
                    Row::new("Device type", Show::Stepper(shown), Do::Select { key: format!("input/{id}"), choices: list, reload: false }).hint("Sets symbol and name, also in the menu next to the clock."),
                    act("Open input", Do::Leave(get("appId").unwrap_or_default())),
                ]
            }
            Page::Energy => vec![
                toggle("option/quickStartMode", "Quick Start+").hint("Turns on fast, needed for Wake-on-LAN."),
                select("option/screenOffTime", "LG screensaver after", &[("5", "5 min"), ("10", "10 min"), ("15", "15 min"), ("30", "30 min"), ("60", "60 min")]),
                toggle("option/standByLight", "Standby light"),
                select("option/logoLight", "Logo light", LEVELS),
                toggle("other/lgLogoDisplay", "LG logo at power-off").hint("Off: LG no longer shows its logo when the TV turns off."),
            ],
            Page::Remote => vec![
                select("option/pointerSize", "Pointer size", &[("small", "Small"), ("medium", "Medium"), ("large", "Large")]),
                select("option/pointerSpeed", "Pointer speed", &[("slow", "Slow"), ("normal", "Normal"), ("fast", "Fast")]),
                system("settingsKey", "Settings key opens this menu").hint("On the home screen the gear key of the remote opens this menu instead of LG's. In apps LG's quick menu stays."),
                toggle("option/audioGuidance", "Audio guidance (read aloud)").hint("LG's voice output for people with low vision: reads LG's menus aloud and changes the pointer. Usually off."),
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
                    info("Wi-Fi", Some(wifi)),
                    meter("Signal strength".into(), level, format!("{level:.0} %"), 2 - grade(level, 40.0, 60.0)).hint("Above 60 % is good, below 40 % streaming may stutter."),
                    info("Cable", Some(match (yes(&["wired", "plugged"]), n(&["wired", "state"]).as_deref()) {
                        (true, Some("connected")) => "Connected",
                        (true, _) => "Plugged in, not connected",
                        _ => "Not plugged in",
                    }.into())),
                    info("Internet", loaded.then(|| if yes(&["internet"]) { "Reachable" } else { "Not reachable" }.into())),
                    info("IP address", n(&["wifi", "ip"]).or_else(|| n(&["wired", "ip"]))),
                    info("Gateway / DNS", Some(format!("{} / {}", n(&["wifi", "gateway"]).unwrap_or("–".into()), n(&["wifi", "dns"]).unwrap_or("–".into())))),
                    info("Assigned by", n(&["wifi", "method"]).map(|m| if m == "dhcp" { "DHCP".into() } else { m })),
                    open("Wi-Fi networks in range", Page::Wifi).hint("Looks for networks and shows signal strength and encryption."),
                    act("Open LG network settings", Do::Call("/action?name=openLgNetwork".into())).hint("To change the Wi-Fi network with its password."),
                ]
            }
            Page::Wifi => {
                if !st.replies.contains_key("/wifi/scan") {
                    return vec![info("Looking for networks …", Some(String::new()))];
                }
                let mut rows: Vec<Row> = st
                    .rows("/wifi/scan", "networks")
                    .iter()
                    .map(|n| {
                        let p = n.get("signalLevel").and_then(Value::as_f64).unwrap_or(0.0);
                        let own = n.get("connected").and_then(Value::as_bool) == Some(true);
                        let ssid = n.get("ssid").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(tr("(hidden network)"));
                        let security: Vec<String> = match n.get("security") {
                            Some(Value::Arr(a)) => a.iter().filter_map(|s| Some(s.as_str()?.to_uppercase())).collect(),
                            _ => Vec::new(),
                        };
                        let lock = if security.is_empty() { tr("open").into() } else { security.join("/") };
                        meter(format!("{}{ssid}", if own { "✓ " } else { "" }), p, format!("{p:.0} % · {lock}"), 2 - grade(p, 40.0, 60.0))
                            .hint(if own { "Connected." } else { "Joining with a password only works in LG's network dialog." })
                    })
                    .collect();
                if rows.is_empty() {
                    rows.push(info("No networks found", Some(String::new())));
                }
                rows.push(act("Search again", Do::Reload));
                rows.push(act("Open LG network settings", Do::Call("/action?name=openLgNetwork".into())));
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
                    Row::new("Overall", Show::Status(tr(["All good", "Busy", "Critical"][worst]).into(), worst), Do::Nothing).hint("Judged from CPU, memory and swap."),
                    meter("CPU".into(), cpu, format!("{cpu:.0} %"), gc).hint("Average of all cores. High for a moment when an app starts, below 20 % when idle."),
                    meter("Memory".into(), mem, format!("{} / {} GB", gb(total - n("memAvailableMB")), gb(total)), gm).hint("In use without buffers and cache. From 92 % webOS restricts apps."),
                    meter("Swap".into(), swap, format!("{:.0} / {:.0} MB", n("swapUsedMB"), n("swapTotalMB")), gs).hint("Memory moved out of the way. A lot of it makes apps sluggish."),
                    meter("Web apps".into(), 100.0 * n("wamMB") / total.max(1.0), format!("{:.0} MB", n("wamMB")), grade(n("wamMB"), 600.0, 900.0)).hint("Memory of all web processes. Oxolight itself is not one of them."),
                    open("Processes", Page::Processes).hint("CPU share and memory of every process, live."),
                    info("Running processes", Some(fill("{} of {}", &[&n("procsRunning").to_string(), &n("procsTotal").to_string()]))).hint("Processes that are really computing right now."),
                    info("Load (1 / 5 / 15 min)", Some(load)).hint("High load with little CPU is normal: LG's kernel drivers wait for I/O all the time."),
                    info("Uptime", Some(format!("{} h", n("uptimeHours")))),
                ]
            }
            Page::Processes => {
                let get = |p: &Value, k: &str| p.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                let name = |p: &Value| process_name(p.get("name").and_then(Value::as_str).unwrap_or("?")).to_owned();
                let pid = |p: &Value| p.get("pid").and_then(Value::as_str).unwrap_or("?").to_owned();
                let (cpu, mem) = (st.rows("/sysinfo", "topCpu"), st.rows("/sysinfo", "top"));
                let most = mem.first().map_or(1.0, |p| get(p, "rssMB")).max(1.0);
                let mut rows: Vec<Row> = cpu
                    .iter()
                    .map(|p| {
                        let c = get(p, "cpu");
                        meter(format!("{} · CPU", name(p)), c.min(100.0), format!("{c:.0} %"), grade(c, 50.0, 85.0)).hint(fill("Share of one core over the last 0.4 s. PID {}.", &[&pid(p)]))
                    })
                    .collect();
                rows.push(info("Memory per process", Some("in use (RSS)".into())));
                rows.extend(mem.iter().map(|p| {
                    let m = get(p, "rssMB");
                    meter(name(p), 100.0 * m / most, format!("{m:.0} MB"), grade(m, 300.0, 600.0)).hint(format!("PID {}", pid(p)))
                }));
                rows
            }
            Page::Launcher => {
                let minutes = [("2", "2 min"), ("5", "5 min"), ("10", "10 min"), ("15", "15 min"), ("30", "30 min")];
                let speeds = [("1", "Normal"), ("0.75", "Slow"), ("0.5", "Very slow"), ("0.35", "Slow motion")];
                let local = |key: &str, default: &str, label: &str, list: &[(&str, &str)]| {
                    let v = st.pref(key, default);
                    let shown = list.iter().find(|(id, _)| *id == v).map_or(v.clone(), |(_, n)| tr(n).into());
                    Row::new(label, Show::Stepper(shown), Do::Select { key: format!("local/{key}"), choices: choices(list), reload: false })
                };
                vec![
                    open("Apps", Page::Tiles).hint("Which apps have a tile on the home screen."),
                    pref("splash", true, "Logo at start").hint("When the home screen starts."),
                    system("bootHome", "Home screen at power-on").hint("If the TV wakes up on an HDMI input without a signal, it goes to the home screen. Inputs with a signal stay."),
                    pref("liveWallpaper", true, "Moving background").hint("Screensaver videos behind the apps instead of a soft glow. Only plays while the home screen is visible."),
                    pref("saver", true, "Screensaver").hint("Starts when the home screen is idle. Any key ends it."),
                    pref("shuffle", false, "Shuffle").hint("Off: in the order of the list."),
                    local("speed", "1", "Speed", &speeds).hint("Slower than normal is interpolated by the TV. Leave it on Normal if it stutters."),
                    local("saverMinutes", "5", "Screensaver after", &minutes),
                    act("Start screensaver now", Do::StartSaver),
                    open("Manage videos", Page::Clips).hint("Every video on or off. To sort, hold OK, move up or down, then OK."),
                    Row::new("Video source", Show::Field(st.pref("catalog", "")), Do::EditPref("catalog"))
                        .hint("Address of a catalog.json on your own server. Empty: no videos."),
                    open("Cameras", Page::ManageCameras).hint("Show the picture of a network camera from a tile."),
                    act("Restart home screen", Do::Restart).hint("Loads the home screen again. Apps keep running."),
                ]
            }
            Page::Clips => {
                let off = st.list("aerialsOff");
                st.clips
                    .iter()
                    .map(|c| {
                        let mut row = Row::new(c.name.clone(), Show::Switch(!off.contains(&c.id)), Do::Clip(c.id.clone()))
                            .hint(format!("{}{}{}", c.category, if c.category.is_empty() { "" } else { ". " }, tr("OK turns it on or off, hold OK to move it.")));
                        row.thumb = Some(c.id.clone());
                        row
                    })
                    .collect()
            }
            Page::Tiles => {
                let hidden = st.list("tilesHidden");
                let mut rows: Vec<Row> = st
                    .rows("/apps", "apps")
                    .iter()
                    .filter_map(|a| Some((a.get("id")?.as_str()?, a.get("title")?.as_str()?)))
                    .map(|(id, title)| {
                        Row::new(title, Show::Switch(!hidden.iter().any(|h| h == id)), Do::Tile(id.into()))
                    })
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
                    rows.push(info("No camera yet", Some(String::new())));
                }
                rows.push(open("Add camera", Page::Camera(None)));
                rows
            }
            Page::Camera(id) => {
                let field = |key: &'static str, label: &str| {
                    Row::new(label, Show::Field(st.form.get(key).cloned().unwrap_or_default()), Do::Edit(key))
                };
                let mut rows = vec![
                    field("name", "Name"),
                    field("url", "Address").hint(if id.is_some() {
                        "Leave it empty to keep the stored address."
                    } else {
                        "The camera's stream, usually rtsp://user:password@address/path. Its manual names the path."
                    }),
                    act("Save", Do::SaveCamera(id.clone())),
                ];
                if let Some(id) = id {
                    rows.push(act("Open", Do::OpenCamera(id.clone())));
                    rows.push(act("Delete camera", Do::DeleteCamera(id.clone())));
                }
                rows
            }
            Page::Homebrew => vec![
                system("ssh", "SSH server").hint("Access from a computer, with a key. Off also ends open sessions."),
                system("blockUpdates", "Block LG updates").hint("An LG update would remove root and this home screen."),
                open("Unneeded LG services", Page::Services).hint("Stop services by group. Takes effect at once and at every start. Can be undone at any time."),
                act("Restart TV", Do::Confirm("/action?name=rebootTv".into())).hint("A full restart, about 90 seconds."),
            ],
            Page::Services => vec![
                system("lean.cloud", "LG cloud and ThinQ off").hint("LG cloud, ThinQ dashboard, remote logging and Alexa adapter. Apps are not affected."),
                system("lean.ai", "AI analysis off").hint("It keeps computing otherwise, even with every AI picture feature off."),
                system("lean.sharing", "Miracast and DLNA off").hint("Screen sharing from Android and Windows. AirPlay and USB stay."),
                system("lean.camera", "Camera service off").hint("LG's service for USB cameras."),
                system("lean.btaudio", "Bluetooth audio off").hint("Bluetooth headphones and speakers. The remote stays connected."),
                system("lean.homekit", "Apple Home off").hint("The TV in Apple's Home app. AirPlay stays on."),
            ],
            Page::System => {
                let p = "/action?name=systemInfo";
                let firmware = st.text(p, &["firmwareVersion"]).map(|v| format!("{v} (webOS {})", st.text(p, &["sdkVersion"]).unwrap_or_default()));
                vec![
                    info("Model", st.text(p, &["modelName"])),
                    info("Firmware", firmware),
                    info("Serial number", st.text(p, &["serialNumber"])),
                    info("Oxolight", Some(env!("CARGO_PKG_VERSION").into())),
                    open("Running apps", Page::Apps).hint("Shows what runs in the background. OK quits an app."),
                    act("Open LG settings", Do::Call("/action?name=openLgSettings".into())).hint("For everything that is missing here."),
                ]
            }
            Page::Apps => {
                let mut rows: Vec<Row> = st
                    .rows("/apps", "running")
                    .iter()
                    .filter_map(|a| Some((a.get("id")?.as_str()?, a.get("title")?.as_str()?)))
                    .filter(|(id, _)| !["com.webos.app.home", crate::APP_ID].contains(id))
                    .map(|(id, title)| Row::new(title, Show::More(tr("Quit").into()), Do::Call(format!("/app/close?id={id}"))).hint(id))
                    .collect();
                if rows.is_empty() {
                    let text = if st.replies.contains_key("/apps") { "No apps in the background" } else { "Loading …" };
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
            Page::Picture => "Brightness, night mode, panel output and picture modes.",
            Page::Sound => "Sound output, sound mode and sync.",
            Page::General => "Inputs, energy and remote.",
            Page::Network => "Wi-Fi, signal strength and addresses.",
            Page::Perf => "Load, memory and running processes.",
            Page::Launcher => "Apps, background, screensaver and cameras.",
            Page::Homebrew => "SSH, updates and LG services.",
            Page::System => "Model, firmware and running apps.",
            _ => "",
        }
    }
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
        Inputs,
        Energy,
        Remote,
        Wifi,
        Processes,
        Tiles,
        ManageCameras,
        Camera(None),
        Services,
        Apps,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(path: &str, json: &str) -> State {
        let mut st = State::default();
        st.replies
            .insert(path.into(), oxo_json::parse(json).unwrap());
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
    fn signal_levels() {
        let level = |p: u32| {
            let st = state("/network", &format!(r#"{{"wifi":{{"signalLevel":{p}}}}}"#));
            match Page::Network.rows(&st)[1].show {
                Show::Meter(_, _, l) => l,
                _ => unreachable!(),
            }
        };
        assert_eq!((level(72), level(50), level(20)), (0, 1, 2));
    }
}
