//! SSAP is the protocol LG's phone remote app speaks to the TV over WebSocket on ports 3000 and 3001. Offpixel
//! uses it to ask a TV for its version before touching it. This crate is the host-side client.
//!
//! Scope: transport ([`ws`]), pairing and requests ([`Ssap`]). The responses are small and known, so
//! a tiny field reader ([`json_string_field`]) is enough; it is not a general JSON parser.

pub mod ws;

use std::io;
use std::time::Duration;
use ws::WsConn;

/// The capabilities the client asks for when pairing. The TV shows a prompt the first time and then
/// returns a client-key that skips the prompt on later connections.
pub const MANIFEST: &str = r#"{"appVersion":"1.1","manifestVersion":1,"permissions":["APP_TO_APP","CLOSE","CONTROL_AUDIO","CONTROL_DISPLAY","CONTROL_INPUT_JOYSTICK","CONTROL_INPUT_MEDIA_PLAYBACK","CONTROL_INPUT_TV","CONTROL_POWER","LAUNCH","LAUNCH_WEBAPP","READ_APP_STATUS","READ_INSTALLED_APPS","READ_NETWORK_STATE","READ_POWER_STATE","READ_RUNNING_APPS","READ_SETTINGS","READ_UPDATE_INFO","WRITE_NOTIFICATION_TOAST","WRITE_SETTINGS"]}"#;

/// Build the `register` message. With a stored key the TV skips the on-screen prompt; without one
/// (`None`) it prompts and the caller must read the key from the `registered` reply and save it.
pub fn register_message(client_key: Option<&str>) -> String {
    let key = match client_key {
        Some(k) => format!(r#""client-key":{},"#, quote(k)),
        None => String::new(),
    };
    format!(
        r#"{{"type":"register","id":"register_0","payload":{{{key}"forcePairing":false,"pairingType":"PROMPT","manifest":{MANIFEST}}}}}"#
    )
}

/// Build a `request` message for a Luna `uri` with a JSON `payload` (already serialized, e.g. "{}").
pub fn request_message(id: &str, uri: &str, payload: &str) -> String {
    format!(
        r#"{{"type":"request","id":{},"uri":{},"payload":{payload}}}"#,
        quote(id),
        quote(uri)
    )
}

/// Find the string value of `key` anywhere in an SSAP reply (the fields we need, like `client-key`,
/// sit under `payload`). Returns `None` if absent or not a string.
pub fn json_string_field(s: &str, key: &str) -> Option<String> {
    find_str(&offpixel_json::parse(s).ok()?, key)
}

fn find_str(v: &offpixel_json::Value, key: &str) -> Option<String> {
    use offpixel_json::Value;
    match v {
        Value::Obj(map) => {
            if let Some(hit) = map.get(key).and_then(Value::as_str) {
                return Some(hit.to_string());
            }
            map.values().find_map(|c| find_str(c, key))
        }
        Value::Arr(items) => items.iter().find_map(|c| find_str(c, key)),
        _ => None,
    }
}

/// The TV's webOS version, for example "6.5.3". TVs tell this to anyone who says hello; nothing appears on
/// the screen. Newer firmware only answers on the encrypted port, older only on the plain one.
pub fn webos_version(ip: std::net::Ipv4Addr, timeout: Duration) -> io::Result<String> {
    let ask = |port: u16, tls: bool| -> io::Result<String> {
        let mut conn = WsConn::connect(&format!("{ip}:{port}"), "/", tls, timeout)?;
        conn.send_text(r#"{"type":"hello","id":"hello_0","payload":{}}"#)?;
        json_string_field(&conn.recv_text()?, "deviceOSReleaseVersion")
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no version in the reply"))
    };
    ask(3001, true).or_else(|_| ask(3000, false))
}

/// A paired SSAP session.
pub struct Ssap {
    conn: WsConn,
    counter: u32,
}

/// Outcome of pairing.
pub struct Paired {
    /// The client-key the TV returned. Save it to skip the prompt next time.
    pub client_key: String,
    /// True if a key was supplied and accepted without a new prompt.
    pub reused: bool,
}

impl Ssap {
    /// Connect to the TV's SSAP port (3000) and pair. With `client_key` = `None` the TV shows a prompt
    /// the user must accept. Reads replies until `registered` (success) or `error`.
    pub fn pair(
        ip: std::net::Ipv4Addr,
        client_key: Option<&str>,
        timeout: Duration,
    ) -> io::Result<(Self, Paired)> {
        let mut conn = WsConn::connect(&format!("{ip}:3001"), "/", true, timeout)
            .or_else(|_| WsConn::connect(&format!("{ip}:3000"), "/", false, timeout))?;
        conn.send_text(&register_message(client_key))?;
        for _ in 0..10 {
            let msg = conn.recv_text()?;
            match json_string_field(&msg, "type").as_deref() {
                Some("registered") => {
                    let key = json_string_field(&msg, "client-key")
                        .or_else(|| client_key.map(str::to_string))
                        .unwrap_or_default();
                    let reused = client_key == Some(key.as_str());
                    return Ok((
                        Ssap { conn, counter: 0 },
                        Paired {
                            client_key: key,
                            reused,
                        },
                    ));
                }
                Some("error") => {
                    let detail = json_string_field(&msg, "error").unwrap_or(msg);
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, detail));
                }
                // "response" with pairingType PROMPT is the "waiting for the user" step; keep reading.
                _ => continue,
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "no registration reply",
        ))
    }

    /// Send a Luna request and return the matching reply as raw JSON. `payload` is serialized JSON.
    pub fn request(&mut self, uri: &str, payload: &str) -> io::Result<String> {
        self.counter += 1;
        let id = format!("req_{}", self.counter);
        self.conn.send_text(&request_message(&id, uri, payload))?;
        for _ in 0..30 {
            let msg = self.conn.recv_text()?;
            if json_string_field(&msg, "id").as_deref() == Some(id.as_str()) {
                return Ok(msg);
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "no reply for request",
        ))
    }

    /// Launch an installed app by id (e.g. to open the exploit host app during rooting, or any app).
    pub fn launch(&mut self, app_id: &str) -> io::Result<String> {
        self.request(
            "ssap://system.launcher/launch",
            &format!(r#"{{"id":{}}}"#, quote(app_id)),
        )
    }
}

/// A JSON string literal.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_message_with_and_without_a_key() {
        let fresh = register_message(None);
        assert!(fresh.contains(r#""type":"register""#));
        assert!(fresh.contains(r#""pairingType":"PROMPT""#));
        assert!(fresh.contains("\"LAUNCH\""));
        assert!(!fresh.contains("client-key"));
        let returning = register_message(Some("abc123"));
        assert!(returning.contains(r#""client-key":"abc123""#));
    }

    #[test]
    fn request_message_is_well_formed() {
        let m = request_message(
            "req_1",
            "ssap://system.launcher/launch",
            r#"{"id":"netflix"}"#,
        );
        assert_eq!(
            m,
            r#"{"type":"request","id":"req_1","uri":"ssap://system.launcher/launch","payload":{"id":"netflix"}}"#
        );
    }

    #[test]
    fn reads_string_fields_including_the_client_key() {
        let reply =
            r#"{"type":"registered","id":"register_0","payload":{"client-key":"d2e9f...a1"}}"#;
        assert_eq!(
            json_string_field(reply, "type").as_deref(),
            Some("registered")
        );
        assert_eq!(
            json_string_field(reply, "client-key").as_deref(),
            Some("d2e9f...a1")
        );
        assert_eq!(json_string_field(reply, "missing"), None);
    }

    #[test]
    fn handles_escapes_and_non_string_values() {
        assert_eq!(
            json_string_field(r#"{"a":"x\"y\\z"}"#, "a").as_deref(),
            Some("x\"y\\z")
        );
        assert_eq!(
            json_string_field(r#"{"socketPath":"wss:\/\/t\/x"}"#, "socketPath").as_deref(),
            Some("wss://t/x")
        );
        assert_eq!(
            json_string_field(r#"{"returnValue":true}"#, "returnValue"),
            None
        );
        assert_eq!(json_string_field(r#"{"n":5}"#, "n"), None);
    }

    #[test]
    fn quote_escapes() {
        assert_eq!(quote(r#"a"b\c"#), r#""a\"b\\c""#);
    }
}
