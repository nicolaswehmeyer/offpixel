//! When night mode comes and goes by itself.
//!
//! Only the moments of change matter: at each one night mode is switched once, and whatever the user does by
//! hand afterwards stays until the next. `applied` remembers the last one dealt with, so a change that fell
//! into standby is made up for on waking and none is made twice.

use crate::clock;
use crate::config::Schedule;
use crate::sun::{self, Place};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Plan {
    #[default]
    Off,
    Sun,
    Fixed,
}

impl Plan {
    pub fn name(self) -> &'static str {
        match self {
            Plan::Off => "off",
            Plan::Sun => "sun",
            Plan::Fixed => "fixed",
        }
    }

    pub fn parse(s: &str) -> Option<Plan> {
        [Plan::Off, Plan::Sun, Plan::Fixed]
            .into_iter()
            .find(|p| p.name() == s)
    }
}

/// `HH:MM` as minutes since midnight.
pub fn parse_time(s: &str) -> Option<u16> {
    let (h, m) = s.split_once(':')?;
    let digits = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) {
        return None;
    }
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

pub fn time_text(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Change {
    pub at: i64,
    pub night: bool,
}

/// The most recent change at or before `now`. `offset` gives local time minus UTC, in seconds.
pub fn latest(s: &Schedule, place: Place, now: i64, offset: fn(i64) -> i64) -> Option<Change> {
    changes(s, place, now, offset)
        .into_iter()
        .filter(|c| c.at <= now)
        .max_by_key(|c| c.at)
}

/// The change that still has to be made, if any.
pub fn due(s: &Schedule, place: Place, now: i64, offset: fn(i64) -> i64) -> Option<Change> {
    // A mark from the future was made with a wrong clock.
    let applied = if s.applied > now { 0 } else { s.applied };
    latest(s, place, now, offset).filter(|c| c.at > applied)
}

fn changes(s: &Schedule, place: Place, now: i64, offset: fn(i64) -> i64) -> Vec<Change> {
    if !clock::is_set(now) {
        return Vec::new();
    }
    let today = now.div_euclid(86_400);
    let days = today - 2..=today + 2;
    let pair = |start: i64, end: i64| {
        [
            Change {
                at: start,
                night: true,
            },
            Change {
                at: end,
                night: false,
            },
        ]
    };
    match s.plan {
        Plan::Off => Vec::new(),
        Plan::Fixed if s.start == s.end => Vec::new(),
        Plan::Fixed => {
            // The offset is looked up for the moment itself, which keeps the times right across a DST change.
            let utc = |day: i64, minutes: u16| {
                let local = day * 86_400 + i64::from(minutes) * 60;
                local - offset(local - offset(local))
            };
            days.flat_map(|d| pair(utc(d, s.start), utc(d, s.end)))
                .collect()
        }
        Plan::Sun => days
            .filter_map(|d| sun::times(place, d))
            .flat_map(|(rise, set)| pair(set, rise))
            .collect(),
    }
}

/// Next sunrise and next sunset after `now`.
pub fn next_sun(place: Place, now: i64) -> (Option<i64>, Option<i64>) {
    let today = now.div_euclid(86_400);
    let times: Vec<_> = (today - 1..=today + 2)
        .filter_map(|d| sun::times(place, d))
        .collect();
    let next = |mut list: Vec<i64>| {
        list.retain(|t| *t > now);
        list.into_iter().min()
    };
    (
        next(times.iter().map(|t| t.0).collect()),
        next(times.iter().map(|t| t.1).collect()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 20_078 * 86_400; // 2024-12-21, 00:00 UTC
    const HERE: Place = Place {
        latitude: 50.0,
        longitude: 10.0,
    };

    fn one_hour_ahead(_: i64) -> i64 {
        3600
    }

    fn at(h: i64, m: i64) -> i64 {
        DAY + h * 3600 + m * 60
    }

    fn fixed(start: &str, end: &str) -> Schedule {
        Schedule {
            plan: Plan::Fixed,
            start: parse_time(start).unwrap(),
            end: parse_time(end).unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn times_of_day() {
        assert_eq!(parse_time("07:30"), Some(450));
        assert_eq!(time_text(450), "07:30");
        for bad in ["", "7:30", "24:00", "12:60", "+1:00", "12:00:00", "ab:cd"] {
            assert_eq!(parse_time(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn fixed_times_are_local() {
        let s = fixed("20:00", "07:00");
        let latest = |now| latest(&s, HERE, now, one_hour_ahead).unwrap();
        // 18:59 UTC is 19:59 on the wall: still day, since 06:00 UTC.
        assert_eq!(
            latest(at(18, 59)),
            Change {
                at: at(6, 0),
                night: false
            }
        );
        assert_eq!(
            latest(at(19, 0)),
            Change {
                at: at(19, 0),
                night: true
            }
        );
        // After midnight the evening's change still holds.
        assert_eq!(
            latest(at(2, 0)),
            Change {
                at: at(-5, 0),
                night: true
            }
        );
    }

    #[test]
    fn a_night_within_one_day_works_too() {
        let s = fixed("01:00", "05:00");
        let night = |now| latest(&s, HERE, now, one_hour_ahead).unwrap().night;
        assert!(night(at(2, 0)));
        assert!(!night(at(12, 0)));
    }

    #[test]
    fn sun_plan_follows_the_sun() {
        let s = Schedule {
            plan: Plan::Sun,
            ..Default::default()
        };
        let night = |now| latest(&s, HERE, now, one_hour_ahead).unwrap().night;
        assert!(night(at(3, 0)));
        assert!(!night(at(12, 0)));
        assert!(night(at(18, 0)));
    }

    #[test]
    fn every_change_is_made_once() {
        let mut s = fixed("20:00", "07:00");
        let due = |s: &Schedule, now| due(s, HERE, now, one_hour_ahead);
        let change = due(&s, at(21, 0)).unwrap();
        assert!(change.night);
        s.applied = change.at;
        assert_eq!(due(&s, at(21, 1)), None);
        // Asleep over the morning and the next evening: only the last change counts.
        let later = due(&s, at(24 + 22, 0)).unwrap();
        assert_eq!((later.at, later.night), (at(24 + 19, 0), true));
        // A mark made while the clock was wrong does not block the plan.
        s.applied = at(24 * 365, 0);
        assert!(due(&s, at(21, 0)).is_some());
    }

    #[test]
    fn nothing_happens_without_a_plan_or_a_clock() {
        let off = Schedule::default();
        assert_eq!(due(&off, HERE, at(21, 0), one_hour_ahead), None);
        assert_eq!(
            due(&fixed("20:00", "20:00"), HERE, at(21, 0), one_hour_ahead),
            None
        );
        assert_eq!(
            due(&fixed("20:00", "07:00"), HERE, 80_000, one_hour_ahead),
            None
        );
    }

    #[test]
    fn next_sun_lies_ahead() {
        let (rise, set) = next_sun(HERE, at(12, 0));
        let (rise, set) = (rise.unwrap(), set.unwrap());
        assert!(rise > at(24, 0) && rise < at(36, 0));
        assert!(set > at(12, 0) && set < at(24, 0));
    }
}
