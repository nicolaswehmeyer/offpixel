//! The early start: Offpixel in the place of LG's home about 20 s before the boot hooks run.
//!
//! The Homebrew Channel starts its hooks late. LG's window manager and service hub are up much earlier, and both read
//! files outside the system partition: the list of key filters and the services in `/var/luna-service2`. A key
//! filter that ignores all keys calls a service that is a shell script (`tv/early`).
//!
//! The way in was found by Luma, https://github.com/ecklf/lg-luma (MIT, see LICENSES/luma-MIT.txt).
//!
//! It is off until the user switches it on. The list of key filters is a setting of LG's that survives restarts, so
//! switching off, or removing Offpixel, has to take our entry out again.

use crate::luna;
use offpixel_json::{quote, Value};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const DIR: &str = "/var/lib/webosbrew/offpixel-early";
const HUB: &str = "/var/luna-service2";
const SERVICE: &str = "com.webos.service.offpixelearly";
const FILTERS: &str = "com.webos.surfacemanager.keyFilters";
const HANDLER: &str = "offpixelKey";
const FILTER_JS: &str = include_str!("../../../tv/early/filter.js");
const START_SH: &str = include_str!("../../../tv/early/start.sh");
/// Stands in for the filter while our entry could not be taken out of LG's list.
const IDLE_JS: &str = "function offpixelKey() { return KeyPolicy.NextPolicy; }\n";
/// After this long the start counts as survived.
const SURVIVED: f64 = 120.0;

/// Tried on webOS 6. Others read the filters elsewhere or have no home program to stand in for.
pub fn available() -> bool {
    let release = std::fs::read_to_string("/etc/starfish-release").unwrap_or_default();
    major(&release) == Some(6) && !crate::home::has_chooser()
}

fn major(release: &str) -> Option<u32> {
    let version = release.split("release ").nth(1)?;
    version.split('.').next()?.parse().ok()
}

pub fn is_on() -> bool {
    Path::new(HUB)
        .join(format!("services.d/{SERVICE}.service"))
        .exists()
}

/// `early on`, `early off`, or nothing where it is not offered.
pub fn state() -> Option<&'static str> {
    available().then(|| if is_on() { "early on" } else { "early off" })
}

/// Everything we add, with its mode. Nothing of LG's is changed but the list of filters.
fn files() -> Vec<(String, String, u32)> {
    let script = format!("{DIR}/start.sh");
    let service = format!("{HUB}/services.d/{SERVICE}.service");
    let role = format!("{HUB}/roles.d/{SERVICE}.json");
    let api = format!("{HUB}/api-permissions.d/{SERVICE}.json");
    let manifest = format!("{HUB}/manifests.d/{SERVICE}.json");
    let q = quote;
    vec![
        (format!("{DIR}/filter.js"), FILTER_JS.into(), 0o644),
        (script.clone(), START_SH.into(), 0o755),
        (
            role.clone(),
            format!(
                "{{\"exeName\":{},\"type\":\"regular\",\"allowedNames\":[{}],\"permissions\":[{{\"service\":{1},\
                 \"inbound\":[\"com.webos.starfish.keyfilters\"],\"outbound\":[]}}]}}\n",
                q(&script),
                q(SERVICE)
            ),
            0o644,
        ),
        (
            // "all" is the only group the key filters may call.
            api.clone(),
            format!("{{\"all\":[{}]}}\n", q(&format!("{SERVICE}/start"))),
            0o644,
        ),
        (
            // The hub drops a manifest without a version of three parts.
            manifest,
            format!(
                "{{\"id\":{},\"version\":\"1.0.0\",\"serviceFiles\":[{}],\"roleFiles\":[{}],\"apiPermissionFiles\":[{}]}}\n",
                q(SERVICE),
                q(&service),
                q(&role),
                q(&api)
            ),
            0o644,
        ),
        // Last, because it tells whether we are on.
        (
            service,
            format!("[D-BUS Service]\nName={SERVICE}\nExec={script}\nType=dynamic\n"),
            0o644,
        ),
    ]
}

pub fn write(path: &str, text: &str, mode: u32) -> std::io::Result<()> {
    if let Some(folder) = Path::new(path).parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = format!("{path}.new");
    let mut file = std::fs::File::create(&new)?;
    file.write_all(text.as_bytes())?;
    file.set_permissions(std::fs::Permissions::from_mode(mode))?;
    file.sync_all()?;
    std::fs::rename(new, path)
}

/// LG's list with our entry once, at the end, or without it.
fn with_ours(list: &[Value], on: bool) -> Vec<Value> {
    let ours = |v: &Value| v.get("handler").and_then(Value::as_str) == Some(HANDLER);
    let mut list: Vec<Value> = list.iter().filter(|v| !ours(v)).cloned().collect();
    if on {
        let entry = format!("{{\"file\":\"{DIR}/filter.js\",\"handler\":\"{HANDLER}\"}}");
        list.extend(offpixel_json::parse(&entry));
    }
    list
}

fn filters() -> Result<Vec<Value>, String> {
    let ask = format!("{{\"configNames\":[\"{FILTERS}\"]}}");
    let reply = luna::call("luna://com.webos.service.config/getConfigs", &ask);
    match reply.as_ref().and_then(|r| r.path(&["configs", FILTERS])) {
        // Never write a list that would leave LG's own filters out.
        Some(Value::Arr(list)) if !list.is_empty() => Ok(list.clone()),
        _ => Err("no list of key filters".into()),
    }
}

fn register(on: bool) -> Result<(), String> {
    let list = filters()?;
    let wanted = with_ours(&list, on);
    if wanted == list {
        return Ok(());
    }
    let text = offpixel_control::to_json(&Value::Arr(wanted.clone()));
    let set = format!("{{\"configs\":{{\"{FILTERS}\":{text}}}}}");
    luna::call("luna://com.webos.service.config/setConfigs", &set);
    // The window manager is told in passing; look until the list has arrived.
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(500));
        if filters().is_ok_and(|now| now == wanted) {
            return Ok(());
        }
    }
    Err("webOS did not take the list of key filters".into())
}

fn rescan() {
    let _ = Command::new("/usr/sbin/ls-control")
        .arg("scan-volatile-dirs")
        .status();
}

pub fn set(on: bool) -> Result<(), String> {
    if on {
        if !available() {
            return Err("not on this TV".into());
        }
        let done = write_files().and_then(|()| {
            rescan();
            register(true)
        });
        if done.is_err() {
            let _ = set(false);
        }
        return done;
    }
    if !Path::new(DIR).exists() && !is_on() {
        return Ok(());
    }
    for (path, ..) in files().iter().filter(|f| f.0.starts_with(HUB)) {
        let _ = std::fs::remove_file(path);
    }
    rescan();
    if let Err(e) = register(false) {
        // The entry stays and names a file. Leave one that does nothing.
        let _ = write(&format!("{DIR}/filter.js"), IDLE_JS, 0o644);
        let _ = std::fs::remove_file(format!("{DIR}/start.sh"));
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(DIR);
    Ok(())
}

fn write_files() -> Result<(), String> {
    for (path, text, mode) in files() {
        if std::fs::read_to_string(&path).ok().as_deref() != Some(&text) {
            write(&path, &text, mode).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    Ok(())
}

/// Runs beside the daemon. Brings the files up to date after an update, and clears the mark of `start.sh` once the TV has
/// been up for a while. If the mark says that two starts in a row broke off, the early start goes. Returns whether it did.
pub fn look_after() -> bool {
    if !is_on() {
        return false;
    }
    let mark = format!("{DIR}/tried");
    let tried = std::fs::read_to_string(&mark).unwrap_or_default();
    let broken =
        tried.trim().parse().unwrap_or(0) >= 2 && !Path::new("/tmp/offpixel-early/ran").exists();
    while uptime() < SURVIVED {
        std::thread::sleep(Duration::from_secs(5));
    }
    if broken || !available() {
        let _ = set(false);
        return true;
    }
    let _ = write_files();
    let _ = std::fs::remove_file(mark);
    false
}

fn uptime() -> f64 {
    let text = std::fs::read_to_string("/proc/uptime").unwrap_or_default();
    let first = text.split(' ').next().unwrap_or("");
    first.parse().unwrap_or(f64::MAX)
}

/// webOS takes the launch of an app like ours only after `minimal-boot-done`. Asked earlier it believes the app to be
/// running and refuses every launch until the next restart. Returns whether there was anything to wait for.
pub fn wait_for_webos() -> bool {
    let mut waited = false;
    // The boot hooks never found it unready.
    while uptime() < 60.0
        && !takes_apps(luna::call("luna://com.webos.bootManager/getBootStatus", "{}").as_ref())
    {
        waited = true;
        std::thread::sleep(Duration::from_millis(500));
    }
    waited
}

fn takes_apps(status: Option<&Value>) -> bool {
    let signal = |name| {
        let v = status.and_then(|s| s.path(&["signals", name]));
        v.is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false)))
    };
    signal("minimal-boot-done") || signal("boot-done")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn json(text: &str) -> Value {
        offpixel_json::parse(text).unwrap()
    }

    #[test]
    fn our_filter_is_there_once_and_leaves_no_trace() {
        let Value::Arr(lg) = json(
            r#"[{"file":"/usr/lib/qml/a.js","handler":"a"},{"file":"/usr/lib/qml/b.js","handler":"b","x":[1,true]}]"#,
        ) else {
            unreachable!()
        };
        let on = with_ours(&lg, true);
        assert_eq!((on.len(), &on[..2]), (3, &lg[..]));
        assert_eq!(with_ours(&on, true), on);
        assert_eq!(with_ours(&on, false), lg);
        assert!(FILTER_JS.contains(&format!("function {HANDLER}(")));
        assert!(IDLE_JS.contains(&format!("function {HANDLER}(")));
        assert!(FILTER_JS.contains(&format!("'{SERVICE}', '/start'")));
    }

    #[test]
    fn the_hub_can_read_what_we_give_it() {
        for (path, text, _) in files() {
            if path.ends_with(".json") {
                json(&text);
            }
        }
        let all = files();
        let manifest = json(&all.iter().find(|f| f.0.contains("manifests.d")).unwrap().1);
        for kind in ["serviceFiles", "roleFiles", "apiPermissionFiles"] {
            let Some(Value::Arr(named)) = manifest.get(kind) else {
                panic!("{kind}")
            };
            assert!(all.iter().any(|f| Some(&*f.0) == named[0].as_str()));
        }
        assert!(all.last().unwrap().0.ends_with(".service"));
    }

    #[test]
    fn apps_wait_until_webos_takes_them() {
        let status = |s: &str| takes_apps(Some(&json(s)));
        assert!(!takes_apps(None));
        assert!(!status(r#"{"signals":{"core-boot-done":true}}"#));
        assert!(!status(r#"{"signals":{"minimal-boot-done":false}}"#));
        assert!(status(r#"{"signals":{"minimal-boot-done":true}}"#));
        assert!(status(r#"{"signals":{"boot-done":true}}"#));
    }

    #[test]
    fn the_webos_version_is_read() {
        assert_eq!(
            major("Rockhopper release 6.5.3-47 (kisscurl-koli)"),
            Some(6)
        );
        assert_eq!(major("Rockhopper release 10.3.1-1"), Some(10));
        assert_eq!(major(""), None);
    }

    /// `start.sh` in a folder that looks like a TV.
    struct Tv(PathBuf);

    impl Tv {
        fn new(name: &str, uptime: &str) -> Tv {
            let root =
                std::env::temp_dir().join(format!("offpixel-early-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let tv = Tv(root);
            tv.put("proc/uptime", uptime, 0o644);
            tv.put("tmp/x", "", 0o644);
            tv.put("var/lib/webosbrew/offpixel-early/filter.js", "", 0o644);
            let log = |what: &str| format!("#!/bin/sh\necho {what} >> {}\n", tv.path("log"));
            tv.put(
                "var/lib/webosbrew/init.d/offpixel-home",
                &log("home"),
                0o755,
            );
            tv.put(
                "var/lib/webosbrew/offpixel/offpixeld",
                &log("daemon"),
                0o755,
            );
            tv.put("bin/setsid", "#!/bin/sh\nexec \"$@\"\n", 0o755);
            tv.put("bin/pidof", "#!/bin/sh\nexit 1\n", 0o755);
            tv.put("bin/sync", "#!/bin/sh\n", 0o755);
            tv.app("org.webosbrew.offpixel");
            tv
        }

        fn path(&self, p: &str) -> String {
            self.0.join(p).display().to_string()
        }

        fn put(&self, p: &str, text: &str, mode: u32) {
            write(&self.path(p), text, mode).unwrap();
        }

        fn app(&self, id: &str) {
            let info = format!("media/developer/apps/usr/palm/applications/{id}/appinfo.json");
            self.put(&info, "{}", 0o644);
        }

        /// What the script started.
        fn start(&self) -> String {
            let mut script = START_SH.replace(
                "PATH=/usr/bin",
                &format!("PATH={}:/usr/bin", self.path("bin")),
            );
            for top in ["/var/l", "/media/", "/tmp/", "/proc/"] {
                script = script.replace(top, &format!("{}{top}", self.0.display()));
            }
            self.put("start.sh", &script, 0o755);
            let done = Command::new("sh")
                .arg(self.path("start.sh"))
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
            std::thread::sleep(Duration::from_millis(300)); // the daemon runs in the background
            std::fs::read_to_string(self.path("log")).unwrap_or_default()
        }
    }

    impl Drop for Tv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn it_starts_once_while_the_tv_starts() {
        let tv = Tv::new("once", "18.20 40.00");
        assert_eq!(tv.start(), "home\ndaemon\n");
        assert_eq!(tv.start(), "home\ndaemon\n");
        assert_eq!(Tv::new("late", "61.00 40.00").start(), "");
    }

    #[test]
    fn it_waits_for_the_app_and_removes_nothing() {
        let tv = Tv::new("partition", "18.20 40.00");
        let apps = tv.path("media/developer");
        std::fs::remove_dir_all(&apps).unwrap();
        assert_eq!(tv.start(), "");
        assert!(Path::new(&tv.path("var/lib/webosbrew/offpixel/offpixeld")).exists());
        // The partition has arrived; the next call works.
        tv.app("org.webosbrew.offpixel");
        assert_eq!(tv.start(), "home\ndaemon\n");
    }

    #[test]
    fn it_steps_back_when_starts_break_off() {
        let tv = Tv::new("failsafe", "18.20 40.00");
        tv.put("var/luna/preferences/webosbrew_failsafe", "", 0o644);
        assert_eq!(tv.start(), "");
        let tv = Tv::new("crash", "18.20 40.00");
        let restart = || std::fs::remove_dir_all(tv.path("tmp/offpixel-early")).unwrap();
        tv.start();
        restart();
        assert_eq!(tv.start(), "home\ndaemon\nhome\ndaemon\n");
        restart();
        assert_eq!(
            tv.start(),
            "home\ndaemon\nhome\ndaemon\n",
            "the third time it stays out"
        );
    }

    #[test]
    fn home_chooser_keeps_the_home_key() {
        let tv = Tv::new("chooser", "18.20 40.00");
        tv.app("org.webosbrew.homechooser");
        assert_eq!(tv.start(), "");
    }
}
