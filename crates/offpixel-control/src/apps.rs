//! Installed and running apps, and their icons.

use crate::core::Core;
use crate::http::{Fail, Params, Reply};
use crate::json::{field, list, obj, parse_untrusted, str_at, with};
use crate::luna::{is_app_id, SETTINGS_APP};
use offpixel_json::Value;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const STOCK_HOME: &str = "com.webos.app.home";
pub const OFFPIXEL: &str = "org.webosbrew.offpixel";

const MAX_ICON: u64 = 2 * 1024 * 1024;

pub fn is_home(app: &str) -> bool {
    matches!(app, STOCK_HOME | OFFPIXEL)
}

/// Where an app's icons may be: its folder, and file names from large to small.
#[derive(Debug, Clone, PartialEq)]
pub struct Icons {
    folder: PathBuf,
    names: Vec<String>,
}

impl Icons {
    /// `listApps` gives names relative to the app's folder; `listLaunchPoints` would give full paths, but
    /// neither the type of an app nor whether it is meant to be seen.
    fn of(app: &Value) -> Icons {
        let names = ["extraLargeIcon", "largeIcon", "icon"].map(|k| str_at(app, k));
        Icons {
            folder: str_at(app, "folderPath").into(),
            names: names
                .into_iter()
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }

    /// The largest usable icon. Names come from the app's own manifest, so they are not trusted either: the
    /// file has to lie inside the app's folder once all links are resolved.
    fn find(&self) -> Option<PathBuf> {
        let folder = self.folder.canonicalize().ok()?;
        self.names.iter().find_map(|name| {
            let path = folder.join(name).canonicalize().ok()?;
            let file = path.metadata().ok()?;
            (path.starts_with(&folder)
                && file.is_file()
                && file.len() <= MAX_ICON
                && image_type(&head(&path)?).is_some())
            .then_some(path)
        })
    }
}

fn head(path: &Path) -> Option<[u8; 4]> {
    let mut head = [0; 4];
    File::open(path).ok()?.read_exact(&mut head).ok()?;
    Some(head)
}

fn image_type(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        _ => None,
    }
}

/// `#rrggbb`. Manifests also have `#rgb`, colour names, or nothing.
fn color(app: &Value) -> Option<String> {
    ["iconColor", "bgColor"].iter().find_map(|k| {
        let c = str_at(app, k).trim().to_ascii_lowercase();
        let hex = match c.as_str() {
            "black" => "000000",
            "white" => "ffffff",
            c => c.strip_prefix('#')?,
        };
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        match hex.len() {
            3 => Some(
                std::iter::once('#')
                    .chain(hex.chars().flat_map(|c| [c, c]))
                    .collect(),
            ),
            6 => Some(format!("#{hex}")),
            _ => None,
        }
    })
}

/// LG's own apps that make sense on a home screen. Only the first, where other apps come from, is shown
/// unasked.
const USEFUL: [&str; 5] = [
    "com.webos.app.discovery",
    "com.webos.app.browser",
    "com.webos.app.mediadiscovery",
    "com.webos.app.igallery",
    "com.webos.app.lgchannels",
];

fn is_optional(app: &Value) -> bool {
    USEFUL[1..].contains(&str_at(app, "id"))
}

/// Something the user installed and can start. "stub" is a store placeholder, not an installed app.
fn is_users_app(app: &Value) -> bool {
    let flag = |k: &str| app.get(k).and_then(Value::as_bool);
    flag("visible") == Some(true)
        && (flag("systemApp") != Some(true) || USEFUL.contains(&str_at(app, "id")))
        && str_at(app, "type") != "stub"
        && str_at(app, "id") != OFFPIXEL
}

impl Core {
    pub fn foreground(&self) -> Option<String> {
        self.luna("com.webos.applicationManager/getForegroundAppInfo", obj! {})
            .get("appId")?
            .as_str()
            .map(str::to_owned)
    }

    pub fn launch(&self, id: &str, params: Value) -> Value {
        if id == SETTINGS_APP {
            *self.lg_settings.lock().unwrap() = Some(Instant::now());
        }
        let reply = self.luna(
            "com.webos.applicationManager/launch",
            obj! { "id": id, "params": params },
        );
        with_ok(reply)
    }

    pub fn close(&self, id: &str) -> Value {
        let reply = self.luna(
            "com.webos.applicationManager/closeByAppId",
            obj! { "id": id },
        );
        with_ok(reply)
    }

    fn list_apps(&self) -> Value {
        // The complete list is several times larger.
        let wanted = vec![
            "id",
            "title",
            "type",
            "visible",
            "systemApp",
            "folderPath",
            "icon",
            "largeIcon",
            "extraLargeIcon",
            "iconColor",
            "bgColor",
        ];
        let reply = self.luna(
            "com.webos.applicationManager/listApps",
            obj! { "properties": wanted },
        );
        let icons = list(&reply, "apps")
            .iter()
            .map(|a| (str_at(a, "id").to_owned(), Icons::of(a)))
            .collect();
        *self.icons.lock().unwrap() = icons;
        reply
    }

    pub fn apps(&self) -> Reply {
        let running = self.luna("com.webos.applicationManager/running", obj! {});
        let all = self.list_apps();
        let title = |id: &str| {
            list(&all, "apps")
                .iter()
                .find(|a| str_at(a, "id") == id)
                .map(|a| str_at(a, "title"))
                .filter(|t| !t.is_empty())
                .unwrap_or(id)
                .to_owned()
        };
        let running: Vec<Value> = list(&running, "running")
            .iter()
            .map(|a| {
                let id = str_at(a, "id");
                obj! { "id": id, "title": title(id), "type": field(a, &["appType"]) }
            })
            .collect();
        let mut apps: Vec<&Value> = list(&all, "apps")
            .iter()
            .filter(|a| is_users_app(a))
            .collect();
        apps.sort_by_key(|a| str_at(a, "title").to_lowercase());
        let apps: Vec<Value> = apps
            .into_iter()
            .map(|a| {
                let icon = Icons::of(a).find();
                obj! {
                    "id": str_at(a, "id"),
                    "title": str_at(a, "title"),
                    "type": str_at(a, "type"),
                    "icon": icon.map(|p| p.to_string_lossy().into_owned()),
                    "color": color(a),
                    "optional": is_optional(a),
                }
            })
            .collect();
        Ok(obj! { "foreground": self.foreground(), "running": running, "apps": apps })
    }

    /// The bytes of an app's icon with their type, for a UI that is jailed and cannot read other apps' files.
    pub fn icon(&self, p: &Params) -> Result<(&'static str, Vec<u8>), Fail> {
        let id = app_id(p)?;
        let known = || self.icons.lock().unwrap().get(id).cloned();
        let path = known().and_then(|i| i.find()).or_else(|| {
            // New or updated since the list was read.
            self.list_apps();
            known()?.find()
        });
        let missing = || Fail(404, "no icon".into());
        let mut data = Vec::new();
        File::open(path.ok_or_else(missing)?)?
            .take(MAX_ICON)
            .read_to_end(&mut data)?;
        let kind = image_type(&data).ok_or_else(missing)?;
        Ok((kind, data))
    }

    pub fn app_launch(&self, p: &Params) -> Reply {
        let params = match p.get("params") {
            None => obj! {},
            Some(text) => parse_untrusted(text)
                .filter(|v| matches!(v, Value::Obj(_)))
                .ok_or_else(|| Fail::bad("params is not an object"))?,
        };
        Ok(self.launch(app_id(p)?, params))
    }

    pub fn app_close(&self, p: &Params) -> Reply {
        Ok(self.close(app_id(p)?))
    }
}

fn app_id(p: &Params) -> Result<&str, Fail> {
    let id = p.need("id")?;
    is_app_id(id)
        .then_some(id)
        .ok_or_else(|| Fail::bad("invalid app id"))
}

/// The reply of a service, plus `ok`. Nothing at all becomes a plain failure.
pub fn with_ok(reply: Value) -> Value {
    let ok = reply.get("returnValue").and_then(Value::as_bool) == Some(true);
    match reply {
        Value::Obj(_) => with(reply, obj! { "ok": ok }),
        _ => obj! { "ok": false },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{core, scratch};
    use std::fs;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake";

    fn id(id: &str) -> Params {
        Params([("id".to_string(), id.to_string())].into())
    }

    #[test]
    fn only_what_the_user_installed_is_listed() {
        let (tv, core) = core("apps");
        tv.reply(
            "com.webos.applicationManager/listApps",
            r##"{"apps":[
                {"id":"b.video","title":"beta","type":"web","visible":true,"systemApp":false,"iconColor":"#ABC"},
                {"id":"a.video","title":"Alpha","type":"native","visible":true,"bgColor":"black"},
                {"id":"c.stub","title":"Placeholder","type":"stub","visible":true},
                {"id":"d.hidden","title":"Hidden","type":"web","visible":false},
                {"id":"e.system","title":"System","type":"web","visible":true,"systemApp":true},
                {"id":"org.webosbrew.offpixel","title":"Offpixel","type":"native","visible":true}]}"##,
        );
        tv.reply(
            "com.webos.applicationManager/running",
            r#"{"running":[{"id":"e.system","appType":"web"},{"id":"gone","appType":"web"}]}"#,
        );
        let reply = core.apps().unwrap();
        let of = |list_name, k| -> Vec<String> {
            let list = list(&reply, list_name);
            list.iter().map(|a| str_at(a, k).to_owned()).collect()
        };
        assert_eq!(of("apps", "id"), ["a.video", "b.video"]);
        assert_eq!(of("apps", "color"), ["#000000", "#aabbcc"]);
        assert_eq!(of("running", "title"), ["System", "gone"]);
    }

    #[test]
    fn the_store_is_offered_and_other_lg_apps_are_optional() {
        let app = |id: &str| obj! { "id": id, "type": "web", "visible": true, "systemApp": true };
        assert!(is_users_app(&app("com.webos.app.discovery")));
        assert!(!is_optional(&app("com.webos.app.discovery")));
        assert!(
            is_users_app(&app("com.webos.app.browser"))
                && is_optional(&app("com.webos.app.browser"))
        );
        assert!(!is_users_app(&app("com.webos.app.voice")));
    }

    #[test]
    fn icons_come_from_the_apps_own_folder_only() {
        let (tv, core) = core("icons");
        let dir = scratch("icon-files");
        let app = dir.join("app");
        fs::create_dir_all(app.join("img")).unwrap();
        fs::write(dir.join("secret.png"), PNG).unwrap();
        fs::write(app.join("img/small.png"), PNG).unwrap();
        fs::write(app.join("text.png"), "not a picture").unwrap();
        fs::write(app.join("huge.png"), vec![0x89; 3 << 20]).unwrap();
        std::os::unix::fs::symlink(dir.join("secret.png"), app.join("link.png")).unwrap();
        let ask = |large: &str, small: &str| {
            let reply = obj! { "apps": vec![obj! {
                "id": "a.b", "folderPath": app.to_string_lossy().into_owned(),
                "largeIcon": large, "icon": small,
            }]};
            tv.reply(
                "com.webos.applicationManager/listApps",
                &crate::json::text(&reply),
            );
            core.list_apps();
            core.icon(&id("a.b"))
        };
        let outside = dir.join("secret.png");
        for bad in [
            "../secret.png",
            "link.png",
            "text.png",
            "huge.png",
            "none.png",
        ] {
            assert_eq!(ask(bad, "").unwrap_err().0, 404, "{bad}");
            let (kind, data) = ask(bad, "./img/small.png").unwrap();
            assert_eq!((kind, &data[..]), ("image/png", PNG));
        }
        assert!(ask(&outside.to_string_lossy(), "").is_err());
        assert_eq!(core.icon(&id("x.y")).unwrap_err().0, 404);
        assert_eq!(core.icon(&id("../a.b")).unwrap_err().0, 400);
    }

    #[test]
    fn launch_requests_are_checked() {
        let (tv, core) = core("launch");
        assert!(core.app_launch(&id("a b")).is_err());
        let mut p = id("a.b");
        p.0.insert("params".into(), "[1]".into());
        assert!(core.app_launch(&p).is_err());
        assert_eq!(tv.count("/launch"), 0);
        tv.reply(
            "com.webos.applicationManager/launch",
            r#"{"returnValue":true}"#,
        );
        p.0.insert("params".into(), "{\"q\":1}".into());
        let reply = core.app_launch(&p).unwrap();
        assert_eq!(reply.get("ok"), Some(&Value::Bool(true)));
    }
}
