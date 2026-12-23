//! The weather for the widget on the home screen, from open-meteo.com. Asked for only while the user has the widget
//! on; the service needs no account. The place is one the user has chosen, or the city their internet address belongs to, which
//! geojs.io knows.

use crate::Link;
use offpixel_json::{quote, Value};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SEARCH: &str = "https://geocoding-api.open-meteo.com/v1/search";
const PLACE: &str = "https://geocoding-api.open-meteo.com/v1/get";
/// The city of an internet address rarely changes.
const KEEP_CITY: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Clone, Debug, PartialEq)]
struct Place {
    /// Its number in the search, if it comes from there.
    id: i64,
    name: String,
    /// State and country, to tell places of the same name apart.
    region: String,
    latitude: f64,
    longitude: f64,
    population: f64,
}

/// `<c|f> <language> [<place>]`, the place as `name|latitude|longitude`, as a mere name, or missing for the city we
/// are in. The answer follows over the link as `weather {...}` or `weather error <why>`.
pub fn handle(request: &str, link: &Link) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let mut words = request.splitn(3, ' ').map(str::to_owned);
    let (Some(unit), Some(language)) = (words.next(), words.next()) else {
        return;
    };
    let place = words.next().unwrap_or_default();
    answer(&BUSY, link, "weather", move || {
        let place = locate(place.trim(), &language)?;
        let forecast = get(
            "https://api.open-meteo.com/v1/forecast",
            &[
                ("latitude", &place.latitude.to_string()),
                ("longitude", &place.longitude.to_string()),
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
        summary(&place.name, &forecast).ok_or("offline")
    });
}

/// `<language> <text>`: places of this name, as `places [...]` or `places error <why>`.
pub fn search(request: &str, link: &Link) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let Some((language, text)) = request.split_once(' ') else {
        return;
    };
    let (language, text) = (language.to_owned(), text.trim().to_owned());
    answer(&BUSY, link, "places", move || {
        let found: Vec<String> = named(&text, &language, "8")?
            .iter()
            .map(|p| {
                format!(
                    r#"{{"name":{},"region":{},"latitude":{},"longitude":{}}}"#,
                    quote(&p.name),
                    quote(&p.region),
                    p.latitude,
                    p.longitude
                )
            })
            .collect();
        Ok(format!("[{}]", found.join(",")))
    });
}

/// Work on a question in the background, one of a kind at a time.
fn answer(
    busy: &'static AtomicBool,
    link: &Link,
    what: &'static str,
    work: impl FnOnce() -> Result<String, &'static str> + Send + 'static,
) {
    if busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let link = link.clone();
    std::thread::spawn(move || {
        link.send(&match work() {
            Ok(json) => format!("{what} {json}"),
            Err(why) => format!("{what} error {why}"),
        });
        busy.store(false, Ordering::SeqCst);
    });
}

fn locate(place: &str, language: &str) -> Result<Place, &'static str> {
    if place.is_empty() {
        return here(language);
    }
    if let Some(chosen) = chosen(place) {
        return Ok(chosen);
    }
    named(place, language, "1")?
        .into_iter()
        .next()
        .ok_or("place")
}

/// A place picked from a search before.
fn chosen(text: &str) -> Option<Place> {
    let mut parts = text.rsplitn(3, '|');
    let (longitude, latitude) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some(Place {
        id: 0,
        name: parts.next()?.into(),
        region: String::new(),
        latitude,
        longitude,
        population: 0.0,
    })
}

/// The city of our internet address, by its name in this language.
fn here(language: &str) -> Result<Place, &'static str> {
    static LAST: Mutex<Option<(Instant, String, Place)>> = Mutex::new(None);
    if let Some((at, spoken, place)) = &*LAST.lock().unwrap() {
        if at.elapsed() < KEEP_CITY && spoken == language {
            return Ok(place.clone());
        }
    }
    let found = city(&get("https://get.geojs.io/v1/ip/geo.json", &[])?).ok_or("here")?;
    let near = |p: &Place| {
        (p.latitude - found.latitude).abs() < 0.5 && (p.longitude - found.longitude).abs() < 0.8
    };
    // The name is English. Look the place up under it, then ask what this language calls it.
    let place = named(&found.name, "en", "10")
        .unwrap_or_default()
        .into_iter()
        .filter(near)
        .max_by(|a, b| a.population.total_cmp(&b.population))
        .and_then(|p| get(PLACE, &[("id", &p.id.to_string()), ("language", language)]).ok())
        .and_then(|v| place(&v))
        .unwrap_or(found);
    *LAST.lock().unwrap() = Some((Instant::now(), language.into(), place.clone()));
    Ok(place)
}

fn city(v: &Value) -> Option<Place> {
    let text = |k: &str| v.get(k).and_then(Value::as_str);
    Some(Place {
        id: 0,
        name: text("city")?.to_owned(),
        region: String::new(),
        latitude: text("latitude")?.parse().ok()?,
        longitude: text("longitude")?.parse().ok()?,
        population: 0.0,
    })
}

fn named(name: &str, language: &str, count: &str) -> Result<Vec<Place>, &'static str> {
    let query = [("name", name), ("language", language), ("count", count)];
    Ok(places(&get(SEARCH, &query)?))
}

fn places(found: &Value) -> Vec<Place> {
    let Some(Value::Arr(results)) = found.get("results") else {
        return Vec::new();
    };
    // Airports, lakes and mountains have names too.
    let lived_in = |r: &&Value| {
        let kind = r.get("feature_code").and_then(Value::as_str);
        kind.is_none_or(|k| k.starts_with("PPL"))
    };
    results.iter().filter(lived_in).filter_map(place).collect()
}

fn place(r: &Value) -> Option<Place> {
    let text = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("");
    let region: Vec<&str> = [text("admin1"), text("country")]
        .into_iter()
        .filter(|t| !t.is_empty() && *t != text("name"))
        .collect();
    Some(Place {
        id: r.get("id").and_then(Value::as_i64).unwrap_or(0),
        // The bar parts name and coordinates in the settings.
        name: r.get("name")?.as_str()?.replace('|', " "),
        region: region.join(", "),
        latitude: r.get("latitude")?.as_f64()?,
        longitude: r.get("longitude")?.as_f64()?,
        population: r.get("population").and_then(Value::as_f64).unwrap_or(0.0),
    })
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

    fn parse(s: &str) -> Value {
        offpixel_json::parse(s).unwrap()
    }

    #[test]
    fn an_answer_becomes_one_line() {
        let forecast = r#"{"current":{"temperature_2m":6.2,"weather_code":3,"is_day":0},
            "daily":{"time":["2026-12-22","2026-12-23"],"weather_code":[3,51],
            "temperature_2m_max":[9.1,9.7],"temperature_2m_min":[5.6,null]}}"#;
        let line = summary("Köln \"am Rhein\"", &parse(forecast)).unwrap();
        assert_eq!(
            line,
            r#"{"place":"Köln \"am Rhein\"","temperature":6.2,"code":3,"day":false,"days":[["2026-12-22",3,9.1,5.6]]}"#
        );
        assert!(!line.contains('\n') && offpixel_json::parse(&line).is_ok());
        assert!(summary("x", &Value::Null).is_none());
    }

    #[test]
    fn places_of_one_name_are_told_apart() {
        let found = places(&parse(
            r#"{"results":[
            {"name":"Paris","latitude":48.85,"longitude":2.35,"admin1":"Île-de-France","country":"France"},
            {"name":"Paris","latitude":33.66,"longitude":-95.55,"admin1":"Texas","country":"United States"},
            {"name":"Monaco","latitude":43.7,"longitude":7.4,"country":"Monaco"},{"name":"nowhere"},
            {"name":"Paris Orly","latitude":48.7,"longitude":2.36,"feature_code":"AIRP"}]}"#,
        ));
        let regions: Vec<&str> = found.iter().map(|p| p.region.as_str()).collect();
        assert_eq!(
            regions,
            ["Île-de-France, France", "Texas, United States", ""]
        );
        assert!(places(&parse(r#"{"generationtime_ms":0.1}"#)).is_empty());
    }

    #[test]
    fn a_chosen_place_needs_no_search() {
        let p = chosen("Paris|33.66|-95.55").unwrap();
        assert_eq!(
            (p.name.as_str(), p.latitude, p.longitude),
            ("Paris", 33.66, -95.55)
        );
        assert!(chosen("Paris").is_none() && chosen("a|b|c").is_none());
    }

    #[test]
    fn an_address_without_a_city_is_no_place() {
        let v = parse(r#"{"city":"Lyon","latitude":"45.7","longitude":"4.8"}"#);
        assert_eq!(city(&v).unwrap().latitude, 45.7);
        assert!(city(&parse(r#"{"latitude":"45.7","longitude":"4.8"}"#)).is_none());
    }
}
