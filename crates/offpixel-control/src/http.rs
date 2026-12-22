//! A tiny HTTP server side: one request per connection, small JSON replies, loopback only.
//!
//! Loopback alone is no protection: a page in the TV's web browser can reach 127.0.0.1 too. See
//! [`Request::is_from_browser`].

use crate::json;
use offpixel_json::Value;
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 64 * 1024;

/// A refused or failed request: status code and reason.
#[derive(Debug, PartialEq)]
pub struct Fail(pub u16, pub String);

impl Fail {
    pub fn bad(why: impl Into<String>) -> Fail {
        Fail(400, why.into())
    }
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Fail {
        Fail(500, e.to_string())
    }
}

pub type Reply = Result<Value, Fail>;

/// The body of a successful answer.
pub enum Body {
    Json(Value),
    /// MIME type and content.
    File(&'static str, Vec<u8>),
}

/// Query string and body fields.
#[derive(Debug, Default, PartialEq)]
pub struct Params(pub BTreeMap<String, String>);

impl Params {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    pub fn need(&self, key: &str) -> Result<&str, Fail> {
        self.get(key)
            .ok_or_else(|| Fail::bad(format!("missing parameter: {key}")))
    }

    fn add_form(&mut self, text: &str) {
        for pair in text.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                self.0.insert(unescape(k), unescape(v));
            }
        }
    }

    fn add_body(&mut self, body: &str) {
        if !body.trim_start().starts_with('{') {
            return self.add_form(&body.replace('+', " "));
        }
        if let Some(Value::Obj(m)) = json::parse_untrusted(body) {
            self.0.extend(m.into_iter().map(|(k, v)| match v {
                Value::Str(s) => (k, s),
                v => (k, json::text(&v)),
            }));
        }
    }
}

/// "on", "1", "true" / "off", "0", "false".
pub fn switch(value: &str) -> Result<bool, Fail> {
    match value {
        "on" | "1" | "true" => Ok(true),
        "off" | "0" | "false" => Ok(false),
        _ => Err(Fail::bad("expected on or off")),
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub params: Params,
    headers: Vec<(String, String)>,
}

impl Request {
    /// Parse everything up to the empty line.
    pub fn parse_head(head: &str) -> Option<Request> {
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let (method, target, version) = (first.next()?, first.next()?, first.next()?);
        if !version.starts_with("HTTP/1.") || !target.starts_with('/') {
            return None;
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let mut request = Request {
            method: method.into(),
            path: path.into(),
            ..Default::default()
        };
        request.params.add_form(query);
        for line in lines.filter(|l| !l.is_empty()) {
            let (name, value) = line.split_once(':')?;
            request
                .headers
                .push((name.to_ascii_lowercase(), value.trim().into()));
        }
        Some(request)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The name the client believes to talk to. Anything but loopback means DNS rebinding.
    fn is_for_us(&self) -> bool {
        let host = self.header("host").unwrap_or("");
        let name = match host.rsplit_once(':') {
            Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
            _ => host,
        };
        name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")
    }

    /// Browsers send `Origin` with scripted requests, but not with a plain `<img src="http://127.0.0.1/...">`,
    /// which is enough to restart the TV. That one is told by what no page can suppress: the browser's
    /// `User-Agent`, and on newer engines `Sec-Fetch-*`.
    fn is_from_browser(&self) -> bool {
        self.headers.iter().any(|(name, value)| {
            matches!(name.as_str(), "origin" | "referer")
                || name.starts_with("sec-")
                || name == "user-agent" && value.contains("Mozilla/")
        })
    }

    pub fn check(&self) -> Result<(), Fail> {
        if !matches!(self.method.as_str(), "GET" | "POST") {
            return Err(Fail(405, "GET or POST only".into()));
        }
        if !self.is_for_us() || self.is_from_browser() {
            return Err(Fail(403, "not for web pages".into()));
        }
        Ok(())
    }
}

/// Read and check one request. The body is only read for requests that are allowed.
pub fn read(stream: &mut TcpStream) -> Result<Request, Fail> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut data = Vec::new();
    let end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if data.len() > MAX_HEAD {
            return Err(Fail(431, "header too large".into()));
        }
        fill(stream, &mut data)?;
    };
    let malformed = || Fail::bad("malformed request");
    let head = std::str::from_utf8(&data[..end]).map_err(|_| malformed())?;
    let mut request = Request::parse_head(head).ok_or_else(malformed)?;
    request.check()?;
    let length = match request.header("content-length") {
        Some(n) => n.parse().map_err(|_| malformed())?,
        None => 0,
    };
    if length > MAX_BODY {
        return Err(Fail(413, "body too large".into()));
    }
    let mut body = data.split_off(end + 4);
    while body.len() < length {
        fill(stream, &mut body)?;
    }
    body.truncate(length);
    let body = String::from_utf8(body).map_err(|_| malformed())?;
    request.params.add_body(&body);
    Ok(request)
}

fn fill(stream: &mut TcpStream, data: &mut Vec<u8>) -> Result<(), Fail> {
    let mut chunk = [0; 4096];
    match stream.read(&mut chunk)? {
        0 => Err(Fail::bad("incomplete request")),
        n => {
            data.extend_from_slice(&chunk[..n]);
            Ok(())
        }
    }
}

pub fn respond(stream: &mut TcpStream, answer: Result<Body, Fail>) -> io::Result<()> {
    const JSON: &str = "application/json; charset=utf-8";
    let (status, kind, body) = match answer {
        Ok(Body::Json(v)) => (200, JSON, json::text(&v).into_bytes()),
        Ok(Body::File(kind, data)) => (200, kind, data),
        Err(Fail(status, why)) => {
            let body = json::obj! { "error": why };
            (status, JSON, json::text(&body).into_bytes())
        }
    };
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        500.. => "Internal Server Error",
        _ => "Refused",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)
}

/// Undo percent encoding. Broken sequences stay as they are.
fn unescape(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let [first, tail @ ..] = rest {
        let hex = |b: u8| (b as char).to_digit(16);
        rest = match (first, tail) {
            (b'%', [a, b, after @ ..]) if hex(*a).is_some() && hex(*b).is_some() => {
                out.push((hex(*a).unwrap_or(0) * 16 + hex(*b).unwrap_or(0)) as u8);
                after
            }
            _ => {
                out.push(*first);
                tail
            }
        };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(method: &str, headers: &str) -> u16 {
        let head = format!("{method} /action?name=rebootTv HTTP/1.1\r\n{headers}");
        match Request::parse_head(&head).unwrap().check() {
            Ok(()) => 200,
            Err(Fail(status, _)) => status,
        }
    }

    #[test]
    fn local_programs_are_served() {
        for host in ["127.0.0.1:9123", "127.0.0.1", "localhost", "LocalHost:80"] {
            assert_eq!(verdict("GET", &format!("Host: {host}")), 200, "{host}");
        }
        assert_eq!(
            verdict("POST", "hOsT: localhost\r\nUser-Agent: curl/8"),
            200
        );
    }

    #[test]
    fn other_names_are_refused() {
        for host in [
            "tv.example",
            "127.0.0.1.example",
            "localhost.example:9123",
            "",
        ] {
            assert_eq!(verdict("GET", &format!("Host: {host}")), 403, "{host}");
        }
        assert_eq!(verdict("GET", ""), 403);
    }

    #[test]
    fn web_pages_are_refused() {
        for extra in [
            "Origin: http://a.example",
            "Origin: null",
            "Referer: http://a.example/",
            "Sec-Fetch-Mode: no-cors",
            "User-Agent: Mozilla/5.0 (Web0S; Linux/SmartTV)",
        ] {
            let headers = format!("Host: 127.0.0.1:9123\r\n{extra}");
            assert_eq!(verdict("GET", &headers), 403, "{extra}");
        }
        assert_eq!(verdict("OPTIONS", "Host: localhost"), 405);
    }

    #[test]
    fn query_and_body_become_parameters() {
        let r =
            Request::parse_head("GET /a/b?x=1&name=Caf%C3%A9%20%26+Co&bad=%zz HTTP/1.0").unwrap();
        assert_eq!(r.path, "/a/b");
        assert_eq!(r.params.get("name"), Some("Café &+Co"));
        assert_eq!(r.params.get("bad"), Some("%zz"));
        assert!(r.params.need("nope").is_err());

        let mut p = Params::default();
        p.add_body("{\"s\":\"x\",\"n\":4,\"o\":{\"a\":true}}");
        assert_eq!(p.get("s"), Some("x"));
        assert_eq!(p.get("n"), Some("4"));
        assert_eq!(p.get("o"), Some("{\"a\":true}"));
        p.add_body("s=a+b");
        assert_eq!(p.get("s"), Some("a b"));
    }

    #[test]
    fn malformed_heads_are_refused() {
        for head in ["", "GET", "GET /", "GET / FTP/1", "GET x HTTP/1.1"] {
            assert!(Request::parse_head(head).is_none(), "{head:?}");
        }
        assert!(Request::parse_head("GET / HTTP/1.1\r\nno colon").is_none());
    }
}
