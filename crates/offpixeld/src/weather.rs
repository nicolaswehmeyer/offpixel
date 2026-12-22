//! The weather for the widget on the home screen, from open-meteo.com. Asked for only while the user has the widget
//! on; the place typed in the settings is all that leaves the TV. No account, no key.

use crate::Link;
use offpixel_json::{quote, Value};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

static BUSY: AtomicBool = AtomicBool::new(false);

/// `<c|f> <language> <place>`; the answer follows over the link as `weather {...}` or `weather error <why>`.
pub fn handle(request: &str, link: &Link) {
    let mut words = request.splitn(3, ' ').map(str::to_owned);
    let (Some(unit), Some(language), Some(place)) = (words.next(), words.next(), words.next())
    else {
        return;
    };
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let link = link.clone();
    std::thread::spawn(move || {
        let answer = look_up(&unit, &language, place.trim());
        link.send(&match answer {
            Ok(json) => format!("weather {json}"),
            Err(why) => format!("weather error {why}"),
        });
        BUSY.store(false, Ordering::SeqCst);
    });
}

fn look_up(unit: &str, language: &str, place: &str) -> Result<String, &'static str> {
    let found = get(
        "https://geocoding-api.open-meteo.com/v1/search",
        &[("name", place), ("language", language), ("count", "1")],
    )?;
    let (name, latitude, longitude) = position(&found).ok_or("place")?;
    let forecast = get(
        "https://api.open-meteo.com/v1/forecast",
        &[
            ("latitude", &latitude.to_string()),
            ("longitude", &longitude.to_string()),
            ("current", "temperature_2m,weather_code,is_day"),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min",
            ),
            ("timezone", "auto"),
            ("forecast_days", "6"),
            (
                "temperature_unit",
                if unit == "f" { "fahrenheit" } else { "celsius" },
            ),
        ],
    )?;
    summary(&name, &forecast).ok_or("offline")
}

/// Name and coordinates of the best match.
fn position(found: &Value) -> Option<(String, f64, f64)> {
    let Some(Value::Arr(results)) = found.get("results") else {
        return None;
    };
    let first = results.first()?;
    let number = |k: &str| first.get(k).and_then(Value::as_f64);
    let name = first.get("name")?.as_str()?.to_owned();
    Some((name, number("latitude")?, number("longitude")?))
}

/// One line with what the widget shows: `days` holds date, code, highest and lowest temperature.
fn summary(name: &str, forecast: &Value) -> Option<String> {
    let current = |k: &str| forecast.path(&["current", k]).and_then(Value::as_f64);
    let daily = |k: &str| match forecast.path(&["daily", k]) {
        Some(Value::Arr(a)) => a.as_slice(),
        _ => &[],
    };
    let days: Vec<String> = daily("time")
        .iter()
        .zip(daily("weather_code"))
        .zip(daily("temperature_2m_max"))
        .zip(daily("temperature_2m_min"))
        .filter_map(|(((date, code), high), low)| {
            Some(format!(
                "[{},{},{},{}]",
                quote(date.as_str()?),
                code.as_f64()?,
                high.as_f64()?,
                low.as_f64()?
            ))
        })
        .collect();
    Some(format!(
        r#"{{"place":{},"temperature":{},"code":{},"day":{},"days":[{}]}}"#,
        quote(name),
        current("temperature_2m")?,
        current("weather_code")?,
        current("is_day")? > 0.0,
        days.join(",")
    ))
}

fn get(url: &str, query: &[(&str, &str)]) -> Result<Value, &'static str> {
    let mut curl = Command::new("curl");
    curl.args(["-sSf", "-G", "--proto", "=https", "-m", "15"])
        .args(["--max-filesize", "65536"]);
    for (key, value) in query {
        curl.args(["--data-urlencode", &format!("{key}={value}")]);
    }
    let out = curl
        .arg(url)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "offline")?;
    let text = String::from_utf8(out.stdout).map_err(|_| "offline")?;
    offpixel_json::parse(&text).map_err(|_| "offline")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_becomes_one_line() {
        let found =
            r#"{"results":[{"name":"Köln \"am Rhein\"","latitude":50.9,"longitude":6.95}]}"#;
        let (name, lat, lon) = position(&offpixel_json::parse(found).unwrap()).unwrap();
        assert_eq!((lat, lon), (50.9, 6.95));
        let forecast = r#"{"current":{"temperature_2m":6.2,"weather_code":3,"is_day":0},
            "daily":{"time":["2026-12-22","2026-12-23"],"weather_code":[3,51],
            "temperature_2m_max":[9.1,9.7],"temperature_2m_min":[5.6,null]}}"#;
        let line = summary(&name, &offpixel_json::parse(forecast).unwrap()).unwrap();
        assert_eq!(
            line,
            r#"{"place":"Köln \"am Rhein\"","temperature":6.2,"code":3,"day":false,"days":[["2026-12-22",3,9.1,5.6]]}"#
        );
        assert!(!line.contains('\n') && offpixel_json::parse(&line).is_ok());
    }

    #[test]
    fn an_unknown_place_is_told_apart_from_no_network() {
        assert!(position(&offpixel_json::parse(r#"{"generationtime_ms":0.1}"#).unwrap()).is_none());
        assert!(summary("x", &Value::Null).is_none());
    }
}
