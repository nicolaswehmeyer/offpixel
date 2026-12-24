//! Photos and videos from a server of the user's own. The address may lead to
//!
//!   a folder          whose file list the web server shows; folders in it are read too
//!   a text file       with one file per line, for servers that show no lists
//!   a single file     a photo or a video
//!   a `catalog.json`  with names, categories and stills, see docs/backgrounds.md
//!
//! Whatever it is, the result is a catalogue as [`crate::wall::Wall`] takes it, with full addresses.

use crate::net::{self, encode, Fault};
use offpixel_json::Value;

/// Enough for a large collection; the end of a list that would never end.
const MAX_FILES: usize = 1000;
const MAX_FOLDERS: usize = 40;
const MAX_DEPTH: usize = 3;
const MAX_LIST: usize = 4 << 20;

const VIDEOS: [&str; 4] = ["mp4", "m4v", "mov", "mkv"];
const PHOTOS: [&str; 3] = ["jpg", "jpeg", "png"];

/// How reading the server went, for the settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Source {
    /// No server.
    #[default]
    None,
    Reading,
    Found {
        videos: usize,
        photos: usize,
    },
    Failed(Problem),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    /// Not an address.
    Address,
    Https,
    Unreachable,
    Locked,
    Missing,
    /// Answers, but neither with a list nor with files we can show.
    Empty,
}

impl Problem {
    /// What is wrong, and what to do about it.
    pub fn text(self) -> (&'static str, &'static str) {
        match self {
            Problem::Address => ("Address Not Valid", "An address looks like this: 192.168.0.20:8080/pictures"),
            Problem::Https => ("https Not Supported", "Offpixel reads from servers in your home network. Use an address that starts with http://."),
            Problem::Unreachable => ("Server Not Reachable", "Is the server turned on and in the same network as the TV? Offpixel keeps trying."),
            Problem::Locked => ("Password Required", "Offpixel can only read folders that open without a password."),
            Problem::Missing => ("Folder Not Found", "The server answers, but there is nothing at this address."),
            Problem::Empty => ("No Photos or Videos", "The folder has to show a list of its files when you open it in a browser. Offpixel plays MP4 videos and shows JPEG and PNG photos."),
        }
    }
}

impl From<Fault> for Problem {
    fn from(fault: Fault) -> Problem {
        match fault {
            Fault::Https => Problem::Https,
            Fault::Status(401 | 403) => Problem::Locked,
            Fault::Status(404 | 410) => Problem::Missing,
            Fault::Address => Problem::Address,
            Fault::Status(_) | Fault::Silence => Problem::Unreachable,
        }
    }
}

/// What people type, as a full address: `nas/pictures` is `http://nas/pictures`.
pub fn address(typed: &str) -> Result<String, Problem> {
    let typed = typed.trim();
    let rest = match typed.split_once("://") {
        Some((scheme, rest)) => match scheme.to_ascii_lowercase().as_str() {
            "http" => rest,
            "https" => return Err(Problem::Https),
            _ => return Err(Problem::Address),
        },
        None => typed,
    };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let name = host.split(':').next().unwrap_or_default();
    let odd = |c: char| !(c.is_alphanumeric() || "-._:".contains(c));
    if name.is_empty() || host.contains(odd) {
        return Err(Problem::Address);
    }
    Ok(clean(&format!(
        "http://{host}{}",
        if path.is_empty() { "/" } else { path }
    )))
}

/// Read what the address leads to.
pub fn read(typed: &str) -> Result<Value, Problem> {
    read_with(typed, |url| net::open(url, MAX_LIST))
}

/// The same with any way of opening an address; it returns the body and the address it finally came from.
fn read_with(
    typed: &str,
    open: impl Fn(&str) -> Result<(String, Vec<u8>), Fault>,
) -> Result<Value, Problem> {
    let start = address(typed)?;
    if kind(&start).is_some() {
        return Ok(catalogue(vec![start.clone()], &start));
    }
    let (url, body) = open(&start)?;
    let text = String::from_utf8_lossy(&body);
    if let Ok(v) = offpixel_json::parse(text.trim()) {
        return match v.get("items") {
            Some(Value::Arr(items)) if !items.is_empty() => Ok(absolute(items, &url)),
            _ => Err(Problem::Empty),
        };
    }
    let mut files = Vec::new();
    if text.to_ascii_lowercase().contains("<a ") {
        // The folders still to be read, and how deep they are.
        let mut folders = vec![(url.clone(), text.into_owned(), 0)];
        let mut opened = 1;
        while let Some((folder, html, depth)) = folders.pop() {
            for link in links(&html).filter_map(|l| resolve(&folder, &l)) {
                if kind(&link).is_some() {
                    files.push(link);
                } else if link.ends_with('/')
                    && link.len() > folder.len()
                    && link.starts_with(&folder)
                    && depth < MAX_DEPTH
                    && opened < MAX_FOLDERS
                    && files.len() < MAX_FILES
                {
                    opened += 1;
                    if let Ok((url, body)) = open(&link) {
                        folders.push((url, String::from_utf8_lossy(&body).into_owned(), depth + 1));
                    }
                }
            }
        }
    } else {
        let lines = text.lines().map(str::trim);
        let lines = lines.filter(|l| !l.is_empty() && !l.starts_with('#'));
        files.extend(
            lines
                .filter_map(|l| resolve(&url, l))
                .filter(|l| kind(l).is_some()),
        );
    }
    files.sort_by_key(|f| sort_key(f));
    files.dedup();
    files.truncate(MAX_FILES);
    if files.is_empty() {
        return Err(Problem::Empty);
    }
    Ok(catalogue(files, &url))
}

/// A catalogue without entries.
pub fn nothing() -> Value {
    catalogue(Vec::new(), "")
}

pub fn count(catalogue: &Value) -> Source {
    let Some(Value::Arr(items)) = catalogue.get("items") else {
        return Source::Failed(Problem::Empty);
    };
    let is_photo = |i: &&Value| {
        i.get("file")
            .and_then(Value::as_str)
            .unwrap_or("")
            .is_empty()
    };
    let photos = items.iter().filter(is_photo).count();
    Source::Found {
        videos: items.len() - photos,
        photos,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Video,
    Photo,
}

fn kind(url: &str) -> Option<Kind> {
    let file = file_name(url);
    // Leftovers of macOS and of NAS systems, which look like pictures but are none.
    if file.starts_with('.') || url.contains("/@eaDir/") {
        return None;
    }
    let end = file.rsplit_once('.')?.1.to_ascii_lowercase();
    if VIDEOS.contains(&end.as_str()) {
        Some(Kind::Video)
    } else if PHOTOS.contains(&end.as_str()) {
        Some(Kind::Photo)
    } else {
        None
    }
}

fn file_name(url: &str) -> &str {
    let path = url.split_once("://").map_or(url, |(_, rest)| rest);
    path.rsplit_once('/').map_or("", |(_, file)| file)
}

fn stem(url: &str) -> &str {
    let end = url.len() - file_name(url).len();
    url[end..].rfind('.').map_or(url, |dot| &url[..end + dot])
}

/// Entries for these files. A photo named like a video is its still, not a picture of its own.
fn catalogue(files: Vec<String>, root: &str) -> Value {
    let folder = &root[..root.rfind('/').map_or(0, |i| i + 1)];
    let is = |f: &str, k: Kind| kind(f) == Some(k);
    let mut items = Vec::new();
    for file in &files {
        let twin = |k: Kind| {
            files
                .iter()
                .find(|f| *f != file && stem(f) == stem(file) && is(f, k))
        };
        let (video, picture) = if is(file, Kind::Video) {
            (file.as_str(), twin(Kind::Photo).map_or("", |f| f))
        } else if twin(Kind::Video).is_some() {
            continue;
        } else {
            ("", file.as_str())
        };
        let below = file.strip_prefix(folder).unwrap_or("");
        let category = below.split_once('/').map_or("", |(first, _)| first);
        items.push(entry(
            &id(file),
            &readable(file_name(stem(file))),
            &readable(category),
            video,
            picture,
        ));
    }
    Value::Obj(
        [("items".to_owned(), Value::Arr(items))]
            .into_iter()
            .collect(),
    )
}

fn entry(id: &str, name: &str, category: &str, file: &str, poster: &str) -> Value {
    let fields = [
        ("id", id),
        ("name", name),
        ("category", category),
        ("file", file),
        ("poster", poster),
    ];
    let fields = fields.map(|(k, v)| (k.to_owned(), Value::Str(v.to_owned())));
    Value::Obj(fields.into_iter().collect())
}

/// A catalogue written by hand: its files are relative to it.
fn absolute(items: &[Value], url: &str) -> Value {
    let entries = items.iter().map(|i| {
        let text = |k: &str| i.get(k).and_then(Value::as_str).unwrap_or("");
        let full = |k: &str| match text(k) {
            "" => String::new(),
            file => resolve(url, file).unwrap_or_default(),
        };
        entry(
            text("id"),
            text("name"),
            text("category"),
            &full("file"),
            &full("poster"),
        )
    });
    Value::Obj(
        [("items".to_owned(), Value::Arr(entries.collect()))]
            .into_iter()
            .collect(),
    )
}

/// Every `href` of a page.
fn links(html: &str) -> impl Iterator<Item = String> + '_ {
    let lower = html.to_ascii_lowercase(); // same length, so positions fit
    let mut at = 0;
    std::iter::from_fn(move || loop {
        at += lower[at..].find("href=")? + 5;
        let rest = &html[at..];
        let quote = rest.chars().next()?;
        if quote == '"' || quote == '\'' {
            let end = rest[1..].find(quote)?;
            return Some(rest[1..=end].replace("&amp;", "&").replace("&#39;", "'"));
        }
    })
}

/// The full address of a link found on the page `base`; nothing for what leads elsewhere.
fn resolve(base: &str, link: &str) -> Option<String> {
    let link = link.trim();
    let bare = &link[..link.find(['?', '#']).unwrap_or(link.len())];
    let bare = bare.trim_start_matches("./");
    if bare.is_empty() || bare.split('/').any(|part| part == "..") {
        return None;
    }
    let host_end = "http://".len() + base.strip_prefix("http://")?.find('/')?;
    let full = if bare.starts_with("http://") {
        bare.to_owned()
    } else if bare.starts_with("//") || bare.split('/').next()?.contains(':') {
        return None;
    } else if bare.starts_with('/') {
        format!("{}{bare}", &base[..host_end])
    } else {
        format!("{}{bare}", &base[..=base.rfind('/')?])
    };
    Some(clean(&full))
}

/// Percent-encode what may not stand in an address, and leave alone what is encoded already.
fn clean(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        if c.is_ascii_graphic() && !"\"<>\\^`{|}".contains(c) {
            out.push(c);
        } else {
            out.push_str(&encode(c.encode_utf8(&mut [0; 4])));
        }
    }
    out
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = s.get(i + 1..i + 3).filter(|_| bytes[i] == b'%');
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `coast_in%20the-morning` as people write it.
fn readable(name: &str) -> String {
    let words = decode(name).replace(['_', '-', '+'], " ");
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The number a camera gave, like `IMG 2034` or `20260714 183012`. Nothing to show under a picture.
pub fn is_camera_name(name: &str) -> bool {
    let known = [
        "img", "dsc", "dscn", "dscf", "pxl", "mvi", "vid", "mov", "gopr", "dji", "photo", "video",
    ];
    name.split(' ').all(|w| {
        let letters =
            w.trim_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '(' || c == ')');
        letters.len() < 2 || known.contains(&letters.to_ascii_lowercase().as_str())
    })
}

/// The same for the same address, so that order and selection survive. (FNV-1a)
fn id(url: &str) -> String {
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
    });
    format!("s{hash:016x}")
}

/// Sorts `2.jpg` before `10.jpg`.
fn sort_key(url: &str) -> String {
    let mut out = String::new();
    let mut digits = String::new();
    for c in decode(url).to_lowercase().chars().chain(['\0']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out.push_str(&format!("{digits:0>20}"));
            digits.clear();
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server with these pages.
    fn server<'a>(
        pages: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&str) -> Result<(String, Vec<u8>), Fault> + 'a {
        move |url| {
            let page = pages.iter().find(|(u, _)| *u == url);
            page.map(|(u, body)| ((*u).to_owned(), body.as_bytes().to_vec()))
                .ok_or(Fault::Status(404))
        }
    }

    fn list(v: &Value) -> Vec<[String; 4]> {
        let Some(Value::Arr(items)) = v.get("items") else {
            panic!()
        };
        let text = |i: &Value, k: &str| i.get(k).unwrap().as_str().unwrap().to_owned();
        items
            .iter()
            .map(|i| ["name", "category", "file", "poster"].map(|k| text(i, k)))
            .collect()
    }

    #[test]
    fn addresses_as_people_type_them() {
        for (typed, full) in [
            ("nas", "http://nas/"),
            (
                " 192.168.0.20:8080/My Pictures ",
                "http://192.168.0.20:8080/My%20Pictures",
            ),
            ("HTTP://nas.local/a/", "http://nas.local/a/"),
            ("http://nas/a%20b", "http://nas/a%20b"),
        ] {
            assert_eq!(address(typed).as_deref(), Ok(full), "{typed}");
        }
        assert_eq!(address("https://nas/"), Err(Problem::Https));
        for wrong in [
            "",
            "smb://nas/a",
            r"\\nas\a",
            "/volume1/photo",
            "http://",
            "two words",
        ] {
            assert_eq!(address(wrong), Err(Problem::Address), "{wrong}");
        }
    }

    #[test]
    fn reads_the_file_list_of_common_servers() {
        // As nginx, Apache, Python and Caddy write them, with their links for sorting and to the folder above.
        let pages = [
            (
                "http://n/tv/",
                r#"<a href="../">../</a><a HREF='?C=M;O=A'>Date</a><a href="10.jpg">10</a><a href="2.jpg">2</a>
                <a href="/tv/Sea%20side/">Sea side/</a><a href="/">Up</a><a href=".hidden.jpg">h</a><a href="notes.txt">n</a>
                <a href="./fire_place.MP4?x=1&amp;y=2">f</a><a href="fire_place.jpg">still</a><a href="https://caddyserver.com/a.png">c</a>"#,
            ),
            (
                "http://n/tv/Sea%20side/",
                r#"<a href="/tv/">Parent</a><a href="Wellen ä.mp4">w</a>"#,
            ),
        ];
        let got = read_with("n/tv/", server(&pages)).unwrap();
        let expected = [
            ["2", "", "", "http://n/tv/2.jpg"],
            ["10", "", "", "http://n/tv/10.jpg"],
            [
                "fire place",
                "",
                "http://n/tv/fire_place.MP4",
                "http://n/tv/fire_place.jpg",
            ],
            [
                "Wellen ä",
                "Sea side",
                "http://n/tv/Sea%20side/Wellen%20%C3%A4.mp4",
                "",
            ],
        ];
        assert_eq!(list(&got), expected.map(|e| e.map(str::to_owned)));
        assert_eq!(
            count(&got),
            Source::Found {
                videos: 2,
                photos: 2
            }
        );
    }

    #[test]
    fn reads_a_text_file_and_a_single_file() {
        let pages = [(
            "http://h:8123/local/list.txt",
            "#EXTM3U\n\nbeach.mp4\r\nhttp://other/b.png\n/local/c.jpeg\nreadme.md\n",
        )];
        let got = read_with("h:8123/local/list.txt", server(&pages)).unwrap();
        let addresses: Vec<String> = list(&got).into_iter().map(|[_, _, f, p]| f + &p).collect();
        assert_eq!(
            addresses,
            [
                "http://h:8123/local/beach.mp4",
                "http://h:8123/local/c.jpeg",
                "http://other/b.png"
            ]
        );
        let one = read_with("h/a/clip.mp4", server(&[])).unwrap();
        assert_eq!(list(&one)[0][2], "http://h/a/clip.mp4");
    }

    #[test]
    fn a_catalogue_keeps_its_own_names() {
        let pages = [(
            "http://h/v/catalog.json",
            r#"{"items":[{"id":"coast","name":"Coast","file":"c.mov","poster":"p/c.jpg"}]}"#,
        )];
        let got = read_with("http://h/v/catalog.json", server(&pages)).unwrap();
        assert_eq!(
            list(&got),
            [["Coast", "", "http://h/v/c.mov", "http://h/v/p/c.jpg"].map(str::to_owned)]
        );
        assert_eq!(
            got.path(&["items"]).map(|_| count(&got)),
            Some(Source::Found {
                videos: 1,
                photos: 0
            })
        );
    }

    #[test]
    fn says_what_is_wrong() {
        let pages = [
            ("http://h/", "<html>It works!</html>"),
            ("http://h/x", "{\"a\":1}"),
        ];
        assert_eq!(read_with("h", server(&pages)), Err(Problem::Empty));
        assert_eq!(read_with("h/x", server(&pages)), Err(Problem::Empty));
        assert_eq!(read_with("h/none", server(&pages)), Err(Problem::Missing));
        assert_eq!(
            read_with("h", |_| Err(Fault::Status(403))),
            Err(Problem::Locked)
        );
        assert_eq!(
            read_with("h", |_| Err(Fault::Silence)),
            Err(Problem::Unreachable)
        );
    }

    #[test]
    fn a_loop_of_folders_comes_to_an_end() {
        let endless = |url: &str| {
            Ok((
                url.to_owned(),
                br#"<a href="again/">x</a><a href="more/">y</a><a href="a.jpg">z</a>"#.to_vec(),
            ))
        };
        let Ok(v) = read_with("h", endless) else {
            panic!()
        };
        assert!(list(&v).len() <= MAX_FOLDERS);
    }

    #[test]
    fn numbers_of_cameras_are_no_titles() {
        for n in [
            "IMG 2034",
            "20260714 183012",
            "DSCF0012",
            "PXL 20260101 120000",
            "1",
        ] {
            assert!(is_camera_name(n), "{n}");
        }
        for n in ["Coast", "Norway 2025", "Oma"] {
            assert!(!is_camera_name(n), "{n}");
        }
    }
}
