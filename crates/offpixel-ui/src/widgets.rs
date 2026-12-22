//! What may stand above the tiles: a clock, the date and the weather. Off until the user turns it on, and then drawn only
//! when something changes.

use crate::gfx::{rect, Align, Gfx, Icon, Style, BLACK, WHITE};
use crate::lang::tr;
use crate::pages::State;
use crate::sdl::Tm;
use offpixel_json::Value;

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

/// Text and icons stand right on the picture. A thin shadow and a hint of shade are all that keeps them readable.
struct Pen<'a> {
    g: &'a Gfx,
    alpha: f32,
}

impl Pen<'_> {
    const SHADOW: [(f32, f32, f32); 3] = [(0.0, 1.0, 0.3), (0.0, 3.0, 0.16), (1.0, 2.0, 0.16)];

    fn text(&self, style: Style, x: f32, y: f32, align: Align, s: &str, ink: f32) -> f32 {
        for (dx, dy, a) in Self::SHADOW {
            let shadow = BLACK.a(a * self.alpha);
            self.g.text(style, x + dx, y + dy, align, s, shadow);
        }
        self.g
            .text(style, x, y, align, s, WHITE.a(ink * self.alpha))
    }

    fn icon(&self, icon: Icon, px: u8, x: f32, y: f32) {
        for (dx, dy, a) in Self::SHADOW {
            self.g
                .icon(icon, px, x + dx, y + dy, BLACK.a(a * self.alpha));
        }
        self.g.icon(icon, px, x, y, WHITE.a(self.alpha));
    }
}

const INK: f32 = 1.0;
const SOFT: f32 = 0.84;

pub fn draw(g: &Gfx, st: &State, now: Option<Tm>, clock: &str, alpha: f32) {
    let clock = Some(clock).filter(|_| st.flag("widgetClock", false));
    let date = now
        .filter(|_| st.flag("widgetDate", false))
        .and_then(|t| date(t.date[3] as usize, t.date[1] as usize, t.date[0]));
    let mode = st.pref("widgetWeather", "off");
    let weather = st.weather.as_ref().filter(|_| mode != "off");
    if alpha <= 0.0 || clock.is_none() && date.is_none() && weather.is_none() {
        return;
    }
    g.glow(rect(-900.0, -900.0, 2900.0, 1900.0), BLACK.a(0.42 * alpha));
    let pen = Pen { g, alpha };

    // The clock takes the height of two lines; date and weather stand beside it, the forecast below.
    let (mut left, mut y) = (LEFT, TOP);
    if let Some(clock) = clock {
        // The first digit has some air on its left.
        let used = pen.text(Style::Clock, LEFT - 5.0, 120.0, Align::Left, clock, INK);
        left += used + 40.0;
        y = 92.0;
    }
    if let Some(date) = date {
        pen.text(Style::Title3, left, y, Align::Left, &date, INK);
        y += if clock.is_some() { 62.0 } else { 74.0 };
    }
    let Some(w) = weather else { return };
    let (icon, name) = look(w.code, w.day);
    pen.icon(icon, 48, left + 24.0, y);
    let x = left + 68.0;
    let used = pen.text(
        Style::Headline,
        x,
        y,
        Align::Left,
        &degrees(w.temperature),
        INK,
    );
    let text = format!("{}, {}", w.place, tr(name));
    pen.text(Style::Body, x + used + 20.0, y, Align::Left, &text, SOFT);
    if mode != "week" {
        return;
    }
    let y = y.max(if clock.is_some() { 154.0 } else { 0.0 }) + 92.0;
    for (i, d) in w.days.iter().enumerate() {
        let x = LEFT + 40.0 + i as f32 * COLUMN;
        let name = if i == 0 { "Today" } else { SHORT[d.weekday] };
        let center = Align::Center;
        pen.text(Style::Caption1, x, y, center, tr(name), SOFT);
        pen.icon(look(d.code, true).0, 48, x, y + 54.0);
        pen.text(Style::BodyEm, x, y + 110.0, center, &degrees(d.high), INK);
        pen.text(Style::Body, x, y + 148.0, center, &degrees(d.low), SOFT);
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
    fn nights_have_no_sun() {
        assert_eq!(look(0, false), (Icon::Moon, "Clear"));
        assert_eq!(look(0, true).0, Icon::Sun);
    }
}
