//! What a sentence asks for. No language model: each word is looked up by meaning (`words`), and a command is a
//! combination of meanings, whatever the order and the words around it. What is left over decides whether it was one at
//! all: "how loud is an aeroplane" has a loud in it, but is none.
//!
//! Names of apps are compared by sound as well as by spelling, because the recogniser writes them as it hears them.

use super::words::{self, Meaning, Meaning::*, Words};

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Open(App),
    Close(Option<App>),
    /// Something to look for, in an app if one was named.
    Search(Option<App>, String),
    Louder(u32),
    Quieter(u32),
    Volume(u32),
    Mute(bool),
    Key(Key),
    Input(u32),
    Home,
    PowerOff,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Play,
    Pause,
    Forward,
    Rewind,
    Next,
    Previous,
    Back,
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub title: String,
    /// How it wants to be asked to search, as its manifest has it.
    pub asks: String,
}

/// Small letters without accents and signs. An apostrophe stays, because it belongs to the word.
pub fn fold(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' | 'à' | 'â' | 'á' | 'ã' => out.push('a'),
            'ö' | 'ô' | 'ó' | 'ò' => out.push('o'),
            'ü' | 'û' | 'ú' | 'ù' => out.push('u'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'î' | 'ï' | 'í' => out.push('i'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            'ß' => out.push_str("ss"),
            'œ' => out.push_str("oe"),
            '’' | '\'' => out.push('\''),
            '+' => out.push_str(" plus "),
            c if c.is_alphanumeric() => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

struct Word<'a> {
    /// As it was said, for titles.
    said: &'a str,
    folded: String,
    means: Vec<Meaning>,
    number: Option<u32>,
}

impl Word<'_> {
    fn is(&self, m: Meaning) -> bool {
        self.means.contains(&m)
    }
}

fn read<'a>(text: &'a str, table: Words) -> Vec<Word<'a>> {
    let mut all = Vec::new();
    for piece in text.split_whitespace() {
        // "HDMI2" is two words.
        let digits = piece.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
        let letters = piece[..digits].chars().all(char::is_alphabetic);
        let (a, b) = if letters {
            piece.split_at(digits)
        } else {
            ("", piece)
        };
        // "Spiel Stranger Things" is easily heard as "Spielstranger Things". Longer endings than "-filme" are names.
        let (a, b) = match piece.get(..5) {
            Some(verb) if fold(verb) == "spiel" && piece.len() > 10 => piece.split_at(5),
            _ => (a, b),
        };
        for said in [a, b] {
            let said = said.trim_matches(|c: char| !c.is_alphanumeric() && c != '+');
            let folded = fold(said).split_whitespace().collect::<Vec<_>>().join("");
            if folded.is_empty() {
                continue;
            }
            all.push(Word {
                said,
                means: meanings(&folded, table),
                number: words::number(&folded),
                folded,
            });
        }
    }
    all
}

fn meanings(word: &str, table: Words) -> Vec<Meaning> {
    let fits = |pattern: &str| match pattern.strip_suffix('*') {
        Some(stem) => word.starts_with(stem),
        None => word == pattern,
    };
    let exact: Vec<Meaning> = table
        .iter()
        .filter(|(_, all)| all.split(' ').any(fits))
        .map(|(m, _)| *m)
        .collect();
    if !exact.is_empty() || word.len() < 6 {
        return exact;
    }
    // One letter off, in a word long enough not to be another one. Never for what switches the TV off.
    let near =
        |pattern: &str| pattern.len() >= 6 && distance(word, pattern.trim_end_matches('*')) <= 1;
    table
        .iter()
        .filter(|(m, all)| !matches!(m, SwitchOff | Off) && all.split(' ').any(near))
        .map(|(m, _)| *m)
        .collect()
}

pub fn understand(text: &str, language: &str, apps: &[App]) -> Option<Command> {
    let words = read(text, words::of(language));
    if words.is_empty() || words.len() > 24 {
        return None;
    }
    let asks = words[0].is(Question);
    if !asks {
        if let Some(c) = about_an_app(&words, apps) {
            return Some(c);
        }
    }
    if let Some(c) = simple(&words) {
        return Some(c);
    }
    if asks {
        return None;
    }
    // "Search for ..." without an app.
    let first = words.iter().position(|w| !w.is(Filler))?;
    if words[first].is(Search) {
        let title = title(&words[first..]);
        return (!title.is_empty()).then_some(Command::Search(None, title));
    }
    None
}

/// Everything that needs neither an app nor a title.
fn simple(words: &[Word]) -> Option<Command> {
    let has = |m: Meaning| words.iter().any(|w| w.is(m));
    let only = |allowed: &[Meaning]| {
        words
            .iter()
            .filter(|w| w.number.is_none() && !w.is(Filler) && !allowed.iter().any(|m| w.is(*m)))
            .count()
    };
    // One word nobody knows is forgiven in a sentence of four; more make it a different sentence.
    let about = |allowed: &[Meaning]| only(allowed) * 4 <= words.len();
    if has(Question) {
        return None;
    }
    let number = words.iter().find_map(|w| w.number);
    let count = words.iter().filter(|w| !w.is(Filler)).count();

    // The one command nobody wants by mistake: it has to be complete, and nothing may be left over, not even a number or
    // an "at". "TV off" is one, "is the TV off" is not.
    let whole = has(SwitchOff) || (has(Off) && (has(Make) || (has(Tv) && words.len() == 2)));
    let named = has(Tv) || (has(SwitchOff) && count == 1);
    if whole && named && number.is_none() && only(&[Make, Off, SwitchOff, Tv]) == 0 {
        return Some(Command::PowerOff);
    }

    let volume = [Make, Off, Up, Down, Loud, Quiet, Too, Sound, On, Thing, Tv];
    if about(&volume) {
        if has(Too) && has(Loud) {
            return Some(Command::Quieter(3));
        }
        if has(Too) && has(Quiet) {
            return Some(Command::Louder(3));
        }
        // Before "off", which a "to" is sometimes heard as: "auf 20", "aus 20".
        if let (Some(n), true) = (number, has(Sound)) {
            return (n <= 100).then_some(Command::Volume(n));
        }
        // "Turn the heating up" is about something else.
        let clear = has(Sound) || has(Loud) || has(Quiet) || only(&volume) == 0;
        let steps = number.unwrap_or(3).clamp(1, 20);
        // "moins fort" has both.
        if has(Down) && clear {
            return Some(Command::Quieter(steps));
        }
        if has(Up) && clear {
            return Some(Command::Louder(steps));
        }
        if has(Quiet) && count <= 3 {
            return Some(Command::Quieter(3));
        }
    }
    if has(Unmute) && about(&[Unmute, Make, Sound, On, Tv]) {
        return Some(Command::Mute(false));
    }
    if (has(Mute) || (has(Sound) && has(Off))) && about(&[Mute, Make, Sound, Off, On, Tv]) {
        return Some(Command::Mute(true));
    }
    if has(Sound) && has(On) && only(&[Sound, On, Make]) == 0 {
        return Some(Command::Mute(false));
    }
    if let (true, Some(n)) = (has(Input), number) {
        if (1..=4).contains(&n) && about(&[Input, Make, Open, On]) {
            return Some(Command::Input(n));
        }
    }
    // Before going home and back, because "zurückspulen" has a "back" in it.
    let media = [
        Make, Thing, On, Play, Forward, Rewind, Back, Next, Previous, Pause, Resume, Open,
    ];
    if about(&media) {
        if has(Rewind) || (has(Back) && has(Forward)) {
            return Some(Command::Key(Key::Rewind));
        }
        if has(Next) {
            return Some(Command::Key(Key::Next));
        }
        if has(Previous) {
            return Some(Command::Key(Key::Previous));
        }
        if has(Pause) {
            return Some(Command::Key(Key::Pause));
        }
        if has(Resume) {
            return Some(Command::Key(Key::Play));
        }
        if has(Forward) {
            return Some(Command::Key(Key::Forward));
        }
    }
    if has(Home) && about(&[Home, Make, Open, On, Back]) {
        return Some(Command::Home);
    }
    if has(Back) && about(&[Back, Make, On]) {
        return Some(Command::Key(Key::Back));
    }
    // "Close it", "play", "start playback".
    if has(Close) && count <= 2 && only(&[Close, Thing]) == 0 {
        return Some(Command::Close(None));
    }
    if has(Play) && only(&[Play, Thing, Make, On]) == 0 && (count == 1 || has(Thing)) {
        return Some(Command::Key(Key::Play));
    }
    None
}

fn about_an_app(words: &[Word], apps: &[App]) -> Option<Command> {
    let (from, to, app) = find_app(words, apps)?;
    let app = app.clone();
    let before = &words[..from];
    let after = &words[to..];
    let linked = before.last().is_some_and(|w| w.is(On));
    let rest: Vec<&Word> = before.iter().chain(after).collect();
    let has = |m: Meaning| rest.iter().any(|w| w.is(m));
    if rest.iter().any(|w| w.is(Question) && !w.is(On)) && !has(Search) {
        return None;
    }
    if rest.iter().all(|w| w.is(Filler)) {
        return Some(Command::Open(app));
    }
    if has(Close) || (has(Off) && !has(Open) && !has(Play)) {
        let nothing_else = rest.iter().all(|w| {
            [Filler, Close, Off, Make, On, SwitchOff]
                .iter()
                .any(|m| w.is(*m))
        });
        return nothing_else.then_some(Command::Close(Some(app)));
    }
    // "Search YouTube for ..." and "play ... on YouTube": what is left without the little word before the app.
    let before = if linked { &before[..from - 1] } else { before };
    let verb = before.iter().chain(after).find(|w| !w.is(Filler))?;
    let asked = [Open, Play, Search].iter().any(|m| verb.is(*m)) || verb.is(Make);
    if !asked && !linked {
        return None;
    }
    let title = [title(before), title(after)]
        .iter()
        .filter(|t| !t.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    Some(if title.is_empty() {
        Command::Open(app)
    } else {
        Command::Search(Some(app), title)
    })
}

/// What remains of "please play the film ... for me": the title as it was said.
fn title(words: &[Word]) -> String {
    const LEAD: [Meaning; 6] = [Open, Play, Search, Make, On, Filler];
    let verbs = [Open, Play, Search, Make];
    let mut words = words;
    let mut verb = false;
    while let Some(w) = words.first() {
        // "the film Alien" is called "Alien", but "The Walking Dead" keeps its article.
        let announced = w.is(Filler) && words.len() > 2 && words[1].is(Thing);
        if verb && announced {
            words = &words[2..];
            continue;
        }
        let goes = if verb {
            w.is(On) || is_small_talk(w)
        } else {
            LEAD.iter().any(|m| w.is(*m))
        };
        if !goes {
            break;
        }
        verb |= verbs.iter().any(|m| w.is(*m));
        words = &words[1..];
    }
    // "... abspielen", "... an", "... please"
    while let Some(w) = words.last() {
        let goes =
            is_small_talk(w) || (words.len() > 1 && w.is(On) && verb) || w.folded == "abspielen";
        if !goes {
            break;
        }
        words = &words[..words.len() - 1];
    }
    if words.iter().all(|w| w.is(Filler)) {
        return String::new();
    }
    words.iter().map(|w| w.said).collect::<Vec<_>>().join(" ")
}

fn is_small_talk(w: &Word) -> bool {
    matches!(
        w.folded.as_str(),
        "bitte"
            | "mal"
            | "doch"
            | "mir"
            | "uns"
            | "please"
            | "me"
            | "us"
            | "moi"
            | "svp"
            | "favor"
            | "nach"
            | "for"
    )
}

/// The app that was named: where in the sentence, and which one.
fn find_app<'a>(words: &[Word], apps: &'a [App]) -> Option<(usize, usize, &'a App)> {
    let mut best: Option<(f32, usize, usize, &App)> = None;
    for app in apps {
        let title = fold(&app.title);
        let parts: Vec<String> = title.split_whitespace().map(by_sound).collect();
        let whole = parts.concat();
        if whole.len() < 2 {
            continue;
        }
        for from in 0..words.len() {
            let mut heard = String::new();
            for to in from + 1..=words.len().min(from + 4) {
                heard.push_str(&by_sound(&words[to - 1].folded));
                let mut score = likeness(&heard, &whole);
                if to == from + 1 && !is_common(&words[from]) {
                    // "Disney" for "Disney+", "Mediathek" for "ARD Mediathek".
                    let part = parts
                        .iter()
                        .filter(|p| p.len() >= 4 && !GENERIC.contains(&p.as_str()));
                    score = part
                        .map(|p| likeness(&heard, p) * 0.9)
                        .fold(score, f32::max);
                }
                let better = match &best {
                    None => true,
                    Some((s, f, t, _)) => score > *s || (score == *s && to - from > t - f),
                };
                if score >= 0.74 && better {
                    best = Some((score, from, to, app));
                }
            }
        }
    }
    best.map(|(_, from, to, app)| (from, to, app))
}

/// Words in names of apps that say nothing about which one. Spelled by sound.
const GENERIC: [&str; 10] = [
    "video",
    "plus",
    "kanels",
    "television",
    "player",
    "stream",
    "music",
    "musik",
    "live",
    "sentral",
];

/// A word with a meaning of its own is no short form of an app's name.
fn is_common(w: &Word) -> bool {
    !w.means.is_empty()
}

/// Spelled so that what sounds alike looks alike, in any of our languages.
fn by_sound(word: &str) -> String {
    let word = word
        .replace("sch", "sh")
        .replace("ph", "f")
        .replace("ck", "k")
        .replace("th", "t")
        .replace("ou", "u")
        .replace("qu", "kw");
    let mut out = String::new();
    let all: Vec<char> = word.chars().filter(|c| c.is_alphanumeric()).collect();
    for (i, c) in all.iter().enumerate() {
        let c = match c {
            'c' if matches!(all.get(i + 1), Some('e' | 'i' | 'y')) => 's',
            'c' => 'k',
            'y' | 'j' => 'i',
            'z' => 's',
            c => *c,
        };
        if !out.ends_with(c) || c.is_ascii_digit() {
            out.push(c);
        }
    }
    out
}

fn likeness(a: &str, b: &str) -> f32 {
    let longest = a.chars().count().max(b.chars().count());
    // Three letters are either right or another word.
    if longest <= 3 {
        return if a == b { 1.0 } else { 0.0 };
    }
    1.0 - distance(a, b) as f32 / longest as f32
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = i;
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let change = corner + usize::from(x != *y);
            corner = row[j + 1];
            row[j + 1] = change.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// If the sentence begins with `name`, what comes after it. For handing on to somebody else.
pub fn addressed<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let (wanted, text) = (fold(name), text.trim_start());
    let wanted = wanted.trim();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let heard = fold(&text[..end]);
    let (heard, close) = (heard.trim(), usize::from(wanted.len() >= 4));
    (!wanted.is_empty() && distance(heard, wanted) <= close).then(|| text[end..].trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> Vec<App> {
        [
            ("netflix", "Netflix"),
            ("youtube.leanback.v4", "YouTube"),
            ("com.disney.disneyplus-prod", "Disney+"),
            ("amazon", "Prime Video"),
            ("ard", "ARD Mediathek"),
            ("spotify", "Spotify - Music and Podcasts"),
            ("com.webos.app.browser", "Web Browser"),
        ]
        .map(|(id, title)| App {
            id: id.into(),
            title: title.into(),
            asks: String::new(),
        })
        .into()
    }

    /// Short enough to read in a table of examples.
    fn say(language: &str, text: &str) -> String {
        match understand(text, language, &apps()) {
            None => "-".into(),
            Some(Command::Open(a)) => format!("open {}", a.id),
            Some(Command::Close(a)) => format!("close {}", a.map_or("it".into(), |a| a.id)),
            Some(Command::Search(a, t)) => format!("search {} {t}", a.map_or("?".into(), |a| a.id)),
            Some(Command::Key(k)) => format!("{k:?}"),
            Some(c) => format!("{c:?}"),
        }
    }

    fn check(language: &str, examples: &[(&str, &str)]) {
        let wrong: Vec<String> = examples
            .iter()
            .filter(|(text, wanted)| say(language, text) != *wanted)
            .map(|(text, wanted)| format!("{text:?}: {} instead of {wanted}", say(language, text)))
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn english() {
        check(
            "en",
            &[
                ("Open YouTube.", "open youtube.leanback.v4"),
                ("YouTube", "open youtube.leanback.v4"),
                ("Could you please open Netflix?", "open netflix"),
                (
                    "Play \"Stranger Things\" on Netflix.",
                    "search netflix Stranger Things",
                ),
                (
                    "Play The Walking Dead on Netflix",
                    "search netflix The Walking Dead",
                ),
                (
                    "Search for lo-Fi music on YouTube.",
                    "search youtube.leanback.v4 lo-Fi music",
                ),
                (
                    "Search YouTube for cat videos",
                    "search youtube.leanback.v4 cat videos",
                ),
                ("Search for cat videos", "search ? cat videos"),
                ("Open Disney Plus", "open com.disney.disneyplus-prod"),
                ("Start Prime Video", "open amazon"),
                ("Close Netflix", "close netflix"),
                ("Turn it up a bit.", "Louder(3)"),
                ("It's too loud.", "Quieter(3)"),
                ("Louder", "Louder(3)"),
                ("Set the volume to 20.", "Volume(20)"),
                ("Volume twenty", "Volume(20)"),
                ("Mute.", "Mute(true)"),
                ("Turn the sound off", "Mute(true)"),
                ("Unmute", "Mute(false)"),
                ("Pause", "Pause"),
                ("Stop the movie", "Pause"),
                ("Resume.", "Play"),
                ("Play", "Play"),
                ("Fast forward!", "Forward"),
                ("Rewind!", "Rewind"),
                ("Next episode", "Next"),
                ("Go back", "Back"),
                ("Turn off the TV.", "PowerOff"),
                ("TV off", "PowerOff"),
                ("Switch to HDMI 2.", "Input(2)"),
                ("Go home.", "Home"),
            ],
        );
    }

    #[test]
    fn german() {
        check(
            "de",
            &[
                ("Starte YouTube.", "open youtube.leanback.v4"),
                ("Starter YouTube.", "open youtube.leanback.v4"),
                ("Kannst du bitte mal Netflix öffnen?", "open netflix"),
                ("Mach YouTube an", "open youtube.leanback.v4"),
                (
                    "Starte The Walking Dead auf Netflix.",
                    "search netflix The Walking Dead",
                ),
                (
                    "Ich möchte Breaking Bad auf Netflix schauen",
                    "search netflix Breaking Bad",
                ),
                (
                    "Suche Lofi Musik auf YouTube.",
                    "search youtube.leanback.v4 Lofi Musik",
                ),
                (
                    "Suche auf YouTube nach Katzenvideos",
                    "search youtube.leanback.v4 Katzenvideos",
                ),
                (
                    "Spiel das Video Gangnam Style auf YouTube",
                    "search youtube.leanback.v4 Gangnam Style",
                ),
                ("Starte prima Video.", "open amazon"),
                ("Öffne die Mediathek.", "open ard"),
                ("Öffne Disney Plus.", "open com.disney.disneyplus-prod"),
                ("Schließe YouTube.", "close youtube.leanback.v4"),
                ("Mach lauter.", "Louder(3)"),
                ("Macht lauter.", "Louder(3)"),
                ("Mach mal bitte ein bisschen leiser", "Quieter(3)"),
                ("Das ist mir zu laut", "Quieter(3)"),
                ("Das ist zu leise", "Louder(3)"),
                ("Lautstärke auf 20.", "Volume(20)"),
                ("Lautstärke auf zwanzig", "Volume(20)"),
                ("Lautstärke aus 20 Stärken", "Volume(20)"),
                (
                    "Spielstranger Things auf Netflix.",
                    "search netflix stranger Things",
                ),
                ("Stumm.", "Mute(true)"),
                ("Mach den Ton aus", "Mute(true)"),
                ("Mach den Ton an", "Mute(false)"),
                ("Pause.", "Pause"),
                ("Stoppe die Wiedergabe", "Pause"),
                ("Halte den Film an", "Pause"),
                ("Weiter.", "Play"),
                ("Starte die Wiedergabe", "Play"),
                ("Spiel weiter", "Play"),
                ("Vorspulen", "Forward"),
                ("Spul mal vor", "Forward"),
                ("Zurückspulen", "Rewind"),
                ("Spul ein bisschen zurück", "Rewind"),
                ("Nächste Folge", "Next"),
                ("Zurück", "Back"),
                ("Schalte den Fernseher aus.", "PowerOff"),
                ("Mach den Fernseher aus", "PowerOff"),
                ("Ausschalten", "PowerOff"),
                ("Wechsel auf ADMI2.", "Input(2)"),
                ("Wechsle auf HDMI 2.", "Input(2)"),
                ("Geh zum Startbildschirm.", "Home"),
            ],
        );
    }

    #[test]
    fn french_and_spanish() {
        check(
            "fr",
            &[
                ("Ouvre YouTube.", "open youtube.leanback.v4"),
                (
                    "Lance Stranger Things sur Netflix",
                    "search netflix Stranger Things",
                ),
                (
                    "Cherche du jazz sur YouTube",
                    "search youtube.leanback.v4 du jazz",
                ),
                ("Plus fort", "Louder(3)"),
                ("Moins fort", "Quieter(3)"),
                ("C'est trop fort", "Quieter(3)"),
                ("Mets le volume à 20", "Volume(20)"),
                ("Coupe le son", "Mute(true)"),
                ("Pause", "Pause"),
                ("Éteins la télé", "PowerOff"),
            ],
        );
        check(
            "es",
            &[
                ("Abre Netflix", "open netflix"),
                (
                    "Busca música jazz en YouTube",
                    "search youtube.leanback.v4 música jazz",
                ),
                ("Sube el volumen", "Louder(3)"),
                ("Baja el volumen", "Quieter(3)"),
                ("Silencio", "Mute(true)"),
                ("Pon salsa en YouTube", "search youtube.leanback.v4 salsa"),
                ("Pausa", "Pause"),
                ("Apaga la tele", "PowerOff"),
            ],
        );
    }

    /// Everything here would be worse done than not done.
    #[test]
    fn what_is_no_command() {
        for (language, text) in [
            ("en", "What's the weather tomorrow?"),
            ("en", "How loud is an aeroplane?"),
            ("en", "Turn off the light in the kitchen"),
            ("en", "Turn off the kitchen light"),
            ("en", "Don't turn off the TV"),
            ("en", "Off"),
            ("en", "Turn off the TV at 10"),
            ("en", "Is the TV off?"),
            ("en", "The end"),
            ("en", "Leave it"),
            ("en", "Turn the heating up"),
            ("de", "Schalte den Fernseher um 10 aus"),
            ("de", "Ich gehe ab und zu fernsehen"),
            ("de", "Schließlich"),
            ("de", "Dreh die Heizung hoch"),
            ("de", "Mach die Rollläden runter"),
            ("fr", "Éteins la télé à 10"),
            ("fr", "Un couple à la télé"),
            ("es", "Salud"),
            ("en", "I was at home yesterday with my whole family"),
            ("en", "What is Netflix?"),
            ("de", "Jarvis, wie wird das Wetter morgen?"),
            ("de", "Schalte das Licht im Wohnzimmer aus"),
            ("de", "Mach das Licht aus"),
            ("de", "Schalte den Fernseher nicht aus"),
            ("de", "Schalte den Fernseher im Schlafzimmer aus"),
            ("de", "Aus."),
            ("de", "Wie laut ist ein Flugzeug?"),
            ("de", "Erzähl mir etwas über den Film"),
            ("de", "Was läuft heute auf Netflix?"),
            ("de", "Schreib Anna, dass ich später komme"),
            ("de", ""),
            ("fr", "Quel temps fera-t-il demain ?"),
            ("es", "¿Qué tiempo hará mañana?"),
        ] {
            assert_eq!(say(language, text), "-", "{language}: {text}");
        }
    }

    #[test]
    fn a_name_at_the_beginning_hands_the_rest_on() {
        assert_eq!(
            addressed("Jarvis, wie spät ist es?", "jarvis"),
            Some("wie spät ist es?")
        );
        assert_eq!(addressed("Jarvi wie spät", "Jarvis"), Some("wie spät"));
        assert_eq!(addressed("Jarvis", "Jarvis"), Some(""));
        assert_eq!(addressed("Hallo Jarvis", "Jarvis"), None);
        assert_eq!(addressed("Hallo", ""), None);
    }
}
