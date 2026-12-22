//! Network state and Wi-Fi scan.

use crate::core::Core;
use crate::http::Reply;
use crate::json::{field, list, obj};
use offpixel_json::Value;

/// A scan takes a few seconds; the UI gives up after 15.
const SCAN_MS: u32 = 13_000;

impl Core {
    pub fn network(&self) -> Reply {
        let connection = self.luna("com.webos.service.connectionmanager/getStatus", obj! {});
        let radio = self.luna("com.webos.service.wifi/getstatus", obj! {});
        let wifi = |k: &str| field(&connection, &["wifi", k]);
        let wired = |k: &str| field(&connection, &["wired", k]);
        let signal = |k: &str| field(&radio, &["networkInfo", k]);
        let online = |v: Value| v.as_str() == Some("yes");
        Ok(obj! {
            "wifi": obj! {
                "state": wifi("state"),
                "ssid": wifi("ssid"),
                "ip": wifi("ipAddress"),
                "channel": wifi("connectedChannel"),
                "signalLevel": signal("signalLevel"),
                "signalBars": signal("signalBars"),
                "gateway": wifi("gateway"),
                "dns": wifi("dns1"),
                "method": wifi("method"),
                "interface": wifi("interfaceName"),
                "wakeOnWlan": field(&radio, &["wakeOnWlan"]),
            },
            "wired": obj! {
                "state": wired("state"),
                "plugged": wired("plugged"),
                "ip": wired("ipAddress"),
            },
            "internet": online(wifi("onInternet")) || online(wired("onInternet")),
        })
    }

    pub fn wifi_scan(&self) -> Reply {
        let uri = "com.webos.service.wifi/findnetworks";
        let reply = self.bus.call(uri, &obj! {}, None, SCAN_MS);
        let mut networks: Vec<Value> = list(&reply, "foundNetworks")
            .iter()
            .map(|n| {
                let info = |k: &str| field(n, &["networkInfo", k]);
                obj! {
                    "ssid": info("ssid"),
                    "signalLevel": info("signalLevel"),
                    "signalBars": info("signalBars"),
                    "security": info("availableSecurityTypes"),
                    "connected": info("connectState").as_str() == Some("ipConfigured"),
                    "profileId": info("profileId"),
                }
            })
            .collect();
        let strength = |n: &Value| n.get("signalLevel").and_then(Value::as_i64).unwrap_or(0);
        networks.sort_by_key(|n| std::cmp::Reverse(strength(n)));
        Ok(obj! { "networks": networks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::core;

    #[test]
    fn strongest_network_first() {
        let (tv, core) = core("wifi");
        tv.reply(
            "com.webos.service.wifi/findnetworks",
            r#"{"foundNetworks":[
                {"networkInfo":{"ssid":"far","signalLevel":20,"availableSecurityTypes":["psk"]}},
                {"networkInfo":{"ssid":"near","signalLevel":90,"connectState":"ipConfigured"}}]}"#,
        );
        let reply = core.wifi_scan().unwrap();
        let networks = list(&reply, "networks");
        assert_eq!(networks[0].get("ssid").unwrap().as_str(), Some("near"));
        assert_eq!(networks[0].get("connected"), Some(&Value::Bool(true)));
        assert_eq!(networks[1].get("connected"), Some(&Value::Bool(false)));
    }

    #[test]
    fn a_silent_service_gives_an_empty_answer() {
        let (_, core) = core("offline");
        let reply = core.network().unwrap();
        assert_eq!(reply.get("internet"), Some(&Value::Bool(false)));
        assert_eq!(reply.path(&["wifi", "state"]), Some(&Value::Null));
        assert!(list(&core.wifi_scan().unwrap(), "networks").is_empty());
    }
}
