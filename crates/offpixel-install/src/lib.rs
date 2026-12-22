//! Installs Offpixel on an LG TV, from this computer over the local network.
//!
//!   find       TVs on the network and their webOS version
//!   packages   software by others, fetched from its authors with the user's consent
//!   shell      SSH and telnet
//!   wallpapers videos for the background
//!
//! What happens depends on how far the TV already is: a stock TV is rooted first (with SlopBro, which installs
//! the Homebrew Channel), a rooted one gets a key for this computer, and then the package from
//! `build/package.sh` is copied over and started.

pub mod find;
pub mod packages;
pub mod shell;
pub mod wallpapers;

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
    /// Offpixel was developed on this generation.
    Tested,
    /// The TV can be opened; nobody has confirmed Offpixel on it yet.
    Expected,
    /// Some TVs with this version can be opened, others not any more: LG closed the gap in between, without a new
    /// webOS version. Also for versions nobody has reported.
    MaybeClosed,
    /// Lacks what Offpixel builds on.
    TooOld,
}

/// From the reports to SlopBro and the data of CanI.RootMy.TV, December 2026. This only tells the user what to expect.
/// It must not keep anybody from trying, because both are behind LG's updates and sometimes contradict each other.
pub fn support(version: &str) -> Support {
    let mut numbers = version.split('.').map(|n| n.parse().unwrap_or(0));
    let mut next = || numbers.next().unwrap_or(0);
    match (next(), next(), next()) {
        (1..=4, ..) => Support::TooOld,
        (6, ..) => Support::Tested,
        (5 | 8 | 9, ..) | (7, 0..=5, _) => Support::Expected,
        (10, 0..=2, _) | (10, 3, 0..=1) | (11, 0..=1, _) => Support::Expected,
        _ => Support::MaybeClosed,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tv {
    pub ip: Ipv4Addr,
    /// webOS version.
    pub version: String,
    pub access: Access,
    /// Not every TV tells.
    pub model: Option<String>,
    /// Version of Offpixel on it.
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
    /// Copy Offpixel.
    Copy,
    /// Restart into Offpixel: the TV the first time, later only the program.
    Start,
}

pub enum Event {
    Step(Step),
    /// The user has to do something at the TV; empty when done.
    Ask(&'static str),
    Log(String),
    /// Percent of a long copy.
    Progress(u32),
}

pub struct Options {
    /// Keep LG's updates away; they would remove root and Offpixel.
    pub block_updates: bool,
}

pub struct Installer<'a> {
    /// Our key, known hosts and downloads.
    pub dir: PathBuf,
    /// `offpixel-tv.tar.gz`.
    pub payload: PathBuf,
    pub emit: &'a dyn Fn(Event),
    /// True once the user has seen that the TV refused; ends the long wait for its restart.
    pub refused: &'a dyn Fn() -> bool,
}

/// Where this computer keeps the key and the downloads.
pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(std::env::temp_dir, PathBuf::from);
    home.join("Library/Application Support/Offpixel")
}

const QUICK: Duration = Duration::from_millis(1200);

/// Look at one TV more closely.
pub fn inspect(ip: Ipv4Addr, dir: &Path) -> Result<Tv, String> {
    let version = offpixel_ssap::webos_version(ip, Duration::from_secs(5))
        .map_err(|_| "No LG TV answers at this address. Is it switched on?".to_owned())?;
    let mut tv = Tv {
        ip,
        version,
        access: Access::Stock,
        model: find::model(ip),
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
                .and_then(|r| offpixel_ssap::json_string_field(r.trim(), "modelName"))
                .or(tv.model);
            let info = "cat /media/developer/apps/usr/palm/applications/org.webosbrew.offpixel/appinfo.json";
            tv.installed = ssh
                .run(info)
                .ok()
                .and_then(|r| offpixel_ssap::json_string_field(&r, "version"));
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

    /// Everything from the TV's present state to a running Offpixel.
    pub fn install(&self, tv: &Tv, options: &Options) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        if !self.payload.exists() {
            return Err("The TV package is missing from this app.".into());
        }
        let mut access = tv.access;
        if support(&tv.version) == Support::TooOld {
            return Err(format!("webOS {} is too old for Offpixel.", tv.version));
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
        // A TV that runs Offpixel already swaps it on the spot.
        let running = ssh.run("pidof offpixeld").is_ok();
        self.copy(&ssh, running)?;
        self.start(&ssh, running)
    }

    /// Remove Offpixel; LG's home screen is back after the restart. Root stays.
    pub fn uninstall(&self, tv: &Tv) -> Result<(), String> {
        let ssh = Ssh::open(tv.ip, &self.dir).ok_or("The TV does not let this Mac in.")?;
        self.log(ssh.run("sh /var/lib/webosbrew/offpixel/uninstall.sh --reboot")?);
        Ok(())
    }

    /// Show this PNG while the home screen starts; without one, the Offpixel logo is back.
    pub fn startup_logo(&self, tv: &Tv, png: Option<&[u8]>) -> Result<(), String> {
        const FILE: &str =
            "/media/developer/apps/usr/palm/applications/org.webosbrew.offpixel/assets/start.png";
        let ssh = Ssh::open(tv.ip, &self.dir).ok_or("The TV does not let this Mac in.")?;
        let Some(png) = png else {
            return ssh.run(&format!("rm -f {FILE}")).map(drop);
        };
        check_logo(png)?;
        let copy = self.dir.join("start.png");
        std::fs::write(&copy, png).map_err(|e| e.to_string())?;
        ssh.send(
            &format!("cat > {FILE}.new && chmod 644 {FILE}.new && mv {FILE}.new {FILE}"),
            &copy,
        )?;
        let _ = std::fs::remove_file(&copy);
        ssh.run(&set_preference("startLogo", "own")).map(drop)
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
        let mut open = false;
        wait_for(Duration::from_secs(600), || {
            open = find::port_open(tv.ip, 23, QUICK) || find::port_open(tv.ip, 22, QUICK);
            open || (self.refused)()
        });
        (self.emit)(Event::Ask(""));
        if !open && (self.refused)() {
            return Err(
                "The TV refused, so its firmware is probably patched. Nothing on it has changed."
                    .into(),
            );
        }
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
            "mkdir -p /var/lib/webosbrew/sshd; netstat -tln | grep -q ':22 ' || \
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

    fn copy(&self, ssh: &Ssh, running: bool) -> Result<(), String> {
        self.step(Step::Copy);
        let how = if running { "--restart" } else { "" };
        let unpack = format!(
            "cd /tmp && rm -rf offpixel && tar xzf - && sh offpixel/install.sh {how} 2>&1; \
             code=$?; rm -rf /tmp/offpixel; exit $code"
        );
        let out = ssh.send(&unpack, &self.payload)?;
        self.log(out.trim());
        Ok(())
    }

    fn start(&self, ssh: &Ssh, running: bool) -> Result<(), String> {
        self.step(Step::Start);
        if running {
            // Another app may have come up from below in the meantime.
            let launch = r#"{"id":"org.webosbrew.offpixel","noSplash":true,"spinner":false}"#;
            ssh.luna("luna://com.webos.applicationManager/launch", launch)?;
        } else {
            ssh.run("sync; (sleep 1; reboot) >/dev/null 2>&1 &")?;
            std::thread::sleep(Duration::from_secs(12));
        }
        if !wait_for(Duration::from_secs(180), || {
            ssh.run("pidof offpixel-ui").is_ok()
        }) {
            return Err("The TV restarted, but Offpixel is not running. Your TV still works; please report \
                this with the details below."
                .into());
        }
        self.log("Offpixel is running");
        Ok(())
    }
}

/// The command that sets a preference of the home screen, which the control service keeps. It takes them as JSON in a
/// string. `value` stands in single quotes.
fn set_preference(key: &str, value: &str) -> String {
    format!(
        r#"curl -sf -m 5 -d '{{"prefs":"{{\"{key}\":\"{value}\"}}"}}' -H 'Content-Type: application/json' http://127.0.0.1:9123/prefs/set"#
    )
}

/// A PNG of sensible size: width and height stand at fixed places in its header.
fn check_logo(png: &[u8]) -> Result<(), String> {
    let number = |at: usize| {
        png.get(at..at + 4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
    };
    match (
        png.starts_with(b"\x89PNG\r\n\x1a\n"),
        number(16),
        number(20),
    ) {
        (true, Some(1..=4096), Some(1..=4096)) if png.len() <= 8 << 20 => Ok(()),
        (true, ..) => Err("The picture is too large. Up to 4096 pixels and 8 MB work.".into()),
        _ => Err("This is not a PNG picture.".into()),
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

    /// The whole way, rooting included, on the TV named by OFFPIXEL_TEST_TV. Somebody has to answer the TV's questions.
    /// Works on a TV that was rooted before: SlopBro does not mind.
    #[test]
    #[ignore = "changes a real TV"]
    fn a_tv_as_shipped() {
        let ip = std::env::var("OFFPIXEL_TEST_TV").unwrap().parse().unwrap();
        let payload = concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/offpixel-tv.tar.gz");
        let installer = Installer {
            dir: std::env::temp_dir().join("offpixel-test"),
            payload: payload.into(),
            emit: &|event| match event {
                Event::Step(step) => println!("== {step:?}"),
                Event::Ask(text) => println!(">> {text}"),
                Event::Log(line) => println!("   {line}"),
                Event::Progress(_) => {}
            },
            refused: &|| false,
        };
        let mut tv = inspect(ip, &installer.dir).unwrap();
        println!("{tv:?}");
        tv.access = Access::Stock;
        let options = Options {
            block_updates: true,
        };
        installer.install(&tv, &options).unwrap();
        assert_eq!(inspect(ip, &installer.dir).unwrap().access, Access::Ready);
    }

    #[test]
    fn versions_and_what_to_expect() {
        let all = |versions: &[&str], expected| {
            for v in versions {
                assert_eq!(support(v), expected, "{v}");
            }
        };
        all(&["6.0.0", "6.5.3"], Support::Tested);
        all(&["5.6.2", "7.5.8", "8.5.0", "9.2.4"], Support::Expected);
        all(&["10.3.1", "11.1.0"], Support::Expected);
        all(&["7.6.0", "10.3.2", "11.2.0"], Support::MaybeClosed);
        all(&["12.0.0", "?", ""], Support::MaybeClosed);
        all(&["4.9.7", "3.4"], Support::TooOld);
    }

    /// Whatever we do not know has to stay possible.
    #[test]
    fn only_old_tvs_are_turned_away() {
        for major in 5..40 {
            for minor in 0..12 {
                assert_ne!(support(&format!("{major}.{minor}.0")), Support::TooOld);
            }
        }
    }

    #[test]
    fn only_reasonable_pictures_become_the_logo() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x02\0\0\0\x01\0".to_vec();
        assert!(check_logo(&png).is_ok());
        png[16] = 1;
        assert!(check_logo(&png).unwrap_err().contains("too large"));
        assert!(check_logo(b"GIF89a").is_err() && check_logo(b"\x89PNG\r\n\x1a\n").is_err());
    }

    #[test]
    fn the_key_command_is_harmless_to_repeat() {
        let command = add_key("ssh-ed25519 AAAA offpixel");
        assert!(command.contains("grep -qF 'ssh-ed25519 AAAA offpixel'"));
    }

    #[test]
    fn error_lines_lose_their_timestamp() {
        assert_eq!(without_time("[01:25:44] no route"), "no route");
        assert_eq!(without_time("no route"), "no route");
    }
}
