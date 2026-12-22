//! HDMI inputs: names and symbols, as kept by webOS' external input manager.

use crate::apps::with_ok;
use crate::core::Core;
use crate::http::{Fail, Params, Reply};
use crate::json::{field, list, obj, str_at};
use crate::luna::is_word;
use offpixel_json::Value;

impl Core {
    pub fn inputs(&self) -> Reply {
        let reply = self.luna("com.webos.service.eim/getAllInputStatus", obj! {});
        let inputs: Vec<Value> = list(&reply, "devices").iter().map(input).collect();
        Ok(obj! { "inputs": inputs })
    }

    /// Change the name and/or symbol of an input.
    pub fn change_input(&self, p: &Params) -> Reply {
        let id = p.need("id")?;
        let known = self.inputs()?;
        let now = list(&known, "inputs")
            .iter()
            .find(|i| str_at(i, "id") == id)
            .ok_or_else(|| Fail(404, "unknown input".into()))?;
        let label = p.get("label").unwrap_or(str_at(now, "label")).trim();
        let icon = p.get("icon").unwrap_or(str_at(now, "icon"));
        if label.is_empty() || label.len() > 64 || label.chars().any(char::is_control) {
            return Err(Fail::bad("invalid label"));
        }
        if !is_word(icon, 64, b"_-.") {
            return Err(Fail::bad("invalid icon"));
        }
        let reply = self.luna(
            "com.webos.service.eim/setDeviceInfo",
            obj! { "id": id, "label": label, "icon": icon },
        );
        self.events.emit(obj! { "type": "inputs" });
        Ok(with_ok(reply))
    }
}

fn input(d: &Value) -> Value {
    // What is connected says its name over HDMI-CEC (osdName); else webOS may have recognised it.
    let device = list(d, "subList").iter().rev().find_map(|sub| {
        [str_at(sub, "osdName"), str_at(sub, "labelName")]
            .into_iter()
            .find(|name| !name.is_empty())
    });
    obj! {
        "id": field(d, &["id"]),
        "label": field(d, &["label"]),
        "icon": field(d, &["icon"]),
        "port": field(d, &["port"]),
        "connected": field(d, &["connected"]),
        // There is a signal, whether or not it is on screen.
        "active": field(d, &["activate"]),
        "appId": field(d, &["appId"]),
        "device": device.unwrap_or(""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::core;

    #[test]
    fn inputs_are_read_and_changes_checked() {
        let (tv, core) = core("inputs");
        tv.reply(
            "com.webos.service.eim/getAllInputStatus",
            r#"{"devices":[{"id":"HDMI_1","label":"Console","icon":"pc.png","port":1,"connected":true,
                "activate":false,"appId":"com.webos.app.hdmi1",
                "subList":[{"labelName":"Box","osdName":""}]}]}"#,
        );
        let reply = core.inputs().unwrap();
        let first = &list(&reply, "inputs")[0];
        assert_eq!(str_at(first, "device"), "Box");
        assert_eq!(first.get("active"), Some(&Value::Bool(false)));

        let change = |id: &str, icon: &str, label: &str| {
            let pairs = [("id", id), ("icon", icon), ("label", label)];
            let own = pairs.map(|(k, v)| (k.to_string(), v.to_string()));
            core.change_input(&Params(own.into()))
        };
        assert_eq!(change("HDMI_9", "pc.png", "x").unwrap_err().0, 404);
        assert!(change("HDMI_1", "../pc.png", "x").is_err());
        assert!(change("HDMI_1", "pc.png", "a\nb").is_err());
        assert_eq!(tv.count("/setDeviceInfo"), 0);
        change("HDMI_1", "ps3.png", "Café").unwrap();
        assert_eq!(tv.count("/setDeviceInfo"), 1);
    }
}
