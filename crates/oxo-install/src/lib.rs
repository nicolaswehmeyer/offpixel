//! Installs Oxolight on an LG TV, from this computer over the local network.
//!
//!   find       TVs on the network and their webOS version
//!   packages   software by others, fetched from its authors with the user's consent
//!   shell      SSH and telnet
//!
//! What happens depends on how far the TV already is: a stock TV is rooted first (with SlopBro, which installs
//! the Homebrew Channel), a rooted one gets a key for this computer, and then the package from
//! `build/package.sh` is copied over and started.

pub mod find;
pub mod packages;
pub mod shell;

use shell::{Login, Ssh, Telnet};
use std::io::{BufRead, BufReader};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How far a TV is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Access {
    /// As it came from the shop.
    Stock,
    /// Rooted a moment ago; only the open shell is there.
    Fresh,
    /// We can log in.
    Ready,
    /// Rooted, but it lets nobody from this computer in.
    Locked,
}

/// What to expect of a webOS version.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Support {
    /// Oxolight was developed on this generation.
    Tested,
    /// Should work, nobody has confirmed it yet.
    Expected,
    /// LG closed the way in with updates from October 2026.
    MaybeClosed,
    /// Lacks what Oxolight builds on.
    TooOld,
}

pub fn support(version: &str) -> Support {
    match version.split('.').next().and_then(|v| v.parse().ok()) {
        Some(6) => Support::Tested,
        Some(5..=9) => Support::Expected,
        Some(0..=4) => Support::TooOld,
        _ => Support::MaybeClosed,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tv {
    pub ip: Ipv4Addr,
    /// webOS version.
    pub version: String,
    pub access: Access,
    /// Only known once we can log in.
    pub model: Option<String>,
    /// Version of Oxolight on it.
    pub installed: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Fetch the packages by others.
    Download,
    /// Root the TV.
    Open,
    /// Wait for the restart after rooting.
    Restart,
    /// Put a key in place and close the open shell.
    Secure,
    /// Copy Oxolight.
    Copy,
    /// Restart into Oxolight.
    Start,
}

pub enum Event {
    Step(Step),
    /// The user has to do something at the TV; empty when done.
    Ask(&'static str),
    Log(String),
}

pub struct Options {
    /// Keep LG's updates away; they would remove root and Oxolight.
    pub block_updates: bool,
}

pub struct Installer<'a> {
    /// Our key, known hosts and downloads.
    pub dir: PathBuf,
    /// `oxolight-tv.tar.gz`.
    pub payload: PathBuf,
    pub emit: &'a dyn Fn(Event),
}

/// Where this computer keeps the key and the downloads.
pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(std::env::temp_dir, PathBuf::from);
    home.join("Library/Application Support/Oxolight")
}

const QUICK: Duration = Duration::from_millis(1200);

/// Look at one TV more closely.
pub fn inspect(ip: Ipv4Addr, dir: &Path) -> Result<Tv, String> {
    let version = oxo_ssap::webos_version(ip, Duration::from_secs(5))
        .map_err(|_| "No LG TV answers at this address. Is it switched on?".to_owned())?;
    let mut tv = Tv {
        ip,
        version,
        access: Access::Stock,
        model: None,
        installed: None,
    };
    if find::port_open(ip, 22, QUICK) {
        tv.access = Access::Locked;
        if let Some(ssh) = Ssh::open(ip, dir) {
            tv.access = Access::Ready;
            let about = ssh.luna(
                "luna://com.webos.service.tv.systemproperty/getSystemInfo",
                r#"{"keys":["modelName"]}"#,
            );
            tv.model = about
                .ok()
                .and_then(|r| oxo_ssap::json_string_field(r.trim(), "modelName"));
            let info = "cat /media/developer/apps/usr/palm/applications/org.webosbrew.oxolight/appinfo.json";
            tv.installed = ssh
                .run(info)
                .ok()
                .and_then(|r| oxo_ssap::json_string_field(&r, "version"));
        }
    }
    if tv.access != Access::Ready && find::port_open(ip, 23, QUICK) {
        tv.access = Access::Fresh;
    }
    Ok(tv)
}

impl Installer<'_> {
    fn step(&self, step: Step) {
        (self.emit)(Event::Step(step));
    }

    fn log(&self, line: impl Into<String>) {
        (self.emit)(Event::Log(line.into()));
    }

    /// Everything from the TV's present state to a running Oxolight.
    pub fn install(&self, tv: &Tv, options: &Options) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        if !self.payload.exists() {
            return Err("The TV package is missing from this app.".into());
        }
        let mut access = tv.access;
        if support(&tv.version) == Support::TooOld {
            return Err(format!("webOS {} is too old for Oxolight.", tv.version));
        }
        if access == Access::Locked {
            return Err("This TV is already rooted, but does not accept this Mac. Add the Mac's key in the \
                Homebrew Channel, or switch telnet on there, and try again."
                .into());
        }
        if access == Access::Stock {
            self.root(tv)?;
            access = Access::Fresh;
        }
        self.step(Step::Secure);
        let ssh = if access == Access::Fresh {
            self.secure_fresh(tv.ip)?
        } else {
            self.secure_ready(tv.ip)?
        };
        if options.block_updates {
            ssh.run("touch /var/luna/preferences/webosbrew_block_updates")?;
        }
        self.copy(&ssh)?;
        self.start(&ssh)
    }

    /// Remove Oxolight; LG's home screen is back after the restart. Root stays.
    pub fn uninstall(&self, tv: &Tv) -> Result<(), String> {
        let ssh = Ssh::open(tv.ip, &self.dir).ok_or("The TV does not let this Mac in.")?;
        self.log(ssh.run("sh /var/lib/webosbrew/oxolight/uninstall.sh --reboot")?);
        Ok(())
    }

    fn root(&self, tv: &Tv) -> Result<(), String> {
        self.step(Step::Download);
        let (python, script) = packages::rooting_tool(&self.dir.join("packages"))?;
        self.step(Step::Open);
        self.log(format!(
            "SlopBro {} -> webOS {}",
            packages::SLOPBRO.version,
            tv.version
        ));
        let mut child = Command::new(python)
            .arg(script)
            .args(["--webos-version", &tv.version, &tv.ip.to_string()])
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut last = String::new();
        let output = child.stderr.take().map(BufReader::new);
        for line in output
            .into_iter()
            .flat_map(BufRead::lines)
            .map_while(Result::ok)
        {
            if line.contains("pairing will be requested") {
                (self.emit)(Event::Ask("Accept the connection request on the TV."));
            } else if line.contains("registered") {
                (self.emit)(Event::Ask(""));
            }
            self.log(line.clone());
            last = line;
        }
        if !child.wait().is_ok_and(|s| s.success()) {
            return Err(format!(
                "The TV could not be opened. SlopBro says: {}",
                without_time(&last)
            ));
        }
        self.step(Step::Restart);
        (self.emit)(Event::Ask(
            "The TV now installs the Homebrew Channel. When it asks, choose \"Reboot now\".",
        ));
        let open = wait_for(Duration::from_secs(600), || {
            find::port_open(tv.ip, 23, QUICK) || find::port_open(tv.ip, 22, QUICK)
        });
        (self.emit)(Event::Ask(""));
        if !open {
            return Err("The TV did not come back opened. If it never showed the question, its firmware is \
                probably patched. Nothing on it has changed."
                .into());
        }
        Ok(())
    }

    /// Swap the open telnet shell for SSH with our key.
    fn secure_fresh(&self, ip: Ipv4Addr) -> Result<Ssh, String> {
        let key = shell::public_key(&self.dir)?;
        shell::forget_host(ip, &self.dir);
        let ssh = Ssh::new(ip, Login::OurKey, &self.dir);
        let mut telnet = Telnet::open(ip).map_err(|e| format!("The TV's shell is closed: {e}"))?;
        telnet.run(&add_key(&key))?;
        telnet.run("touch /var/luna/preferences/webosbrew_sshd_enabled")?;
        telnet.run(
            "mkdir -p /var/lib/webosbrew/sshd; pidof dropbear >/dev/null || \
             /media/developer/apps/usr/palm/services/org.webosbrew.hbchannel.service/bin/dropbear -R",
        )?;
        // Only once the new door works is the old one closed.
        if !wait_for(Duration::from_secs(40), || ssh.run("true").is_ok()) {
            return Err("SSH did not start on the TV.".into());
        }
        ssh.run(
            "touch /var/luna/preferences/webosbrew_telnet_disabled; sync; pkill telnetd; true",
        )?;
        self.log("SSH with a key works, telnet is closed");
        Ok(ssh)
    }

    fn secure_ready(&self, ip: Ipv4Addr) -> Result<Ssh, String> {
        let ssh = Ssh::open(ip, &self.dir).ok_or("The TV does not let this Mac in any more.")?;
        if ssh.login == Login::OurKey {
            return Ok(ssh);
        }
        ssh.run(&add_key(&shell::public_key(&self.dir)?))?;
        let ours = Ssh::new(ip, Login::OurKey, &self.dir);
        ours.run("true")?;
        self.log("This Mac now has a key of its own on the TV");
        Ok(ours)
    }

    fn copy(&self, ssh: &Ssh) -> Result<(), String> {
        self.step(Step::Copy);
        let unpack = "cd /tmp && rm -rf oxolight && tar xzf - && sh oxolight/install.sh 2>&1; \
            code=$?; rm -rf /tmp/oxolight; exit $code";
        let out = ssh.send(unpack, &self.payload)?;
        self.log(out.trim());
        Ok(())
    }

    fn start(&self, ssh: &Ssh) -> Result<(), String> {
        self.step(Step::Start);
        ssh.run("sync; (sleep 1; reboot) >/dev/null 2>&1 &")?;
        std::thread::sleep(Duration::from_secs(12));
        if !wait_for(Duration::from_secs(180), || ssh.run("pidof oxo-gl").is_ok()) {
            return Err("The TV restarted, but Oxolight is not running. Your TV still works; please report \
                this with the details below."
                .into());
        }
        self.log("Oxolight is running");
        Ok(())
    }
}

/// Add the key once, however often this runs.
fn add_key(key: &str) -> String {
    format!(
        "mkdir -p /home/root/.ssh && chmod 700 /home/root/.ssh && touch /home/root/.ssh/authorized_keys && \
         chmod 600 /home/root/.ssh/authorized_keys && \
         (grep -qF '{key}' /home/root/.ssh/authorized_keys || echo '{key}' >> /home/root/.ssh/authorized_keys)"
    )
}

fn without_time(line: &str) -> &str {
    line.strip_prefix('[')
        .and_then(|l| l.split_once("] "))
        .map_or(line, |(_, rest)| rest)
}

fn wait_for(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_what_to_expect() {
        assert_eq!(support("6.5.3"), Support::Tested);
        assert_eq!(support("8.2.0"), Support::Expected);
        assert_eq!(support("11.2.0"), Support::MaybeClosed);
        assert_eq!(support("4.9.7"), Support::TooOld);
        assert_eq!(support("?"), Support::MaybeClosed);
    }

    #[test]
    fn the_key_command_is_harmless_to_repeat() {
        let command = add_key("ssh-ed25519 AAAA oxolight");
        assert!(command.contains("grep -qF 'ssh-ed25519 AAAA oxolight'"));
    }

    #[test]
    fn error_lines_lose_their_timestamp() {
        assert_eq!(without_time("[01:25:44] no route"), "no route");
        assert_eq!(without_time("no route"), "no route");
    }
}
