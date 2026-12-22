//! Whether the internet can be reached. webOS knows when the Wi-Fi is gone, but takes minutes to notice that only the
//! line behind the router is dead. So while the home screen is in front, the DNS server of this network is asked for a
//! name nobody has: if it can say that there is no such name, it has reached the rest of the world. Nobody outside learns
//! more than that somebody mistyped a name.

use crate::{luna, Link, OUR_APP};
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What webOS says.
static LINKED: AtomicBool = AtomicBool::new(true);
/// What the DNS server says.
static REACHED: AtomicBool = AtomicBool::new(true);

const WHILE_ONLINE: Duration = Duration::from_secs(60);
const WHILE_OFFLINE: Duration = Duration::from_secs(8);

pub fn watch_webos(link: Link) {
    luna::follow(
        "luna://com.webos.service.connectionmanager/getStatus",
        "{\"subscribe\":true}",
        |status| {
            if let Some(online) = is_online(status) {
                LINKED.store(online, Ordering::SeqCst);
                tell(&link);
            }
        },
    )
}

pub fn watch_dns(link: Link) {
    let mut last: Option<Instant> = None;
    let mut misses = 0;
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let pause = if misses == 0 {
            WHILE_ONLINE
        } else {
            WHILE_OFFLINE
        };
        let due = last.is_none_or(|t| t.elapsed() > pause);
        if !due || !link.shows(OUR_APP) {
            continue;
        }
        // Without a server to ask there is nothing to learn here.
        let Some(server) = std::fs::read_to_string("/etc/resolv.conf")
            .ok()
            .and_then(|s| name_server(&s))
        else {
            continue;
        };
        misses = if reaches_the_world(server) {
            0
        } else {
            misses + 1
        };
        last = Some(Instant::now());
        // A single lost packet is no outage.
        REACHED.store(misses < 2, Ordering::SeqCst);
        tell(&link);
    }
}

fn tell(link: &Link) {
    let online = LINKED.load(Ordering::SeqCst) && REACHED.load(Ordering::SeqCst);
    link.remember_net(if online { "net on" } else { "net off" });
}

fn is_online(status: &offpixel_json::Value) -> Option<bool> {
    if let Some(known) = status
        .get("isInternetConnectionAvailable")
        .and_then(|v| v.as_bool())
    {
        return Some(known);
    }
    // Older versions only say it for each connection.
    status.get("wifi").or(status.get("wired"))?;
    let on = |k: &str| status.path(&[k, "onInternet"]).and_then(|v| v.as_str()) == Some("yes");
    Some(on("wifi") || on("wired"))
}

fn name_server(resolv_conf: &str) -> Option<IpAddr> {
    resolv_conf.lines().find_map(|l| {
        let mut words = l.split_whitespace();
        (words.next() == Some("nameserver"))
            .then(|| words.next()?.parse().ok())
            .flatten()
    })
}

fn reaches_the_world(server: IpAddr) -> bool {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.subsec_nanos());
    let ask = || -> std::io::Result<bool> {
        let any = if server.is_ipv6() {
            "[::]:0"
        } else {
            "0.0.0.0:0"
        };
        let socket = UdpSocket::bind(any)?;
        socket.set_read_timeout(Some(Duration::from_secs(4)))?;
        socket.connect(SocketAddr::new(server, 53))?;
        socket.send(&question(id))?;
        let mut answer = [0; 512];
        let n = socket.recv(&mut answer)?;
        Ok(is_answer(&answer[..n], id as u16))
    };
    ask().unwrap_or(false)
}

/// Asks for the address of `offpixel-<number>.example.com`, a name that never exists and so is in no cache.
fn question(id: u32) -> Vec<u8> {
    let mut q = (id as u16).to_be_bytes().to_vec();
    q.extend([1, 0, 0, 1, 0, 0, 0, 0, 0, 0]); // a single question, to be looked up for us
    for label in [&format!("offpixel-{id}"), "example", "com"] {
        q.push(label.len() as u8);
        q.extend(label.as_bytes());
    }
    q.extend([0, 0, 1, 0, 1]);
    q
}

/// "Here it is" and "there is no such name" both come from outside; everything else is the server's own trouble.
fn is_answer(bytes: &[u8], id: u16) -> bool {
    const NO_ERROR: u8 = 0;
    const NO_SUCH_NAME: u8 = 3;
    bytes.len() >= 12
        && bytes[..2] == id.to_be_bytes()
        && matches!(bytes[3] & 0x0f, NO_ERROR | NO_SUCH_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_versions_of_webos_say_it_for_each_connection() {
        let online = |s: &str| is_online(&offpixel_json::parse(s).unwrap());
        assert_eq!(
            online(r#"{"isInternetConnectionAvailable":false}"#),
            Some(false)
        );
        assert_eq!(
            online(r#"{"wifi":{"onInternet":"no"},"wired":{"onInternet":"yes"}}"#),
            Some(true)
        );
        assert_eq!(online(r#"{"returnValue":false}"#), None);
    }

    #[test]
    fn the_first_server_is_asked() {
        let conf = "# comment\nsearch lan\nnameserver 192.0.2.1\nnameserver 192.0.2.2\n";
        assert_eq!(name_server(conf), Some("192.0.2.1".parse().unwrap()));
        assert_eq!(name_server("nameserver\n"), None);
    }

    #[test]
    fn only_answers_from_outside_count() {
        let mut a = question(0x1234);
        assert_eq!(a[..2], [0x12, 0x34]);
        assert!(a.windows(8).any(|w| w == b"\x07example"));
        for (code, good) in [(0, true), (3, true), (2, false), (5, false)] {
            a[3] = 0x80 | code;
            assert_eq!(is_answer(&a, 0x1234), good, "code {code}");
        }
        a[3] = 3;
        assert!(!is_answer(&a, 1) && !is_answer(&a[..5], 0x1234));
    }
}
