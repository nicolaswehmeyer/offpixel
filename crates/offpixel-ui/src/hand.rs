//! Keys and pointer of the Magic Remote. The pointer follows every movement of the hand, also while the arrow keys are
//! in use, and would take the focus away from what they chose. So a key puts the pointer aside, and only a movement that
//! is meant brings it back.

use crate::Input;
use std::time::{Duration, Instant};

/// After a key nothing the hand does counts for this long.
const CALM: Duration = Duration::from_millis(700);
/// After that the pointer has to cover this many pixels within this time. A hand at rest or pressing a key stays below.
const REACH: f32 = 160.0;
const WITHIN: Duration = Duration::from_millis(450);

#[derive(Default)]
pub struct Hand {
    /// The last key, while the keys are in charge.
    key: Option<Instant>,
    /// Where the pointer was at a moment not long ago.
    from: Option<(f32, f32, Instant)>,
}

#[derive(Debug, PartialEq)]
pub enum Turn {
    Take,
    Ignore,
    /// The wheel was pressed with the pointer put aside: OK for what has the focus.
    Ok,
}

impl Hand {
    /// Whether the pointer is to be seen.
    pub fn points(&self) -> bool {
        self.key.is_none()
    }

    /// The keys are in charge until the pointer is moved on purpose.
    pub fn rest(&mut self, now: Instant) {
        self.key = Some(now);
        self.from = None;
    }

    pub fn turn(&mut self, input: &Input, now: Instant) -> Turn {
        let (x, y, click) = match *input {
            Input::Down(..) => {
                self.rest(now);
                return Turn::Take;
            }
            Input::Up(_) => return Turn::Take,
            Input::Pointer(x, y, click) => (x, y, click),
        };
        let Some(key) = self.key else {
            return Turn::Take;
        };
        if click {
            self.rest(now);
            return Turn::Ok;
        }
        if now.duration_since(key) < CALM {
            return Turn::Ignore;
        }
        match self.from {
            Some((fx, fy, at)) if now.duration_since(at) <= WITHIN => {
                if (x - fx).hypot(y - fy) < REACH {
                    return Turn::Ignore;
                }
                self.key = None;
                self.from = None;
                Turn::Take
            }
            _ => {
                self.from = Some((x, y, now));
                Turn::Ignore
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Key;

    struct Remote(Hand, Instant);

    impl Remote {
        fn after(&mut self, ms: u64, input: Input) -> Turn {
            self.1 += Duration::from_millis(ms);
            self.0.turn(&input, self.1)
        }
    }

    fn remote() -> Remote {
        Remote(Hand::default(), Instant::now())
    }

    #[test]
    fn the_pointer_works_until_a_key_is_pressed() {
        let mut r = remote();
        assert_eq!(r.after(0, Input::Pointer(10.0, 10.0, false)), Turn::Take);
        assert_eq!(r.after(10, Input::Pointer(11.0, 10.0, true)), Turn::Take);
        assert_eq!(r.after(10, Input::Down(Key::Right, false)), Turn::Take);
        assert!(!r.0.points());
    }

    #[test]
    fn a_hand_that_presses_keys_does_not_move_the_focus() {
        let mut r = remote();
        for i in 0..40 {
            if i % 10 == 0 {
                r.after(16, Input::Down(Key::Right, false));
                // The jerk of the press itself.
                assert_eq!(
                    r.after(16, Input::Pointer(900.0 + 30.0 * i as f32, 500.0, false)),
                    Turn::Ignore
                );
            }
            // Slow drifting afterwards, for as long as one likes.
            let drift = Input::Pointer(500.0 + 4.0 * i as f32, 500.0 + 2.0 * i as f32, false);
            assert_eq!(r.after(60, drift), Turn::Ignore);
        }
    }

    #[test]
    fn a_wave_of_the_remote_brings_the_pointer_back() {
        let mut r = remote();
        r.after(0, Input::Down(Key::Down, false));
        assert_eq!(
            r.after(800, Input::Pointer(100.0, 100.0, false)),
            Turn::Ignore
        );
        assert_eq!(
            r.after(100, Input::Pointer(200.0, 120.0, false)),
            Turn::Ignore
        );
        assert_eq!(
            r.after(100, Input::Pointer(320.0, 150.0, false)),
            Turn::Take
        );
        assert!(r.0.points());
        assert_eq!(r.after(16, Input::Pointer(321.0, 150.0, true)), Turn::Take);
    }

    #[test]
    fn ok_never_opens_what_an_unseen_pointer_lies_on() {
        let mut r = remote();
        r.after(0, Input::Down(Key::Left, false));
        assert_eq!(r.after(50, Input::Pointer(700.0, 700.0, true)), Turn::Ok);
        assert_eq!(r.after(5_000, Input::Pointer(700.0, 700.0, true)), Turn::Ok);
        assert!(!r.0.points());
    }
}
