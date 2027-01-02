//! The speech models: one package of TinyASR for a language, and a detector that tells speech from silence. Neither is part
//! of Offpixel. They are fetched from Hugging Face when the user switches voice control on, in exactly the version named
//! here, and only used if their checksum is right.
//!
//! TinyASR by the Telegram team: https://github.com/dkaraush/tinyasr (code and models Apache-2.0).
//! Silero VAD: https://github.com/snakers4/silero-vad (MIT).

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

const DIR: &str = "/var/lib/webosbrew/offpixel-voice";
const FROM: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/92e3cd22052e233b2eec70f91f5fafb6ceda338b/models";

#[derive(Debug, PartialEq)]
struct Model {
    name: &'static str,
    /// Of the packed file: size and SHA-256.
    size: u64,
    sum: &'static str,
    unpacked: u64,
}

const DETECTOR: Model = Model {
    name: "silero_vad.onnx",
    size: 1_936_861,
    sum: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
    unpacked: 2_204_103,
};
const ENGLISH: Model = Model {
    name: "en.tzf",
    size: 35_370_459,
    sum: "90099a89382206519d84202a902d818cac6779187932e2b1f4571c48ba314574",
    unpacked: 39_890_767,
};
const FRENCH_GERMAN: Model = Model {
    name: "fr-de.tzf",
    size: 32_274_593,
    sum: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226",
    unpacked: 37_013_290,
};
const ROMANCE: Model = Model {
    name: "en-es-it-pt.tzf",
    size: 32_201_841,
    sum: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
    unpacked: 36_923_569,
};

pub const LANGUAGES: [&str; 4] = ["en", "de", "fr", "es"];

fn speech(language: &str) -> &'static Model {
    match language {
        "de" | "fr" => &FRENCH_GERMAN,
        "es" => &ROMANCE,
        _ => &ENGLISH,
    }
}

fn place(m: &Model) -> PathBuf {
    PathBuf::from(DIR).join(m.name)
}

fn is_there(m: &Model) -> bool {
    std::fs::metadata(place(m)).is_ok_and(|f| f.len() == m.unpacked)
}

/// Where the files for a language are, if they are all there.
pub fn files(language: &str) -> Option<(PathBuf, PathBuf)> {
    let speech = speech(language);
    (is_there(speech) && is_there(&DETECTOR)).then(|| (place(speech), place(&DETECTOR)))
}

/// Fetches what is missing and removes the package of another language. Reports percent.
pub fn fetch(language: &str, progress: &dyn Fn(u64)) -> Result<(), &'static str> {
    std::fs::create_dir_all(DIR).map_err(|_| "storage")?;
    let wanted = [&DETECTOR, speech(language)];
    let missing: Vec<_> = wanted.into_iter().filter(|m| !is_there(m)).collect();
    let all: u64 = missing.iter().map(|m| m.size).sum();
    let mut done = 0;
    for m in missing {
        get(m, &|n| progress((done + n) * 100 / all))?;
        done += m.size;
    }
    for file in std::fs::read_dir(DIR).into_iter().flatten().flatten() {
        let name = file.file_name();
        if !wanted.iter().any(|m| name == m.name) {
            let _ = std::fs::remove_file(file.path());
        }
    }
    Ok(())
}

fn get(m: &Model, progress: &dyn Fn(u64)) -> Result<(), &'static str> {
    let to = place(m);
    let (packed, new) = (
        format!("{}.gz", to.display()),
        format!("{}.new", to.display()),
    );
    let clean = || {
        let _ = std::fs::remove_file(&packed);
        let _ = std::fs::remove_file(&new);
    };
    clean();
    let result = (|| {
        let limit = m.size.to_string();
        let mut child = Command::new("curl")
            .args([
                "-sSfL",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--connect-timeout",
                "10",
            ])
            .args([
                "--speed-time",
                "30",
                "--speed-limit",
                "1000",
                "--max-filesize",
                &limit,
                "-o",
                &packed,
            ])
            .arg(format!("{FROM}/{}.gz", m.name))
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "download")?;
        let fine = loop {
            if let Ok(Some(status)) = child.try_wait() {
                break status.success();
            }
            progress(std::fs::metadata(&packed).map_or(0, |f| f.len().min(m.size)));
            std::thread::sleep(Duration::from_millis(300));
        };
        if !fine {
            return Err("download");
        }
        if checksum(&packed).as_deref() != Some(m.sum) {
            return Err("signature");
        }
        let out = std::fs::File::create(&new).map_err(|_| "storage")?;
        let unpacked = Command::new("gzip")
            .args(["-dc", &packed])
            .stdin(Stdio::null())
            .stdout(out)
            .status();
        let size = std::fs::metadata(&new).map_or(0, |f| f.len());
        if !unpacked.is_ok_and(|s| s.success()) || size != m.unpacked {
            return Err("storage");
        }
        std::fs::File::open(&new)
            .and_then(|f| f.sync_all())
            .map_err(|_| "storage")?;
        std::fs::rename(&new, &to).map_err(|_| "storage")
    })();
    clean();
    result
}

fn checksum(file: &str) -> Option<String> {
    let out = Command::new("sha256sum").arg(file).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    Some(text.split_whitespace().next()?.to_owned())
}

/// Takes the models away again, for a user who has no more use for them.
pub fn remove() {
    let _ = std::fs::remove_dir_all(DIR);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_a_package() {
        assert_eq!(speech("de"), speech("fr"));
        for l in LANGUAGES {
            let m = speech(l);
            assert!(
                m.name.trim_end_matches(".tzf").split('-').any(|n| n == l),
                "{l}"
            );
            assert!(m.sum.len() == 64 && m.size < m.unpacked);
        }
    }
}
