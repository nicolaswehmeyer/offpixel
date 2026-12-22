//! Network cameras: a list of names and stream addresses the user adds. The player opens the address itself.

use crate::config::Camera;
use crate::core::Core;
use crate::http::{Fail, Params, Reply};
use crate::json::obj;
use offpixel_json::Value;

impl Core {
    pub fn cameras(&self) -> Reply {
        let cameras: Vec<Value> = self.config().cameras.iter().map(shown).collect();
        Ok(obj! { "cameras": cameras })
    }

    fn camera(&self, p: &Params) -> Result<Camera, Fail> {
        let id = p.need("id")?;
        let mut cameras = self.config().cameras.into_iter();
        cameras
            .find(|c| c.id == id)
            .ok_or_else(|| Fail(404, "unknown camera".into()))
    }

    pub fn open_camera(&self, p: &Params) -> Reply {
        Ok(obj! { "ok": true, "stream": self.camera(p)?.url })
    }

    /// Nothing runs on behalf of a camera, so there is nothing to stop.
    pub fn close_camera(&self) -> Reply {
        Ok(obj! { "ok": true })
    }

    /// Change a camera, or add one if there is no `id`. What is not given stays.
    pub fn change_camera(&self, p: &Params) -> Reply {
        let given = |k: &str| p.get(k).map(str::trim).filter(|v| !v.is_empty());
        let mut camera = match given("id") {
            Some(_) => self.camera(p)?,
            None => Camera {
                id: String::new(),
                name: "Camera".into(),
                url: String::new(),
            },
        };
        if let Some(name) = given("name") {
            if name.chars().count() > 64 || name.chars().any(char::is_control) {
                return Err(Fail::bad("invalid name"));
            }
            camera.name = name.into();
        }
        // An edit form that was filled with the masked address sends it back unchanged.
        if let Some(url) = given("url").filter(|u| *u != masked(&camera.url)) {
            camera.url = url.into();
        }
        if !is_stream(&camera.url) {
            return Err(Fail::bad("expected an rtsp:// or http(s):// address"));
        }
        let camera = self.update(|c| {
            match c.cameras.iter_mut().find(|c| c.id == camera.id) {
                Some(old) => *old = camera.clone(),
                None => {
                    camera.id = free_id(&camera.name, &c.cameras);
                    c.cameras.push(camera.clone());
                }
            }
            camera
        })?;
        Ok(obj! { "ok": true, "camera": shown(&camera) })
    }

    pub fn delete_camera(&self, p: &Params) -> Reply {
        let id = self.camera(p)?.id;
        self.update(|c| c.cameras.retain(|c| c.id != id))?;
        Ok(obj! { "ok": true })
    }
}

fn shown(c: &Camera) -> Value {
    obj! {
        "id": c.id.as_str(),
        "name": c.name.as_str(),
        "url": masked(&c.url),
        "stream": c.url.as_str(),
        "ptz": false,
        "warm": false,
    }
}

/// A readable id made from the name.
fn free_id(name: &str, others: &[Camera]) -> String {
    let words: Vec<String> = name
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let base = match words.join("-") {
        s if s.is_empty() => "camera".into(),
        s => s,
    };
    std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|id| others.iter().all(|c| c.id != *id))
        .unwrap_or(base)
}

fn is_stream(url: &str) -> bool {
    let rest = ["rtsp://", "http://", "https://"]
        .iter()
        .find_map(|scheme| url.strip_prefix(scheme));
    url.len() <= 1024
        && rest.is_some_and(|r| !r.is_empty() && !r.starts_with('/'))
        && url
            .chars()
            .all(|c| !c.is_whitespace() && !c.is_control() && !matches!(c, '"' | '\\' | '`'))
}

/// The address without passwords, for the screen.
fn masked(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return String::new();
    };
    let (address, query) = match rest.split_once('?') {
        Some((a, q)) => (a, Some(q)),
        None => (rest, None),
    };
    // The last @ counts, even behind a slash: an unescaped password may contain either.
    let address = match address.rsplit_once('@') {
        Some((login, host)) => match login.split_once(':') {
            Some((user, _)) => format!("{user}:***@{host}"),
            None => format!("{login}@{host}"),
        },
        None => address.into(),
    };
    let query = query.map(|q| {
        let hide = |pair: &str| match pair.split_once('=') {
            Some((k, _)) if is_secret(k) => format!("{k}=***"),
            _ => pair.to_owned(),
        };
        let pairs: Vec<String> = q.split('&').map(hide).collect();
        format!("?{}", pairs.join("&"))
    });
    format!("{scheme}://{address}{}", query.unwrap_or_default())
}

fn is_secret(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["pass", "pwd", "pw", "token", "key", "auth", "secret"]
        .iter()
        .any(|s| key.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{list, str_at};
    use crate::tests::core;

    fn params(list: &[(&str, &str)]) -> Params {
        let own = |(k, v): &(&str, &str)| (k.to_string(), v.to_string());
        Params(list.iter().map(own).collect())
    }

    #[test]
    fn passwords_are_masked() {
        for (url, shown) in [
            (
                "rtsp://viewer:pass@cam.example:554/1",
                "rtsp://viewer:***@cam.example:554/1",
            ),
            (
                "rtsp://viewer:p@s/s@cam.example/1",
                "rtsp://viewer:***@cam.example/1",
            ),
            ("http://viewer@cam.example/", "http://viewer@cam.example/"),
            ("http://cam.example/v.mjpg", "http://cam.example/v.mjpg"),
            (
                "http://cam.example/v?user=a&Password=b&x=1",
                "http://cam.example/v?user=a&Password=***&x=1",
            ),
        ] {
            assert_eq!(masked(url), shown);
        }
    }

    #[test]
    fn addresses_are_checked() {
        for ok in ["rtsp://h/1", "http://h", "https://u:p@h:8443/a?b=c"] {
            assert!(is_stream(ok), "{ok}");
        }
        for bad in [
            "",
            "h/1",
            "file:///etc/passwd",
            "rtsp://",
            "rtsp:///x",
            "http://a b",
            "http://a\"b",
        ] {
            assert!(!is_stream(bad), "{bad:?}");
        }
    }

    #[test]
    fn add_change_open_delete() {
        let (_, core) = core("cameras");
        assert!(list(&core.cameras().unwrap(), "cameras").is_empty());
        let url = "rtsp://viewer:pass@cam.example/1";
        for _ in 0..2 {
            core.change_camera(&params(&[("name", "Front Door"), ("url", url)]))
                .unwrap();
        }
        let all = core.cameras().unwrap();
        let first = &list(&all, "cameras")[0];
        assert_eq!(str_at(first, "id"), "front-door");
        assert_eq!(str_at(first, "url"), "rtsp://viewer:***@cam.example/1");
        assert_eq!(str_at(first, "stream"), url);
        assert_eq!(str_at(&list(&all, "cameras")[1], "id"), "front-door-2");

        // Renaming with an empty or the masked address keeps the stored one.
        for kept in ["", "rtsp://viewer:***@cam.example/1"] {
            let p = params(&[("id", "front-door"), ("name", "Gate"), ("url", kept)]);
            core.change_camera(&p).unwrap();
            let open = core.open_camera(&params(&[("id", "front-door")])).unwrap();
            assert_eq!(str_at(&open, "stream"), url);
        }
        core.delete_camera(&params(&[("id", "front-door")]))
            .unwrap();
        let gone = params(&[("id", "front-door"), ("name", "x")]);
        for reply in [
            core.open_camera(&gone),
            core.change_camera(&gone),
            core.delete_camera(&gone),
        ] {
            assert_eq!(reply.unwrap_err().0, 404);
        }
        assert!(core
            .change_camera(&params(&[("name", "No address")]))
            .is_err());
    }
}
