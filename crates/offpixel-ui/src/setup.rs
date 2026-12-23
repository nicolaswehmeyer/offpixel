//! The first start after an installation from the Homebrew Channel. The app is there, but the part that needs root is
//! not running yet. One press of OK asks the Homebrew Channel to run `system/install.sh`.

use crate::gfx::{rect, rgb, Align, Gfx, Style, Tex, BLACK, H, W, WHITE};
use crate::lang::tr;
use crate::menu::highlight;
use crate::net::Net;
use crate::sdl::Rect;
use crate::Key;
use std::cell::Cell;
use std::path::PathBuf;

const BUTTON_Y: f32 = 800.0;
const BUTTON_H: f32 = 78.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Welcome,
    Working,
    Failed(&'static str),
    /// It runs, but on this TV only Home Chooser can give us the Home key.
    NeedsChooser,
    Done,
}

/// What the app has to do after a key.
#[derive(PartialEq, Debug)]
pub enum Next {
    Stay,
    Leave,
    Store,
}

pub struct Setup {
    stage: Stage,
    /// Where the button was drawn last; its width follows the text.
    button: Cell<Rect>,
    script: PathBuf,
    net: Net,
}

/// `dir` is the folder of the app.
fn script(dir: &str) -> Option<PathBuf> {
    let script = PathBuf::from(dir).join("system/install.sh");
    script.exists().then_some(script)
}

/// Bring the part with root to the version of this app, without a word: an update from the Homebrew Channel only
/// replaces the app.
pub fn renew(dir: &str, net: &Net) {
    if let Some(script) = script(dir) {
        net.setup(&script);
    }
}

impl Setup {
    /// `None` if everything is running, as on every start but the first.
    pub fn needed(dir: &str, net: &Net) -> Option<Setup> {
        if Net::has_daemon() {
            return None;
        }
        Some(Setup {
            stage: Stage::Welcome,
            button: Cell::default(),
            script: script(dir)?,
            net: net.clone(),
        })
    }

    pub fn key(&mut self, key: Key) -> Next {
        match (key, self.stage) {
            (Key::Ok, Stage::Welcome | Stage::Failed(_)) => {
                self.stage = Stage::Working;
                self.net.setup(&self.script);
                Next::Stay
            }
            (Key::Ok, Stage::NeedsChooser) => {
                self.stage = Stage::Done;
                Next::Store
            }
            (Key::Back, Stage::NeedsChooser) => {
                self.stage = Stage::Done;
                Next::Stay
            }
            (Key::Back, Stage::Welcome | Stage::Failed(_)) => Next::Leave,
            _ => Next::Stay,
        }
    }

    pub fn pointer(&mut self, x: f32, y: f32, click: bool) -> Next {
        if click && self.button.get().has(x, y) {
            self.key(Key::Ok)
        } else {
            Next::Stay
        }
    }

    /// What `install.sh` printed, or why it could not run.
    pub fn result(&mut self, said: &Result<String, String>) {
        self.stage = match said {
            Ok(text) if text.contains("home none") => Stage::NeedsChooser,
            Ok(text) if text.contains("installed ") => Stage::Done,
            Ok(text) | Err(text) => Stage::Failed(reason(text)),
        };
    }

    pub fn is_done(&self) -> bool {
        self.stage == Stage::Done
    }

    pub fn draw(&self, g: &Gfx, logo: Option<&Tex>) {
        g.fill(rect(0.0, 0.0, W, H), rgb(0x0b0b0d));
        if let Some(t) = logo {
            g.image(t, rect((W - t.w) / 2.0, 170.0, t.w, t.h), 1.0);
        }
        let (title, text, button) = match self.stage {
            Stage::Welcome => (
                "Welcome to Offpixel",
                "Offpixel becomes the home screen of this TV. Your apps, inputs and settings stay as they are. If you delete Offpixel, LG's home screen is back.",
                "Set Up",
            ),
            Stage::Working | Stage::Done => ("Setting up …", "This takes a few seconds.", ""),
            Stage::Failed(why) => ("That did not work", why, "Try Again"),
            Stage::NeedsChooser => (
                "One more step",
                "On this TV, the Home key needs the app Home Chooser. Install it from the Homebrew Channel, open it and choose Offpixel.",
                "Open Homebrew Channel",
            ),
        };
        let middle = W / 2.0;
        g.text(
            Style::Title2,
            middle,
            490.0,
            Align::Center,
            tr(title),
            WHITE,
        );
        let soft = WHITE.a(0.62);
        g.paragraph(Style::Body, middle, 560.0, 980.0, 44.0, tr(text), soft);
        let button = tr(button);
        let w = (g.text_width(Style::Row, button) + 120.0).max(440.0);
        let r = rect(middle - w / 2.0, BUTTON_Y, w, BUTTON_H);
        self.button.set(if button.is_empty() {
            Rect::default()
        } else {
            r
        });
        if !button.is_empty() {
            highlight(g, r, BUTTON_H / 2.0, 1.0);
            g.text(Style::Row, middle, r.mid(), Align::Center, button, BLACK);
        }
    }
}

fn reason(said: &str) -> &'static str {
    let has = |word: &str| said.contains(word);
    if has("needs root") || has("not elevated") {
        "The Homebrew Channel has no root access. Open it, look in its settings, and restart the TV."
    } else if has("does not exist") || has("ServiceUnknown") {
        "The Homebrew Channel was not found. Offpixel needs it, and a rooted TV."
    } else if has("Denied method") {
        "The Homebrew Channel is too old for this TV. Update it to version 0.8.0 or newer."
    } else if has("MB of free space") {
        "Not enough storage. Offpixel needs 8 MB."
    } else if has("too old") {
        "This webOS version is too old for Offpixel."
    } else {
        "The Homebrew Channel did not finish the setup. Restart the TV and try again."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Setup {
        Setup {
            stage: Stage::Welcome,
            button: Cell::default(),
            script: "/nowhere/install.sh".into(),
            net: Net::silent(),
        }
    }

    #[test]
    fn one_key_and_it_runs() {
        let mut s = setup();
        assert_eq!(s.key(Key::Ok), Next::Stay);
        assert_eq!(s.stage, Stage::Working);
        assert_eq!(s.key(Key::Back), Next::Stay, "not in the middle of it");
        s.result(&Ok("home own\ninstalled 0.9.0\n".into()));
        assert!(s.is_done());
    }

    #[test]
    fn a_tv_without_our_way_needs_home_chooser() {
        let mut s = setup();
        s.result(&Ok("home none\ninstalled 0.9.0\n".into()));
        assert_eq!(s.stage, Stage::NeedsChooser);
        assert_eq!(s.key(Key::Ok), Next::Store);
        assert!(s.is_done());
    }

    #[test]
    fn a_failure_says_why_and_can_be_repeated() {
        let mut s = setup();
        s.result(&Ok("error: needs root\n".into()));
        assert!(matches!(s.stage, Stage::Failed(why) if why.contains("root access")));
        s.key(Key::Ok);
        assert_eq!(s.stage, Stage::Working);
        s.result(&Err(
            "Service does not exist: org.webosbrew.hbchannel.service.".into(),
        ));
        assert!(matches!(s.stage, Stage::Failed(why) if why.contains("was not found")));
        assert_eq!(s.key(Key::Back), Next::Leave);
    }
}
