//! Sunrise and sunset, computed on the TV: no service has to be asked and no location leaves the device.

/// Degrees north and east.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub latitude: f64,
    pub longitude: f64,
}

/// Sunrise and sunset (Unix time) of the solar day around noon at `place`, for a day counted from 1970.
/// `None` while the sun stays up or down all day. Good to about two minutes.
pub fn times(place: Place, day: i64) -> Option<(i64, i64)> {
    const J2000: f64 = 2_451_545.0;
    const UNIX: f64 = 2_440_587.5;
    // The "sunrise equation" as found in any astronomy textbook.
    let n = day as f64 + 0.5 + UNIX - J2000;
    let noon = n + 0.0008 - place.longitude / 360.0;
    let anomaly = (357.5291 + 0.985_600_28 * noon).to_radians();
    let center =
        1.9148 * anomaly.sin() + 0.02 * (2.0 * anomaly).sin() + 0.0003 * (3.0 * anomaly).sin();
    let ecliptic = anomaly + (center + 180.0 + 102.9372).to_radians();
    let transit = noon + 0.0053 * anomaly.sin() - 0.0069 * (2.0 * ecliptic).sin();
    let sin_declination = ecliptic.sin() * 23.4397_f64.to_radians().sin();
    let cos_declination = sin_declination.asin().cos();
    let latitude = place.latitude.to_radians();
    // The sun's upper edge, lifted by refraction, touches the horizon at -0.833 degrees.
    let cos_hour = ((-0.833_f64).to_radians().sin() - latitude.sin() * sin_declination)
        / (latitude.cos() * cos_declination);
    if !(-1.0..=1.0).contains(&cos_hour) {
        return None;
    }
    let half_day = cos_hour.acos().to_degrees() / 360.0;
    let unix = |j2000: f64| ((j2000 + J2000 - UNIX) * 86_400.0).round() as i64;
    Some((unix(transit - half_day), unix(transit + half_day)))
}

/// Where the TV probably is, from the name of its time zone. Coarse on purpose; good to about half an hour.
pub fn place_of(zone: &str) -> Place {
    let (latitude, longitude) = ZONES
        .iter()
        .find(|(name, ..)| *name == zone)
        .map_or((50.0, 10.0), |(_, lat, lon)| (*lat, *lon));
    Place {
        latitude,
        longitude,
    }
}

const ZONES: &[(&str, f64, f64)] = &[
    ("Africa/Cairo", 30.0, 31.2),
    ("Africa/Casablanca", 33.6, -7.6),
    ("Africa/Johannesburg", -26.2, 28.0),
    ("Africa/Lagos", 6.5, 3.4),
    ("Africa/Nairobi", -1.3, 36.8),
    ("America/Anchorage", 61.2, -149.9),
    ("America/Argentina/Buenos_Aires", -34.6, -58.4),
    ("America/Bogota", 4.6, -74.1),
    ("America/Chicago", 41.9, -87.7),
    ("America/Denver", 39.7, -105.0),
    ("America/Halifax", 44.7, -63.6),
    ("America/Lima", -12.1, -77.0),
    ("America/Los_Angeles", 34.1, -118.2),
    ("America/Mexico_City", 19.4, -99.1),
    ("America/New_York", 40.7, -74.0),
    ("America/Phoenix", 33.4, -112.1),
    ("America/Santiago", -33.4, -70.7),
    ("America/Sao_Paulo", -23.5, -46.6),
    ("America/Toronto", 43.7, -79.4),
    ("America/Vancouver", 49.3, -123.1),
    ("Asia/Bangkok", 13.8, 100.5),
    ("Asia/Dubai", 25.3, 55.3),
    ("Asia/Ho_Chi_Minh", 10.8, 106.7),
    ("Asia/Hong_Kong", 22.3, 114.2),
    ("Asia/Jakarta", -6.2, 106.8),
    ("Asia/Jerusalem", 31.8, 35.2),
    ("Asia/Karachi", 24.9, 67.1),
    ("Asia/Kolkata", 22.6, 77.5),
    ("Asia/Kuala_Lumpur", 3.2, 101.7),
    ("Asia/Manila", 14.6, 121.0),
    ("Asia/Riyadh", 24.6, 46.7),
    ("Asia/Seoul", 37.6, 127.0),
    ("Asia/Shanghai", 31.2, 121.5),
    ("Asia/Singapore", 1.3, 103.9),
    ("Asia/Taipei", 25.1, 121.5),
    ("Asia/Tokyo", 35.7, 139.7),
    ("Atlantic/Reykjavik", 64.2, -21.9),
    ("Australia/Adelaide", -34.9, 138.6),
    ("Australia/Brisbane", -27.5, 153.0),
    ("Australia/Melbourne", -37.8, 145.0),
    ("Australia/Perth", -32.0, 115.9),
    ("Australia/Sydney", -33.9, 151.2),
    ("Europe/Amsterdam", 52.4, 4.9),
    ("Europe/Athens", 38.0, 23.7),
    ("Europe/Belgrade", 44.8, 20.5),
    ("Europe/Berlin", 51.0, 10.0),
    ("Europe/Brussels", 50.8, 4.4),
    ("Europe/Bucharest", 44.4, 26.1),
    ("Europe/Budapest", 47.5, 19.1),
    ("Europe/Copenhagen", 55.7, 12.6),
    ("Europe/Dublin", 53.3, -6.3),
    ("Europe/Helsinki", 60.2, 25.0),
    ("Europe/Istanbul", 41.0, 29.0),
    ("Europe/Kiev", 50.4, 30.5),
    ("Europe/Kyiv", 50.4, 30.5),
    ("Europe/Lisbon", 38.7, -9.1),
    ("Europe/London", 51.5, -0.1),
    ("Europe/Madrid", 40.4, -3.7),
    ("Europe/Moscow", 55.8, 37.6),
    ("Europe/Oslo", 59.9, 10.8),
    ("Europe/Paris", 48.9, 2.3),
    ("Europe/Prague", 50.1, 14.4),
    ("Europe/Riga", 56.9, 24.1),
    ("Europe/Rome", 41.9, 12.5),
    ("Europe/Sofia", 42.7, 23.3),
    ("Europe/Stockholm", 59.3, 18.1),
    ("Europe/Tallinn", 59.4, 24.8),
    ("Europe/Vienna", 48.2, 16.4),
    ("Europe/Vilnius", 54.7, 25.3),
    ("Europe/Warsaw", 52.2, 21.0),
    ("Europe/Zagreb", 45.8, 16.0),
    ("Europe/Zurich", 47.4, 8.5),
    ("Pacific/Auckland", -36.8, 174.8),
    ("Pacific/Honolulu", 21.3, -157.9),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::iso;

    /// Within `slack` minutes of `HH:MM` UTC on any day.
    fn near(at: i64, clock: (i64, i64), slack: i64) {
        let diff = (at.rem_euclid(86_400) - clock.0 * 3600 - clock.1 * 60).abs();
        assert!(diff <= slack * 60, "{} is not near {clock:?}", iso(at));
    }

    #[test]
    fn matches_published_times() {
        let london = place_of("Europe/London");
        let (rise, set) = times(london, 19_894).unwrap(); // 2024-06-20
        near(rise, (3, 43), 3);
        near(set, (20, 21), 3);
        let (rise, set) = times(place_of("America/New_York"), 20_078).unwrap(); // 2024-12-21
        near(rise, (12, 17), 3);
        near(set, (21, 32), 3);
        // East of Greenwich the sun rises on the evening before, in UTC.
        let (rise, set) = times(place_of("Australia/Sydney"), 20_078).unwrap();
        near(rise, (18, 41), 3);
        near(set, (9, 5), 3);
        assert!(set > rise && set - rise < 86_400);
    }

    #[test]
    fn polar_day_and_night_have_no_times() {
        let far_north = Place {
            latitude: 78.0,
            longitude: 15.0,
        };
        assert_eq!(times(far_north, 19_894), None);
        assert_eq!(times(far_north, 20_078), None);
        assert!(times(far_north, 19_802).is_some()); // equinox
    }

    #[test]
    fn unknown_zones_fall_back() {
        let p = place_of("Moon/Tranquility");
        assert_eq!((p.latitude, p.longitude), (50.0, 10.0));
        for (name, lat, lon) in ZONES {
            assert!(lat.abs() < 66.0 && lon.abs() <= 180.0, "{name}");
        }
    }
}
