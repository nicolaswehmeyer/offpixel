//! What may stand above the tiles: a clock, the date and the weather. Off until the user turns it on, and then drawn only
//! when something changes.

use crate::gfx::{rect, Align, Gfx, Icon, Style, Tex, BLACK, WHITE};
use crate::lang::tr;
use crate::pages::State;
use crate::sdl::Tm;
use crate::sky::{self, Scene};
use offpixel_json::Value;
use std::collections::HashMap;

const LEFT: f32 = 80.0;
/// Centre of the first line, level with the clock.
const TOP: f32 = 91.0;
const COLUMN: f32 = 150.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub place: String,
    temperature: f64,
    code: i64,
    day: bool,
    days: Vec<Day>,
}

#[derive(Clone, Debug, PartialEq)]
struct Day {
    /// 0 is Sunday.
    weekday: usize,
    code: i64,
    high: f64,
    low: f64,
}

impl Weather {
    pub fn read(v: &Value) -> Option<Weather> {
        let day = |d: &Value| {
            let Value::Arr(d) = d else { return None };
            let number = |i: usize| d.get(i).and_then(Value::as_f64);
            Some(Day {
                weekday: weekday(d.first()?.as_str()?)?,
                code: number(1)? as i64,
                high: number(2)?,
                low: number(3)?,
            })
        };
        Some(Weather {
            place: v.get("place")?.as_str()?.to_owned(),
            temperature: v.get("temperature")?.as_f64()?,
            code: v.get("code")?.as_i64()?,
            day: v.get("day")?.as_bool()?,
            days: match v.get("days") {
                Some(Value::Arr(a)) => a.iter().filter_map(day).collect(),
                _ => Vec::new(),
            },
        })
    }
}

/// Day of the week of a date like `2026-12-22`, after Sakamoto.
fn weekday(date: &str) -> Option<usize> {
    let mut parts = date.split('-').map(|p| p.parse::<usize>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let shift = *[0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4].get(m.checked_sub(1)?)?;
    let y = if m < 3 { y.checked_sub(1)? } else { y };
    Some((y + y / 4 - y / 100 + y / 400 + shift + d) % 7)
}

/// The weather codes of the WMO, as far as Open-Meteo uses them.
fn look(code: i64, day: bool) -> (Icon, &'static str) {
    match code {
        0 | 1 if day => (Icon::Sun, "Sunny"),
        0 | 1 => (Icon::Moon, "Clear"),
        2 => (Icon::Cloud, "Partly Cloudy"),
        3 => (Icon::Cloud, "Cloudy"),
        45 | 48 => (Icon::Fog, "Fog"),
        51..=57 => (Icon::Rain, "Drizzle"),
        61..=67 => (Icon::Rain, "Rain"),
        80..=82 => (Icon::Rain, "Showers"),
        71..=77 | 85 | 86 => (Icon::Snow, "Snow"),
        95..=99 => (Icon::Storm, "Thunderstorm"),
        _ => (Icon::Cloud, "Cloudy"),
    }
}

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `Tuesday, December 22`, in the order the language wants.
fn date(weekday: usize, month: usize, day: i32) -> Option<String> {
    let (weekday, month) = (tr(WEEKDAYS.get(weekday)?), tr(MONTHS.get(month)?));
    let text = tr("%weekday, %month %day").replace("%weekday", weekday);
    Some(
        text.replace("%month", month)
            .replace("%day", &day.to_string()),
    )
}

fn degrees(t: f64) -> String {
    // Without the minus of a rounded -0.4.
    format!("{}°", t.round() as i64)
}

/// The clock with its little sky.
const CARD: (f32, f32, f32, f32) = (LEFT, 56.0, sky::W as f32, sky::H as f32);

/// What the sky behind the clock has to look like; nothing while there is no clock.
pub fn scene(st: &State, hour: i32) -> Option<(Scene, bool)> {
    if !st.flag("widgetClock", false) {
        return None;
    }
    let shown = st
        .weather
        .as_ref()
        .filter(|_| st.pref("widgetWeather", "off") != "off");
    Some(match shown {
        Some(w) => (sky::scene(w.code), w.day),
        // Without the weather it at least knows day from night.
        None => (Scene::Clear, (7..19).contains(&hour)),
    })
}

pub fn draw(
    g: &Gfx,
    st: &State,
    art: &HashMap<String, Tex>,
    now: Option<Tm>,
    clock: &str,
    alpha: f32,
) {
    let has_clock = st.flag("widgetClock", false);
    let date = now
        .filter(|_| st.flag("widgetDate", false))
        .and_then(|t| date(t.date[3] as usize, t.date[1] as usize, t.date[0]));
    let mode = st.pref("widgetWeather", "off");
    let weather = st.weather.as_ref().filter(|_| mode != "off");
    if alpha <= 0.0 || !has_clock && date.is_none() && weather.is_none() {
        return;
    }
    let (ink, soft) = (WHITE.a(0.95 * alpha), WHITE.a(0.8 * alpha));
    let mut left = LEFT;
    if has_clock {
        left += CARD.2 + 48.0;
    }
    if date.is_some() || weather.is_some() {
        // One soft shade behind all of it keeps the text readable on bright pictures.
        let x = left - LEFT;
        g.glow(
            rect(x - 900.0, -900.0, 3000.0, 2000.0),
            BLACK.a(0.72 * alpha),
        );
    }
    if has_clock {
        let r = rect(CARD.0, CARD.1, CARD.2, CARD.3);
        g.shadow(r.down(12.0), 36.0, 30, BLACK.a(0.35 * alpha));
        if let Some(sky) = art.get("sky") {
            // It carries a transparent pixel on each side, like the tiles.
            g.image(sky, r.grow(1.0), alpha);
        }
        g.text(
            Style::Clock,
            r.x + 32.0,
            r.y + 170.0,
            Align::Left,
            clock,
            WHITE.a(alpha),
        );
    }
    let mut y = TOP;
    if let Some(date) = date {
        g.text(Style::Title3, left, y, Align::Left, &date, ink);
        y += 74.0;
    }
    let Some(w) = weather else { return };
    let (icon, name) = look(w.code, w.day);
    g.icon(icon, 48, left + 24.0, y, ink);
    let x = left + 68.0;
    let used = g.text(
        Style::Headline,
        x,
        y,
        Align::Left,
        &degrees(w.temperature),
        ink,
    );
    let text = format!("{}, {}", w.place, tr(name));
    g.text(Style::Body, x + used + 20.0, y, Align::Left, &text, soft);
    if mode != "week" {
        return;
    }
    y += 92.0;
    for (i, d) in w.days.iter().enumerate() {
        let x = left + 40.0 + i as f32 * COLUMN;
        let name = if i == 0 { "Today" } else { SHORT[d.weekday] };
        g.text(Style::Caption1, x, y, Align::Center, tr(name), soft);
        g.icon(look(d.code, true).0, 48, x, y + 54.0, ink);
        g.text(
            Style::BodyEm,
            x,
            y + 110.0,
            Align::Center,
            &degrees(d.high),
            ink,
        );
        g.text(
            Style::Body,
            x,
            y + 148.0,
            Align::Center,
            &degrees(d.low),
            soft,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_have_the_right_day() {
        for (d, n) in [("2026-12-22", 2), ("2024-02-29", 4), ("2000-01-01", 6)] {
            assert_eq!(weekday(d), Some(n), "{d}");
        }
        assert!(
            weekday("2026-13-01").is_none() && weekday("").is_none() && weekday("x-1-1").is_none()
        );
        assert_eq!(date(2, 11, 22).unwrap(), "Tuesday, December 22");
        assert!(date(7, 0, 1).is_none() && date(0, 12, 1).is_none());
    }

    #[test]
    fn a_reply_is_read_and_half_a_reply_is_not() {
        let v = |s: &str| offpixel_json::parse(s).unwrap();
        let w = Weather::read(&v(
            r#"{"place":"Cologne","temperature":-0.4,"code":3,"day":false,
            "days":[["2026-12-22",3,9.1,5.6],["bad"]]}"#,
        ))
        .unwrap();
        assert_eq!((w.days.len(), w.days[0].weekday), (1, 2));
        assert_eq!(degrees(w.temperature), "0°");
        assert!(Weather::read(&v(r#"{"place":"Cologne"}"#)).is_none());
    }

    #[test]
    fn the_sky_follows_the_weather_or_else_the_hour() {
        let mut st = State::default();
        assert_eq!(scene(&st, 12), None);
        st.prefs.insert("widgetClock".into(), Value::Bool(true));
        assert_eq!(scene(&st, 12), Some((Scene::Clear, true)));
        assert_eq!(scene(&st, 23), Some((Scene::Clear, false)));
        let rain = r#"{"place":"x","temperature":1,"code":63,"day":true}"#;
        st.weather = Weather::read(&offpixel_json::parse(rain).unwrap());
        assert_eq!(scene(&st, 23), Some((Scene::Clear, false)), "switched off");
        st.prefs
            .insert("widgetWeather".into(), Value::Str("now".into()));
        assert_eq!(scene(&st, 23), Some((Scene::Rain, true)));
    }

    #[test]
    fn nights_have_no_sun() {
        assert_eq!(look(0, false), (Icon::Moon, "Clear"));
        assert_eq!(look(0, true).0, Icon::Sun);
    }
}
