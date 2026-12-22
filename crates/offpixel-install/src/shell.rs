//! Ways to run commands on a rooted TV: SSH through the system's own client, and telnet for the one moment
//! after rooting when nothing else is there yet.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How this computer gets in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Login {
    /// The key made for this purpose.
    OurKey,
    /// One of the user's own keys, on a TV that was rooted before.
    UserKeys,
    /// The Homebrew Channel's well-known password, valid until a key is set.
    DefaultPassword,
}

/// The TV as seen from this computer; `dir` holds the key and the known hosts.
#[derive(Clone)]
pub struct Ssh {
    pub ip: Ipv4Addr,
    pub login: Login,
    dir: PathBuf,
}

impl Ssh {
    pub fn new(ip: Ipv4Addr, login: Login, dir: &Path) -> Ssh {
        Ssh {
            ip,
            login,
            dir: dir.to_owned(),
        }
    }

    /// The first login that works.
    pub fn open(ip: Ipv4Addr, dir: &Path) -> Option<Ssh> {
        [Login::OurKey, Login::UserKeys, Login::DefaultPassword]
            .into_iter()
            .map(|login| Ssh::new(ip, login, dir))
            .find(|ssh| ssh.run("echo in").is_ok_and(|out| out.trim() == "in"))
    }

    fn command(&self) -> Command {
        let known = format!(
            "UserKnownHostsFile={}",
            quoted(&self.dir.join("known_hosts"))
        );
        let mut c = Command::new("/usr/bin/ssh");
        // The user's own ssh settings are none of our business and could get in the way.
        c.args(["-F", "none", "-o", "StrictHostKeyChecking=accept-new"])
            .args(["-o", &known, "-o", "ConnectTimeout=6"])
            .args(["-o", "ServerAliveInterval=5", "-o", "LogLevel=ERROR"]);
        match self.login {
            Login::OurKey => {
                c.args(["-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-i"])
                    .arg(self.dir.join("id_ed25519"));
            }
            Login::UserKeys => {
                c.args(["-o", "BatchMode=yes"]);
            }
            Login::DefaultPassword => {
                let ask = self.dir.join("askpass");
                let _ = write_script(&ask, "#!/bin/sh\necho alpine\n");
                c.args([
                    "-o",
                    "PubkeyAuthentication=no",
                    "-o",
                    "NumberOfPasswordPrompts=1",
                ])
                .env("SSH_ASKPASS", ask)
                .env("SSH_ASKPASS_REQUIRE", "force");
            }
        }
        c.arg(format!("root@{}", self.ip));
        c
    }

    pub fn run(&self, command: &str) -> Result<String, String> {
        finish(self.command().arg(command).stdin(Stdio::null()))
    }

    /// Run with a file as input.
    pub fn send(&self, command: &str, file: &Path) -> Result<String, String> {
        let input = std::fs::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
        finish(self.command().arg(command).stdin(input))
    }

    /// The same for large files, reporting percent as it goes.
    pub fn send_slowly(
        &self,
        command: &str,
        file: &Path,
        progress: &dyn Fn(u32),
    ) -> Result<(), String> {
        let mut input =
            std::fs::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let size = input.metadata().map_err(|e| e.to_string())?.len().max(1);
        let mut child = self
            .command()
            .arg(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut pipe = child.stdin.take().expect("piped");
        let (mut buf, mut done, mut told) = (vec![0u8; 256 * 1024], 0u64, 101);
        loop {
            let n = input.read(&mut buf).map_err(|e| e.to_string())?;
            // A failed write means that the other side has given up; its message says why.
            if n == 0 || pipe.write_all(&buf[..n]).is_err() {
                break;
            }
            done += n as u64;
            let percent = (done * 100 / size) as u32;
            if percent != told {
                told = percent;
                progress(percent);
            }
        }
        drop(pipe);
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(if why.is_empty() {
                "The connection to the TV was lost.".into()
            } else {
                why
            })
        }
    }

    /// Ask webOS. `luna-send` stays silent without a terminal.
    pub fn luna(&self, uri: &str, payload: &str) -> Result<String, String> {
        let ask = format!("luna-send -n 1 -w 5000 '{uri}' '{payload}'");
        finish(self.command().arg("-tt").arg(ask).stdin(Stdio::null()))
    }
}

fn finish(command: &mut Command) -> Result<String, String> {
    let out = command.output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(text);
    }
    let error = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    Err(if error.is_empty() { text } else { error })
}

/// ssh splits option values at spaces, and "Application Support" has one.
fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

fn write_script(path: &Path, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

/// The public half of our key; made on first use.
pub fn public_key(dir: &Path) -> Result<String, String> {
    let key = dir.join("id_ed25519");
    if !key.exists() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        finish(
            Command::new("/usr/bin/ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-C", "offpixel", "-f"])
                .arg(&key),
        )?;
    }
    let text = std::fs::read_to_string(dir.join("id_ed25519.pub")).map_err(|e| e.to_string())?;
    Ok(text.trim().to_owned())
}

/// Forget the TV's old identity. A freshly rooted TV has a new one.
pub fn forget_host(ip: Ipv4Addr, dir: &Path) {
    let _ = finish(
        Command::new("/usr/bin/ssh-keygen")
            .args(["-R", &ip.to_string(), "-f"])
            .arg(dir.join("known_hosts")),
    );
}

/// A root shell without a password, which the Homebrew Channel leaves open after rooting.
pub struct Telnet(TcpStream);

impl Telnet {
    pub fn open(ip: Ipv4Addr) -> std::io::Result<Telnet> {
        let s = TcpStream::connect_timeout(&SocketAddr::from((ip, 23)), Duration::from_secs(3))?;
        s.set_read_timeout(Some(Duration::from_millis(300)))?;
        Ok(Telnet(s))
    }

    /// Run a command and return what it printed.
    pub fn run(&mut self, command: &str) -> Result<String, String> {
        // The shell echoes what is typed, so the typed marker differs from the printed one.
        let line = format!("{command}; echo OFF''DONE $?\n");
        self.0
            .write_all(line.as_bytes())
            .map_err(|e| e.to_string())?;
        let end = Instant::now() + Duration::from_secs(25);
        let (mut raw, mut buf) = (Vec::new(), [0u8; 2048]);
        while Instant::now() < end {
            match self.0.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let (text, answer) = negotiate(&buf[..n]);
                    raw.extend(text);
                    let _ = self.0.write_all(&answer);
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(e.to_string()),
            }
            let text = String::from_utf8_lossy(&raw);
            if let Some((out, status)) = text.split_once("OFFDONE ") {
                if let Some((code, _)) = status.split_once(['\r', '\n']) {
                    return if code.trim() == "0" {
                        Ok(out.to_owned())
                    } else {
                        Err(out.trim().to_owned())
                    };
                }
            }
        }
        Err("The TV's shell does not answer.".into())
    }
}

/// Take telnet's option talk out of the stream and refuse every option.
fn negotiate(data: &[u8]) -> (Vec<u8>, Vec<u8>) {
    const IAC: u8 = 255;
    let (mut text, mut answer) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < data.len() {
        match (data[i], data.get(i + 1), data.get(i + 2)) {
            // WILL and WONT get DONT, DO and DONT get WONT.
            (IAC, Some(verb @ 251..=254), Some(option)) => {
                let refuse = if *verb < 253 { 254 } else { 252 };
                answer.extend([IAC, refuse, *option]);
                i += 3;
            }
            (IAC, Some(_), _) => i += 2,
            (byte, ..) => {
                text.push(byte);
                i += 1;
            }
        }
    }
    (text, answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn telnet_options_are_refused_and_removed() {
        let (text, answer) = negotiate(&[255, 253, 1, b'#', 255, 251, 3, b' ']);
        assert_eq!(text, b"# ");
        assert_eq!(answer, [255, 252, 1, 255, 254, 3]);
    }

    #[test]
    fn telnet_reads_output_and_status() {
        // A stand-in for the TV that echoes the line and then answers it.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            for reply in ["one\r\nOFFDONE 0\r\n# ", "no\r\nOFFDONE 2\r\n# "] {
                let mut buf = [0; 256];
                let n = s.read(&mut buf).unwrap();
                s.write_all(&buf[..n]).unwrap();
                s.write_all(reply.as_bytes()).unwrap();
            }
        });
        let s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let mut telnet = Telnet(s);
        assert!(telnet.run("echo one").unwrap().contains("one\r\n"));
        assert!(telnet.run("false").is_err());
    }

    #[test]
    fn paths_with_spaces_survive_ssh() {
        assert_eq!(quoted(Path::new("/a b/c")), "\"/a b/c\"");
    }
}
