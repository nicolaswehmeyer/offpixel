//! Building and writing JSON; `offpixel_json` only reads it.

use offpixel_json::Value;

/// `obj! { "ok": true, "id": id }`. Missing (`None`) values become `null`.
macro_rules! obj {
    ($($key:literal : $value:expr),* $(,)?) => {
        offpixel_json::Value::Obj(
            [$(($key.to_string(), $crate::json::Json::json($value))),*].into_iter().collect(),
        )
    };
}
pub(crate) use obj;

/// Anything that can stand on the right side in `obj!`.
pub trait Json {
    fn json(self) -> Value;
}

impl Json for Value {
    fn json(self) -> Value {
        self
    }
}

impl Json for &str {
    fn json(self) -> Value {
        Value::Str(self.into())
    }
}

impl Json for String {
    fn json(self) -> Value {
        Value::Str(self)
    }
}

impl Json for bool {
    fn json(self) -> Value {
        Value::Bool(self)
    }
}

impl Json for f64 {
    fn json(self) -> Value {
        Value::Num(self)
    }
}

impl Json for i64 {
    fn json(self) -> Value {
        Value::Num(self as f64)
    }
}

impl Json for u8 {
    fn json(self) -> Value {
        Value::Num(self.into())
    }
}

impl<T: Json> Json for Option<T> {
    fn json(self) -> Value {
        self.map_or(Value::Null, Json::json)
    }
}

impl<T: Json> Json for Vec<T> {
    fn json(self) -> Value {
        Value::Arr(self.into_iter().map(Json::json).collect())
    }
}

/// Copy a field, `null` if it is not there.
pub fn field(v: &Value, path: &[&str]) -> Value {
    v.path(path).cloned().unwrap_or(Value::Null)
}

pub fn str_at<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    match v.get(key) {
        Some(Value::Arr(a)) => a,
        _ => &[],
    }
}

/// Add fields to an object.
pub fn with(mut v: Value, more: Value) -> Value {
    if let (Value::Obj(to), Value::Obj(from)) = (&mut v, more) {
        to.extend(from);
    }
    v
}

pub fn text(v: &Value) -> String {
    let mut out = String::new();
    write(v, &mut out);
    out
}

fn write(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        // JSON has no NaN or infinity.
        Value::Num(n) if !n.is_finite() => out.push_str("null"),
        Value::Num(n) => out.push_str(&n.to_string()),
        Value::Str(s) => quote(s, out),
        Value::Arr(a) => {
            out.push('[');
            for (i, v) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(v, out);
            }
            out.push(']');
        }
        Value::Obj(m) => {
            out.push('{');
            for (i, (k, v)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                quote(k, out);
                out.push(':');
                write(v, out);
            }
            out.push('}');
        }
    }
}

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Parse JSON sent by a client. The parser is recursive, so nesting must be bounded before it runs: a few
/// kilobytes of `[` would otherwise exhaust the stack and take the whole daemon down.
pub fn parse_untrusted(s: &str) -> Option<Value> {
    let (mut depth, mut in_string, mut escaped) = (0u32, false, false);
    for b in s.bytes() {
        match b {
            _ if escaped => escaped = false,
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            _ if in_string => {}
            b'[' | b'{' => {
                depth += 1;
                if depth > 32 {
                    return None;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    offpixel_json::parse(s).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_reads_back() {
        let v = obj! {
            "text": "a \"quoted\" \\ line\nand \u{1} é",
            "whole": 1_797_952_385_123_i64,
            "part": 0.5,
            "none": None::<bool>,
            "list": vec!["a", "b"],
            "deep": obj! { "on": true },
        };
        assert_eq!(offpixel_json::parse(&text(&v)).unwrap(), v);
        assert!(text(&v).contains("\"whole\":1797952385123"));
        assert_eq!(text(&Value::Num(f64::NAN)), "null");
    }

    #[test]
    fn nesting_is_bounded() {
        assert!(parse_untrusted(&"[".repeat(50_000)).is_none());
        assert!(parse_untrusted(&format!("{}{}", "[".repeat(40), "]".repeat(40))).is_none());
        assert!(parse_untrusted("{\"a\":\"[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[\"}").is_some());
        assert!(parse_untrusted("[[1],[2],{\"a\":[]}]").is_some());
    }
}
