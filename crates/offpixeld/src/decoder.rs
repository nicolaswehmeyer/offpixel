//! What `offpixel-decoder` needs from webOS before it may use the hardware decoder by itself: a role on the system bus.
//! Without one LG's library cannot register with the resource manager and ends the program. The files lie outside the
//! system partition and are written the first time a remote screen is opened. `uninstall.sh` removes them.

use offpixel_json::quote as q;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub const PROGRAM: &str = "/var/lib/webosbrew/offpixel/offpixel-decoder";
const HUB: &str = "/var/luna-service2";
const NAME: &str = "offpixel-decoder";
/// Under which names LG's library registers: without one, for the resources and for picture and sound.
const NAMES: [&str; 4] = [
    "",
    "com.webos.rm.client.*",
    "com.webos.avconnector.*",
    "com.webos.pipe.avmuteclient.*",
];

fn files() -> [(String, String); 3] {
    let role = format!("{HUB}/roles.d/{NAME}.json");
    let client = format!("{HUB}/client-permissions.d/{NAME}.json");
    let each = |f: fn(&str) -> String| NAMES.map(f).join(",");
    [
        (
            role.clone(),
            format!(
                "{{\"exeName\":{},\"type\":\"regular\",\"allowedNames\":[{}],\"permissions\":[{}]}}\n",
                q(PROGRAM),
                each(q),
                each(|n| format!("{{\"service\":{},\"outbound\":[\"*\"]}}", q(n)))
            ),
        ),
        (
            // The groups LG's own player has.
            client.clone(),
            format!(
                "{{{}}}\n",
                each(|n| format!("{}:[\"public\",\"private\",\"media\"]", q(n)))
            ),
        ),
        (
            format!("{HUB}/manifests.d/{NAME}.json"),
            format!(
                "{{\"id\":{},\"version\":\"1.0.0\",\"roleFiles\":[{}],\"clientPermissionFiles\":[{}]}}\n",
                q(NAME),
                q(&role),
                q(&client)
            ),
        ),
    ]
}

/// Whether the decoder can be started. Takes two seconds the first time.
pub fn prepare() -> bool {
    if !Path::new(PROGRAM).exists() || !Path::new(HUB).exists() {
        return false;
    }
    let mut new = false;
    for (path, text) in files() {
        if std::fs::read_to_string(&path).ok().as_deref() != Some(&text) {
            if let Err(e) = crate::early::write(&path, &text, 0o644) {
                eprintln!("{path}: {e}");
                return false;
            }
            new = true;
        }
    }
    if new {
        // Only this makes the hub read a role that has changed.
        let _ = Command::new("/usr/sbin/ls-control")
            .arg("scan-services")
            .status();
        std::thread::sleep(Duration::from_secs(2));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_are_json_and_name_each_other() {
        let files = files();
        for (path, text) in &files {
            assert!(offpixel_json::parse(text).is_ok(), "{path}: {text}");
        }
        assert!(files[2].1.contains(&files[0].0) && files[2].1.contains(&files[1].0));
        assert!(files[0].1.contains(PROGRAM));
    }
}
