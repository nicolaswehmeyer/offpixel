//! Everything the service remembers, in one JSON file. The defaults change nothing on the TV: whatever is
//! unset has never been touched by the user here.

use crate::json::{list, obj, str_at, text};
use crate::schedule::{parse_time, time_text, Plan};
use crate::sun::Place;
use offpixel_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    pub light: Light,
    /// Automatic dimmers (`category/key`) the user chose a value for in our menu.
    pub hold: BTreeMap<String, String>,
    pub schedule: Schedule,
    pub place: Option<Place>,
    /// Go to the home screen when the TV comes on with an input that has no signal.
    pub boot_home: bool,
    /// The remote's settings key opens our menu while the home screen is in front.
    pub settings_key: bool,
    pub cameras: Vec<Camera>,
    /// Belongs to the UI; stored as it comes.
    pub prefs: BTreeMap<String, Value>,
}

/// Brightness, 0 to 100, as last set by the user or by night mode.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Light {
    pub sdr: Option<u8>,
    pub hdr: Option<u8>,
    /// What to go back to after the night.
    pub day: Option<u8>,
    pub night: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    pub plan: Plan,
    /// Minutes since midnight, local time.
    pub start: u16,
    pub end: u16,
    pub night_level: u8,
    /// Unset: the level the day before had.
    pub day_level: Option<u8>,
    /// Time of the last change made, see `schedule`.
    pub applied: i64,
}

impl Default for Schedule {
    fn default() -> Self {
        Schedule {
            plan: Plan::Off,
            start: 20 * 60,
            end: 7 * 60,
            night_level: 40,
            day_level: None,
            applied: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Camera {
    pub id: String,
    pub name: String,
    pub url: String,
}

/// A brightness; anything out of range is a broken file.
fn level(v: Option<&Value>) -> Option<u8> {
    let n = v?.as_i64()?;
    (0..=100).contains(&n).then_some(n as u8)
}

impl Config {
    /// Missing or invalid parts fall back to their defaults one by one.
    pub fn from_value(v: &Value) -> Config {
        let flag = |path: &[&str]| v.path(path).and_then(Value::as_bool) == Some(true);
        let light = |k: &str| level(v.path(&["light", k]));
        let schedule = |k: &str| v.path(&["schedule", k]);
        let time = |k: &str| parse_time(schedule(k)?.as_str()?);
        let place = |k: &str| v.path(&["place", k]).and_then(Value::as_f64);
        let default = Schedule::default();
        let map = |k: &str| match v.get(k) {
            Some(Value::Obj(m)) => m.clone(),
            _ => BTreeMap::new(),
        };
        Config {
            light: Light {
                sdr: light("sdr"),
                hdr: light("hdr"),
                day: light("day"),
                night: flag(&["light", "night"]),
            },
            hold: map("hold")
                .into_iter()
                .filter_map(|(k, v)| Some((k, v.as_str()?.to_owned())))
                .collect(),
            schedule: Schedule {
                plan: schedule("plan")
                    .and_then(|p| Plan::parse(p.as_str()?))
                    .unwrap_or_default(),
                start: time("start").unwrap_or(default.start),
                end: time("end").unwrap_or(default.end),
                night_level: level(schedule("nightLevel")).unwrap_or(default.night_level),
                day_level: level(schedule("dayLevel")),
                applied: schedule("applied").and_then(Value::as_i64).unwrap_or(0),
            },
            place: place("latitude")
                .zip(place("longitude"))
                .map(|(latitude, longitude)| Place {
                    latitude,
                    longitude,
                }),
            boot_home: flag(&["bootHome"]),
            settings_key: flag(&["settingsKey"]),
            cameras: list(v, "cameras")
                .iter()
                .map(|c| Camera {
                    id: str_at(c, "id").into(),
                    name: str_at(c, "name").into(),
                    url: str_at(c, "url").into(),
                })
                .filter(|c| !c.id.is_empty() && !c.url.is_empty())
                .collect(),
            prefs: map("prefs"),
        }
    }

    pub fn to_value(&self) -> Value {
        let s = &self.schedule;
        obj! {
            "light": obj! {
                "sdr": self.light.sdr,
                "hdr": self.light.hdr,
                "day": self.light.day,
                "night": self.light.night,
            },
            "hold": Value::Obj(
                self.hold.iter().map(|(k, v)| (k.clone(), Value::Str(v.clone()))).collect()
            ),
            "schedule": obj! {
                "plan": s.plan.name(),
                "start": time_text(s.start),
                "end": time_text(s.end),
                "nightLevel": s.night_level,
                "dayLevel": s.day_level,
                "applied": s.applied,
            },
            "place": self.place.map(|p| obj! {
                "latitude": p.latitude,
                "longitude": p.longitude,
            }),
            "bootHome": self.boot_home,
            "settingsKey": self.settings_key,
            "cameras": self.cameras.iter().map(|c| obj! {
                "id": c.id.as_str(),
                "name": c.name.as_str(),
                "url": c.url.as_str(),
            }).collect::<Vec<_>>(),
            "prefs": Value::Obj(self.prefs.clone()),
        }
    }

    pub fn load(path: &Path) -> Config {
        let Ok(content) = fs::read_to_string(path) else {
            return Config::default();
        };
        match offpixel_json::parse(&content) {
            Ok(v) => Config::from_value(&v),
            Err(e) => {
                // The next save would wipe out what may only be a typo.
                let aside = path.with_extension("json.broken");
                eprintln!("{}: {e}; moved to {}", path.display(), aside.display());
                let _ = fs::rename(path, aside);
                Config::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        // Camera addresses contain passwords.
        write_atomically(path, &text(&self.to_value()), 0o600)
    }
}

/// Replace a file in one step: a power cut leaves the old or the new content, never half of it.
pub fn write_atomically(path: &Path, content: &str, mode: u32) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    // The mode only applies to a new file.
    let _ = fs::remove_file(&part);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&part)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn full() -> Config {
        Config {
            light: Light {
                sdr: Some(40),
                hdr: Some(60),
                day: Some(85),
                night: true,
            },
            hold: [("picture/energySaving".to_string(), "auto".to_string())].into(),
            schedule: Schedule {
                plan: Plan::Fixed,
                start: 21 * 60 + 30,
                end: 6 * 60,
                night_level: 25,
                day_level: Some(70),
                applied: 1_734_800_000,
            },
            place: Some(Place {
                latitude: -12.5,
                longitude: 100.25,
            }),
            boot_home: true,
            settings_key: true,
            cameras: vec![Camera {
                id: "door".into(),
                name: "Front \"door\"".into(),
                url: "rtsp://viewer:pass@cam.example/1".into(),
            }],
            prefs: [("speed".to_string(), Value::Str("0.5".into()))].into(),
        }
    }

    #[test]
    fn survives_a_round_trip_through_the_file() {
        let dir = crate::tests::scratch("config");
        let path = dir.join("new/service.json");
        assert_eq!(Config::load(&path), Config::default());
        for config in [full(), Config::default()] {
            config.save(&path).unwrap();
            assert_eq!(Config::load(&path), config);
        }
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_broken_file_is_set_aside_not_overwritten() {
        let dir = crate::tests::scratch("broken");
        let path = dir.join("service.json");
        fs::write(&path, "{\"cameras\": [oops").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert!(dir.join("service.json.broken").exists());
    }

    #[test]
    fn invalid_parts_do_not_spoil_the_rest() {
        let v = offpixel_json::parse(
            r#"{"light":{"sdr":400,"day":70},"schedule":{"plan":"moon","start":"9","nightLevel":-1},
                "place":{"latitude":1},"cameras":[{"id":"x"},7],"bootHome":"yes","settingsKey":true}"#,
        )
        .unwrap();
        let c = Config::from_value(&v);
        assert_eq!((c.light.sdr, c.light.day), (None, Some(70)));
        assert_eq!(c.schedule, Schedule::default());
        assert_eq!((c.place, c.cameras.len()), (None, 0));
        assert_eq!((c.boot_home, c.settings_key), (false, true));
    }
}
