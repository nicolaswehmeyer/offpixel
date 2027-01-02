//! Switches for the TV as a rooted device, and one-off actions.

use crate::apps::{is_home, with_ok, STOCK_HOME};
use crate::config::write_atomically;
use crate::core::{Core, Job};
use crate::http::{switch, Fail, Params, Reply};
use crate::json::{obj, str_at, text};
use crate::luna::SETTINGS_APP;
use offpixel_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

/// Flag files of the Homebrew Channel; its startup script acts on them at boot.
const SSH_FLAG: &str = "webosbrew_sshd_enabled";
const UPDATES_FLAG: &str = "webosbrew_block_updates";

/// Groups of LG services the `lean` hook can stop, each with files that show that this TV has any of it.
const LEAN: &[(&str, &[&str])] = &[
    (
        "cloud",
        &["/usr/sbin/ocpservice", "/usr/sbin/iconnectivity"],
    ),
    (
        "ai",
        &[
            "/etc/systemd/system/nn-proxy.service",
            "/lib/systemd/system/nn-proxy.service",
        ],
    ),
    (
        "sharing",
        &[
            "/lib/systemd/system/miracast.service",
            "/lib/systemd/system/dmr.service",
        ],
    ),
    (
        "camera",
        &[
            "/etc/systemd/system/com.webos.service.camera.service",
            "/lib/systemd/system/com.webos.service.camera.service",
            "/lib/systemd/system/com.webos.camera.service",
        ],
    ),
    (
        "btaudio",
        &[
            "/lib/systemd/system/btaudiosnk.service",
            "/etc/systemd/system/btaudiosnk.service",
        ],
    ),
    ("voice", &["/usr/sbin/voiceconductor"]),
    ("airplay", &["/usr/sbin/airplay"]),
    ("homekit", &["/usr/sbin/homekit"]),
];

impl Core {
    /// Only what this TV supports; the UI hides the rest.
    pub fn system(&self) -> Reply {
        let c = self.config();
        let mut out: BTreeMap<String, Value> = BTreeMap::new();
        let mut add = |k: &str, v: Value| out.insert(k.into(), v);
        let name = self.luna(
            "com.webos.settingsservice/getSystemSettings",
            obj! { "category": "network", "keys": vec![Value::Str("deviceName".into())] },
        );
        if let Some(Value::Str(name)) = name.path(&["settings", "deviceName"]) {
            add("name", Value::Str(name.clone()));
        }
        add("bootHome", Value::Bool(c.boot_home));
        add("settingsKey", Value::Bool(c.settings_key));
        if self.dropbear().exists() {
            add("ssh", Value::Bool(self.flag(SSH_FLAG)));
            add("sshRunning", Value::Bool(sshd_is_running()));
        }
        if self.paths.homebrew.exists() {
            add("blockUpdates", Value::Bool(self.flag(UPDATES_FLAG)));
        }
        if self.paths.lean_hook.exists() {
            let config = self.lean_config();
            let groups = LEAN
                .iter()
                .filter(|(_, signs)| cfg!(test) || signs.iter().any(|f| Path::new(f).exists()))
                .map(|(g, _)| {
                    (
                        g.to_string(),
                        config.get(*g).cloned().unwrap_or(Value::Bool(false)),
                    )
                });
            add("lean", Value::Obj(groups.collect()));
        }
        Ok(Value::Obj(out))
    }

    pub fn change_system(&self, p: &Params) -> Reply {
        if p.need("key")? == "name" {
            return self.rename(p.need("value")?);
        }
        let (key, on) = (p.need("key")?, switch(p.need("value")?)?);
        let supported = self.system()?;
        let path: Vec<&str> = key.split('.').collect();
        if key == "sshRunning" || supported.path(&path).and_then(Value::as_bool).is_none() {
            return Err(Fail::bad("not supported on this TV"));
        }
        match key {
            "ssh" => self.switch_ssh(on)?,
            "blockUpdates" => self.set_flag(UPDATES_FLAG, on)?,
            "bootHome" => {
                self.update(|c| c.boot_home = on)?;
                self.push(Job::BootTarget);
            }
            "settingsKey" => self.update(|c| c.settings_key = on)?,
            _ => self.switch_lean(path[path.len() - 1], on)?,
        }
        self.system()
    }

    /// What phones and computers show for this TV.
    fn rename(&self, name: &str) -> Reply {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
            return Err(Fail::bad("a name has 1 to 32 characters"));
        }
        let reply = self.bus.call(
            "com.webos.settingsservice/setSystemSettings",
            &obj! { "category": "network", "settings": obj! { "deviceName": name } },
            Some(SETTINGS_APP),
            5000,
        );
        if reply.get("returnValue") != Some(&Value::Bool(true)) {
            return Err(Fail(500, "the TV did not take the name".into()));
        }
        self.system()
    }

    // ---- Homebrew Channel ---------------------------------------------------------------------------

    fn flag(&self, name: &str) -> bool {
        self.paths.preferences.join(name).exists()
    }

    fn set_flag(&self, name: &str, on: bool) -> Result<(), Fail> {
        let path = self.paths.preferences.join(name);
        if on {
            File::create(&path)?;
        } else if path.exists() {
            fs::remove_file(&path)?;
        }
        // The user may pull the plug next.
        let _ = File::open(&self.paths.preferences).and_then(|dir| dir.sync_all());
        Ok(())
    }

    fn dropbear(&self) -> std::path::PathBuf {
        self.paths.homebrew.join("bin/dropbear")
    }

    /// Takes effect now and at every boot. Off ends open sessions too. Success is only claimed if the server
    /// is really there or really gone.
    fn switch_ssh(&self, on: bool) -> Result<(), Fail> {
        self.set_flag(SSH_FLAG, on)?;
        if on != sshd_is_running() {
            if on {
                fs::create_dir_all(&self.paths.sshd)?; // host keys, made on demand
                quiet(Command::new(self.dropbear()).arg("-R"))?;
            } else {
                quiet(Command::new("pkill").args(["-x", "dropbear"]))?;
            }
        }
        for _ in 0..20 {
            if sshd_is_running() == on {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let state = if on {
            "did not start"
        } else {
            "is still running"
        };
        Err(Fail(500, format!("the SSH server {state}")))
    }

    // ---- lean ---------------------------------------------------------------------------------------

    fn lean_config(&self) -> BTreeMap<String, Value> {
        let content = fs::read_to_string(&self.paths.lean_conf).unwrap_or_default();
        match offpixel_json::parse(&content) {
            Ok(Value::Obj(m)) => m,
            _ => BTreeMap::new(),
        }
    }

    fn switch_lean(&self, group: &str, on: bool) -> Result<(), Fail> {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let mut config = self.lean_config();
        for (g, _) in LEAN {
            // Written out in full, so that the hook does not fill in defaults of its own.
            config.entry(g.to_string()).or_insert(Value::Bool(false));
        }
        config.insert(group.into(), Value::Bool(on));
        write_atomically(&self.paths.lean_conf, &text(&Value::Obj(config)), 0o644)?;
        // Stopping services can take longer than the UI waits.
        let hook = self.paths.lean_hook.clone();
        std::thread::spawn(move || {
            let _turn = ONE_AT_A_TIME.lock().unwrap();
            let _ = quiet(Command::new("/bin/sh").arg(hook));
        });
        Ok(())
    }

    // ---- power-on -----------------------------------------------------------------------------------

    /// webOS wakes up with what the file `lastinput` names. It is written on every change to an input, but
    /// not on the way back, so a TV last seen on the home screen could come up on a dead HDMI input. Settings
    /// that sound right (`general/lastInputApp`) are not what it reads.
    pub fn keep_boot_target(&self) {
        if !self.config().boot_home || !self.foreground().is_some_and(|a| is_home(&a)) {
            return;
        }
        let path = &self.paths.last_input;
        let Some(old) = fs::read_to_string(path)
            .ok()
            .and_then(|s| offpixel_json::parse(&s).ok())
        else {
            return; // unknown on this version of webOS: leave it alone
        };
        // Always LG's own home: Offpixel stands in for it once it can run, whereas a sideloaded app named here
        // is launched too early in the boot and then stays black.
        if str_at(&old, "physicalLastSourceAppId") != STOCK_HOME
            || str_at(&old, "appId") != STOCK_HOME
        {
            let new = obj! {
                "type": "",
                "appId": STOCK_HOME,
                "physicalLastSourceId": "",
                "physicalLastSourceAppId": STOCK_HOME,
            };
            if let Err(e) = write_atomically(path, &text(&new), 0o644) {
                eprintln!("{}: {e}", path.display());
            }
        }
    }

    /// The TV is on: if it shows an HDMI input nothing comes from, go home.
    pub fn leave_dead_input(&self) {
        let front = self.foreground().unwrap_or_default();
        if !front.starts_with("com.webos.app.hdmi") {
            return;
        }
        let alive = self.inputs().is_ok_and(|v| {
            crate::json::list(&v, "inputs").iter().any(|i| {
                str_at(i, "appId") == front
                    && i.get("active").and_then(Value::as_bool) == Some(true)
            })
        });
        if !alive {
            self.launch(STOCK_HOME, obj! {});
        }
    }

    // ---- actions ------------------------------------------------------------------------------------

    pub fn action(&self, p: &Params) -> Reply {
        Ok(match p.need("name")? {
            "panelInfo" => obj! {
                "usage": self.luna(
                    "com.webos.service.panelcontroller/getPanelUsageTime",
                    obj! { "subscribe": false },
                ),
                "pixelRefresher": self.luna(
                    "com.webos.service.oledepl/getPixelRefresherMode",
                    obj! {},
                ),
            },
            "systemInfo" => self.luna(
                "com.webos.service.tv.systemproperty/getSystemInfo",
                obj! { "keys": vec!["modelName", "firmwareVersion", "sdkVersion", "serialNumber"] },
            ),
            "openLgSettings" => self.launch(SETTINGS_APP, obj! {}),
            "openLgNetwork" => self.launch(SETTINGS_APP, obj! { "target": "network" }),
            "screenOff" => with_ok(self.luna(
                "com.webos.service.tvpower/power/turnOffScreen",
                obj! { "standbyMode": "active" },
            )),
            "rebootTv" => {
                std::thread::spawn(|| {
                    // Let the answer out first.
                    std::thread::sleep(Duration::from_secs(1));
                    quiet(&mut Command::new("reboot"))
                });
                obj! { "ok": true }
            }
            _ => return Err(Fail::bad("unknown action")),
        })
    }
}

/// Run a program without giving it our input or output.
fn quiet(cmd: &mut Command) -> std::io::Result<()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(drop)
}

fn sshd_is_running() -> bool {
    let Ok(all) = fs::read_dir("/proc") else {
        return false;
    };
    all.flatten().any(|p| {
        fs::read_to_string(p.path().join("comm")).is_ok_and(|name| name.trim() == "dropbear")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::core;

    fn change(core: &Core, key: &str, value: &str) -> Reply {
        let pairs = [("key", key), ("value", value)];
        core.change_system(&Params(
            pairs.map(|(k, v)| (k.to_string(), v.to_string())).into(),
        ))
    }

    #[test]
    fn what_a_tv_lacks_is_left_out() {
        let (_, core) = core("bare");
        let v = core.system().unwrap();
        assert_eq!(text(&v), r#"{"bootHome":false,"settingsKey":false}"#);
        for key in ["ssh", "blockUpdates", "lean.cloud", "sshRunning", "nope"] {
            assert!(change(&core, key, "on").is_err(), "{key}");
        }
        assert!(change(&core, "bootHome", "maybe").is_err());
    }

    #[test]
    fn switches_are_stored_where_the_hooks_look() {
        let (_, core) = core("switches");
        fs::create_dir_all(&core.paths.homebrew).unwrap();
        fs::create_dir_all(&core.paths.preferences).unwrap();
        fs::write(&core.paths.lean_hook, "exit 0\n").unwrap();

        let v = change(&core, "blockUpdates", "on").unwrap();
        assert_eq!(v.get("blockUpdates"), Some(&Value::Bool(true)));
        assert!(core.paths.preferences.join(UPDATES_FLAG).exists());
        change(&core, "blockUpdates", "off").unwrap();
        assert!(!core.paths.preferences.join(UPDATES_FLAG).exists());

        let v = change(&core, "lean.ai", "on").unwrap();
        assert_eq!(v.path(&["lean", "ai"]), Some(&Value::Bool(true)));
        assert_eq!(v.path(&["lean", "cloud"]), Some(&Value::Bool(false)));
        // The hook greps for `"ai": *true`.
        let conf = fs::read_to_string(&core.paths.lean_conf).unwrap();
        assert!(conf.contains(r#""ai":true"#) && conf.contains(r#""homekit":false"#));
        assert!(change(&core, "lean.nope", "on").is_err());
        assert!(change(&core, "lean", "on").is_err());
    }

    #[test]
    fn the_name_is_checked_before_the_tv_gets_it() {
        let (tv, core) = core("name");
        tv.set("network/deviceName", "Living Room");
        let v = core.system().unwrap();
        assert_eq!(v.get("name").and_then(Value::as_str), Some("Living Room"));
        let v = change(&core, "name", " Büro \"2\" ").unwrap();
        assert_eq!(v.get("name").and_then(Value::as_str), Some("Büro \"2\""));
        for bad in ["", "  ", "a\nb", &"x".repeat(33)] {
            assert!(change(&core, "name", bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_boot_target_is_only_kept_if_wanted() {
        let (tv, core) = core("boot");
        let hdmi = r#"{"type":"","appId":"com.webos.app.hdmi1","physicalLastSourceAppId":"com.webos.app.hdmi1"}"#;
        let read = || fs::read_to_string(&core.paths.last_input).unwrap_or_default();
        let front = |id: &str| {
            tv.reply(
                "com.webos.applicationManager/getForegroundAppInfo",
                &format!(r#"{{"appId":"{id}"}}"#),
            );
        };
        front(STOCK_HOME);
        fs::write(&core.paths.last_input, hdmi).unwrap();
        core.keep_boot_target();
        assert_eq!(read(), hdmi); // off by default
        core.update(|c| c.boot_home = true).unwrap();
        front("netflix");
        core.keep_boot_target();
        assert_eq!(read(), hdmi);
        front(STOCK_HOME);
        core.keep_boot_target();
        assert!(!read().contains("hdmi1") && read().contains(STOCK_HOME));
        fs::remove_file(&core.paths.last_input).unwrap();
        core.keep_boot_target();
        assert_eq!(read(), "");
    }

    #[test]
    fn a_dead_input_is_left_a_live_one_is_not() {
        let (tv, core) = core("dead");
        tv.reply(
            "com.webos.service.eim/getAllInputStatus",
            r#"{"devices":[{"appId":"com.webos.app.hdmi1","activate":true},
                           {"appId":"com.webos.app.hdmi2","activate":false}]}"#,
        );
        for (front, launches) in [
            ("com.webos.app.hdmi1", 0),
            ("netflix", 0),
            ("com.webos.app.livetv", 0),
            ("com.webos.app.hdmi2", 1),
        ] {
            tv.reply(
                "com.webos.applicationManager/getForegroundAppInfo",
                &format!(r#"{{"appId":"{front}"}}"#),
            );
            core.leave_dead_input();
            assert_eq!(tv.count("/launch"), launches, "{front}");
        }
    }
}
