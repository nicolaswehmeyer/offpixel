//! The door to webOS services: the TV's own `luna-send` (works for root only).

use crate::json;
use offpixel_json::Value;
use std::io;
use std::process::{Child, Command, Stdio};

const LUNA_SEND: &str = "/usr/bin/luna-send";

/// The picture processor only honours values that seem to come from LG's settings app.
pub const SETTINGS_APP: &str = "com.palm.app.settings";

/// One request, one reply. A trait so that everything above it can be tested without a TV.
pub trait Bus: Send + Sync {
    /// `null` if the service does not exist or does not answer.
    fn call(&self, uri: &str, params: &Value, as_app: Option<&str>, timeout_ms: u32) -> Value;
}

pub struct LunaSend;

impl Bus for LunaSend {
    fn call(&self, uri: &str, params: &Value, as_app: Option<&str>, timeout_ms: u32) -> Value {
        let mut cmd = Command::new(LUNA_SEND);
        if let Some(app) = as_app {
            cmd.args(["-a", app]);
        }
        cmd.args(["-n", "1", "-w", &timeout_ms.to_string()])
            .args([&format!("luna://{uri}"), &json::text(params)])
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        match cmd.output() {
            Ok(out) => last_reply(&String::from_utf8_lossy(&out.stdout)),
            Err(_) => Value::Null,
        }
    }
}

fn last_reply(output: &str) -> Value {
    output
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .and_then(|l| offpixel_json::parse(l).ok())
        .unwrap_or(Value::Null)
}

/// Start a subscription. The replies are lines on the child's standard output.
pub fn subscribe(uri: &str, params: &str) -> io::Result<Child> {
    let mut cmd = Command::new(LUNA_SEND);
    cmd.args(["-i", &format!("luna://{uri}"), params])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    end_with_us(&mut cmd);
    cmd.spawn()
}

/// Have the kernel end the child when the thread that started it is gone, or every crash or update of the
/// daemon would leave its subscriptions behind.
#[cfg(target_os = "linux")]
fn end_with_us(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    extern "C" {
        fn prctl(option: i32, ...) -> i32;
    }
    const PR_SET_PDEATHSIG: i32 = 1;
    const SIGKILL: std::ffi::c_ulong = 9;
    // SAFETY: prctl is a plain system call, allowed between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            prctl(PR_SET_PDEATHSIG, SIGKILL);
            Ok(())
        });
    }
}

#[cfg(not(target_os = "linux"))]
fn end_with_us(_: &mut Command) {}

/// webOS app ids: letters, digits, dot, dash, underscore.
pub fn is_app_id(id: &str) -> bool {
    is_word(id, 128, b".-_")
}

/// Letters, digits and the given extra characters, neither empty nor overlong.
pub fn is_word(s: &str, max: usize, extra: &[u8]) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_line_counts() {
        let v = last_reply("noise\n{\"a\":1}\n{\"a\":2}\n\n");
        assert_eq!(v.get("a").and_then(Value::as_i64), Some(2));
        assert_eq!(last_reply(""), Value::Null);
        assert_eq!(last_reply("not json"), Value::Null);
    }

    #[test]
    fn app_ids() {
        for id in ["netflix", "youtube.leanback.v4", "com.example.app-prod_2"] {
            assert!(is_app_id(id), "{id}");
        }
        for id in ["", "a b", "a\"b", "a;b", "$(x)", "../x", "a\nb", "ä"] {
            assert!(!is_app_id(id), "{id:?}");
        }
        assert!(!is_app_id(&"x".repeat(200)));
    }
}
