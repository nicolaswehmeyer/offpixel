//! Frosted glass over a moving video. The video runs in a hardware plane below our surface, where we cannot read it. So the
//! daemon has webOS take a tiny picture of it every few seconds; blurred, and faded from one to the next, it cannot be
//! told from the video itself behind glass. Between two pictures nothing is drawn, and the UI sleeps as before.

use crate::gfx::Tex;
use crate::net::Net;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_millis(2500);
/// A TV that cannot take pictures of its video never answers.
const PATIENCE: Duration = Duration::from_secs(8);
const FADE: f32 = 1.6;
/// Steps of a fade. More could not be seen on something this blurred.
const STEPS: f32 = 16.0;

pub struct Glass {
    net: Net,
    now: Option<Tex>,
    next: Option<Tex>,
    /// 0 to 1, from one to the other.
    mix: f32,
    drawn: f32,
    asked: Option<Instant>,
    waiting: bool,
}

impl Glass {
    pub fn new(net: Net) -> Glass {
        Glass {
            net,
            now: None,
            next: None,
            mix: 0.0,
            drawn: 0.0,
            asked: None,
            waiting: false,
        }
    }

    /// What lies behind the glass from now on, blurred already.
    pub fn show(&mut self, picture: Tex) {
        if let Some(half_way) = self.next.take() {
            self.now = Some(half_way);
        }
        if self.now.is_none() {
            self.now = Some(picture);
        } else {
            self.next = Some(picture);
        }
        (self.mix, self.drawn) = (0.0, 0.0);
    }

    /// The daemon's answer.
    pub fn answered(&mut self) {
        self.waiting = false;
    }

    pub fn fades(&self) -> bool {
        self.next.is_some()
    }

    /// True when it is time to draw again. `live`: a video is running and can be seen.
    pub fn step(&mut self, dt: f32, live: bool) -> bool {
        let since = self.asked.map_or(EVERY, |t| t.elapsed());
        if live && since >= if self.waiting { PATIENCE } else { EVERY } {
            self.asked = Some(Instant::now());
            self.waiting = true;
            self.net.daemon("glass");
        }
        if self.next.is_none() {
            return false;
        }
        self.mix += dt / FADE;
        if self.mix >= 1.0 {
            self.now = self.next.take();
            return true;
        }
        let due = self.mix - self.drawn >= 1.0 / STEPS;
        if due {
            self.drawn = self.mix;
        }
        due
    }

    /// The pictures to draw on top of each other, with their opacity.
    pub fn layers(&self) -> Vec<(&Tex, f32)> {
        let next = self.next.iter().map(|t| (t, self.drawn));
        self.now.iter().map(|t| (t, 1.0)).chain(next).collect()
    }
}
