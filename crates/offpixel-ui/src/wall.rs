//! The moving background: video wallpapers, one after the other, shared by the home screen and the
//! screensaver.
//!
//! The clips play on the hardware video plane below our surface. There is only one such plane, so two
//! clips can never overlap; the dissolve is done with the clip's first frame as a still:
//!
//!   running clip -> still of the next clip fades in over it -> the next clip loads underneath and
//!   starts -> as soon as its clock moves, the still fades out.
//!
//! The same still covers for a clip that cannot be reached, so the screen is never black.

use crate::gfx::{rect, smooth, Gfx, Image, Tex, H, W};
use crate::net::Net;
use crate::photo;
use offpixel_json::Value;
use std::time::{Duration, Instant};

/// Dissolve between clips.
const FADE_IN: f32 = 2.0;
/// Reveal of the running clip under its own first frame.
const FADE_OUT: f32 = 0.6;
/// Have the next still decoded this long before the clip ends.
const PREPARE_MS: f32 = 8000.0;
/// Touch the next file this long before it is needed, so a sleepy server has it in memory by then.
const WARM_MS: f32 = 30_000.0;
/// A clip that does not start is tried again this soon, this often, before the next one gets its turn.
const RETRY: Duration = Duration::from_secs(4);
const RETRIES: u32 = 3;
const LOAD_TIMEOUT: Duration = Duration::from_secs(12);
/// A running clip reports its time five times a second; silence means it was taken from us.
const SILENCE: Duration = Duration::from_secs(4);
/// How long a still stays when there is no video to show.
const STILL_TIME: Duration = Duration::from_secs(45);
/// How long a photo stays. Short enough to be kind to an OLED.
const PHOTO_TIME: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: String,
    pub name: String,
    pub category: String,
    /// Empty for a photo: then the poster is all there is.
    url: String,
    /// Its first frame. Empty if there is none; then it fades in from black.
    poster: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Off,
    /// Waiting for the still of the current clip.
    Decode,
    FadeIn,
    /// The still covers everything; the clip is loading.
    Load(Instant),
    FadeOut,
    Play,
    /// No video: stay on the still for a while, then try the next clip.
    Still(Instant),
}

pub struct Wall {
    net: Net,
    base: String,
    window: String,
    clips: Vec<Clip>,
    order: Vec<usize>,
    at: usize,
    /// Id of the clip at `at`; survives a new catalogue or order.
    showing: String,
    phase: Phase,
    fade: f32,
    still: Option<Tex>,
    below: Option<Tex>,
    next: Option<(String, Tex)>,
    /// Blurred stand-in of the newest still, for panels that cover the screen.
    pub backdrop: Option<Tex>,
    /// The newest still as it looks through frosted glass, until somebody takes it.
    pub frost: Option<Tex>,
    asked: String,
    remaining: f32,
    duration: f32,
    pub rate: f32,
    tries: u32,
    warmed: bool,
    /// Last sign of life of the running clip.
    heard: Instant,
    /// Video may use the decoder (we are in front and the panel is on).
    allowed: bool,
    /// Set when a new clip takes the screen; the screensaver shows its name.
    pub changed: bool,
    /// Photos in a row that could not be shown.
    failed: usize,
}

impl Wall {
    pub fn new(net: Net, base: &str, window: &str) -> Self {
        Wall {
            net,
            base: base.into(),
            window: window.into(),
            clips: Vec::new(),
            order: Vec::new(),
            at: 0,
            showing: String::new(),
            phase: Phase::Off,
            fade: 0.0,
            still: None,
            below: None,
            next: None,
            backdrop: None,
            frost: None,
            asked: String::new(),
            remaining: f32::MAX,
            duration: 0.0,
            rate: 1.0,
            allowed: false,
            heard: Instant::now(),
            tries: 0,
            warmed: false,
            changed: false,
            failed: 0,
        }
    }

    /// Take over a catalogue; `url` is where it lives, clip files are relative to it.
    pub fn set_catalog(&mut self, v: &Value, url: &str) {
        let Some(Value::Arr(items)) = v.get("items") else {
            return;
        };
        let root = &url[..url.rfind('/').map_or(0, |i| i + 1)];
        let text = |i: &Value, k: &str| i.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        let full = |file: String| match () {
            () if file.is_empty() || file.contains("://") => file,
            () => format!("{root}{file}"),
        };
        self.clips = items
            .iter()
            .map(|i| Clip {
                id: text(i, "id"),
                name: text(i, "name"),
                category: text(i, "category"),
                url: full(text(i, "file")),
                poster: full(text(i, "poster")),
            })
            .filter(|c| !c.id.is_empty())
            .collect();
    }

    /// Apply the user's order, selection and shuffle. Keeps the clip that is on screen.
    pub fn arrange(&mut self, order: &[String], off: &[String], shuffle: bool) {
        let rank = |c: &Clip| {
            order
                .iter()
                .position(|id| *id == c.id)
                .unwrap_or(usize::MAX)
        };
        self.clips.sort_by_key(rank);
        let on: Vec<usize> = (0..self.clips.len())
            .filter(|i| !off.contains(&self.clips[*i].id))
            .collect();
        self.order = if on.is_empty() {
            (0..self.clips.len()).collect()
        } else {
            on
        };
        if shuffle {
            let mut seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64 | 1);
            for i in (1..self.order.len()).rev() {
                // xorshift: plenty for a playlist
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                self.order.swap(i, (seed % (i as u64 + 1)) as usize);
            }
        }
        let there = self
            .order
            .iter()
            .position(|i| self.clips[*i].id == self.showing);
        self.at = there.unwrap_or(0);
        if self.phase == Phase::Off {
            return;
        }
        if self.order.is_empty() {
            self.stop();
        } else if there.is_none() || self.phase == Phase::Decode {
            // What is on screen has gone, with its server or because it was switched off; or the clip we were waiting
            // for may be a different one now.
            self.show_current();
        }
    }

    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    pub fn clip(&self) -> Option<&Clip> {
        self.order.get(self.at).map(|i| &self.clips[*i])
    }

    /// A photo with nothing to follow it would burn in as a screensaver.
    pub fn stands_still(&self) -> bool {
        self.order.len() < 2 && self.is_photo()
    }

    /// Only the stills of the clip on screen and of the one after it are of use.
    fn expects(&self, id: &str) -> bool {
        let n = self.order.len().max(1);
        let mut near = [self.at, (self.at + 1) % n].into_iter();
        near.any(|i| self.order.get(i).is_some_and(|c| self.clips[*c].id == id))
    }

    fn has_no_still(&self) -> bool {
        self.clip().is_some_and(|c| c.poster.is_empty())
    }

    fn is_photo(&self) -> bool {
        self.clip().is_some_and(|c| c.url.is_empty())
    }

    /// Exported window the video plane is bound to.
    pub fn window(&self) -> &str {
        &self.window
    }

    /// A video is running, with nothing of ours on top of it.
    pub fn plays(&self) -> bool {
        self.phase == Phase::Play
    }

    pub fn is_on(&self) -> bool {
        self.phase != Phase::Off
    }

    pub fn start(&mut self) {
        if self.phase == Phase::Off && !self.order.is_empty() {
            self.show_current();
        }
    }

    pub fn stop(&mut self) {
        self.net.daemon("video stop");
        self.phase = Phase::Off;
        self.fade = 0.0;
        self.still = None;
        self.below = None;
    }

    /// Give the decoder away or take it back. While away, the current still stands in.
    pub fn allow(&mut self, yes: bool) {
        if yes == self.allowed {
            return;
        }
        self.allowed = yes;
        if self.phase == Phase::Off {
            return;
        }
        if !yes {
            self.net.daemon("video stop");
        }
        // The clip's first frame is still at hand: it is on screen at once, the video follows below it.
        if self.still.is_some() {
            self.fade = 1.0;
            self.below = None;
            self.load();
        } else {
            self.show_current();
        }
    }

    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate;
        if self.phase == Phase::Play {
            self.net.daemon(&format!("video rate {rate}"));
        }
    }

    /// True while something moves on our own surface (the video itself needs no redraws).
    pub fn animating(&self) -> bool {
        matches!(self.phase, Phase::FadeIn | Phase::FadeOut)
    }

    fn show_current(&mut self) {
        self.tries = 0;
        self.warmed = false;
        self.phase = Phase::Decode;
        self.remaining = f32::MAX;
        self.showing = self.clip().map(|c| c.id.clone()).unwrap_or_default();
        if self.has_no_still() && self.still.is_some() && self.fade >= 1.0 {
            // The photo before it stays until the video runs.
            self.changed = true;
            return self.load();
        }
        self.request_still(self.at);
    }

    fn load(&mut self) {
        if self.is_photo() {
            self.net.daemon("video stop"); // the decoder has nothing to do meanwhile
            self.phase = Phase::Still(Instant::now());
            return;
        }
        let url = self.clip().map(|c| c.url.clone()).unwrap_or_default();
        self.phase = if self.allowed && url.contains("://") && !self.window.is_empty() {
            self.net
                .daemon(&format!("video load {url} {}", self.window));
            Phase::Load(Instant::now())
        } else {
            Phase::Still(Instant::now())
        };
    }

    fn advance(&mut self) {
        if !self.order.is_empty() {
            self.at = (self.at + 1) % self.order.len();
            self.show_current();
        }
    }

    fn request_still(&mut self, at: usize) {
        let Some(clip) = self.order.get(at).map(|i| self.clips[*i].clone()) else {
            return;
        };
        if self.next.as_ref().is_some_and(|(id, _)| *id == clip.id) || self.asked == clip.id {
            return;
        }
        self.asked = clip.id.clone();
        let local = format!("{}/{}.jpg", self.base, clip.id);
        self.net.picture(&format!("still:{}", clip.id), move || {
            Image::load(&local).or_else(|| {
                if clip.poster.is_empty() {
                    return Some(Image::black());
                }
                // A clip newer than our bundle: fetch its still once.
                let tmp = format!("/tmp/offpixel-{}.jpg", std::process::id());
                let file = crate::net::fetch(&clip.poster)?;
                let turn = photo::turn(&file)?;
                std::fs::write(&tmp, file).ok()?;
                let img = Image::load(&tmp);
                let _ = std::fs::remove_file(&tmp);
                img.map(|i| i.turned(turn).fill_screen())
            })
        });
    }

    pub fn picture(&mut self, gfx: &Gfx, id: &str, img: Option<Image>) {
        if self.asked == id {
            self.asked.clear();
        }
        // Asked for before the selection changed. It would push out the one we wait for.
        if !self.expects(id) {
            return;
        }
        match img {
            Some(img) => {
                self.failed = 0;
                self.backdrop = Some(gfx.upload(&img.backdrop()));
                self.frost = Some(gfx.upload(&img.frost()));
                self.next = Some((id.into(), gfx.upload(&img)));
            }
            // The next photo gets its turn, unless none can be read.
            None if self.phase == Phase::Decode && self.is_photo() => {
                self.failed += 1;
                if self.failed < self.order.len() {
                    self.advance();
                } else {
                    self.failed = 0;
                    self.phase = Phase::Still(Instant::now());
                }
            }
            None if self.phase == Phase::Decode => self.phase = Phase::Load(Instant::now()),
            None => {}
        }
    }

    /// A `video ...` line from the daemon.
    pub fn video(&mut self, line: &str) {
        let mut words = line.split(' ');
        let (event, arg) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        let loading = matches!(self.phase, Phase::Load(_));
        match event {
            "ready" if loading => {
                self.duration = arg.parse().unwrap_or(0.0);
                self.net.daemon("video play");
                if self.rate != 1.0 {
                    self.net.daemon(&format!("video rate {}", self.rate));
                }
            }
            // Loaded is not visible yet: right after power-on the plane stays black for a moment longer.
            // Only a clock that moves proves that pictures are coming.
            "time" if loading && arg.parse::<f32>().is_ok_and(|t| t > 0.0) => {
                self.phase = Phase::FadeOut;
                self.fade = 1.0;
            }
            "time" if self.phase == Phase::Play && self.duration > 0.0 => {
                self.heard = Instant::now();
                self.tries = 0;
                let t: f32 = arg.parse().unwrap_or(0.0);
                self.remaining = (self.duration - t) / self.rate.max(0.1);
                if self.remaining < WARM_MS && !self.warmed {
                    self.warmed = true;
                    let next = self.order[(self.at + 1) % self.order.len()];
                    self.net.warm(&self.clips[next].url);
                }
                if self.remaining < PREPARE_MS && self.next.is_none() {
                    self.request_still((self.at + 1) % self.order.len());
                }
                if self.remaining < FADE_IN * 1000.0 + 300.0 {
                    self.advance();
                }
            }
            "end" if self.phase == Phase::Play => self.advance(),
            "error" if loading || self.phase == Phase::Play => {
                eprintln!("video: {line}");
                self.phase = Phase::Still(Instant::now());
                self.fade = 1.0;
            }
            _ => {}
        }
    }

    pub fn step(&mut self, dt: f32) {
        match self.phase {
            Phase::Decode => {
                if self
                    .next
                    .as_ref()
                    .is_some_and(|(id, _)| *id == self.showing)
                {
                    if self.still.is_none() {
                        // The very first picture: there is nothing to dissolve from.
                        self.still = self.next.take().map(|(_, t)| t);
                        self.fade = 1.0;
                        self.changed = true;
                        return self.load();
                    }
                    // Over a running clip the still fades in; over an older visible still it covers that.
                    self.below = self.still.take().filter(|_| self.fade >= 1.0);
                    self.still = self.next.take().map(|(_, t)| t);
                    self.fade = 0.0;
                    self.phase = Phase::FadeIn;
                    self.changed = true;
                }
            }
            Phase::FadeIn => {
                self.fade += dt / FADE_IN;
                if self.fade >= 1.0 {
                    self.fade = 1.0;
                    self.below = None;
                    self.load();
                }
            }
            Phase::Load(since) if since.elapsed() > LOAD_TIMEOUT => {
                self.net.daemon("video stop");
                self.phase = Phase::Still(Instant::now());
            }
            Phase::FadeOut => {
                self.fade -= dt / FADE_OUT;
                if self.fade <= 0.0 {
                    // Keep the still: it steps in the moment the video has to go.
                    self.fade = 0.0;
                    self.heard = Instant::now();
                    self.phase = Phase::Play;
                }
            }
            Phase::Play if self.heard.elapsed() > SILENCE => {
                self.fade = 1.0;
                self.load();
            }
            Phase::Still(since) if self.is_photo() => {
                if since.elapsed() > PHOTO_TIME && self.order.len() > 1 {
                    self.advance();
                }
            }
            Phase::Still(since) if self.allowed => {
                // Without a still the screen may be black meanwhile, so do not wait long.
                let (tries, rest) = if self.has_no_still() {
                    (1, RETRY)
                } else {
                    (RETRIES, STILL_TIME)
                };
                if self.tries < tries && since.elapsed() > RETRY {
                    self.tries += 1;
                    self.load();
                } else if since.elapsed() > rest {
                    self.advance();
                }
            }
            _ => {}
        }
    }

    pub fn draw(&self, gfx: &Gfx) {
        let full = rect(0.0, 0.0, W, H);
        if let Some(below) = &self.below {
            gfx.image(below, full, 1.0);
        }
        if let Some(still) = self.still.as_ref().filter(|_| self.fade > 0.0) {
            gfx.image(still, full, smooth(self.fade));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog(ids: &[&str]) -> Value {
        let items: Vec<String> = ids
            .iter()
            .map(|i| format!(r#"{{"id":"{i}","name":"{i}","file":"{i}.mp4","poster":"{i}.jpg"}}"#))
            .collect();
        offpixel_json::parse(&format!(r#"{{"items":[{}]}}"#, items.join(","))).unwrap()
    }

    fn wall() -> Wall {
        Wall::new(Net::silent(), "/nowhere", "_Window_Id_1")
    }

    #[test]
    fn a_new_catalogue_keeps_the_clip_on_screen() {
        let mut w = wall();
        let order = ["c".to_string(), "a".into()];
        w.set_catalog(&catalog(&["a", "b", "c"]), "http://h/x/catalog.json");
        w.arrange(&order, &[], false);
        w.start();
        assert_eq!(w.clip().unwrap().url, "http://h/x/c.mp4");
        w.set_catalog(&catalog(&["a", "b", "c", "d"]), "http://h/x/catalog.json");
        w.arrange(&order, &[], false);
        assert_eq!(w.clip().unwrap().id, "c");
    }

    #[test]
    fn a_clip_that_is_gone_makes_way_at_once() {
        let mut w = wall();
        w.set_catalog(&catalog(&["a", "b"]), "http://h/catalog.json");
        w.arrange(&[], &[], false);
        w.start();
        w.phase = Phase::Play;
        w.set_catalog(&catalog(&["x", "y"]), "http://other/catalog.json");
        w.arrange(&[], &[], false);
        assert_eq!((w.phase, w.showing.as_str()), (Phase::Decode, "x"));
        w.phase = Phase::Play;
        w.arrange(&[], &["x".into()], false);
        assert_eq!((w.phase, w.showing.as_str()), (Phase::Decode, "y"));
        w.set_catalog(&catalog(&[]), "");
        w.arrange(&[], &[], false);
        assert_eq!(w.phase, Phase::Off);
    }

    #[test]
    fn a_still_that_comes_too_late_is_not_wanted() {
        let mut w = wall();
        w.set_catalog(&catalog(&["a", "b", "c", "d"]), "http://h/catalog.json");
        w.arrange(&[], &[], false);
        w.start();
        assert!(w.expects("a") && w.expects("b") && !w.expects("c"));
        w.arrange(&[], &["a".into(), "b".into()], false);
        assert!(w.expects("c") && w.expects("d") && !w.expects("a"));
    }

    #[test]
    fn switched_off_clips_are_skipped_but_never_all() {
        let mut w = wall();
        w.set_catalog(&catalog(&["a", "b"]), "http://h/catalog.json");
        w.arrange(&[], &["a".into()], false);
        assert_eq!(w.clip().unwrap().id, "b");
        w.arrange(&[], &["a".into(), "b".into()], false);
        assert_eq!(w.order.len(), 2);
    }

    #[test]
    fn the_next_clip_starts_before_the_current_one_ends() {
        let mut w = wall();
        w.set_catalog(&catalog(&["a", "b"]), "http://h/catalog.json");
        w.arrange(&[], &[], false);
        w.phase = Phase::Load(Instant::now());
        w.video("ready 60000");
        w.video("time 0");
        assert!(
            matches!(w.phase, Phase::Load(_)),
            "still black: keep the still"
        );
        w.video("time 200");
        for _ in 0..60 {
            w.step(1.0 / 60.0);
        }
        assert_eq!(w.phase, Phase::Play);
        w.video("time 30000");
        assert_eq!(w.clip().unwrap().id, "a");
        w.video("time 57900");
        assert_eq!(
            (w.phase, w.clip().unwrap().id.as_str()),
            (Phase::Decode, "b")
        );
    }
}
