//! User-facing text. The code speaks English; other languages are tables from the English text to theirs.
//! What a table does not know stays English, so names and numbers simply pass through.
//!
//! To add a language, copy `lang/de.rs`, translate it, and add it to `LANGUAGES` and to the choice in `pages.rs`.

mod de;
mod es;
mod fr;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

type Table = &'static [(&'static str, &'static str)];

const LANGUAGES: [(&str, Table); 4] = [
    ("en", &[]),
    ("de", de::TABLE),
    ("es", es::TABLE),
    ("fr", fr::TABLE),
];

/// Index into `LANGUAGES`.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// Speak this language, or with "auto" that of the TV's own menus. English is what everybody else gets.
pub fn choose(language: &str) {
    static TV: OnceLock<String> = OnceLock::new();
    let tv = TV.get_or_init(|| {
        std::fs::read_to_string("/var/luna/preferences/localeInfo")
            .ok()
            .and_then(|s| tv_language(&s))
            .unwrap_or_default()
    });
    let wanted = if language == "auto" { tv } else { language };
    let index = LANGUAGES.iter().position(|(id, _)| *id == wanted);
    ACTIVE.store(index.unwrap_or(0), Ordering::Relaxed);
}

fn tv_language(info: &str) -> Option<String> {
    let info = offpixel_json::parse(info).ok()?;
    let locale = info.path(&["localeInfo", "locales", "UI"])?.as_str()?;
    Some(locale.split('-').next()?.to_owned())
}

/// The language in use, as `en`.
pub fn code() -> &'static str {
    LANGUAGES[ACTIVE.load(Ordering::Relaxed)].0
}

pub fn tr(text: &str) -> &str {
    find(LANGUAGES[ACTIVE.load(Ordering::Relaxed)].1, text)
}

fn find(table: Table, text: &str) -> &str {
    match table.binary_search_by(|(en, _)| (*en).cmp(text)) {
        Ok(i) => table[i].1,
        Err(_) => text,
    }
}

/// Translate a sentence with gaps and fill each `{}` in turn.
pub fn fill(text: &str, parts: &[&str]) -> String {
    let mut out = String::new();
    let mut parts = parts.iter();
    for (i, piece) in tr(text).split("{}").enumerate() {
        if i > 0 {
            out.push_str(parts.next().copied().unwrap_or_default());
        }
        out.push_str(piece);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_sorted_and_free_of_leftovers() {
        let source = concat!(
            include_str!("pages.rs"),
            include_str!("menu.rs"),
            include_str!("home.rs"),
            include_str!("widgets.rs"),
            include_str!("main.rs"),
            include_str!("hud.rs"),
            include_str!("keyboard.rs"),
            include_str!("setup.rs"),
            include_str!("source.rs")
        );
        for (language, table) in LANGUAGES {
            let sorted = table.windows(2).all(|w| w[0].0 < w[1].0);
            assert!(sorted, "{language}: sort by English");
            for (en, text) in table {
                let said = source.contains(&format!("\"{en}\""));
                assert!(said, "{language}: nobody says {en:?}");
                let gaps = |s: &str| s.matches("{}").count();
                assert_eq!(gaps(en), gaps(text), "{language}: gaps of {en:?}");
            }
        }
    }

    #[test]
    fn every_page_is_translated() {
        // The same in German, or a name.
        const SAME: &str =
            "Name Apps System Homebrew Gamma CPU DNS Internet Firmware Offpixel Gateway eARC \
            Real Motion FILMMAKER AI Super LG Quick Live Status Videos \
            AirPlay Apple Screen Position Transparent Layout Celsius Fahrenheit Widgets Ethernet";
        let st = crate::pages::State::default();
        for page in crate::pages::all() {
            for row in page.rows(&st) {
                for text in [&row.section, &row.label, &row.hint] {
                    let name = SAME.contains(text.split([' ', '.']).next().unwrap());
                    let known = name || find(de::TABLE, text) != text;
                    assert!(known, "no German for {text:?}");
                }
            }
        }
    }

    /// What needs German needs the others too.
    #[test]
    fn no_language_falls_behind() {
        for (language, table) in &LANGUAGES[1..] {
            for (en, _) in de::TABLE {
                let known = table.binary_search_by(|(k, _)| (*k).cmp(en)).is_ok();
                assert!(known, "{language}: no text for {en:?}");
            }
        }
    }

    /// The bundled fonts only hold the letters `build/fonts/build.py` names.
    #[test]
    fn every_letter_is_in_the_fonts() {
        let script = include_str!("../../../build/fonts/build.py");
        for (language, table) in LANGUAGES {
            for c in table.iter().flat_map(|(_, text)| text.chars()) {
                let there = c.is_ascii() || c == '\u{a0}' || script.contains(c);
                assert!(there, "{language}: {c:?} is missing");
            }
        }
    }

    #[test]
    fn unknown_text_passes_through() {
        assert_eq!(find(de::TABLE, "Sound"), "Ton");
        assert_eq!(find(de::TABLE, "HDMI 1"), "HDMI 1");
        assert_eq!(find(&[], "Sound"), "Sound");
    }

    #[test]
    fn gaps_are_filled_in_order() {
        assert_eq!(fill("{} of {}", &["1", "2"]), "1 of 2");
    }

    #[test]
    fn language_of_the_tv() {
        let info = r#"{"localeInfo":{"locales":{"UI":"de-DE"}}}"#;
        assert_eq!(tv_language(info).as_deref(), Some("de"));
    }
}
