//! Keeps the app up to date from its releases on GitHub. The package for the TV travels inside the app, so a
//! newer app is all it takes to bring a TV up to date as well.
//!
//! Nothing is trusted for coming from the right address: an update has to carry the signature of the same
//! developer as this app, be notarized by Apple, and be newer.

use std::path::{Path, PathBuf};
use std::process::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A build for testing may look elsewhere; see `docs/building.md`.
const RELEASES: &str = match option_env!("OFFPIXEL_RELEASES") {
    Some(url) => url,
    None => "https://github.com/nicolaswehmeyer/offpixel/releases",
};

/// What the signature has to say: Apple's Developer ID, our identifier, our team.
const SIGNED_BY_US: &str = "=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \
    and identifier \"io.github.nicolaswehmeyer.offpixel\" and certificate leaf[subject.OU] = \"RSNRB7EA8H\"";

/// The latest release, if it is newer than this app.
pub fn newer() -> Result<Option<String>, String> {
    // `latest` redirects to the release's own page, whose address ends in its tag.
    let page = run(curl()
        .args(["-o", "/dev/null", "-w", "%{redirect_url}"])
        .arg(format!("{RELEASES}/latest")))?;
    let version = page
        .trim()
        .rsplit("/v")
        .next()
        .unwrap_or_default()
        .to_owned();
    Ok(is_newer(&version, VERSION).then_some(version))
}

/// Download a release, check it, and put it in the place of this app. The new app is not started yet.
pub fn install(version: &str, dir: &Path) -> Result<PathBuf, String> {
    if !is_newer(version, VERSION) {
        return Err("This is the latest version already.".into());
    }
    let here = this_app()?;
    let work = dir.join("update");
    let _ = std::fs::remove_dir_all(&work);
    let disk = work.join("disk");
    std::fs::create_dir_all(&disk).map_err(|e| e.to_string())?;
    let image = work.join("Offpixel.dmg");
    run(curl()
        .args(["-L", "--retry", "2", "-o"])
        .arg(&image)
        .arg(format!("{RELEASES}/download/v{version}/Offpixel.dmg")))
    .map_err(|_| "The update could not be downloaded.")?;
    run(Command::new("/usr/bin/hdiutil")
        .args(["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&disk)
        .arg(&image))
    .map_err(|_| "The update could not be opened.")?;
    // A copy next to the old app, so that the swap below is one step on the same disk.
    let fresh = here.with_extension("update");
    let copied = run(Command::new("/usr/bin/ditto")
        .arg(disk.join("Offpixel.app"))
        .arg(&fresh));
    let _ = run(Command::new("/usr/bin/hdiutil")
        .args(["detach", "-quiet", "-force"])
        .arg(&disk));
    let _ = std::fs::remove_dir_all(&work);
    let checked = copied
        .map_err(|_| {
            "The app's folder cannot be changed. Move Offpixel to Applications and try again."
                .to_owned()
        })
        .and_then(|_| check(&fresh, version))
        .and_then(|()| swap(&here, &fresh));
    if let Err(e) = checked {
        let _ = std::fs::remove_dir_all(&fresh);
        return Err(e);
    }
    Ok(here)
}

fn check(app: &Path, version: &str) -> Result<(), String> {
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", "-R", SIGNED_BY_US])
        .arg(app))
    .map_err(|_| "The update does not carry the right signature and was thrown away.")?;
    run(Command::new("/usr/sbin/spctl")
        .args(["--assess", "--type", "execute"])
        .arg(app))
    .map_err(|_| "macOS does not accept the update, so it was thrown away.")?;
    let inside = run(Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist")))?;
    if inside.trim() != version {
        return Err("The update is not the version it claims to be and was thrown away.".into());
    }
    Ok(())
}

/// Put `fresh` in the place of `here`; if that fails, the old app stays.
fn swap(here: &Path, fresh: &Path) -> Result<(), String> {
    let old = here.with_extension("old");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(here, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(fresh, here) {
        let _ = std::fs::rename(&old, here);
        return Err(e.to_string());
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// The bundle this program runs from, if it can be replaced.
fn this_app() -> Result<PathBuf, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let app = program
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .ok_or("This is not the packaged app.")?;
    let path = app.to_string_lossy();
    // Opened from the disk image, or moved out of sight by macOS until the user has moved it.
    if path.starts_with("/Volumes/") || path.contains("/AppTranslocation/") {
        return Err(
            "Move Offpixel to the Applications folder first, then open it from there.".into(),
        );
    }
    Ok(app.to_owned())
}

/// Start the app at `path` once this one is gone.
pub fn restart(path: &Path) {
    let _ = Command::new("/bin/sh")
        .args([
            "-c",
            "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; open \"$2\"",
            "sh",
        ])
        .arg(std::process::id().to_string())
        .arg(path)
        .spawn();
}

fn curl() -> Command {
    let mut c = Command::new("/usr/bin/curl");
    c.args(["-fsS", "--connect-timeout", "10"]);
    if option_env!("OFFPIXEL_RELEASES").is_none() {
        c.args(["--proto", "=https"]);
    }
    c
}

fn run(command: &mut Command) -> Result<String, String> {
    let out = command.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// Compares `1.10.0` style versions; anything else is never newer.
pub fn is_newer(candidate: &str, than: &str) -> bool {
    let parts = |v: &str| -> Option<Vec<u32>> {
        let p: Vec<u32> = v
            .split('.')
            .map(|n| n.parse().ok())
            .collect::<Option<_>>()?;
        (p.len() == 3).then_some(p)
    };
    match (parts(candidate), parts(than)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.10.0", "0.9.3"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        for junk in ["", "https:", "1.2", "1.2.x", "../../x"] {
            assert!(!is_newer(junk, "0.0.1"), "{junk}");
        }
    }

    #[test]
    fn unsigned_apps_are_refused() {
        let app = std::env::temp_dir().join(format!("offpixel-{}.app", std::process::id()));
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        assert!(check(&app, "9.9.9").is_err());
        // Signed, but not by us.
        assert!(check(Path::new("/System/Applications/Calculator.app"), "9.9.9").is_err());
        std::fs::remove_dir_all(&app).unwrap();
    }

    #[test]
    fn a_failed_swap_keeps_the_old_app() {
        let dir = std::env::temp_dir().join(format!("offpixel-swap-{}", std::process::id()));
        let here = dir.join("A.app");
        std::fs::create_dir_all(&here).unwrap();
        assert!(swap(&here, &dir.join("missing")).is_err());
        assert!(here.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
