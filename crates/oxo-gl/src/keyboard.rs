//! On-screen keyboard for the few text fields of the settings menu.

use crate::gfx::{rect, rgb, Align, Gfx, Style, BLACK, H, W, WHITE};
use crate::lang::tr;
use crate::sdl::Rect;
use crate::Key;

/// Translated like any text, so every language gets its usual layout.
const LAYOUT: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl-", "zxcvbnm._/"];
const SPECIAL: [&str; 5] = ["Shift", ":@", "Space", "Delete", "Done"];

pub struct Keyboard {
    pub field: &'static str,
    /// The text is a preference, not part of a form.
    pub pref: bool,
    label: String,
    pub text: String,
    shift: bool,
    symbols: bool,
    row: usize,
    col: usize,
    hits: Vec<(Rect, usize, usize)>,
}

const SYMBOLS: [&str; 4] = ["1234567890", "!\"§$%&/()=", "?+*#'~<>|{", "}[]@:,;.-_"];

impl Keyboard {
    pub fn new(field: &'static str, label: &str, text: String) -> Self {
        Keyboard {
            field,
            pref: false,
            label: label.into(),
            text,
            shift: false,
            symbols: false,
            row: 1,
            col: 0,
            hits: Vec::new(),
        }
    }

    fn cell(&self, row: usize, col: usize) -> String {
        let layout = if self.symbols { SYMBOLS } else { LAYOUT };
        let c = tr(layout[row]).chars().nth(col).unwrap_or(' ');
        if self.shift {
            c.to_uppercase().collect()
        } else {
            c.to_string()
        }
    }

    /// True when done.
    pub fn key(&mut self, key: Key) -> bool {
        let special = LAYOUT.len();
        match key {
            Key::Up if self.row > 0 => {
                if self.row == special {
                    self.col *= 2;
                }
                self.row -= 1;
            }
            Key::Down if self.row < special => {
                self.row += 1;
                if self.row == special {
                    self.col /= 2;
                }
            }
            Key::Left => self.col = self.col.saturating_sub(1),
            Key::Right => self.col = (self.col + 1).min(if self.row == special { 4 } else { 9 }),
            Key::Ok if self.row < special => {
                let c = self.cell(self.row, self.col);
                self.text.push_str(&c);
                self.shift = false;
            }
            Key::Ok => match self.col {
                0 => self.shift = !self.shift,
                1 => self.symbols = !self.symbols,
                2 => self.text.push(' '),
                3 => {
                    self.text.pop();
                }
                _ => return true,
            },
            Key::Back => return true,
            _ => {}
        }
        false
    }

    pub fn pointer(&mut self, x: f32, y: f32, click: bool) -> bool {
        if let Some((_, r, c)) = self.hits.iter().find(|(r, ..)| r.has(x, y)) {
            (self.row, self.col) = (*r, *c);
            return click && self.key(Key::Ok);
        }
        false
    }

    pub fn draw(&mut self, g: &Gfx) {
        g.fill(rect(0.0, 0.0, W, H), BLACK.a(0.55));
        let panel = rect(420.0, 270.0, 1080.0, 620.0);
        g.shadow(panel.down(20.0), 40.0, 40, BLACK.a(0.6));
        g.round(panel, 40.0, rgb(0x1c1c1f));
        g.text(
            Style::Caption1,
            panel.x + 50.0,
            panel.y + 48.0,
            Align::Left,
            &self.label,
            WHITE.a(0.55),
        );
        let field = rect(panel.x + 40.0, panel.y + 76.0, panel.w - 80.0, 76.0);
        g.round(field, 22.0, WHITE.a(0.08));
        let w = g.text(
            Style::Body,
            field.x + 26.0,
            field.mid(),
            Align::Left,
            &self.text,
            WHITE,
        );
        g.fill(
            rect(field.x + 28.0 + w, field.mid() - 18.0, 3.0, 36.0),
            rgb(0x0a84ff),
        );

        self.hits.clear();
        for row in 0..=LAYOUT.len() {
            let n = if row < LAYOUT.len() {
                10
            } else {
                SPECIAL.len()
            };
            let w = (panel.w - 80.0 - 10.0 * (n - 1) as f32) / n as f32;
            for col in 0..n {
                let r = rect(
                    field.x + col as f32 * (w + 10.0),
                    panel.y + 178.0 + row as f32 * 82.0,
                    w,
                    72.0,
                );
                let focused = (row, col) == (self.row, self.col);
                let on =
                    row == LAYOUT.len() && (col == 0 && self.shift || col == 1 && self.symbols);
                g.round(
                    r,
                    18.0,
                    WHITE.a(if focused {
                        0.96
                    } else if on {
                        0.28
                    } else {
                        0.10
                    }),
                );
                let (style, text) = if row < LAYOUT.len() {
                    (Style::Body, self.cell(row, col))
                } else {
                    (
                        Style::Caption1,
                        tr(SPECIAL.get(col).copied().unwrap_or_default()).into(),
                    )
                };
                let color = if focused { BLACK } else { WHITE.a(0.92) };
                g.text(style, r.x + r.w / 2.0, r.mid(), Align::Center, &text, color);
                self.hits.push((r, row, col));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_shift_and_delete() {
        let mut k = Keyboard::new("name", "Name", String::new());
        assert!(!k.key(Key::Ok)); // q
        for _ in 0..3 {
            k.key(Key::Down);
        }
        k.key(Key::Ok); // shift
        for _ in 0..3 {
            k.key(Key::Up);
        }
        k.key(Key::Ok);
        assert_eq!(k.text, "qQ");
        for _ in 0..3 {
            k.key(Key::Down);
        }
        for _ in 0..3 {
            k.key(Key::Right);
        }
        k.key(Key::Ok);
        assert_eq!(k.text, "q");
        k.key(Key::Right);
        assert!(k.key(Key::Ok));
    }
}
