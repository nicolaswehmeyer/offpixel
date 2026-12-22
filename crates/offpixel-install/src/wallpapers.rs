//! Wallpapers stored on the TV. They live in the app's folder: `<id>.mp4`, its first frame as `<id>.jpg`,
//! or only the latter for a photo, a small `<id>-thumb.jpg` for the settings menu, and `catalog.json`, which lists them.

use crate::packages::{self, Package};
use crate::shell::Ssh;
use crate::{Event, Installer, Tv};
use offpixel_json::Value;
use std::path::Path;

const DIR: &str = "/media/developer/apps/usr/palm/applications/org.webosbrew.offpixel/wallpapers";
/// Left free on the TV, so that apps can still be installed and updated.
const RESERVE_MB: u64 = 200;

/// Six videos made from NASA footage by `build/wallpapers.py`.
pub const PACK: Package = packages::WALLPAPERS;

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: String,
    pub name: String,
    pub category: String,
    /// A picture without a video.
    pub photo: bool,
}

pub struct Stored {
    pub clips: Vec<Clip>,
    pub free_mb: u64,
}

/// A video or photo of the user's own, prepared by the app.
pub struct Own<'a> {
    pub name: &'a str,
    /// Nothing for a photo.
    pub video: Option<&'a Path>,
    pub still: &'a [u8],
    pub thumb: &'a [u8],
}

impl Installer<'_> {
    pub fn wallpapers(&self, tv: &Tv) -> Result<Stored, String> {
        stored(&self.enter(tv)?)
    }

    /// Fetch the free videos and copy them to the TV.
    pub fn add_pack(&self, tv: &Tv) -> Result<(), String> {
        let ssh = self.enter(tv)?;
        let dir = self.dir.join("packages");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = packages::fetch(&PACK, &dir)?;
        let before = stored(&ssh)?;
        room_for(&file, before.free_mb)?;
        ssh.run(&format!("mkdir -p {DIR}"))?;
        // The pack brings a catalogue of its own; what was there before goes in front of it again.
        ssh.send_slowly(&format!("tar -xf - -C {DIR}"), &file, &|p| self.progress(p))?;
        let mut clips = before.clips;
        for clip in stored(&ssh)?.clips {
            if !clips.iter().any(|c| c.id == clip.id) {
                clips.push(clip);
            }
        }
        write(&ssh, &self.dir, &clips)?;
        // It is large and can be fetched again at any time.
        let _ = std::fs::remove_file(&file);
        Ok(())
    }

    pub fn add_own(&self, tv: &Tv, own: &Own) -> Result<(), String> {
        let ssh = self.enter(tv)?;
        let Stored { mut clips, free_mb } = stored(&ssh)?;
        if let Some(video) = own.video {
            room_for(video, free_mb)?;
        }
        let id = new_id(own.name, &clips);
        ssh.run(&format!("mkdir -p {DIR}"))?;
        for (bytes, name) in [
            (own.still, format!("{id}.jpg")),
            (own.thumb, format!("{id}-thumb.jpg")),
        ] {
            let copy = self.dir.join("wallpaper.jpg");
            std::fs::write(&copy, bytes).map_err(|e| e.to_string())?;
            ssh.send(&format!("cat > {DIR}/{name}"), &copy)?;
            let _ = std::fs::remove_file(&copy);
        }
        let put = format!("cat > {DIR}/{id}.part && mv {DIR}/{id}.part {DIR}/{id}.mp4");
        if let Some(video) = own.video {
            ssh.send_slowly(&put, video, &|p| self.progress(p))?;
        }
        clips.push(Clip {
            id,
            name: own.name.trim().to_owned(),
            category: String::new(),
            photo: own.video.is_none(),
        });
        write(&ssh, &self.dir, &clips)
    }

    pub fn remove_wallpaper(&self, tv: &Tv, id: &str) -> Result<(), String> {
        let ssh = self.enter(tv)?;
        let mut clips = stored(&ssh)?.clips;
        if !clips.iter().any(|c| c.id == id) || !is_id(id) {
            return Err("This video is not on the TV.".into());
        }
        clips.retain(|c| c.id != id);
        write(&ssh, &self.dir, &clips)?;
        ssh.run(&format!(
            "cd {DIR} && rm -f {id}.mp4 {id}.jpg {id}-thumb.jpg"
        ))
        .map(drop)
    }

    fn enter(&self, tv: &Tv) -> Result<Ssh, String> {
        Ssh::open(tv.ip, &self.dir).ok_or_else(|| "The TV does not let this Mac in.".into())
    }

    fn progress(&self, percent: u32) {
        (self.emit)(Event::Progress(percent));
    }
}

fn stored(ssh: &Ssh) -> Result<Stored, String> {
    let out = ssh.run(&format!(
        "df -m /media/developer | tail -1; cat {DIR}/catalog.json 2>/dev/null; true"
    ))?;
    let (disk, catalog) = out.split_once('\n').unwrap_or((&out, ""));
    Ok(Stored {
        clips: clips(catalog),
        free_mb: free_mb(disk),
    })
}

/// Third column from the right end, wherever the device name breaks the line.
fn free_mb(df: &str) -> u64 {
    df.split_whitespace()
        .rev()
        .nth(2)
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn clips(catalog: &str) -> Vec<Clip> {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    match offpixel_json::parse(catalog)
        .ok()
        .as_ref()
        .and_then(|c| c.get("items"))
    {
        Some(Value::Arr(items)) => items
            .iter()
            .map(|i| Clip {
                id: text(i, "id"),
                name: text(i, "name"),
                category: text(i, "category"),
                photo: text(i, "file").is_empty(),
            })
            .filter(|c| is_id(&c.id))
            .collect(),
        _ => Vec::new(),
    }
}

/// Write the catalogue and tell the home screen that it changed.
fn write(ssh: &Ssh, dir: &Path, clips: &[Clip]) -> Result<(), String> {
    let items: Vec<String> = clips
        .iter()
        .map(|c| {
            let q = offpixel_ssap::quote;
            let file = if c.photo {
                String::new()
            } else {
                format!("{}.mp4", c.id)
            };
            let poster = format!("{}.jpg", c.id);
            format!(
                "{{\"id\":{},\"name\":{},\"category\":{},\"file\":{},\"poster\":{}}}",
                q(&c.id),
                q(&c.name),
                q(&c.category),
                q(&file),
                q(&poster)
            )
        })
        .collect();
    let copy = dir.join("catalog.json");
    std::fs::write(&copy, format!("{{\"items\":[{}]}}", items.join(",")))
        .map_err(|e| e.to_string())?;
    ssh.send(&format!("cat > {DIR}/catalog.new && mv {DIR}/catalog.new {DIR}/catalog.json && chmod -R a+rX {DIR}"), &copy)?;
    let _ = std::fs::remove_file(&copy);
    ssh.run(&crate::set_preference("wallpapers", "'$(date +%s)'"))
        .map(drop)
}

fn room_for(file: &Path, free_mb: u64) -> Result<(), String> {
    let size = std::fs::metadata(file).map_err(|e| e.to_string())?.len() / 1_000_000;
    if size + RESERVE_MB > free_mb {
        return Err(format!(
            "This needs {size} MB. The TV has {free_mb} MB free, and {RESERVE_MB} MB of that stay reserved for apps."
        ));
    }
    Ok(())
}

fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A file name made from the title, different from all others.
fn new_id(name: &str, taken: &[Clip]) -> String {
    let mut id: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(40)
        .collect();
    while id.contains("--") {
        id = id.replace("--", "-");
    }
    let base = match id.trim_matches('-') {
        "" => "video",
        id => id,
    };
    let free = |id: &String| !taken.iter().any(|c| c.id == *id);
    std::iter::once(base.to_owned())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(free)
        .expect("there is always another number")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: &str) -> Clip {
        Clip {
            id: id.into(),
            name: "x".into(),
            category: String::new(),
            photo: false,
        }
    }

    #[test]
    fn ids_are_safe_and_unique() {
        assert_eq!(
            new_id("Ostsee: Sommer/2026 & Co.", &[]),
            "ostsee-sommer-2026-co"
        );
        assert_eq!(new_id("$(reboot)", &[clip("reboot")]), "reboot-2");
        assert_eq!(new_id("日本", &[]), "video");
        for id in ["", "../x", "a b", "A", "a;b"] {
            assert!(!is_id(id), "{id:?}");
        }
    }

    #[test]
    fn free_space_and_catalogue_are_read() {
        assert_eq!(
            free_mb("/dev/mmcblk0p56  2764  2108  656  76% /mnt/lg/appstore"),
            656
        );
        assert_eq!(free_mb(""), 0);
        let found =
            clips(r#"{"items":[{"id":"a","name":"A","file":"a.mp4"},{"id":"../b"},{"id":"c"}]}"#);
        assert_eq!(found.len(), 2);
        assert!(!found[0].photo && found[1].photo);
        assert!(clips("").is_empty());
    }
}
