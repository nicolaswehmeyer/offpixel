//! Whether the Home key is ours, and what happens when it is not.
//!
//! On webOS 6 to 9 the boot hook puts us in the place of LG's home app. Home Chooser, a homebrew app of its own, does
//! the same job on webOS 4 to 12 and lets the user pick a launcher. Whoever has it decides there; two programs fighting
//! over the key would help nobody.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const APPS: &str = "/media/developer/apps/usr/palm/applications";
const CHOOSER: &str = "org.webosbrew.homechooser";
const CHOICE: &str = "/var/lib/webosbrew/homechooser/home";
const UNINSTALL: &str = "/var/lib/webosbrew/offpixel/uninstall.sh";
/// An update takes the app away for a few seconds, too.
const GONE_FOR: u32 = 60;

fn app_info(id: &str) -> PathBuf {
    Path::new(APPS).join(id).join("appinfo.json")
}

pub fn has_chooser() -> bool {
    app_info(CHOOSER).exists()
}

/// Should Offpixel come up when nothing else is on the screen?
pub fn is_ours() -> bool {
    let choice = std::fs::read_to_string(CHOICE).ok();
    is_chosen(has_chooser(), choice.as_deref())
}

fn is_chosen(chooser: bool, choice: Option<&str>) -> bool {
    !chooser || choice.is_some_and(|c| c.trim() == crate::OUR_APP)
}

/// Take our program off LG's when Home Chooser arrives while the TV is on. At the next start the hook does not put it
/// there in the first place.
pub fn watch_chooser() {
    const COVERED: [&str; 2] = [
        "/usr/bin/com.webos.app.home",
        "/etc/palm/webos-preload-manager-conf.json",
    ];
    while !has_chooser() {
        std::thread::sleep(Duration::from_secs(3));
    }
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    for file in COVERED {
        if mounts.contains(&format!(" {file} ")) {
            let _ = Command::new("umount").arg(file).status();
        }
    }
}

/// Somebody deleted Offpixel in LG's app list or in the Homebrew Channel. That only removes the app, so take the rest
/// away as well, or the Home key would do nothing any more.
pub fn watch_removal() {
    let mut gone = 0;
    while gone < GONE_FOR {
        std::thread::sleep(Duration::from_secs(1));
        gone = if app_info(crate::OUR_APP).exists() {
            0
        } else {
            gone + 1
        };
    }
    // It ends this process, so it needs a session of its own.
    let _ = Command::new("setsid")
        .args(["sh", UNINSTALL, "--now"])
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_chooser_has_the_last_word() {
        assert!(is_chosen(false, None));
        assert!(is_chosen(true, Some("org.webosbrew.offpixel\n")));
        assert!(!is_chosen(true, Some("com.example.launcher\n")));
        assert!(!is_chosen(true, None), "LG's own home was chosen");
    }
}
