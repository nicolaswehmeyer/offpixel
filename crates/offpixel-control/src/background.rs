//! The light watch: follows a few webOS subscriptions, but only those some setting needs, and looks at the
//! clock every now and then.

use crate::apps::is_home;
use crate::clock;
use crate::core::{Core, Job};
use crate::json::{obj, str_at};
use crate::luna::{self, SETTINGS_APP};
use crate::picture::OVERRIDES;
use offpixel_json::Value;
use std::io::{BufRead, BufReader};
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(20);
/// webOS suspends to a snapshot. Afterwards our processes are back, but their subscriptions are dead without
/// ever saying so; all there is to notice is that the clock has jumped.
const JUMP: i64 = 75;

struct Watch {
    uri: &'static str,
    params: &'static str,
    needed: fn(&Core) -> bool,
    /// Gets each reply, and whether it is the first of its subscription.
    on_reply: fn(&Arc<Core>, &Value, bool),
}

const SETTINGS: &str = "com.webos.settingsservice/getSystemSettings";

const WATCHES: [Watch; 6] = [
    Watch {
        uri: SETTINGS,
        params: r#"{"category":"picture","keys":["energySaving"],"subscribe":true}"#,
        needed: Core::manages_light,
        on_reply: |core, reply, _| on_setting(core, reply),
    },
    Watch {
        uri: SETTINGS,
        params: r#"{"category":"aiPicture","keys":["ai_Brightness"],"subscribe":true}"#,
        needed: Core::manages_light,
        on_reply: |core, reply, _| on_setting(core, reply),
    },
    Watch {
        uri: SETTINGS,
        params: r#"{"category":"other","keys":["oledCareMode"],"subscribe":true}"#,
        needed: Core::manages_light,
        on_reply: |core, reply, _| on_setting(core, reply),
    },
    Watch {
        uri: "com.webos.service.tvpower/power/getPowerState",
        params: r#"{"subscribe":true}"#,
        needed: |core| core.config().boot_home || core.manages_light(),
        on_reply: |core, reply, _| on_power(core, str_at(reply, "state")),
    },
    Watch {
        uri: "com.webos.applicationManager/getAppLifeEvents",
        params: r#"{"subscribe":true}"#,
        needed: |core| core.config().boot_home || core.config().settings_key,
        on_reply: on_app,
    },
    Watch {
        uri: "com.webos.applicationManager/listApps",
        params: r#"{"subscribe":true,"properties":["id"]}"#,
        needed: |_| true,
        on_reply: |core, _, first| {
            if !first {
                core.events.emit(obj! { "type": "apps" });
            }
        },
    },
];

pub fn run(core: &Arc<Core>) {
    core.push(Job::Wake);
    core.push(Job::BootTarget);
    if core.config().boot_home && uptime() < 300.0 {
        let core = core.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(20));
            core.leave_dead_input();
        });
    }
    let mut running: [Option<Child>; WATCHES.len()] = Default::default();
    let mut last = clock::now();
    loop {
        let now = clock::now();
        if (now - last).abs() > JUMP {
            running.iter_mut().filter_map(Option::take).for_each(end);
            let mut power = core.power.lock().unwrap();
            if !power.is_empty() {
                *power = "Suspend".into();
            }
        }
        last = now;
        for (watch, child) in WATCHES.iter().zip(&mut running) {
            let ended = child
                .as_mut()
                .is_some_and(|c| !matches!(c.try_wait(), Ok(None)));
            if ended {
                *child = None;
            }
            match (child.is_some(), (watch.needed)(core)) {
                (false, true) => *child = start(core, watch),
                (true, false) => child.take().into_iter().for_each(end),
                _ => {}
            }
        }
        if !is_asleep(&core.power.lock().unwrap()) {
            core.follow_schedule(now);
        }
        core.wait_for_change(TICK);
    }
}

fn uptime() -> f64 {
    let text = std::fs::read_to_string("/proc/uptime").unwrap_or_default();
    let first = text.split(' ').next().unwrap_or("");
    first.parse().unwrap_or(f64::MAX)
}

fn start(core: &Arc<Core>, watch: &'static Watch) -> Option<Child> {
    let mut child = luna::subscribe(watch.uri, watch.params).ok()?;
    let out = child.stdout.take()?;
    let core = core.clone();
    std::thread::spawn(move || {
        let lines = BufReader::new(out).lines().map_while(Result::ok);
        let replies = lines.filter_map(|l| offpixel_json::parse(l.trim()).ok());
        for (n, reply) in replies.enumerate() {
            (watch.on_reply)(&core, &reply, n == 0);
        }
    });
    Some(child)
}

fn end(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Off, in standby or on the way there. A dark or saved screen is still on.
fn is_asleep(state: &str) -> bool {
    !matches!(state, "" | "Active" | "Screen Off" | "Screen Saver")
}

fn on_power(core: &Arc<Core>, state: &str) {
    if state.is_empty() {
        return;
    }
    let before = std::mem::replace(&mut *core.power.lock().unwrap(), state.into());
    if state != "Active" || !is_asleep(&before) {
        return;
    }
    core.push(Job::Wake);
    core.push(Job::BootTarget);
    if core.config().boot_home {
        let core = core.clone();
        std::thread::spawn(move || {
            // Devices on HDMI need a while to wake up too.
            std::thread::sleep(Duration::from_secs(8));
            core.leave_dead_input();
        });
    }
}

/// An automatic dimmer has changed. Undo it unless the user asked for it here; at most five times a minute, so
/// that this can never turn into a fight.
fn on_setting(core: &Arc<Core>, reply: &Value) {
    static RECENT: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
    let unwanted = OVERRIDES.iter().any(|(category, key)| {
        str_at(reply, "category") == *category
            && reply
                .path(&["settings", key])
                .and_then(Value::as_str)
                .is_some_and(|v| v != core.wanted(category, key))
    });
    if !unwanted {
        return;
    }
    let mut recent = RECENT.lock().unwrap();
    recent.retain(|t| t.elapsed() < Duration::from_secs(60));
    if recent.len() < 5 {
        recent.push(Instant::now());
        core.push(Job::Overrides);
    }
}

fn on_app(core: &Arc<Core>, reply: &Value, first: bool) {
    if first {
        *core.front.lock().unwrap() = core.foreground().unwrap_or_default();
    }
    let (app, event) = (str_at(reply, "appId"), str_at(reply, "event"));
    if event == "foreground" && str_at(reply, "windowType") == "_WEBOS_WINDOW_TYPE_CARD" {
        *core.front.lock().unwrap() = app.into();
        if is_home(app) {
            core.push(Job::BootTarget);
        }
    }
    if app == SETTINGS_APP && matches!(event, "launch" | "foreground") && takes_settings_key(core) {
        // webOS itself reacts to the key, with an overlay of LG's. Nothing can stop that; so close it, and
        // open ours.
        if event == "launch" {
            core.events.emit(obj! { "type": "settings" });
        }
        core.close(SETTINGS_APP);
    }
}

/// Only on top of our home screen, and not if it was us who opened LG's settings.
fn takes_settings_key(core: &Core) -> bool {
    let ours = core
        .lg_settings
        .lock()
        .unwrap()
        .is_some_and(|t| t.elapsed() < Duration::from_secs(8));
    core.config().settings_key && !ours && is_home(&core.front.lock().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{OFFPIXEL, STOCK_HOME};
    use crate::json::list;

    fn event(app: &str, event: &str, window: &str) -> Value {
        obj! { "appId": app, "event": event, "windowType": window }
    }

    const CARD: &str = "_WEBOS_WINDOW_TYPE_CARD";
    const OVERLAY: &str = "_WEBOS_WINDOW_TYPE_OVERLAY";

    #[test]
    fn subscriptions_run_only_for_what_is_switched_on() {
        let (_, core) = crate::tests::core("needed");
        let needed = || WATCHES.map(|w| (w.needed)(&core));
        assert_eq!(needed(), [false, false, false, false, false, true]);
        core.update(|c| c.settings_key = true).unwrap();
        assert_eq!(needed(), [false, false, false, false, true, true]);
        core.update(|c| c.light.sdr = Some(50)).unwrap();
        assert_eq!(needed(), [true; 6]);
        for w in &WATCHES {
            assert!(offpixel_json::parse(w.params).is_ok(), "{}", w.params);
        }
    }

    #[test]
    fn the_settings_key_opens_our_menu_on_the_home_screen_only() {
        let (tv, core) = crate::tests::core("key");
        let core = Arc::new(core);
        core.update(|c| c.settings_key = true).unwrap();
        let start = core.events.wait(-1, Duration::ZERO);
        let start = start.get("seq").and_then(Value::as_i64).unwrap();
        let opened = || list(&core.events.wait(start, Duration::ZERO), "events").len();
        let press = || {
            on_app(&core, &event(SETTINGS_APP, "launch", ""), false);
            on_app(&core, &event(SETTINGS_APP, "foreground", OVERLAY), false);
        };
        on_app(&core, &event("netflix", "foreground", CARD), false);
        press();
        assert_eq!((opened(), tv.count("/closeByAppId")), (0, 0));
        on_app(&core, &event(OFFPIXEL, "foreground", CARD), false);
        press();
        assert_eq!((opened(), tv.count("/closeByAppId")), (1, 2));
        core.launch(SETTINGS_APP, obj! {}); // the menu's own link to LG's settings
        press();
        assert_eq!((opened(), tv.count("/closeByAppId")), (1, 2));
    }

    #[test]
    fn a_dimmer_that_comes_back_is_switched_off_again() {
        let (tv, core) = crate::tests::core("dimmer");
        let core = Arc::new(core);
        core.set_backlight(50);
        tv.set("picture/energySaving", "auto");
        let change = obj! { "category": "picture", "settings": obj! { "energySaving": "auto" } };
        on_setting(&core, &change);
        core.finish_jobs();
        assert_eq!(tv.get("picture/energySaving"), "off");
    }

    #[test]
    fn waking_up_is_told_from_a_dark_screen() {
        let (tv, core) = crate::tests::core("power");
        let core = Arc::new(core);
        core.set_backlight(50);
        let disturb = || tv.set("picture/energySaving", "auto");
        for (states, restored) in [
            (&["Active"][..], false),
            (&["Screen Off", "Active"], false),
            (&["Active Standby", "Active"], true),
        ] {
            disturb();
            for s in states {
                on_power(&core, s);
            }
            core.finish_jobs();
            assert_eq!(
                tv.get("picture/energySaving") == "off",
                restored,
                "{states:?}"
            );
        }
        assert!(is_home(STOCK_HOME));
    }
}
