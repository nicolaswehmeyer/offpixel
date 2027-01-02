//! Doing what was asked for. Every call is one the remote or LG's own menus could have made.

use super::commands::{App, Command, Key};
use crate::luna;
use offpixel_json::{quote, Value};
use std::io::Write;
use std::time::Duration;

/// What to show afterwards: a sentence in English with gaps, as `lang::fill` takes it, and what belongs into them.
pub type Said = (&'static str, Vec<String>);

const YOUTUBE: &str = "youtube.leanback.v4";
/// Says it takes searches, and then shows its start page (tried with 6.3.46 on webOS 6.5).
const DEAF: [&str; 1] = ["amazon"];

/// What to start an app with so that it searches for `text`. Apps say in their manifest how they want to be told what
/// somebody has asked LG's voice for (`inAppVoiceIntent`), and we fill in the same form.
fn search_in(app: &App, text: &str, language: &str) -> Option<Value> {
    if app.id == YOUTUBE {
        let url = format!("https://www.youtube.com/tv#/search?q={}", encode(text));
        return Some(Value::Obj(
            [("contentTarget".into(), Value::Str(url))].into(),
        ));
    }
    if DEAF.contains(&&*app.id) {
        return None;
    }
    let mut form = offpixel_json::parse(&app.asks).ok()?;
    matches!(form, Value::Obj(_)).then(|| fill(&mut form, text, language))?;
    Some(form)
}

fn fill(form: &mut Value, text: &str, language: &str) {
    match form {
        Value::Obj(all) => all.values_mut().for_each(|v| fill(v, text, language)),
        Value::Str(s) => {
            *s = match s.as_str() {
                "$INTENT" => "SearchContent",
                "$INTENT_PARAM" => text,
                "$LANG_CODE" => match language {
                    "de" => "de-DE",
                    "fr" => "fr-FR",
                    "es" => "es-ES",
                    _ => "en-US",
                },
                "$VOICE_ENGINE" => "thinQtv",
                other => other,
            }
            .into();
        }
        _ => {}
    }
}

pub fn apps() -> Vec<App> {
    let wanted = r#"{"properties":["id","title","visible","systemApp","inAppVoiceIntent"]}"#;
    let reply = luna::call("luna://com.webos.applicationManager/listApps", wanted);
    let Some(Value::Arr(all)) = reply.as_ref().and_then(|r| r.get("apps")) else {
        return Vec::new();
    };
    all.iter().filter_map(app).collect()
}

fn app(a: &Value) -> Option<App> {
    let text = |k: &str| a.get(k).and_then(Value::as_str);
    let (id, title) = (text("id")?, text("title")?.trim());
    // Inputs have a command of their own, and our own app is the home screen.
    let wanted = a.get("visible").and_then(Value::as_bool) == Some(true)
        && !id.starts_with("com.webos.app.hdmi")
        && !id.starts_with(crate::OUR_APP)
        && !title.is_empty();
    wanted.then(|| App {
        id: id.into(),
        title: title.into(),
        asks: text("inAppVoiceIntent").unwrap_or_default().into(),
    })
}

pub fn run(command: Command, front: &str, apps: &[App], language: &str) -> Said {
    match command {
        Command::Open(a) => {
            launch(&a.id, None);
            ("Opening {}", vec![a.title])
        }
        Command::Search(a, text) => {
            // Without a name: the app in front if it can search, else YouTube.
            let named = |id: &str| apps.iter().find(|a| a.id == id).cloned();
            let there = named(front).filter(|a| search_in(a, "", language).is_some());
            let Some(a) = a.or(there).or_else(|| named(YOUTUBE)) else {
                return ("No app to search in", vec![]);
            };
            let target = search_in(&a, &text, language);
            launch(&a.id, target.as_ref());
            if target.is_some() {
                ("Searching {} for {}", vec![a.title, text])
            } else {
                ("Opening {}. Search there for {}", vec![a.title, text])
            }
        }
        Command::Close(a) => {
            let id = a.as_ref().map_or(front, |a| &a.id);
            if id.is_empty() || id == crate::OUR_APP {
                return ("No app is open", vec![]);
            }
            luna::call(
                "luna://com.webos.applicationManager/closeByAppId",
                &format!("{{\"id\":{}}}", quote(id)),
            );
            let title = apps.iter().find(|x| x.id == id).map(|x| x.title.clone());
            ("Closed {}", vec![title.unwrap_or_default()])
        }
        Command::Louder(n) => {
            step("volumeUp", n);
            ("Volume {}", vec![shown_volume()])
        }
        Command::Quieter(n) => {
            step("volumeDown", n);
            ("Volume {}", vec![shown_volume()])
        }
        Command::Volume(n) => {
            // A soundbar on ARC only takes steps.
            if let Some(now) = volume() {
                let (what, by) = if n > now {
                    ("volumeUp", n - now)
                } else {
                    ("volumeDown", now - n)
                };
                step(what, by);
            }
            ("Volume {}", vec![shown_volume()])
        }
        Command::Mute(on) => {
            luna::call(
                "luna://com.webos.audio/setMuted",
                &format!("{{\"muted\":{on}}}"),
            );
            (if on { "Sound off" } else { "Sound on" }, vec![])
        }
        Command::Key(key) => {
            let (code, said) = match key {
                Key::Play => (207, "Play"),
                Key::Pause => (119, "Pause"),
                Key::Forward => (208, "Fast forward"),
                Key::Rewind => (168, "Rewind"),
                Key::Next => (814, "Next"),
                Key::Previous => (813, "Previous"),
                Key::Back => (412, "Back"),
            };
            if press(code).is_err() {
                return ("That did not work", vec![]);
            }
            (said, vec![])
        }
        Command::Input(n) => {
            launch(&format!("com.webos.app.hdmi{n}"), None);
            ("HDMI {}", vec![n.to_string()])
        }
        Command::Home => {
            crate::home_key();
            ("Home", vec![])
        }
        Command::PowerOff => {
            luna::call(
                "luna://com.webos.service.tvpower/power/powerOff",
                r#"{"reason":"remoteKey"}"#,
            );
            ("Turning off", vec![])
        }
    }
}

fn launch(id: &str, params: Option<&Value>) {
    let params = params.map_or(String::new(), |p| format!(",\"params\":{}", write(p)));
    luna::call(
        "luna://com.webos.applicationManager/launch",
        &format!(
            "{{\"id\":{},\"noSplash\":true,\"spinner\":false{params}}}",
            quote(id)
        ),
    );
}

fn write(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => n.to_string(),
        Value::Str(s) => quote(s),
        Value::Arr(all) => format!("[{}]", all.iter().map(write).collect::<Vec<_>>().join(",")),
        Value::Obj(all) => {
            let pair = |(k, v): (&String, &Value)| format!("{}:{}", quote(k), write(v));
            format!("{{{}}}", all.iter().map(pair).collect::<Vec<_>>().join(","))
        }
    }
}

fn step(what: &str, times: u32) {
    for _ in 0..times.min(100) {
        luna::call(&format!("luna://com.webos.audio/{what}"), "{}");
    }
}

/// What the soundbar or the TV really plays at.
fn volume() -> Option<u32> {
    let reply = luna::call("luna://com.webos.service.audio/master/getVolume", "{}")?;
    let n = reply.path(&["volumeStatus", "volume"])?.as_i64()?;
    u32::try_from(n).ok()
}

fn shown_volume() -> String {
    volume().map_or(String::new(), |n| n.to_string())
}

/// Presses a key as the remote would, through the input device LG's remotes without a pointer use. Apps see no difference.
fn press(code: u16) -> std::io::Result<()> {
    let all = std::fs::read_to_string("/proc/bus/input/devices")?;
    let node = all
        .split("\n\n")
        .find(|d| d.contains("N: Name=\"LGE RCU\""))
        .and_then(|d| d.split_whitespace().find(|w| w.starts_with("event")))
        .ok_or(std::io::ErrorKind::NotFound)?;
    let mut to = std::fs::File::options()
        .write(true)
        .open(format!("/dev/input/{node}"))?;
    for down in [1i32, 0] {
        to.write_all(&event(1, code, down))?;
        to.write_all(&event(0, 0, 0))?;
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}

fn event(kind: u16, code: u16, value: i32) -> Vec<u8> {
    let mut e = vec![0; 2 * size_of::<usize>()];
    e.extend(kind.to_ne_bytes());
    e.extend(code.to_ne_bytes());
    e.extend(value.to_ne_bytes());
    e
}

/// Writes into the text field in front.
pub fn insert(text: &str) {
    luna::call(
        "luna://com.webos.service.ime/insertText",
        &format!("{{\"text\":{},\"replace\":false}}", quote(text)),
    );
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_are_asked_in_their_own_words() {
        let app = |id: &str, asks: &str| App {
            id: id.into(),
            title: id.into(),
            asks: asks.into(),
        };
        // From the manifests of Netflix and Apple TV.
        let netflix =
            r#"{"intent":"$INTENT","intentParam":"$INTENT_PARAM","languageCode":"$LANG_CODE"}"#;
        let apple = r#"{"contentTarget":{"intent":"$INTENT","intentParam":"$INTENT_PARAM"},"voiceConfig":{"supportedIntent":["PlayContent"]}}"#;
        let ask = |a: App, text: &str| search_in(&a, text, "de").map(|v| write(&v));
        assert_eq!(
            ask(app("netflix", netflix), "Tom & \"Jerry\"").unwrap(),
            r#"{"intent":"SearchContent","intentParam":"Tom & \"Jerry\"","languageCode":"de-DE"}"#
        );
        assert_eq!(
            ask(app("apple", apple), "$INTENT").unwrap(),
            r#"{"contentTarget":{"intent":"SearchContent","intentParam":"$INTENT"},"voiceConfig":{"supportedIntent":["PlayContent"]}}"#
        );
        assert_eq!(
            ask(app(YOUTUBE, ""), "a&b=ä").unwrap(),
            r#"{"contentTarget":"https://www.youtube.com/tv#/search?q=a%26b%3D%C3%A4"}"#
        );
        assert_eq!(ask(app("dazn", ""), "x"), None);
        assert_eq!(ask(app("amazon", netflix), "x"), None);
    }

    #[test]
    fn only_what_the_user_sees_is_an_app() {
        let read = |s: &str| app(&offpixel_json::parse(s).unwrap());
        assert!(read(r#"{"id":"netflix","title":"Netflix","visible":true}"#).is_some());
        assert!(read(r#"{"id":"x","title":"X","visible":false}"#).is_none());
        assert!(read(r#"{"id":"com.webos.app.hdmi1","title":"HDMI 1","visible":true}"#).is_none());
        assert!(
            read(r#"{"id":"org.webosbrew.offpixel","title":"Offpixel","visible":true}"#).is_none()
        );
    }
}
