//! The recogniser as seen from here: a process without rights of its own, told over a pipe what was heard. See
//! `crates/offpixel-voice`.

use super::{model, words};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const DIR: &str = "/var/lib/webosbrew/offpixel";
/// Three are hardly faster than two and leave less for the app in front.
const THREADS: &str = "2";
/// What has to be free besides the model (50 MB, 65 MB at work).
const NEEDED_KB: u64 = 180_000;
const PR_SET_NO_NEW_PRIVS: i32 = 38;

pub struct Engine {
    child: Child,
    /// Written by a thread of its own: a recogniser that hangs must never keep us from seeing the key come up.
    to: Sender<Vec<u8>>,
    from: Receiver<String>,
    asked: u32,
}

impl Engine {
    /// Starts loading the model, which takes about a second. What is said meanwhile waits in the pipe.
    pub fn start(language: &str, names: &[String]) -> Result<Engine, &'static str> {
        let (speech, detector) = model::files(language).ok_or("The speech model is missing.")?;
        if free_memory().is_some_and(|kb| kb < NEEDED_KB) {
            return Err("Not enough memory.");
        }
        let program = program().ok_or("Voice control does not work on this TV.")?;
        let mut command = Command::new(program);
        command
            .arg(speech)
            .arg(detector)
            .args([language, THREADS])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        unprivileged(&mut command, 10);
        let child = command
            .spawn()
            .map_err(|_| "Voice control does not work on this TV.")?;
        Ok(Engine::over(child, language, names))
    }

    /// Talks to a recogniser that has been started, and tells it which names to expect.
    pub fn over(mut child: Child, language: &str, names: &[String]) -> Engine {
        let (say, from) = channel();
        if let Some(out) = child.stdout.take() {
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if say.send(line).is_err() {
                        return;
                    }
                }
            });
        }
        let (to, messages) = channel::<Vec<u8>>();
        if let Some(mut pipe) = child.stdin.take() {
            std::thread::spawn(move || {
                for message in messages {
                    if pipe.write_all(&message).is_err() {
                        return;
                    }
                }
            });
        }
        let engine = Engine {
            to,
            child,
            from,
            asked: 0,
        };
        engine.expect(language, names);
        engine
    }

    /// Tells it which names to think of.
    pub fn expect(&self, language: &str, names: &[String]) {
        let mut expected: Vec<&str> = words::expected(language).to_vec();
        expected.extend(names.iter().map(String::as_str));
        self.tell(b'w', expected.join("\n").as_bytes());
    }

    fn tell(&self, kind: u8, data: &[u8]) {
        let mut message = vec![kind];
        message.extend((data.len() as u32).to_le_bytes());
        message.extend(data);
        let _ = self.to.send(message); // if nobody takes it, there will be no answer
    }

    pub fn begin(&mut self) {
        self.tell(b'n', &[]);
    }

    pub fn hear(&mut self, samples: &[i16]) {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.tell(b'a', &data);
    }

    /// Asks for what has been said so far; the number tells the answers apart.
    pub fn ask(&mut self) -> u32 {
        self.asked += 1;
        self.tell(b't', self.asked.to_string().as_bytes());
        self.asked
    }

    /// Waits for the answer to question `number`.
    pub fn answer(&mut self, number: u32, time: Duration) -> Option<String> {
        let until = Instant::now() + time;
        loop {
            let left = until.checked_duration_since(Instant::now())?;
            let line = self.from.recv_timeout(left).ok()?;
            if let Some(text) = answer_to(&line, number) {
                return Some(text.into());
            }
        }
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn answer_to(line: &str, number: u32) -> Option<&str> {
    let (n, text) = line.strip_prefix("text ")?.split_once(' ')?;
    (n.parse() == Ok(number)).then(|| text.trim())
}

/// Time to give ours back.
pub fn is_memory_short() -> bool {
    free_memory().is_some_and(|kb| kb < NEEDED_KB / 2)
}

fn free_memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?;
    line.split_whitespace().next()?.parse().ok()
}

/// The fastest build this processor can run. Its kernel does not say: on a webOS 6 TV with Cortex-A55 cores the
/// instructions are there, but `/proc/cpuinfo` does not list them. So each build is asked to try.
fn program() -> Option<String> {
    ["offpixel-voice-fast", "offpixel-voice"]
        .map(|name| format!("{DIR}/{name}"))
        .into_iter()
        .find(|p| {
            let mut probe = Command::new(p);
            probe
                .arg("--probe")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            probe.status().is_ok_and(|s| s.success())
        })
}

/// Runs a program as `nobody`, with no way back to more, and behind the others (`yields`).
pub fn unprivileged(command: &mut Command, yields: i32) {
    extern "C" {
        fn nice(by: i32) -> i32;
        fn prctl(option: i32, a: usize, b: usize, c: usize, d: usize) -> i32;
    }
    let (user, group) = nobody(&std::fs::read_to_string("/etc/passwd").unwrap_or_default());
    command.env_clear().current_dir("/").uid(user).gid(group);
    unsafe {
        command.pre_exec(move || {
            nice(yields);
            if prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

fn nobody(passwd: &str) -> (u32, u32) {
    let line = passwd.lines().find(|l| l.starts_with("nobody:"));
    let mut ids = line
        .into_iter()
        .flat_map(|l| l.split(':').skip(2))
        .map(str::parse);
    match (ids.next(), ids.next()) {
        (Some(Ok(user)), Some(Ok(group))) if user != 0 => (user, group),
        _ => (65534, 65534),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_belong_to_questions() {
        assert_eq!(answer_to("text 2 Open YouTube.", 2), Some("Open YouTube."));
        assert_eq!(answer_to("text 2 ", 2), Some(""));
        assert_eq!(answer_to("text 1 Open", 2), None);
        assert_eq!(answer_to("ready", 2), None);
    }

    #[test]
    fn nobody_is_never_root() {
        assert_eq!(
            nobody("root:x:0:0::/:/bin/sh\nnobody:x:99:99:nobody:/home:/bin/false\n"),
            (99, 99)
        );
        assert_eq!(nobody("nobody:x:0:0::/:/bin/sh\n"), (65534, 65534));
        assert_eq!(nobody(""), (65534, 65534));
    }
}
