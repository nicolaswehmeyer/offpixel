//! Voice control: hold the microphone key, speak, let go. Everything happens on the TV.
//!
//!   key down    the remote's microphone is opened, its sound goes to the recogniser
//!   key up      the microphone is closed; the text becomes a command, goes into the text field in front, or to a program of
//!               the user's (`handler`)
//!
//! This runs as a process of its own (`offpixeld --voice`). Should it ever crash, the daemon closes the microphone and starts
//! it again, and the home screen does not notice. Nothing that was said is written down anywhere, neither sound nor text.
//!
//! docs/voice.md describes it from the outside.

mod act;
mod commands;
mod engine;
mod hud;
mod model;
mod msbc;
mod remote;
mod words;

use crate::{luna, Link};
use act::Said;
use engine::Engine;
use hud::Hud;
use offpixel_json::{quote, Value};
use remote::{Keys, Remote, MICROPHONE};
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const ARGUMENT: &str = "--voice";
const CONFIG: &str = "/var/lib/webosbrew/offpixel/voice.json";
const HANDLER: &str = "/var/lib/webosbrew/offpixel/voice-handler";
const LEAN: &str = "/var/lib/webosbrew/init.d/lean";
const LEAN_CONF: &str = "/var/lib/webosbrew/lean.conf";
const LGS: &str = "/usr/sbin/voiceconductor";
/// TVs with less memory than this are better off without.
const MEMORY_KB: u64 = 1_200_000;

/// Nobody speaks longer to a TV. Whatever happens, the microphone is closed then.
const LONGEST: Duration = Duration::from_secs(15);
/// How long a program of the user's may think.
const PATIENCE: Duration = Duration::from_secs(45);
/// A shorter press is a slip.
const SHORTEST: Duration = Duration::from_millis(250);
/// How often to look whether everything is ready, while nobody presses anything.
const CARE: Duration = Duration::from_secs(20);
/// How old the list of apps may get.
const APPS_LAST: Duration = Duration::from_secs(600);

// ---- settings --------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct Config {
    on: bool,
    /// `auto` or one of `model::LANGUAGES`.
    language: String,
    /// What begins with this name goes to the handler, whatever follows.
    name: String,
    /// LG's voice was off before we came, so it stays off when we go.
    lgs_was_off: bool,
}

impl Config {
    fn load() -> Config {
        read_config(&std::fs::read_to_string(CONFIG).unwrap_or_default())
    }

    fn save(&self) -> std::io::Result<()> {
        let text = format!(
            "{{\"on\":{},\"language\":{},\"name\":{},\"lgVoiceWasOff\":{}}}\n",
            self.on,
            quote(&self.language),
            quote(&self.name),
            self.lgs_was_off
        );
        crate::early::write(CONFIG, &text, 0o644)
    }

    fn language(&self) -> String {
        let wanted = match &*self.language {
            "auto" => tv_language().unwrap_or_default(),
            l => l.into(),
        };
        let known = model::LANGUAGES.contains(&&*wanted);
        if known {
            wanted
        } else {
            "en".into()
        }
    }
}

/// The language of the TV's own menus.
fn tv_language() -> Option<String> {
    let info = std::fs::read_to_string("/var/luna/preferences/localeInfo").ok()?;
    let info = offpixel_json::parse(&info).ok()?;
    let locale = info.path(&["localeInfo", "locales", "UI"])?.as_str()?;
    Some(locale.split('-').next()?.to_owned())
}

fn read_config(text: &str) -> Config {
    let v = offpixel_json::parse(text).unwrap_or(Value::Null);
    let word = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let language = word("language");
    Config {
        on: v.get("on").and_then(Value::as_bool) == Some(true),
        language: if model::LANGUAGES.contains(&&*language) {
            language
        } else {
            "auto".into()
        },
        name: word("name"),
        lgs_was_off: v.get("lgVoiceWasOff").and_then(Value::as_bool) == Some(true),
    }
}

// ---- in the daemon ---------------------------------------------------------------------------------------

static BUSY: AtomicBool = AtomicBool::new(false);
/// Switched off while the model was still on its way.
static STOP: AtomicBool = AtomicBool::new(false);
/// Goes up with every change, so that the process starts anew.
static CHANGES: AtomicU32 = AtomicU32::new(0);

/// Whether this TV can do it at all: a Magic Remote, and room for the model.
fn is_possible() -> bool {
    let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let all = info.lines().find_map(|l| l.strip_prefix("MemTotal:"));
    let kb = all.and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok());
    kb.is_some_and(|kb| kb >= MEMORY_KB) && !Keys::open().is_empty()
}

/// For the settings: `voice on|off <language>`, or nothing where it is not offered.
pub fn state() -> Option<String> {
    is_possible().then(|| {
        let c = Config::load();
        format!("voice {} {}", if c.on { "on" } else { "off" }, c.language)
    })
}

/// `on`, `off` or `language <l>`. None of it opens the microphone; only the key does.
pub fn handle(request: &str, link: &Link) {
    let mut config = Config::load();
    match request.split_once(' ') {
        None if request == "on" && is_possible() => config.on = true,
        None if request == "off" => config.on = false,
        Some(("language", l)) if l == "auto" || model::LANGUAGES.contains(&l) => {
            config.language = l.into()
        }
        _ => return,
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        // A download is going on. Whoever says no meanwhile means it.
        if request == "off" && config.save().is_ok() {
            STOP.store(true, Ordering::SeqCst);
        }
        return;
    }
    let link = link.clone();
    std::thread::spawn(move || {
        if let Err(why) = apply(&mut config, &link) {
            link.send(&format!("voice error {why}"));
        }
        BUSY.store(false, Ordering::SeqCst);
        link.send(&state().unwrap_or_default());
    });
}

fn apply(config: &mut Config, link: &Link) -> Result<(), &'static str> {
    let was = Config::load().on;
    STOP.store(false, Ordering::SeqCst);
    if config.on {
        // First everything that can go wrong. Until it is there, LG's voice stays as it is.
        let last = AtomicU32::new(101);
        model::fetch(&config.language(), &|percent| {
            if last.swap(percent as u32, Ordering::Relaxed) != percent as u32 {
                link.send(&format!("voice progress {percent}"));
            }
        })?;
    }
    if STOP.swap(false, Ordering::SeqCst) {
        model::remove();
        return Ok(());
    }
    if config.on && !was {
        let all = lean_config();
        config.lgs_was_off = all.get("voice").and_then(Value::as_bool) == Some(true);
    }
    config.save().map_err(|_| "storage")?;
    CHANGES.fetch_add(1, Ordering::SeqCst);
    if was != config.on {
        lgs_voice(!config.on && !config.lgs_was_off).map_err(|_| "storage")?;
    }
    if !config.on {
        model::remove();
    }
    Ok(())
}

fn lean_config() -> std::collections::BTreeMap<String, Value> {
    let text = std::fs::read_to_string(LEAN_CONF).unwrap_or_default();
    match offpixel_json::parse(&text) {
        Ok(Value::Obj(all)) => all,
        _ => Default::default(),
    }
}

/// Switches LG's voice services back on or off, as the switch under LG Services does.
fn lgs_voice(on: bool) -> std::io::Result<()> {
    let mut all = lean_config();
    all.insert("voice".into(), Value::Bool(!on));
    let pairs = all
        .iter()
        .map(|(k, v)| format!("{}:{}", quote(k), v.as_bool() == Some(true)));
    let text = format!("{{{}}}\n", pairs.collect::<Vec<_>>().join(","));
    crate::early::write(LEAN_CONF, &text, 0o644)?;
    let alerts = on.then(Alerts::watch).flatten();
    lean();
    if let Some(alerts) = alerts {
        // Not for the settings to wait for.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(12));
            drop(alerts);
        });
    }
    Ok(())
}

/// webOS keeps the presses of the microphone key that nobody took and hands them to LG's service as soon as it is back. It
/// answers with a dialog over the whole screen that nobody has asked for. This closes it.
struct Alerts(std::process::Child);

impl Alerts {
    fn watch() -> Option<Alerts> {
        const NOTIFICATION: &str = "luna://com.webos.notification";
        let ask = format!("{NOTIFICATION}/getAlertNotification");
        let mut child = luna::subscribe(&ask, "{\"subscribe\":true}").ok()?;
        let replies = luna::replies(&mut child);
        std::thread::spawn(move || {
            for reply in replies {
                if let Some(id) = alert_of_lgs_voice(&reply) {
                    let which = format!("{{\"alertId\":{}}}", quote(&id));
                    luna::call(&format!("{NOTIFICATION}/closeAlert"), &which);
                }
            }
        });
        Some(Alerts(child))
    }
}

impl Drop for Alerts {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The id of an alert, if LG's voice has raised it. Ids begin with the name of who did.
fn alert_of_lgs_voice(reply: &Value) -> Option<String> {
    match reply {
        Value::Obj(all) => {
            let id = all.get("alertId").and_then(Value::as_str);
            let id = id.filter(|id| id.contains("voice")).map(str::to_owned);
            id.or_else(|| all.values().find_map(alert_of_lgs_voice))
        }
        Value::Arr(all) => all.iter().find_map(alert_of_lgs_voice),
        _ => None,
    }
}

/// The group "voice" alone, at once.
fn lean() {
    let mut c = Command::new("sh");
    c.args([LEAN, "voice"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _ = c.status();
}

/// Ours takes the place of LG's unless the user says otherwise: it is on from the start, where the TV speaks a language we
/// understand. LG's voice stays until the model is there. Whoever has ever used the switch is not asked again.
pub fn begin(link: Link) {
    let undecided = || !Path::new(CONFIG).exists();
    // The home screen and the network come first.
    std::thread::sleep(Duration::from_secs(90));
    while undecided() {
        let ours = tv_language().is_some_and(|l| model::LANGUAGES.contains(&&*l));
        if !ours || !is_possible() {
            return;
        }
        if !BUSY.swap(true, Ordering::SeqCst) {
            let mut config = Config::load();
            config.on = true;
            let result = if undecided() {
                apply(&mut config, &link)
            } else {
                Ok(())
            };
            BUSY.store(false, Ordering::SeqCst);
            if let Err(why) = result {
                link.send(&format!("voice error {why}"));
            }
            link.send(&state().unwrap_or_default());
            if result != Err("download") {
                return; // done, or it would fail the same way again
            }
        }
        std::thread::sleep(Duration::from_secs(1800)); // no internet, perhaps
    }
}

/// Keeps the process going while voice control is on.
pub fn watch() {
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    loop {
        let seen = CHANGES.load(Ordering::SeqCst);
        let changed = || CHANGES.load(Ordering::SeqCst) != seen;
        let config = Config::load();
        if config.on && model::files(&config.language()).is_none() {
            // The TV speaks another language than when the model was fetched.
            let fetched = if BUSY.swap(true, Ordering::SeqCst) {
                Err("busy")
            } else {
                let fetched = model::fetch(&config.language(), &|_| ());
                BUSY.store(false, Ordering::SeqCst);
                fetched
            };
            let pause = match fetched {
                Ok(()) => 0,
                Err("busy") => 2,
                Err(_) => 1800,
            };
            let until = Instant::now() + Duration::from_secs(pause);
            while !changed() && Instant::now() < until {
                std::thread::sleep(Duration::from_secs(1));
            }
        } else if config.on {
            if let Ok(mut child) = Command::new(&me).arg(ARGUMENT).stdin(Stdio::null()).spawn() {
                while !changed() && matches!(child.try_wait(), Ok(None)) {
                    std::thread::sleep(Duration::from_millis(500));
                }
                let _ = child.kill();
                let _ = child.wait();
                // It may have ended in the middle of a sentence.
                if let Some(remote) = Remote::find() {
                    remote.silence();
                }
            }
            if !changed() {
                std::thread::sleep(Duration::from_secs(5));
            }
        } else {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

// ---- the process -----------------------------------------------------------------------------------------

/// Is LG's own voice out of the way? As long as it is not, the key belongs to it.
fn is_ours() -> bool {
    let covered = |mounts: String| mounts.contains(&format!(" {LGS} "));
    !Path::new(LGS).exists() || std::fs::read_to_string("/proc/mounts").is_ok_and(covered)
}

pub fn run() {
    let config = Config::load();
    let language = config.language();
    if let Some(remote) = Remote::find() {
        remote.silence();
    }
    if !is_ours() {
        lean(); // at boot the other groups take their time
    }
    let hud = Hud::open();
    let mut voice = Voice {
        config,
        language,
        hud,
        engine: None,
        apps: Vec::new(),
        closing: None,
        asked: Instant::now(),
        tries: 0,
    };
    let mut keys = Keys::open();
    loop {
        // Devices are opened anew now and then: after standby an old handle may be deaf without saying so.
        let files: Vec<_> = keys.files().collect();
        let quiet = !remote::wait(&files, CARE).contains(&true);
        let presses = if quiet { Ok(Vec::new()) } else { keys.read() };
        if quiet || presses.is_err() {
            let new = Keys::open();
            if presses.is_err() || new.is_empty() {
                std::thread::sleep(Duration::from_secs(1));
            }
            keys = new;
        }
        let presses = presses.unwrap_or_default();
        if presses.iter().any(|p| p.down) && is_ours() {
            voice.warm();
        }
        if presses.iter().any(|p| p.down && p.code == MICROPHONE) && is_ours() {
            voice.conversation(&keys);
        }
        if quiet {
            voice.care();
        }
    }
}

struct Voice {
    config: Config,
    language: String,
    hud: Hud,
    engine: Option<Engine>,
    apps: Vec<commands::App>,
    /// The last microphone that was closed, until it is certain.
    closing: Option<std::thread::JoinHandle<()>>,
    /// When the apps were asked for.
    asked: Instant,
    /// How often the pill was started without showing up.
    tries: u32,
}

/// A question asked while the key was still down.
struct Early {
    number: u32,
    /// How much had been said by then.
    loud: u32,
    text: Option<String>,
}

/// What came of a press.
enum Heard {
    /// Too short, or nobody said anything.
    Nothing(bool),
    Text(String),
}

impl Voice {
    /// Has everything ready before anybody asks: whoever takes the remote and presses the microphone first must not lose
    /// the beginning of the sentence. At boot this begins with the first quiet moment.
    fn care(&mut self) {
        if !is_ours() || !is_on() {
            return;
        }
        if engine::is_memory_short() {
            self.engine = None; // the app in front needs it more; the next key tries again
            return;
        }
        self.warm();
        if self.asked.elapsed() > APPS_LAST {
            let names = self.names();
            if let Some(engine) = &self.engine {
                engine.expect(&self.language, &names);
            }
        }
        // Without a restart after the installation it never comes.
        self.tries = if self.hud.is_there() {
            0
        } else {
            self.tries + 1
        };
        if (1..=5).contains(&self.tries) {
            self.hud.start();
        }
    }

    /// The names of the apps, read anew.
    fn names(&mut self) -> Vec<String> {
        self.asked = Instant::now();
        let apps = act::apps();
        if !apps.is_empty() {
            self.apps = apps;
        }
        let mut names: Vec<String> = self.apps.iter().map(|a| a.title.clone()).collect();
        names.push(self.config.name.clone());
        names
    }

    /// Loads the model if it is not there. Called with every key, because then the microphone may be next.
    fn warm(&mut self) -> Option<&'static str> {
        if self.engine.as_mut().is_some_and(Engine::is_alive) {
            return None;
        }
        let names = self.names();
        match Engine::start(&self.language, &names) {
            Ok(engine) => {
                self.engine = Some(engine);
                self.hud.start();
                None
            }
            Err(why) => {
                self.engine = None;
                Some(why)
            }
        }
    }

    fn conversation(&mut self, keys: &Keys) {
        if let Some(why) = self.warm() {
            return self.hud.say("problem", &(why, vec![]));
        }
        let (kind, said, heard) = match self.listen(keys) {
            Err(why) => ("problem", (why, vec![]), String::new()),
            Ok(Heard::Nothing(false)) => return self.hud.hide(),
            Ok(Heard::Nothing(true)) => (
                "problem",
                ("Hold the button while you speak", vec![]),
                String::new(),
            ),
            Ok(Heard::Text(text)) => {
                let (kind, said) = self.answer(&text);
                (kind, said, text)
            }
        };
        self.hud.result(kind, &said, &heard);
    }

    /// From key down to key up. The microphone is open in here and nowhere else.
    fn listen(&mut self, keys: &Keys) -> Result<Heard, &'static str> {
        if let Some(closing) = self.closing.take() {
            let _ = closing.join();
        }
        let start = Instant::now();
        // A remote that has just woken up needs a moment to connect.
        let remote = loop {
            match Remote::find() {
                Some(r) => break r,
                None if start.elapsed() > Duration::from_secs(2) => {
                    return Err("The remote does not answer.")
                }
                None if !keys.is_down(MICROPHONE) => return Ok(Heard::Nothing(true)),
                None => std::thread::sleep(Duration::from_millis(30)),
            }
        };
        // First the sign, then the microphone, and only if the key is still down: waiting for the model, the remote or an
        // answer may have taken a while.
        self.hud.listening(&self.language);
        let engine = self
            .engine
            .as_mut()
            .ok_or("Voice control does not work on this TV.")?;
        engine.begin();
        if !is_on() || !keys.is_down(MICROPHONE) {
            return Ok(Heard::Nothing(false));
        }
        let opened = remote.microphone(true);
        let mut speech = Speech::default();
        let mut early: Option<Early> = None;
        let mut lost = false;
        let mut decoder = msbc::Decoder::new();
        while opened && keys.is_down(MICROPHONE) && start.elapsed() < LONGEST {
            remote::wait(&[&remote.file], Duration::from_millis(50));
            let mut samples = Vec::new();
            match remote.sound() {
                Ok(reports) => {
                    for r in &reports {
                        remote::samples(r, &mut decoder, &mut samples);
                    }
                }
                Err(_) => {
                    lost = true;
                    break;
                }
            }
            if samples.is_empty() {
                continue;
            }
            engine.hear(&samples);
            if let Some(level) = speech.hear(&samples) {
                self.hud.level(level);
            }
            // A pause may be the end: start on what there is, so that the text is there when the key comes up. One at a
            // time, or the last question would have to wait for all before it.
            if let Some(e) = &mut early {
                e.text = e
                    .text
                    .take()
                    .or_else(|| engine.answer(e.number, Duration::ZERO));
            }
            let free = early
                .as_ref()
                .is_none_or(|e| e.text.is_some() && e.loud != speech.loud);
            if speech.pauses() && free {
                early = Some(Early {
                    number: engine.ask(),
                    loud: speech.loud,
                    text: None,
                });
            }
        }
        remote.microphone(false);
        let held = start.elapsed();
        self.closing = Some(std::thread::spawn(move || {
            if !(0..10).any(|_| remote.silence()) {
                // The daemon tries again, and starts us anew.
                std::process::exit(1);
            }
        }));
        if !opened {
            return Err("The remote does not answer.");
        }
        if lost {
            return Err("The connection to the remote was lost.");
        }
        if speech.loud < Speech::ENOUGH {
            return Ok(Heard::Nothing(held < SHORTEST));
        }
        self.hud.say("thinking", &("One moment", vec![]));
        let patience = Duration::from_secs(8);
        let text = match early.filter(|e| e.loud == speech.loud) {
            Some(e) => e.text.or_else(|| engine.answer(e.number, patience)),
            None => {
                let number = engine.ask();
                engine.answer(number, patience)
            }
        };
        let Some(text) = text else {
            self.engine = None; // stuck; the next key starts a new one
            return Err("That took too long.");
        };
        Ok(if text.chars().any(char::is_alphanumeric) {
            Heard::Text(text)
        } else {
            Heard::Nothing(false)
        })
    }

    fn answer(&self, text: &str) -> (&'static str, Said) {
        if let Some(rest) = commands::addressed(text, &self.config.name) {
            return self.hand_on(if rest.is_empty() { text } else { rest });
        }
        match text_field() {
            Field::Open => {
                let text = text.trim_end_matches(['.', '…']);
                act::insert(text);
                return ("done", ("{}", vec![text.into()]));
            }
            Field::Secret => return ("problem", ("No voice input for passwords", vec![])),
            Field::None => {}
        }
        match commands::understand(text, &self.language, &self.apps) {
            Some(command) => (
                "done",
                act::run(command, &front(), &self.apps, &self.language),
            ),
            None => self.hand_on(text),
        }
    }

    /// To a program of the user's, if there is one.
    fn hand_on(&self, text: &str) -> (&'static str, Said) {
        if !is_trusted(Path::new(HANDLER)) {
            return ("problem", ("Not understood: {}", vec![text.into()]));
        }
        self.hud.say("thinking", &("{}", vec![text.into()]));
        let mut program = Command::new(HANDLER);
        program.arg(&self.language);
        engine::unprivileged(&mut program, 5);
        match handler(program, text, PATIENCE) {
            Some(answer) if answer.is_empty() => ("done", ("{}", vec![text.into()])),
            Some(answer) => ("answer", ("{}", vec![answer])),
            None => ("problem", ("No answer", vec![])),
        }
    }
}

/// Tells speech from silence by how loud it is, in steps of 20 ms.
#[derive(Default)]
struct Speech {
    rest: Vec<i16>,
    /// Steps with speech in them, and silent ones since the last of those.
    loud: u32,
    silent: u32,
}

impl Speech {
    const STEP: usize = 320;
    /// The click of the key is louder than this for one or two steps, a word for ten and more.
    const LOUD: f32 = 300.0;
    const ENOUGH: u32 = 5;

    /// Returns the loudest step as 0 to 100.
    fn hear(&mut self, samples: &[i16]) -> Option<u32> {
        self.rest.extend(samples);
        let whole = self.rest.len() / Self::STEP * Self::STEP;
        let mut most: Option<f32> = None;
        for step in self.rest[..whole].as_chunks::<{ Self::STEP }>().0 {
            let power = step.iter().map(|s| f32::from(*s).powi(2)).sum::<f32>() / Self::STEP as f32;
            let level = power.sqrt();
            if level > Self::LOUD {
                self.loud += 1;
                self.silent = 0;
            } else {
                self.silent += 1;
            }
            most = Some(most.map_or(level, |m| m.max(level)));
        }
        self.rest.drain(..whole);
        // From -50 dB to -14 dB of full scale.
        most.map(|l| {
            (((l / 32768.0).max(1e-5).log10() * 20.0 + 50.0) / 36.0 * 100.0).clamp(0.0, 100.0)
                as u32
        })
    }

    fn pauses(&self) -> bool {
        self.loud >= 2 * Self::ENOUGH && self.silent >= 10
    }
}

fn is_on() -> bool {
    let reply = luna::call("luna://com.webos.service.tvpower/power/getPowerState", "{}");
    reply.as_ref().and_then(|r| r.get("state")?.as_str()) == Some("Active")
}

fn front() -> String {
    let reply = luna::call(
        "luna://com.webos.applicationManager/getForegroundAppInfo",
        "{}",
    );
    let id = reply.as_ref().and_then(|r| r.get("appId")?.as_str());
    id.unwrap_or_default().into()
}

#[derive(Debug, PartialEq)]
enum Field {
    None,
    Open,
    Secret,
}

fn text_field() -> Field {
    let reply = luna::call(
        "luna://com.webos.service.ime/registerRemoteKeyboard",
        "{\"subscribe\":true}",
    );
    reply.map_or(Field::None, |r| field(&r))
}

fn field(reply: &Value) -> Field {
    let widget = reply.get("currentWidget").unwrap_or(reply);
    let flag = |k: &str| widget.get(k).and_then(Value::as_bool) == Some(true);
    if !flag("focus") {
        return Field::None;
    }
    let kind = widget
        .get("contentType")
        .and_then(Value::as_str)
        .unwrap_or("");
    let kind = kind.to_ascii_lowercase();
    if flag("hiddenText")
        || flag("sensitiveData")
        || ["password", "pin", "secret"]
            .iter()
            .any(|s| kind.contains(s))
    {
        Field::Secret
    } else {
        Field::Open
    }
}

/// Only root may have put it there, or any app could listen in.
fn is_trusted(file: &Path) -> bool {
    let roots = |p: &Path| {
        std::fs::symlink_metadata(p).is_ok_and(|m| {
            m.uid() == 0
                && m.mode() & 0o022 == 0
                && (m.is_dir() || (m.is_file() && m.mode() & 0o111 != 0))
        })
    };
    file.ancestors().all(roots)
}

/// Gives the text to the program and waits for what it has to say. It runs as `nobody`, with an empty environment.
fn handler(mut command: Command, text: &str, patience: Duration) -> Option<String> {
    const MOST: u64 = 4096;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command.process_group(0);
    let mut child = command.spawn().ok()?;
    if let Some(mut to) = child.stdin.take() {
        let text = text.to_owned();
        std::thread::spawn(move || to.write_all(text.as_bytes()));
    }
    let out = child.stdout.take()?;
    let (say, said) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = out.take(MOST).read_to_end(&mut all);
        let _ = say.send(all);
    });
    let until = Instant::now() + patience;
    let all = said.recv_timeout(patience).ok();
    let mut fine = None;
    while all.is_some() && fine.is_none() && Instant::now() < until {
        match child.try_wait() {
            Ok(Some(status)) => fine = Some(status.success()),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    // It and everything it has started.
    extern "C" {
        fn kill(process: i32, signal: i32) -> i32;
    }
    unsafe { kill(-(child.id() as i32), 9) };
    let _ = child.wait();
    let answer = String::from_utf8_lossy(&all?).into_owned();
    let answer: Vec<&str> = answer.split_whitespace().collect();
    (fine == Some(true)).then(|| answer.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_until_switched_on() {
        let c = read_config("");
        assert_eq!((c.on, &*c.language, &*c.name), (false, "auto", ""));
        let c = read_config(r#"{"on":true,"language":"de","name":"Jarvis"}"#);
        assert_eq!((c.on, &*c.language, &*c.name), (true, "de", "Jarvis"));
        assert_eq!(read_config(r#"{"language":"../x"}"#).language, "auto");
    }

    #[test]
    fn only_the_alert_of_lgs_voice_is_closed() {
        let read = |s: &str| alert_of_lgs_voice(&offpixel_json::parse(s).unwrap());
        let voice = r#"{"alertAction":"open","alertInfo":{"alertId":"com.webos.service.voiceconductor-1"}}"#;
        assert_eq!(
            read(voice).as_deref(),
            Some("com.webos.service.voiceconductor-1")
        );
        assert_eq!(
            read(r#"{"alertInfo":{"alertId":"com.webos.service.update-1"}}"#),
            None
        );
        assert_eq!(read(r#"{"subscribed":true,"returnValue":true}"#), None);
    }

    #[test]
    fn a_click_is_no_speech() {
        let mut s = Speech::default();
        s.hear(&[8000; 320]);
        s.hear(&[10; 320 * 20]);
        assert!(s.loud < Speech::ENOUGH && !s.pauses());
        for _ in 0..20 {
            s.hear(&[2000; 320]);
        }
        assert!(s.loud >= Speech::ENOUGH && !s.pauses());
        s.hear(&[10; 320 * 9]);
        assert!(!s.pauses());
        s.hear(&[10; 320]);
        assert!(s.pauses());
    }

    #[test]
    fn passwords_are_not_dictated() {
        let read = |s: &str| field(&offpixel_json::parse(s).unwrap());
        assert_eq!(read(r#"{"currentWidget":{"focus":false}}"#), Field::None);
        assert_eq!(
            read(r#"{"currentWidget":{"focus":true,"contentType":"text"}}"#),
            Field::Open
        );
        assert_eq!(
            read(r#"{"currentWidget":{"focus":true,"contentType":"password"}}"#),
            Field::Secret
        );
        assert_eq!(
            read(r#"{"currentWidget":{"focus":true,"hiddenText":true}}"#),
            Field::Secret
        );
        assert_eq!(read(r#"{"returnValue":false}"#), Field::None);
    }

    #[test]
    fn a_handler_gets_its_time_and_no_more() {
        let run = |script: &str| {
            let mut program = Command::new("sh");
            program.args(["-c", script]);
            let start = Instant::now();
            let answer = handler(program, "hello", Duration::from_millis(600));
            assert!(start.elapsed() < Duration::from_millis(1500), "{script}");
            answer
        };
        assert_eq!(run("cat; echo ' you'").as_deref(), Some("hello you"));
        assert_eq!(run("echo no; exit 1"), None);
        assert_eq!(run("sleep 5; echo late"), None);
        assert_eq!(
            run("sleep 5 & echo early"),
            None,
            "its children hold the pipe"
        );
        assert_eq!(run("echo closed; exec >&-; sleep 5"), None);
    }

    #[test]
    fn a_handler_others_can_change_is_not_run() {
        let file = std::env::temp_dir().join("offpixel-handler-test");
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        assert!(!is_trusted(&file), "not root's");
        assert!(!is_trusted(Path::new("/nowhere/voice-handler")));
    }
}

/// The whole way from the sound of the remote to the command, with recordings of your own (docs/voice.md, "Testing"):
///
///   VOICE_ENGINE=<offpixel-voice> VOICE_MODELS=<folder> VOICE_CLIPS=<folder with *.msbc> VOICE_LANGUAGE=de \
///       cargo test -p offpixeld recordings -- --ignored --nocapture
#[cfg(test)]
mod recordings {
    use super::*;

    #[test]
    #[ignore = "needs a model and recordings"]
    fn recordings() {
        let from = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
        let (models, language) = (from("VOICE_MODELS"), from("VOICE_LANGUAGE"));
        let apps: Vec<commands::App> = [
            "YouTube",
            "Netflix",
            "Disney+",
            "Prime Video",
            "ARD Mediathek",
            "Apple TV",
        ]
        .map(|title| commands::App {
            id: title.to_lowercase(),
            title: title.into(),
            asks: String::new(),
        })
        .into();
        let model = match &*language {
            "en" => "en.tzf",
            "es" => "en-es-it-pt.tzf",
            _ => "fr-de.tzf",
        };
        let child = Command::new(from("VOICE_ENGINE"))
            .args([
                format!("{models}/{model}"),
                format!("{models}/silero_vad.onnx"),
                language.clone(),
                "2".into(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let names: Vec<String> = apps.iter().map(|a| a.title.clone()).collect();
        let mut engine = Engine::over(child, &language, &names);
        let mut clips: Vec<_> = std::fs::read_dir(from("VOICE_CLIPS"))
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| e == "msbc"))
            .collect();
        clips.sort();
        for clip in clips {
            let sound = std::fs::read(&clip).unwrap();
            let (mut decoder, mut samples) = (msbc::Decoder::new(), Vec::new());
            for frame in sound.chunks(msbc::FRAME) {
                samples.extend(decoder.frame(frame).into_iter().flatten());
            }
            let mut speech = Speech::default();
            speech.hear(&samples);
            engine.begin();
            engine.hear(&samples);
            let number = engine.ask();
            let text = engine
                .answer(number, Duration::from_secs(20))
                .expect("an answer");
            let command = commands::understand(&text, &language, &apps);
            let name = clip.file_stem().unwrap().to_string_lossy().into_owned();
            println!("{name} | {} steps | {text} | {command:?}", speech.loud);
        }
    }
}
