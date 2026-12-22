//! SSAP is the protocol LG's phone remote app speaks to the TV over WebSocket on ports 3000 and 3001. Offpixel
//! uses it to ask a TV for its version before touching it. This crate is the host-side client.
//!
//! Scope: transport ([`ws`]) and the one question that needs no pairing. The responses are small and known, so
//! a tiny field reader ([`json_string_field`]) is enough; it is not a general JSON parser.

pub mod ws;

use std::io;
use std::time::Duration;
use ws::WsConn;

/// Find the string value of `key` anywhere in a reply (the fields we need, like `deviceOSReleaseVersion`,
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
