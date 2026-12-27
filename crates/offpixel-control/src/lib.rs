//! The control service behind Offpixel's settings: a small HTTP server on the TV's loopback interface that
//! reads and changes TV settings over the Luna bus, and keeps a light watch in the background.
//!
//! Nothing on the TV changes until the user asks for it. [`run`] blocks, so a host program gives it a thread.

mod apps;
mod background;
mod cameras;
mod clock;
mod config;
mod core;
mod events;
mod http;
mod inputs;
mod json;
mod luna;
mod network;
mod picture;
mod routes;
mod schedule;
mod sun;
mod sysinfo;
mod system;

pub use json::text as to_json;

use crate::core::{Core, Paths};
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;

/// Clients served at the same time. The UI needs a handful, one of them for its long poll.
const MAX_CLIENTS: usize = 32;

/// Serve on `127.0.0.1:port` for good. Returns only if the port cannot be bound.
pub fn run(port: u16) -> io::Result<()> {
    serve(port, true)
}

/// Like [`run`]; without `background`, nothing happens except on request.
pub fn serve(port: u16, background: bool) -> io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let core = Arc::new(Core::new(Box::new(luna::LunaSend), Paths::on_tv()));
    let worker = core.clone();
    std::thread::spawn(move || worker.work());
    if background {
        let core = core.clone();
        std::thread::spawn(move || background::run(&core));
    }
    let clients = Arc::new(());
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else {
            // Out of file descriptors, for example: do not spin.
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        };
        if Arc::strong_count(&clients) > MAX_CLIENTS {
            continue;
        }
        let (core, client) = (core.clone(), clients.clone());
        std::thread::spawn(move || {
            let reply = http::read(&mut stream).and_then(|r| routes::answer(&core, &r));
            let _ = http::respond(&mut stream, reply);
            drop(client);
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    //! A pretend TV for the other modules' tests.

    use super::*;
    use crate::json::{list, obj, str_at, text};
    use crate::luna::Bus;
    use offpixel_json::Value;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// A fresh directory for one test.
    pub fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("offpixel-control-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[derive(Default)]
    pub struct Tv {
        /// `category/key@input/mode` or `category/key`, like the real thing.
        pub settings: Mutex<BTreeMap<String, String>>,
        pub replies: Mutex<BTreeMap<String, Value>>,
        pub calls: Mutex<Vec<(String, String)>>,
    }

    impl Tv {
        pub fn set(&self, key: &str, value: &str) {
            self.settings
                .lock()
                .unwrap()
                .insert(key.into(), value.into());
        }

        pub fn get(&self, key: &str) -> String {
            self.settings
                .lock()
                .unwrap()
                .get(key)
                .cloned()
                .unwrap_or_default()
        }

        pub fn reply(&self, uri: &str, reply: &str) {
            let v = offpixel_json::parse(reply).unwrap();
            self.replies.lock().unwrap().insert(uri.into(), v);
        }

        /// How often something was called.
        pub fn count(&self, uri: &str) -> usize {
            let calls = self.calls.lock().unwrap();
            calls.iter().filter(|(u, _)| u.ends_with(uri)).count()
        }

        fn key(params: &Value, key: &str) -> String {
            let category = str_at(params, "category");
            if category != "picture"
                || matches!(key, "pictureMode" | "energySaving" | "eyeComfortMode")
            {
                return format!("{category}/{key}");
            }
            let now = obj! { "input": "default", "pictureMode": "cinema" };
            let d = params.get("dimension").unwrap_or(&now);
            format!(
                "{category}/{key}@{}/{}",
                str_at(d, "input"),
                str_at(d, "pictureMode")
            )
        }
    }

    impl Bus for Arc<Tv> {
        fn call(&self, uri: &str, params: &Value, as_app: Option<&str>, _: u32) -> Value {
            self.calls.lock().unwrap().push((uri.into(), text(params)));
            if uri.ends_with("/getSystemSettings") {
                let settings = self.settings.lock().unwrap();
                let found = list(params, "keys")
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|k| {
                        let v = settings.get(&Tv::key(params, k))?;
                        Some((k.to_string(), Value::Str(v.clone())))
                    })
                    .collect();
                return obj! {
                    "returnValue": true,
                    "settings": Value::Obj(found),
                    "dimension": obj! {
                        "input": "default", "pictureMode": "cinema", "_3dStatus": "2d", "dynamicRange": "sdr",
                    },
                };
            }
            if uri.ends_with("/setSystemSettings") {
                assert_eq!(as_app, Some(luna::SETTINGS_APP));
                if let Some(Value::Obj(m)) = params.get("settings") {
                    for (k, v) in m {
                        self.set(&Tv::key(params, k), v.as_str().unwrap());
                    }
                }
                return obj! { "returnValue": true };
            }
            if uri.ends_with("/getSystemSettingDesc") {
                let results = list(params, "keys")
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|k| {
                        let per_mode =
                            matches!(k, "backlight" | "contrast" | "sharpness" | "peakBrightness");
                        let dims = if per_mode {
                            vec!["input", "pictureMode", "_3dStatus"]
                        } else {
                            vec![]
                        };
                        obj! { "key": k, "dimension": dims }
                    })
                    .collect::<Vec<_>>();
                return obj! { "returnValue": true, "results": results };
            }
            let replies = self.replies.lock().unwrap();
            replies.get(uri).cloned().unwrap_or(Value::Null)
        }
    }

    /// A service on a pretend TV that shows SDR in cinema mode.
    pub fn core(name: &str) -> (Arc<Tv>, Core) {
        let tv = Arc::new(Tv::default());
        tv.set("picture/pictureMode", "cinema");
        tv.set("picture/energySaving", "auto");
        tv.set("aiPicture/ai_Brightness", "on");
        tv.set("other/oledCareMode", "off");
        tv.set("picture/backlight@default/cinema", "65");
        let core = Core::new(Box::new(tv.clone()), Paths::below(&scratch(name)));
        (tv, core)
    }
}
