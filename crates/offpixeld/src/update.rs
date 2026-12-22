//! Updates Offpixel from its releases on GitHub, when the user asks for it on the TV.
//!
//! A package has to carry the project's signature, and the signature names the version it is for, so neither a
//! foreign nor an old package gets in. `install.sh` of the package does the rest; it goes back to the version
//! before if the new one does not come up.

use crate::Link;
use minisign_verify::{PublicKey, Signature};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Another address can be set when building, to try an update before it is published (docs/building.md).
const RELEASES: &str = match option_env!("OFFPIXEL_RELEASES") {
    Some(url) => url,
    None => "https://github.com/nicolaswehmeyer/offpixel/releases",
};
const KEY: &str = "RWRaJE4z72UpFB5WHWag//R1C8ow6ZS3Wo4HEApX9pEEvqxoXn93NWq8";
const DIR: &str = "/tmp/offpixel-update";
/// What `install.sh` leaves here is passed on to the new home screen.
pub const RESULT: &str = "/tmp/offpixel-update.result";

static BUSY: AtomicBool = AtomicBool::new(false);

/// `check` or `install`; answers follow over the link as `update ...` lines.
pub fn handle(what: &str, link: &Link) {
    let install = match what {
        "check" => false,
        "install" => true,
        _ => return,
    };
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let link = link.clone();
    std::thread::spawn(move || {
        match latest() {
            Err(()) => link.send("update error offline"),
            Ok(v) if !is_newer(&v, VERSION) => link.send("update none"),
            Ok(v) if !install => link.send(&format!("update available {v}")),
            Ok(v) => {
                if let Err(why) = fetch_and_install(&v, &link) {
                    link.send(&format!("update error {why}"));
                }
            }
        }
        BUSY.store(false, Ordering::SeqCst);
    });
}

/// Version of the latest release: `latest` redirects to a page whose address ends in the tag.
fn latest() -> Result<String, ()> {
    let out = curl()
        .args(["-o", "/dev/null", "-w", "%{redirect_url}"])
        .arg(format!("{RELEASES}/latest"))
        .output()
        .map_err(drop)?;
    let page = String::from_utf8_lossy(&out.stdout).into_owned();
    match page.trim().rsplit_once("/v") {
        Some((_, version)) if out.status.success() => Ok(version.into()),
        _ => Err(()),
    }
}

fn fetch_and_install(version: &str, link: &Link) -> Result<(), &'static str> {
    let _ = std::fs::remove_dir_all(DIR);
    // Fails if somebody else made it first.
    std::fs::create_dir(DIR).map_err(|_| "storage")?;
    let name = "offpixel-tv.tar.gz";
    let (package, signature) = (format!("{DIR}/{name}"), format!("{DIR}/{name}.minisig"));
    let url = format!("{RELEASES}/download/v{version}/{name}");
    download(&format!("{url}.minisig"), &signature, &|_| {})?;
    download(&url, &package, &|percent| {
        link.send(&format!("update progress {percent}"))
    })?;
    let data = std::fs::read(&package).map_err(|_| "storage")?;
    let signature = std::fs::read_to_string(&signature).map_err(|_| "storage")?;
    if !is_genuine(&data, &signature, version, KEY) {
        let _ = std::fs::remove_dir_all(DIR);
        return Err("signature");
    }
    link.send("update installing");
    let unpacked = Command::new("tar")
        .args(["-xzf", &package, "-C", DIR])
        .status()
        .is_ok_and(|s| s.success());
    let script = format!("{DIR}/offpixel/install.sh");
    if !unpacked || !Path::new(&script).exists() {
        return Err("storage");
    }
    // In a session of its own: the script replaces and ends this very program.
    Command::new("setsid")
        .args(["sh", &script, "--update"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "storage")?;
    // Normally we do not live to see the end of this.
    std::thread::sleep(Duration::from_secs(60));
    Err("install")
}

fn download(url: &str, to: &str, progress: &dyn Fn(u64)) -> Result<(), &'static str> {
    let size = curl()
        .args(["-IL"])
        .arg(url)
        .output()
        .ok()
        .and_then(|o| content_length(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(0);
    let mut child = curl()
        .args(["-L", "--max-filesize", "33554432", "-o", to, url])
        .spawn()
        .map_err(|_| "download")?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    Ok(())
                } else {
                    Err("download")
                }
            }
            Ok(None) => {}
            Err(_) => return Err("download"),
        }
        let done = std::fs::metadata(to).map_or(0, |m| m.len());
        if let Some(percent) = (done * 100).checked_div(size) {
            progress(percent.min(100));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Of the last answer, after all redirects.
fn content_length(headers: &str) -> Option<u64> {
    headers.lines().rev().find_map(|l| {
        l.to_ascii_lowercase()
            .strip_prefix("content-length:")?
            .trim()
            .parse()
            .ok()
    })
}

fn curl() -> Command {
    let mut c = Command::new("curl");
    let protocol = if RELEASES.starts_with("https:") {
        "=https"
    } else {
        "=http"
    };
    c.args(["-sSf", "--proto", protocol, "--connect-timeout", "10"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    c
}

fn is_genuine(data: &[u8], signature: &str, version: &str, key: &str) -> bool {
    let (Ok(key), Ok(signature)) = (PublicKey::from_base64(key), Signature::decode(signature))
    else {
        return false;
    };
    key.verify(data, &signature, false).is_ok()
        && signature.trusted_comment() == format!("offpixel {version}")
}

/// Compares `1.10.0` style versions; anything else is never newer.
fn is_newer(candidate: &str, than: &str) -> bool {
    let parts = |v: &str| -> Option<Vec<u32>> {
        let p: Vec<u32> = v
            .split('.')
            .map(|n| n.parse().ok())
            .collect::<Option<_>>()?;
        (p.len() == 3).then_some(p)
    };
    matches!((parts(candidate), parts(than)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_higher_versions_count() {
        assert!(is_newer("0.10.0", "0.9.9") && !is_newer("0.3.0", "0.3.0"));
        assert!(
            !is_newer("1.0", "0.1.0") && !is_newer("", "0.1.0") && !is_newer("1.0.0-x", "0.1.0")
        );
    }

    #[test]
    fn size_is_that_of_the_last_answer() {
        let headers =
            "HTTP/2 302\r\ncontent-length: 0\r\n\r\nHTTP/2 200\r\nContent-Length: 1299502\r\n\r\n";
        assert_eq!(content_length(headers), Some(1_299_502));
        assert_eq!(content_length("HTTP/2 200\r\n"), None);
    }

    /// A package of five bytes, signed with a key made for this test only.
    #[test]
    fn a_package_needs_our_signature_for_its_version() {
        let key = include_str!("../tests/update.pub").lines().nth(1).unwrap();
        let signature = include_str!("../tests/update.minisig");
        assert!(is_genuine(b"hello", signature, "9.9.9", key));
        assert!(!is_genuine(b"hallo", signature, "9.9.9", key), "changed");
        assert!(
            !is_genuine(b"hello", signature, "9.9.8", key),
            "for another version"
        );
        assert!(
            !is_genuine(b"hello", signature, "9.9.9", KEY),
            "somebody else's key"
        );
        assert!(!is_genuine(b"hello", "junk", "9.9.9", key));
    }

    #[test]
    fn the_projects_key_is_a_key() {
        assert!(PublicKey::from_base64(KEY).is_ok());
    }
}
