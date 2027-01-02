//! What is to be seen of voice control: a pill at the lower edge of the screen, above whatever app is in front. It is this
//! program again, started by webOS under an app id of its own, so that it lives and ends apart from the home screen.
//!
//! The daemon tells it what to show (`crates/offpixeld/src/voice/hud.rs`). It waits out of sight while the remote is in use, and ends when the
//! daemon closes the connection.

use crate::gfx::{rect, rgb, Align, Gfx, Icon, Spring, Style, BLACK, WHITE};
use crate::lang::{self, fill};
use crate::sdl;
use crate::shell::{self, Shell};
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

pub const APP_ID: &str = "org.webosbrew.offpixel.voice";
const SOCKET: &str = "/tmp/offpixel-voice.sock";
const SIZE: (i32, i32) = (1400, 320);
const BOTTOM: f32 = SIZE.1 as f32 - 40.0;
const WIDEST: f32 = 1240.0;
const LINE: f32 = 42.0;
const MOST_LINES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Listening,
    Thinking,
    Done,
    Problem,
    Answer,
    Hide,
}

#[derive(Debug, PartialEq)]
enum Line {
    Level(f32),
    Show(Kind, String),
}

fn read(line: &str) -> Option<Line> {
    let mut parts = line.split('\t');
    let (kind, text) = (parts.next()?, parts.next().unwrap_or(""));
    let kind = match kind {
        "level" => return Some(Line::Level(text.parse::<f32>().ok()? / 100.0)),
        "listening" => Kind::Listening,
        "thinking" => Kind::Thinking,
        "done" => Kind::Done,
        "problem" => Kind::Problem,
        "answer" => Kind::Answer,
        "hide" => Kind::Hide,
        _ => return None,
    };
    let parts: Vec<&str> = parts.collect();
    Some(Line::Show(kind, fill(text, &parts).trim().into()))
}

/// How long something stays, if nothing else comes.
fn stays(kind: Kind, text: &str) -> Duration {
    let letters = text.chars().count() as u64;
    Duration::from_millis(match kind {
        // The daemon says when; this only is for the case that it cannot.
        Kind::Listening => 20_000,
        Kind::Thinking => 50_000,
        Kind::Done => 1600 + 20 * letters,
        Kind::Problem => 2400 + 20 * letters,
        Kind::Answer => 4000 + 60 * letters,
        Kind::Hide => 0,
    })
}

/// The words in lines no wider than `width`, and what does not fit cut off.
fn wrap(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let longer = lines.last().map(|l| format!("{l} {word}"));
        match longer {
            Some(l) if measure(&l) <= width => *lines.last_mut().unwrap() = l,
            _ => lines.push(word.into()),
        }
    }
    if lines.len() > MOST_LINES {
        lines.truncate(MOST_LINES);
        lines.last_mut().unwrap().push('…');
    }
    lines
}

fn follow() -> Option<Receiver<Line>> {
    let stream = UnixStream::connect(SOCKET).ok()?;
    let (say, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            let Some(line) = read(&line) else { continue };
            if say.send(line).is_err() {
                return;
            }
        }
    });
    Some(lines)
}

struct Pill {
    kind: Kind,
    lines: Vec<String>,
    since: Instant,
    until: Instant,
    shown: Spring,
    wanted: f32,
    width: Spring,
    height: Spring,
    level: Spring,
}

pub fn run(dir: &str) {
    choose_language(dir);
    let Some(news) = follow() else { return };
    // Before SDL starts, or it registers us as an app for the whole screen.
    let hint = c"SDL_HINT_WEBOS_REGISTER_APP";
    unsafe { sdl::SDL_SetHint(hint.as_ptr(), c"false".as_ptr()) };
    let g = match Gfx::open_window(&format!("{dir}/assets"), SIZE, false) {
        Ok(g) => g,
        Err(e) => return eprintln!("cannot open a window: {e}"),
    };
    let shell = Shell::of(g.win);
    // Out of sight it is a dot in the corner, or it would be in the way of the pointer.
    let place = |seen: bool| {
        if let Some(shell) = &shell {
            if seen {
                shell.float((1920 - SIZE.0) / 2, 1080 - SIZE.1, SIZE.0, SIZE.1);
            } else {
                shell.float(0, 1078, 2, 2);
            }
        }
    };
    place(false);
    shell::register(APP_ID);

    let now = Instant::now();
    let mut pill = Pill {
        kind: Kind::Listening,
        lines: Vec::new(),
        since: now,
        until: now + Duration::from_secs(2),
        shown: Spring::at(0.0),
        wanted: 0.0,
        width: Spring::at(300.0),
        height: Spring::at(84.0),
        level: Spring::at(0.0),
    };
    let mut last = Instant::now();
    let mut seen = false;
    // webOS takes a window for a full-screen app if it has nothing to show at first.
    g.begin();
    g.present();
    loop {
        let mut event = [0u64; 16];
        while unsafe { sdl::SDL_PollEvent(event.as_mut_ptr().cast()) } != 0 {}
        // Asleep until the daemon has something to say, except while something moves.
        let mut line = if seen {
            news.try_recv()
        } else {
            news.recv_timeout(Duration::from_millis(500))
                .map_err(|e| match e {
                    RecvTimeoutError::Timeout => TryRecvError::Empty,
                    RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
                })
        };
        while let Ok(l) = line {
            pill.take(l, &g);
            line = news.try_recv();
        }
        if line == Err(TryRecvError::Disconnected) {
            return; // at once, and never with a microphone on the screen that nobody takes away
        }
        if Instant::now() > pill.until {
            pill.wanted = 0.0;
        }
        if !seen {
            last = Instant::now();
            if pill.wanted == 0.0 {
                continue;
            }
            seen = true;
            place(true);
        }
        let dt = last.elapsed().as_secs_f32().min(0.05);
        last = Instant::now();
        pill.step(dt);
        if pill.wanted == 0.0 && pill.shown.x < 0.01 {
            pill.shown = Spring::at(0.0);
            seen = false;
        }
        g.begin();
        if seen {
            pill.draw(&g);
        }
        g.present();
        if !seen {
            place(false);
        }
    }
}

fn choose_language(dir: &str) {
    // The home screen keeps what the user has chosen in its own folder next to ours.
    let cache = format!("{}/cache.json", dir.trim_end_matches(".voice"));
    let chosen = std::fs::read_to_string(cache)
        .ok()
        .and_then(|s| offpixel_json::parse(&s).ok())
        .and_then(|c| Some(c.path(&["prefs", "language"])?.as_str()?.to_owned()));
    lang::choose(chosen.as_deref().unwrap_or("auto"));
}

impl Pill {
    fn take(&mut self, line: Line, g: &Gfx) {
        let (kind, text) = match line {
            Line::Level(l) => {
                self.level.to = l;
                return;
            }
            Line::Show(kind, text) => (kind, text),
        };
        self.since = Instant::now();
        self.until = self.since + stays(kind, &text);
        self.wanted = if kind == Kind::Hide { 0.0 } else { 1.0 };
        if kind == Kind::Hide {
            return;
        }
        self.kind = kind;
        self.level.to = 0.0;
        self.lines = wrap(&text, WIDEST - 150.0, |s| g.text_width(Style::Body, s));
        let widest = self.lines.iter().map(|l| g.text_width(Style::Body, l));
        self.width.to = widest.fold(0.0, f32::max) + 150.0;
        self.height.to = 84.0 + LINE * (self.lines.len().max(1) - 1) as f32;
        if self.shown.x < 0.05 {
            self.width = Spring::at(self.width.to);
            self.height = Spring::at(self.height.to);
        }
    }

    fn step(&mut self, dt: f32) {
        self.shown.to = self.wanted;
        self.shown.step(dt, 0.28);
        self.width.step(dt, 0.3);
        self.height.step(dt, 0.3);
        self.level.step(dt, 0.12);
    }

    fn draw(&self, g: &Gfx) {
        let shown = self.shown.x.clamp(0.0, 1.0);
        let (w, h) = (self.width.x, self.height.x);
        let middle = SIZE.0 as f32 / 2.0;
        let r = rect(middle - w / 2.0, BOTTOM - h + 24.0 * (1.0 - shown), w, h);
        g.faded(shown, || {
            g.shadow(r.down(8.0), 42.0, 30, BLACK.a(0.45));
            g.round(r, 42.0, rgb(0x1c1c20).a(0.94));
            g.rim(r, 42.0, WHITE.a(0.16));
            let (x, y) = (r.x + 52.0, r.y + 42.0);
            self.sign(g, x, y);
            for (i, line) in self.lines.iter().enumerate() {
                let y = r.y + 42.0 + LINE * i as f32;
                let dim = if self.kind == Kind::Thinking {
                    0.7
                } else {
                    0.96
                };
                g.clipped(r, || {
                    g.text(Style::Body, r.x + 102.0, y, Align::Left, line, WHITE.a(dim));
                });
            }
        });
    }

    fn sign(&self, g: &Gfx, x: f32, y: f32) {
        let dot = |size: f32, c| {
            g.round(
                rect(x - size / 2.0, y - size / 2.0, size, size),
                size / 2.0,
                c,
            )
        };
        let t = self.since.elapsed().as_secs_f32();
        match self.kind {
            Kind::Listening => {
                // Red, as everywhere where something records.
                let level = self.level.x.clamp(0.0, 1.0);
                dot(52.0 + 26.0 * level, rgb(0xff453a).a(0.28));
                dot(52.0, rgb(0xff453a));
                g.icon(Icon::Microphone, 32, x, y, WHITE);
            }
            Kind::Thinking => {
                for i in 0..3 {
                    let wave = ((t * 5.0 - i as f32 * 0.7).sin() + 1.0) / 2.0;
                    let at = x + (i as f32 - 1.0) * 16.0;
                    g.round(
                        rect(at - 5.0, y - 5.0, 10.0, 10.0),
                        5.0,
                        WHITE.a(0.3 + 0.6 * wave),
                    );
                }
            }
            Kind::Done => g.icon(Icon::Check, 32, x, y, rgb(0x30d158)),
            _ => {
                dot(52.0, WHITE.a(0.14));
                g.icon(Icon::Microphone, 32, x, y, WHITE.a(0.9));
            }
        }
    }
}

/// The sentences the daemon sends, in one place for the test of the translations.
#[cfg(test)]
const SENTENCES: [&str; 33] = [
    "{}",
    "Listening",
    "One moment",
    "Opening {}",
    "Searching {} for {}",
    "Opening {}. Search there for {}",
    "Closed {}",
    "Volume {}",
    "Sound off",
    "Sound on",
    "Play",
    "Pause",
    "Fast forward",
    "Rewind",
    "Next",
    "Previous",
    "Back",
    "HDMI {}",
    "Home",
    "Turning off",
    "No app is open",
    "No app to search in",
    "That did not work",
    "Hold the button while you speak",
    "The remote does not answer.",
    "The connection to the remote was lost.",
    "That took too long.",
    "No voice input for passwords",
    "Not understood: {}",
    "No answer",
    "Not enough memory.",
    "The speech model is missing.",
    "Voice control does not work on this TV.",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_the_daemon() {
        assert_eq!(read("level\t50"), Some(Line::Level(0.5)));
        let wanted = Line::Show(Kind::Done, "Searching YouTube for jazz".into());
        assert_eq!(
            read("done\tSearching {} for {}\tYouTube\tjazz"),
            Some(wanted)
        );
        assert_eq!(read("hide\t"), Some(Line::Show(Kind::Hide, String::new())));
        assert_eq!(read("format c:"), None);
    }

    #[test]
    fn long_answers_are_wrapped_and_cut() {
        let wide = |s: &str| s.chars().count() as f32;
        assert_eq!(wrap("one two three", 7.0, wide), ["one two", "three"]);
        let many = wrap(&"word ".repeat(40), 9.0, wide);
        assert_eq!(many.len(), MOST_LINES);
        assert!(many[4].ends_with('…'));
        assert!(wrap("", 9.0, wide).is_empty());
    }

    /// The daemon and this list must not drift apart.
    #[test]
    fn every_sentence_of_the_daemon_is_known() {
        let daemon = concat!(
            include_str!("../../offpixeld/src/voice/mod.rs"),
            include_str!("../../offpixeld/src/voice/act.rs"),
            include_str!("../../offpixeld/src/voice/engine.rs"),
            include_str!("../../offpixeld/src/voice/hud.rs")
        );
        for s in SENTENCES {
            assert!(daemon.contains(&format!("\"{s}\"")), "nobody says {s:?}");
        }
    }
}
