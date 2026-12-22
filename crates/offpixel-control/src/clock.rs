//! Wall clock, local time and date text.

use std::ffi::{c_char, c_int, c_long};
use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since 1970. Before the TV has the time from the network this may be far off, see [`is_set`].
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub fn is_set(now: i64) -> bool {
    now > 1_700_000_000
}

#[repr(C)]
struct Tm {
    fields: [c_int; 9],
    gmtoff: c_long,
    zone: *const c_char,
}

extern "C" {
    fn localtime_r(time: *const c_long, out: *mut Tm) -> *mut Tm;
}

/// Seconds the TV's local time is ahead of UTC at `at`.
pub fn utc_offset(at: i64) -> i64 {
    let time = at as c_long;
    let mut tm = Tm {
        fields: [0; 9],
        gmtoff: 0,
        zone: std::ptr::null(),
    };
    // SAFETY: both pointers are valid for the call, and `Tm` has the layout of `struct tm` in musl, glibc
    // and macOS.
    unsafe { localtime_r(&time, &mut tm) };
    tm.gmtoff as i64
}

/// `2026-01-31T07:05:09+00:00`
#[allow(clippy::many_single_char_names)]
pub fn iso(at: i64) -> String {
    // Days to year, month, day: Howard Hinnant's `civil_from_days`, with years starting in March.
    let z = at.div_euclid(86_400) + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let s = at.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}+00:00",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(iso(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(iso(951_782_400), "2000-02-29T00:00:00+00:00");
        assert_eq!(iso(1_735_689_599), "2024-12-31T23:59:59+00:00");
    }

    #[test]
    fn the_offset_is_a_plausible_one() {
        let offset = utc_offset(1_735_689_599);
        assert!((-12 * 3600..=14 * 3600).contains(&offset) && offset % 900 == 0);
    }
}
