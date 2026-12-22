//! Which path does what.

use crate::core::Core;
use crate::http::{Body, Fail, Params, Reply, Request};
use crate::json::{obj, parse_untrusted};
use offpixel_json::Value;
use std::time::Duration;

/// The UI waits 40 seconds before it asks again.
const LONG_POLL: Duration = Duration::from_secs(25);

pub fn answer(core: &Core, request: &Request) -> Result<Body, Fail> {
    let p = &request.params;
    if request.path == "/icon" {
        return core.icon(p).map(|(kind, data)| Body::File(kind, data));
    }
    match request.path.as_str() {
        "/health" => Ok(obj! {
            "ok": true, "service": "offpixel-control", "version": env!("CARGO_PKG_VERSION"),
        }),
        "/status" => core.status(),
        "/set" => core.set(p),
        "/settings" => core.settings(p),
        "/settings/set" => core.change_setting(p),
        "/panel" => core.panel(),
        "/panel/set" => core.change_panel(p),
        "/schedule" => core.schedule(),
        "/schedule/set" => core.change_schedule(p),
        "/system" => core.system(),
        "/system/set" => core.change_system(p),
        "/action" => core.action(p),
        "/inputs" => core.inputs(),
        "/inputs/set" => core.change_input(p),
        "/apps" => core.apps(),
        "/app/launch" => core.app_launch(p),
        "/app/close" => core.app_close(p),
        "/cameras" => core.cameras(),
        "/cameras/set" => core.change_camera(p),
        "/cameras/delete" => core.delete_camera(p),
        "/cameras/open" => core.open_camera(p),
        "/cameras/close" => core.close_camera(),
        "/prefs" => Ok(Value::Obj(core.config().prefs)),
        "/prefs/set" => change_prefs(core, p),
        "/network" => core.network(),
        "/wifi/scan" => core.wifi_scan(),
        "/sysinfo" => Ok(crate::sysinfo::read()),
        "/events" => {
            let since = p.get("since").and_then(|s| s.parse().ok()).unwrap_or(-1);
            Ok(core.events.wait(since, LONG_POLL))
        }
        _ => Err(Fail(404, "not found".into())),
    }
    .map(Body::Json)
}

/// `prefs` is an object with only the changed keys. Whoever sends it can name itself with `from=launcher` to
/// be spared the event about its own change.
fn change_prefs(core: &Core, p: &Params) -> Reply {
    let Some(Value::Obj(new)) = parse_untrusted(p.need("prefs")?) else {
        return Err(Fail::bad("prefs is not an object"));
    };
    let all = core.update(|c| {
        c.prefs.extend(new);
        c.prefs.clone()
    })?;
    if p.get("from") != Some("launcher") {
        core.events.emit(obj! { "type": "prefs" });
    }
    Ok(Value::Obj(all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{list, text};
    use crate::tests::core;

    fn get(core: &Core, target: &str) -> Reply {
        let head = format!("GET {target} HTTP/1.1\r\nHost: localhost");
        match answer(core, &Request::parse_head(&head).unwrap())? {
            Body::Json(v) => Ok(v),
            Body::File(kind, _) => Ok(Value::Str(kind.into())),
        }
    }

    #[test]
    fn every_path_the_ui_reads_answers() {
        let (_, core) = core("routes");
        for path in [
            "/health",
            "/status",
            "/panel",
            "/schedule",
            "/system",
            "/inputs",
            "/apps",
            "/cameras",
            "/prefs",
            "/network",
            "/wifi/scan",
            "/sysinfo",
            "/events",
            "/settings?keys=contrast",
            "/action?name=panelInfo",
            "/action?name=systemInfo",
            "/cameras/close",
        ] {
            assert!(get(&core, path).is_ok(), "{path}");
        }
        assert_eq!(get(&core, "/nope").unwrap_err().0, 404);
        assert_eq!(get(&core, "/action?name=nope").unwrap_err().0, 400);
        assert_eq!(get(&core, "/settings").unwrap_err().0, 400);
    }

    #[test]
    fn prefs_are_merged_and_announced() {
        let (_, core) = core("prefs");
        get(
            &core,
            "/prefs/set?prefs=%7B%22a%22%3A1%2C%22b%22%3A%5B%22x%22%5D%7D&from=launcher",
        )
        .unwrap();
        let events = |since: i64| core.events.wait(since, Duration::ZERO);
        let start = events(-1).get("seq").and_then(Value::as_i64).unwrap();
        let v = get(&core, "/prefs/set?prefs=%7B%22a%22%3A2%7D").unwrap();
        assert_eq!(text(&v), r#"{"a":2,"b":["x"]}"#);
        assert_eq!(get(&core, "/prefs").unwrap(), v);
        assert_eq!(list(&events(start), "events").len(), 1);
        assert!(get(&core, "/prefs/set?prefs=5").is_err());
    }
}
