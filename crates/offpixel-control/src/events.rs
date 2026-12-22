//! What the UI has to know at once, delivered by long polling: `/events?since=<seq>` answers as soon as
//! there is something newer than `since`, or empty after a while.

use crate::json::{obj, with};
use offpixel_json::Value;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const KEEP: usize = 50;

pub struct Events {
    log: Mutex<Log>,
    news: Condvar,
}

struct Log {
    seq: i64,
    events: VecDeque<(i64, Value)>,
}

impl Events {
    /// `start` has to grow from one start of the service to the next, so that a UI that kept its number does
    /// not wait for one that is long gone.
    pub fn new(start: i64) -> Events {
        Events {
            log: Mutex::new(Log {
                seq: start,
                events: VecDeque::new(),
            }),
            news: Condvar::new(),
        }
    }

    pub fn emit(&self, event: Value) {
        let mut log = self.log.lock().unwrap();
        log.seq += 1;
        let seq = log.seq;
        log.events.push_back((seq, event));
        if log.events.len() > KEEP {
            log.events.pop_front();
        }
        self.news.notify_all();
    }

    /// A negative `since` asks for the current number only.
    pub fn wait(&self, since: i64, timeout: Duration) -> Value {
        let deadline = Instant::now() + timeout;
        let mut log = self.log.lock().unwrap();
        loop {
            let news: Vec<Value> = log
                .events
                .iter()
                .filter(|(seq, _)| since >= 0 && *seq > since)
                .map(|(seq, event)| with(event.clone(), obj! { "seq": *seq }))
                .collect();
            let left = deadline.saturating_duration_since(Instant::now());
            // A number from the future belongs to an earlier service: let the UI catch up right away.
            if !news.is_empty() || left.is_zero() || since < 0 || since > log.seq {
                return obj! { "seq": log.seq, "events": news };
            }
            log = self.news.wait_timeout(log, left).unwrap().0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::list;
    use std::sync::Arc;

    fn seq(v: &Value) -> i64 {
        v.get("seq").and_then(Value::as_i64).unwrap()
    }

    #[test]
    fn a_new_client_starts_at_the_present() {
        let e = Events::new(100);
        e.emit(obj! { "type": "old" });
        let r = e.wait(-1, Duration::from_secs(9));
        assert_eq!((seq(&r), list(&r, "events").len()), (101, 0));
        let ahead = e.wait(5000, Duration::from_secs(9));
        assert_eq!(seq(&ahead), 101);
    }

    #[test]
    fn events_reach_a_waiting_client_and_are_kept_for_a_late_one() {
        let e = Arc::new(Events::new(0));
        let waiting = e.clone();
        let t = std::thread::spawn(move || waiting.wait(0, Duration::from_secs(9)));
        e.emit(obj! { "type": "settings" });
        let r = t.join().unwrap();
        assert_eq!(
            list(&r, "events")[0].get("type").unwrap().as_str(),
            Some("settings")
        );
        assert_eq!(list(&e.wait(0, Duration::ZERO), "events").len(), 1);
        assert_eq!(list(&e.wait(1, Duration::ZERO), "events").len(), 0);
    }

    #[test]
    fn only_recent_events_are_kept() {
        let e = Events::new(0);
        (0..80).for_each(|_| e.emit(obj! { "type": "x" }));
        assert_eq!(list(&e.wait(0, Duration::ZERO), "events").len(), KEEP);
    }
}
