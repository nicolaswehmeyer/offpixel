//! TV settings in general, and brightness and night mode in particular.
//!
//! What had to be learnt the hard way:
//!   - Picture values are stored per input and picture mode (the "dimension"). A write is only visible at once
//!     if it names the dimension and seems to come from LG's settings app.
//!   - Keys with different dimensions cannot be read in one request.
//!   - Some automatic features override the brightness whatever is set; with energy saving on "auto", a slider
//!     at 80 drives the panel at less than 40. The TV turns that one back on by itself.

use crate::config::Schedule;
use crate::core::{Core, Job};
use crate::http::{switch, Fail, Params, Reply};
use crate::json::{field, list, obj, str_at};
use crate::luna::{is_word, SETTINGS_APP};
use crate::{clock, schedule, sun};
use offpixel_json::Value;
use std::time::Duration;

const SDR_MODES: &[&str] = &[
    "cinema",
    "filmMaker",
    "expert1",
    "expert2",
    "normal",
    "eco",
    "game",
    "vivid",
    "sports",
    "eyeq", // AI Picture Pro
];
const HDR_MODES: &[&str] = &[
    "hdrCinema",
    "hdrCinemaBright",
    "hdrFilmMaker",
    "hdrStandard",
    "hdrVivid",
    "hdrGame",
    "dolbyHdrCinema",
    "dolbyHdrCinemaBright",
    "dolbyHdrStandard",
    "dolbyHdrVivid",
    "dolbyHdrGame",
];
/// Apps count as "default".
const INPUTS: &[&str] = &["default", "hdmi1", "hdmi2", "hdmi3", "hdmi4"];

/// Categories the menu may touch. Others hold the parental PIN, for example.
const CATEGORIES: &[&str] = &[
    "picture",
    "aiPicture",
    "sound",
    "option",
    "general",
    "other",
];

/// Dims by itself, whatever the brightness is set to: (category, key).
pub const OVERRIDES: [(&str, &str); 3] = [
    ("picture", "energySaving"),
    ("aiPicture", "ai_Brightness"),
    ("other", "oledCareMode"),
];

/// Day level if nothing else is known.
const DAY_LEVEL: u8 = 80;
/// HDR carries absolute brightness; anything below 100 only cuts it.
const HDR_LEVEL: u8 = 100;
/// At night HDR stays this much above SDR, or dark scenes drown.
const HDR_NIGHT_EXTRA: u8 = 20;

fn is_hdr(mode: &str) -> bool {
    mode.to_ascii_lowercase().contains("hdr")
}

/// A brightness from a request.
pub fn level(text: &str) -> Result<u8, Fail> {
    match text.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v.clamp(0.0, 100.0) as u8),
        _ => Err(Fail::bad("expected a number")),
    }
}

fn dimension(input: &str, mode: &str) -> Value {
    obj! { "input": input, "pictureMode": mode, "_3dStatus": "2d" }
}

/// `{category}/{key}` as used in the settings file.
fn full_key(category: &str, key: &str) -> String {
    format!("{category}/{key}")
}

impl Core {
    // ---- settings in general ------------------------------------------------------------------------

    fn read_settings(&self, category: &str, keys: &[&str], dimension: Option<Value>) -> Value {
        let mut params = obj! { "category": category, "keys": keys.to_vec() };
        if let (Value::Obj(p), Some(d)) = (&mut params, dimension) {
            p.insert("dimension".into(), d);
        }
        self.luna("com.webos.settingsservice/getSystemSettings", params)
    }

    pub fn read_setting(&self, category: &str, key: &str) -> Option<String> {
        self.read_settings(category, &[key], None)
            .path(&["settings", key])?
            .as_str()
            .map(str::to_owned)
    }

    pub fn write_settings(&self, category: &str, new: Value, dimension: Option<Value>) -> bool {
        let mut params = obj! { "category": category, "settings": new };
        if let (Value::Obj(p), Some(d)) = (&mut params, dimension) {
            p.insert("dimension".into(), d);
        }
        let reply = self.bus.call(
            "com.webos.settingsservice/setSystemSettings",
            &params,
            Some(SETTINGS_APP),
            5000,
        );
        reply.get("returnValue").and_then(Value::as_bool) == Some(true)
    }

    fn write_picture(&self, key: &str, value: &str, input: &str, mode: &str) {
        let new = Value::Obj([(key.to_string(), Value::Str(value.into()))].into());
        self.write_settings("picture", new, Some(dimension(input, mode)));
    }

    /// What is on screen now: input, picture mode, dynamic range.
    fn dimension_now(&self) -> Value {
        let reply = self.read_settings("picture", &["pictureMode"], None);
        let mut now = obj! {
            "input": "default", "pictureMode": "cinema", "_3dStatus": "2d", "dynamicRange": "sdr",
        };
        if let (Value::Obj(to), Some(Value::Obj(from))) = (&mut now, reply.get("dimension")) {
            to.extend(from.clone());
        }
        now
    }

    /// The part of `now` each key depends on, in the order of `keys`.
    fn dimensions_of(&self, category: &str, keys: &[&str], now: &Value) -> Vec<Option<Value>> {
        let mut known = self.dimensions.lock().unwrap();
        let unknown: Vec<&str> = keys
            .iter()
            .copied()
            .filter(|k| !known.contains_key(&full_key(category, k)))
            .collect();
        if !unknown.is_empty() {
            let reply = self.luna(
                "com.webos.settingsservice/getSystemSettingDesc",
                obj! { "category": category, "keys": unknown },
            );
            for r in list(&reply, "results") {
                let names = list(r, "dimension").iter().filter_map(Value::as_str);
                known.insert(
                    full_key(category, str_at(r, "key")),
                    names.map(str::to_owned).collect(),
                );
            }
        }
        keys.iter()
            .map(|k| {
                let part: Vec<_> = known
                    .get(&full_key(category, k))?
                    .iter()
                    .filter_map(|d| Some((d.clone(), now.get(d)?.clone())))
                    .collect();
                (!part.is_empty()).then(|| Value::Obj(part.into_iter().collect()))
            })
            .collect()
    }

    pub fn settings(&self, p: &Params) -> Reply {
        let category = category(p)?;
        let keys: Vec<&str> = p.need("keys")?.split(',').filter(|k| is_key(k)).collect();
        let now = self.dimension_now();
        let mut groups: Vec<(Option<Value>, Vec<&str>)> = Vec::new();
        for (key, dimension) in keys.iter().zip(self.dimensions_of(category, &keys, &now)) {
            match groups.iter_mut().find(|(d, _)| *d == dimension) {
                Some((_, keys)) => keys.push(key),
                None => groups.push((dimension, vec![key])),
            }
        }
        let mut values = obj! {};
        for (dimension, keys) in groups {
            let reply = self.read_settings(category, &keys, dimension);
            if let (Value::Obj(all), Some(Value::Obj(some))) = (&mut values, reply.get("settings"))
            {
                all.extend(some.clone());
            }
        }
        Ok(obj! { "values": values, "dimension": now })
    }

    pub fn change_setting(&self, p: &Params) -> Reply {
        let (category, key, value) = (category(p)?, p.need("key")?, p.need("value")?);
        if !is_key(key) || !is_word(value, 64, b"_-.:+ ") {
            return Err(Fail::bad("invalid key or value"));
        }
        if (category, key) == ("picture", "backlight") {
            self.push(Job::Backlight(level(value)?));
            return Ok(obj! { "ok": true, "key": key, "value": value, "pending": true });
        }
        if OVERRIDES.contains(&(category, key)) {
            self.update(|c| c.hold.insert(full_key(category, key), value.into()))?;
        }
        let now = self.dimension_now();
        let dimension = self.dimensions_of(category, &[key], &now).remove(0);
        let new = Value::Obj([(key.to_string(), Value::Str(value.into()))].into());
        let ok = self.write_settings(category, new, dimension);
        Ok(obj! { "ok": ok, "key": key, "value": value })
    }

    // ---- brightness ---------------------------------------------------------------------------------

    /// True once the user has set the brightness here. Until then the TV's own ways are left alone.
    pub fn manages_light(&self) -> bool {
        let light = self.config().light;
        light.sdr.is_some() || light.hdr.is_some()
    }

    /// What an automatic dimmer should be on: off, unless the user chose otherwise in our menu.
    pub fn wanted(&self, category: &str, key: &str) -> String {
        let hold = self.config().hold;
        hold.get(&full_key(category, key))
            .map_or("off", String::as_str)
            .into()
    }

    pub fn enforce_overrides(&self) {
        for (category, key) in OVERRIDES {
            let wanted = self.wanted(category, key);
            if self
                .read_setting(category, key)
                .is_some_and(|v| v != wanted)
            {
                eprintln!("{category}/{key} back to {wanted}");
                let new = Value::Obj([(key.to_string(), Value::Str(wanted))].into());
                self.write_settings(category, new, None);
            }
        }
    }

    /// What the panel is really driven at, 0 to 100.
    fn panel_level(&self) -> Option<f64> {
        self.luna(
            "com.webos.service.pqcontroller/getInfo",
            obj! { "key": "backlight" },
        )
        .get("backlight")?
        .as_f64()
    }

    fn brightness_now(&self) -> Option<u8> {
        level(&self.read_setting("picture", "backlight")?).ok()
    }

    /// Set the brightness of all SDR and/or all HDR modes: first what is on screen, then the rest, so that a
    /// change of input or mode does not change it.
    fn set_light(&self, sdr: Option<u8>, hdr: Option<u8>) {
        self.enforce_overrides();
        let now = self.dimension_now();
        let (input, mode) = (str_at(&now, "input"), str_at(&now, "pictureMode"));
        let on_screen = if is_hdr(mode) { hdr } else { sdr };
        if let Some(v) = on_screen {
            self.write_picture("backlight", &v.to_string(), input, mode);
        }
        for (modes, level) in [(SDR_MODES, sdr), (HDR_MODES, hdr)] {
            let Some(level) = level else { continue };
            for i in INPUTS {
                for m in modes.iter().filter(|m| (*i, **m) != (input, mode)) {
                    self.write_picture("backlight", &level.to_string(), i, m);
                }
            }
        }
        // For SDR, the slider is the panel's drive level one to one. If it is not, something got in between.
        let Some(wanted) = on_screen.filter(|_| !is_hdr(mode)) else {
            return;
        };
        let differs = |real: f64| (real - f64::from(wanted)).abs() > 1.0;
        if self.wanted("picture", "energySaving") == "off"
            && self.panel_level().is_some_and(differs)
        {
            std::thread::sleep(Duration::from_millis(500));
            self.enforce_overrides();
            self.write_picture("backlight", &wanted.to_string(), input, mode);
        }
    }

    /// The slider means what is on screen: SDR normally, HDR while HDR plays.
    pub fn set_backlight(&self, level: u8) {
        let hdr = is_hdr(str_at(&self.dimension_now(), "pictureMode"));
        self.remember(|c| {
            if hdr {
                c.light.hdr = Some(level);
            } else {
                c.light.sdr = Some(level);
                if !c.light.night {
                    c.light.day = Some(level);
                }
            }
        });
        if hdr {
            self.set_light(None, Some(level));
        } else {
            self.set_light(Some(level), None);
        }
    }

    /// Night: less blue, and the night level. Day: neither, and the level the day had, or the one from the
    /// schedule if that is what ends the night.
    pub fn set_night(&self, on: bool, scheduled: bool) {
        let light = self.config().light;
        let Schedule {
            night_level,
            day_level,
            ..
        } = self.config().schedule;
        let mut day = light.day;
        let (sdr, hdr) = if on {
            let sdr = if light.night {
                night_level
            } else {
                let showing_hdr = is_hdr(str_at(&self.dimension_now(), "pictureMode"));
                let now = light
                    .sdr
                    .or_else(|| self.brightness_now().filter(|_| !showing_hdr))
                    .unwrap_or(DAY_LEVEL);
                day = Some(now);
                night_level.min(now) // never brighter than the evening was
            };
            (sdr, (sdr + HDR_NIGHT_EXTRA).min(100))
        } else {
            let from_plan = day_level.filter(|_| scheduled);
            (from_plan.or(day).unwrap_or(DAY_LEVEL), HDR_LEVEL)
        };
        self.remember(|c| {
            c.light.sdr = Some(sdr);
            c.light.hdr = Some(hdr);
            c.light.day = if on { day } else { Some(sdr) };
            c.light.night = on;
        });
        let filter = obj! { "eyeComfortMode": if on { "on" } else { "off" } };
        self.write_settings("picture", filter, None);
        self.set_light(Some(sdr), Some(hdr));
    }

    /// The TV resets things at power-on. The levels themselves mostly survive, so look before writing.
    pub fn restore_picture(&self) {
        let light = self.config().light;
        if !self.manages_light() {
            return;
        }
        self.enforce_overrides();
        let hdr = is_hdr(str_at(&self.dimension_now(), "pictureMode"));
        let wanted = if hdr { light.hdr } else { light.sdr };
        if wanted.is_some() && self.brightness_now() != wanted {
            self.set_light(light.sdr, light.hdr);
        }
    }

    pub fn status(&self) -> Reply {
        let reply = self.read_settings(
            "picture",
            &[
                "backlight",
                "eyeComfortMode",
                "colorTemperature",
                "pictureMode",
                "energySaving",
            ],
            None,
        );
        let volume = self.luna("com.webos.audio/getVolume", obj! {});
        let light = self.config().light;
        let setting = |k: &str| field(&reply, &["settings", k]);
        Ok(obj! {
            "backlight": setting("backlight").as_str().and_then(|s| level(s).ok()).or(light.sdr),
            "panel": self.panel_level(),
            "night": light.night,
            "energySaving": setting("energySaving"),
            "eyeComfortMode": setting("eyeComfortMode"),
            "colorTemperature": setting("colorTemperature"),
            "pictureMode": setting("pictureMode"),
            "dimension": field(&reply, &["dimension"]),
            "volume": field(&volume, &["volume"]),
            "muted": volume.get("muted").and_then(Value::as_bool) == Some(true),
            "foreground": self.foreground(),
        })
    }

    /// `/set`: answers at once, the work goes to the queue.
    pub fn set(&self, p: &Params) -> Reply {
        let backlight = p.get("backlight").map(level).transpose()?;
        let night = p.get("night").map(switch).transpose()?;
        if let Some(on) = night {
            self.push(Job::Night {
                on,
                scheduled: false,
            });
        }
        // After the night, which brings a level of its own: one named explicitly has to win.
        if let Some(v) = backlight {
            self.push(Job::Backlight(v));
        }
        let light = self.config().light;
        Ok(obj! {
            "backlight": backlight.or(light.sdr),
            "night": night.unwrap_or(light.night),
            "pending": true,
        })
    }

    // ---- panel --------------------------------------------------------------------------------------

    pub fn panel(&self) -> Reply {
        let peak = self.read_settings(
            "picture",
            &["peakBrightness"],
            Some(dimension("default", "cinema")),
        );
        let usage = self.luna(
            "com.webos.service.panelcontroller/getPanelUsageTime",
            obj! { "subscribe": false },
        );
        let refresh = self.luna(
            "com.webos.service.oledepl/getPixelRefresherInfoList",
            obj! {},
        );
        let number = |v: &Value, k: &str| v.get(k).and_then(Value::as_i64);
        let guard = |method: &str| {
            let reply = self.luna(&format!("com.webos.service.oledepl/{method}"), obj! {});
            field(&reply, &["enable"])
        };
        let max = peak
            .path(&["settings", "peakBrightness"])
            .and_then(Value::as_str)
            == Some("high");
        let light = self.config().light;
        Ok(obj! {
            "profile": if max { "max" } else { "balanced" },
            "panel": self.panel_level(),
            "slider": light.sdr,
            "hdr": light.hdr,
            // Counted in units of ten minutes.
            "hours": number(&usage, "panelUsageTime").map(|n| (n + 3) / 6),
            "nextRefresh": number(&refresh, "jbLastTime")
                .zip(number(&refresh, "jbInterval"))
                .map(|(last, interval)| last + interval),
            "tpc": guard("getTemporalPeakControl"),
            "gsr": guard("getGlobalStressReduction"),
        })
    }

    pub fn change_panel(&self, p: &Params) -> Reply {
        let max = match p.need("profile")? {
            "max" => true,
            "balanced" => false,
            _ => return Err(Fail::bad("unknown profile")),
        };
        self.push(Job::Panel { max });
        let now = self.panel()?;
        let profile = if max { "max" } else { "balanced" };
        Ok(crate::json::with(
            now,
            obj! { "profile": profile, "pending": true },
        ))
    }

    /// "max" opens the brightness limits that are user settings. The panel's own protection (TPC, GSR, logo
    /// dimming) is not touched: it is what keeps an OLED free of burn-in.
    pub fn set_panel(&self, max: bool) {
        let peak = if max { "high" } else { "off" };
        for input in INPUTS {
            for mode in SDR_MODES {
                self.write_picture("peakBrightness", peak, input, mode);
            }
            if max {
                for mode in HDR_MODES {
                    let new = obj! { "peakBrightness": "high", "contrast": "100" };
                    self.write_settings("picture", new, Some(dimension(input, mode)));
                }
            }
        }
        if max {
            let new = obj! { "hdrDynamicToneMapping": "on" };
            self.write_settings("picture", new, Some(self.dimension_now()));
            let light = self.config().light;
            if !light.night && light.hdr.is_some_and(|v| v < HDR_LEVEL) {
                self.remember(|c| c.light.hdr = Some(HDR_LEVEL));
                self.set_light(None, Some(HDR_LEVEL));
            }
        }
    }

    // ---- schedule -----------------------------------------------------------------------------------

    /// The place from the settings, or a guess.
    pub fn place(&self) -> sun::Place {
        self.config().place.unwrap_or_else(|| {
            let read = |name: &str| self.paths.preferences.join(name);
            let zone = std::fs::read_to_string(read("timezone")).unwrap_or_default();
            let link = std::fs::read_link(read("localtime")).unwrap_or_default();
            let link = link.to_string_lossy();
            let linked = link.split_once("zoneinfo/").map_or("", |(_, name)| name);
            let zone = zone.trim();
            sun::place_of(if zone.is_empty() { linked } else { zone })
        })
    }

    pub fn schedule(&self) -> Reply {
        let c = self.config();
        let place = self.place();
        let (rise, set) = schedule::next_sun(place, clock::now());
        let day = c.schedule.day_level.or(c.light.day);
        Ok(obj! {
            "plan": c.schedule.plan.name(),
            "start": schedule::time_text(c.schedule.start),
            "end": schedule::time_text(c.schedule.end),
            "nightLevel": c.schedule.night_level,
            "dayLevel": day.or_else(|| self.brightness_now()).unwrap_or(DAY_LEVEL),
            "night": c.light.night,
            "nextSunrise": rise.map(clock::iso),
            "nextSunset": set.map(clock::iso),
            "latitude": place.latitude,
            "longitude": place.longitude,
        })
    }

    pub fn change_schedule(&self, p: &Params) -> Reply {
        let (key, value) = (p.need("key")?, p.need("value")?);
        let time = || schedule::parse_time(value).ok_or_else(|| Fail::bad("expected HH:MM"));
        let degrees = |max: f64| match value.parse::<f64>() {
            Ok(v) if v.abs() <= max => Ok(v),
            _ => Err(Fail::bad("expected degrees")),
        };
        let place = self.place();
        match key {
            "plan" => {
                let plan = schedule::Plan::parse(value)
                    .ok_or_else(|| Fail::bad("expected off, sun or fixed"))?;
                self.update(|c| c.schedule.plan = plan)?;
            }
            "start" => {
                let t = time()?;
                self.update(|c| c.schedule.start = t)?;
            }
            "end" => {
                let t = time()?;
                self.update(|c| c.schedule.end = t)?;
            }
            "nightLevel" => {
                let v = level(value)?;
                self.update(|c| c.schedule.night_level = v)?;
            }
            "dayLevel" => {
                let v = level(value)?;
                self.update(|c| c.schedule.day_level = Some(v))?;
            }
            "latitude" => {
                let latitude = degrees(90.0)?;
                self.update(|c| c.place = Some(sun::Place { latitude, ..place }))?;
            }
            "longitude" => {
                let longitude = degrees(180.0)?;
                self.update(|c| c.place = Some(sun::Place { longitude, ..place }))?;
            }
            _ => return Err(Fail::bad("unknown key")),
        }
        let c = self.config();
        let follows = c.schedule.plan != schedule::Plan::Off;
        match key {
            // A new level shows at once if it is the one in force.
            "nightLevel" if c.light.night => self.push(Job::Night {
                on: true,
                scheduled: true,
            }),
            "dayLevel" if follows && !c.light.night => self.push(Job::Night {
                on: false,
                scheduled: true,
            }),
            "nightLevel" | "dayLevel" => {}
            _ => self.adopt_schedule(clock::now()),
        }
        self.schedule()
    }

    /// The plan is new: switch only if it wants something else than what is there.
    fn adopt_schedule(&self, now: i64) {
        let c = self.config();
        if let Some(change) = schedule::latest(&c.schedule, self.place(), now, clock::utc_offset) {
            self.remember(|c| c.schedule.applied = change.at);
            self.follow(change);
        }
    }

    /// Make the scheduled change that is due, if any.
    pub fn follow_schedule(&self, now: i64) {
        let c = self.config();
        if let Some(change) = schedule::due(&c.schedule, self.place(), now, clock::utc_offset) {
            self.remember(|c| c.schedule.applied = change.at);
            self.follow(change);
        }
    }

    fn follow(&self, change: schedule::Change) {
        if self.config().light.night != change.night {
            self.push(Job::Night {
                on: change.night,
                scheduled: true,
            });
        }
    }
}

fn category(p: &Params) -> Result<&str, Fail> {
    let category = p.get("category").unwrap_or("picture");
    CATEGORIES
        .contains(&category)
        .then_some(category)
        .ok_or_else(|| Fail::bad("unknown category"))
}

fn is_key(key: &str) -> bool {
    is_word(key, 64, b"_")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::core;

    fn params(list: &[(&str, &str)]) -> Params {
        let own = |(k, v): &(&str, &str)| (k.to_string(), v.to_string());
        Params(list.iter().map(own).collect())
    }

    const SCREEN: &str = "picture/backlight@default/cinema";

    #[test]
    fn nothing_is_written_until_the_user_acts() {
        let (tv, core) = core("untouched");
        core.restore_picture();
        core.follow_schedule(1_800_000_000);
        core.finish_jobs();
        for read in [core.status(), core.panel(), core.schedule()] {
            read.unwrap();
        }
        assert_eq!(tv.count("/setSystemSettings"), 0);
        assert!(!core.paths.config.exists());
    }

    #[test]
    fn the_slider_reaches_every_sdr_mode_and_no_hdr_mode() {
        let (tv, core) = core("slider");
        core.set(&params(&[("backlight", "55")])).unwrap();
        core.finish_jobs();
        assert_eq!(tv.get(SCREEN), "55");
        assert_eq!(tv.get("picture/backlight@hdmi4/game"), "55");
        assert_eq!(tv.get("picture/backlight@default/hdrCinema"), "");
        // The automatic dimmers would override it.
        assert_eq!(tv.get("picture/energySaving"), "off");
        assert_eq!(tv.get("aiPicture/ai_Brightness"), "off");
    }

    #[test]
    fn night_and_day() {
        let (tv, core) = core("night");
        core.set_night(true, false);
        assert_eq!(tv.get(SCREEN), "40");
        assert_eq!(tv.get("picture/backlight@hdmi1/hdrGame"), "60");
        assert_eq!(tv.get("picture/eyeComfortMode"), "on");
        core.set_backlight(20); // only for tonight
        core.set_night(false, false);
        assert_eq!(tv.get(SCREEN), "65");
        assert_eq!(tv.get("picture/backlight@hdmi1/hdrGame"), "100");
        assert_eq!(tv.get("picture/eyeComfortMode"), "off");
    }

    #[test]
    fn night_never_makes_it_brighter() {
        let (tv, core) = core("dim");
        core.set_backlight(15);
        core.set_night(true, true);
        assert_eq!(tv.get(SCREEN), "15");
        core.set_night(false, true);
        assert_eq!(tv.get(SCREEN), "15");
    }

    #[test]
    fn the_schedule_brings_its_own_levels() {
        let (tv, core) = core("levels");
        core.change_schedule(&params(&[("key", "dayLevel"), ("value", "90")]))
            .unwrap();
        core.finish_jobs();
        assert_eq!(tv.get(SCREEN), "65"); // no plan yet
        core.set_night(true, true);
        core.change_schedule(&params(&[("key", "nightLevel"), ("value", "30")]))
            .unwrap();
        core.finish_jobs();
        assert_eq!(tv.get(SCREEN), "30");
        core.set_night(false, true);
        assert_eq!(tv.get(SCREEN), "90");
    }

    #[test]
    fn schedule_values_are_checked() {
        let (_, core) = core("schedule");
        for (key, value) in [
            ("plan", "sunset"),
            ("start", "8 pm"),
            ("nightLevel", "NaN"),
            ("latitude", "91"),
            ("nope", "1"),
        ] {
            let p = params(&[("key", key), ("value", value)]);
            assert!(core.change_schedule(&p).is_err(), "{key}={value}");
        }
        let p = params(&[("key", "longitude"), ("value", "-70.5")]);
        let reply = core.change_schedule(&p).unwrap();
        assert_eq!(reply.get("longitude").unwrap().as_f64(), Some(-70.5));
        assert_eq!(reply.get("latitude").unwrap().as_f64(), Some(50.0));
        assert_eq!(str_at(&reply, "plan"), "off");
        assert_eq!(str_at(&reply, "nextSunset").len(), 25);
    }

    #[test]
    fn a_dimmer_chosen_in_our_menu_stays() {
        let (tv, core) = core("hold");
        core.set_backlight(50);
        let p = params(&[
            ("category", "picture"),
            ("key", "energySaving"),
            ("value", "min"),
        ]);
        core.change_setting(&p).unwrap();
        core.enforce_overrides();
        assert_eq!(tv.get("picture/energySaving"), "min");
        assert_eq!(tv.get("aiPicture/ai_Brightness"), "off");
    }

    #[test]
    fn values_are_read_and_written_for_what_is_on_screen() {
        let (tv, core) = core("settings");
        tv.set("picture/sharpness@default/cinema", "10");
        tv.set("picture/sharpness@hdmi1/game", "30");
        let p = params(&[("keys", "sharpness,energySaving,bad key")]);
        let reply = core.settings(&p).unwrap();
        let value = |k| reply.path(&["values", k]).and_then(Value::as_str);
        assert_eq!(value("sharpness"), Some("10"));
        assert_eq!(value("energySaving"), Some("auto"));
        let p = params(&[("key", "sharpness"), ("value", "12")]);
        core.change_setting(&p).unwrap();
        assert_eq!(tv.get("picture/sharpness@default/cinema"), "12");
        assert_eq!(tv.get("picture/sharpness@hdmi1/game"), "30");
    }

    #[test]
    fn odd_settings_are_refused() {
        let (tv, core) = core("odd");
        for (category, key, value) in [
            ("lock", "systemPin", "0000"),
            ("picture", "a\"b", "1"),
            ("picture", "contrast", "1\",\"x\":\"2"),
            ("picture", "backlight", "bright"),
        ] {
            let p = params(&[("category", category), ("key", key), ("value", value)]);
            assert!(core.change_setting(&p).is_err(), "{category}/{key}");
        }
        assert_eq!(tv.count("/setSystemSettings"), 0);
    }

    #[test]
    fn waking_up_only_writes_what_was_lost() {
        let (tv, core) = core("wake");
        core.set_backlight(50);
        let writes = tv.count("/setSystemSettings");
        core.restore_picture();
        assert_eq!(tv.count("/setSystemSettings"), writes);
        tv.set("picture/energySaving", "auto");
        tv.set(SCREEN, "80");
        core.restore_picture();
        assert_eq!(tv.get("picture/energySaving"), "off");
        assert_eq!(tv.get(SCREEN), "50");
    }
}
