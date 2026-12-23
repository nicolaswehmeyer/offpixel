//! Thin wrapper around the TV's own `luna-send` (root only), which reaches every webOS service.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const LUNA_SEND: &str = "/usr/bin/luna-send";

/// One request, one reply.
pub fn call(uri: &str, payload: &str) -> Option<offpixel_json::Value> {
    let out = Command::new(LUNA_SEND)
        .args(["-n", "1", "-w", "5000", uri, payload])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    offpixel_json::parse(text.trim()).ok()
}

/// Start a subscription; the caller owns the process and reads its replies with [`replies`].
pub fn subscribe(uri: &str, payload: &str) -> std::io::Result<Child> {
    Command::new(LUNA_SEND)
        .args(["-i", uri, payload])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

pub fn replies(child: &mut Child) -> impl Iterator<Item = offpixel_json::Value> {
    child
        .stdout
        .take()
        .into_iter()
        .flat_map(|out| BufReader::new(out).lines().map_while(Result::ok))
        .filter_map(|line| offpixel_json::parse(line.trim()).ok())
}

/// Follow a subscription for as long as the daemon lives, re-subscribing whenever the stream ends.
pub fn follow(uri: &str, payload: &str, mut on_reply: impl FnMut(&offpixel_json::Value)) -> ! {
    loop {
        if let Ok(mut child) = subscribe(uri, payload) {
            for reply in replies(&mut child) {
                on_reply(&reply);
            }
            let _ = child.wait();
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}
