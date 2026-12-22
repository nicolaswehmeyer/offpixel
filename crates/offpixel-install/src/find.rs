//! Finding LG TVs on the local network. SSDP is the polite way, but routers and access points often swallow
//! multicast, so the computer's own subnets are searched for LG's control port as well.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// LG's control ports: plain on older firmware, TLS on newer.
const CONTROL: [u16; 2] = [3001, 3000];

const SEARCH: &str =
    "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\n\
    ST: urn:lge-com:service:webos-second-screen:1\r\n\r\n";

/// Every address that behaves like an LG TV and says which webOS it runs.
pub fn find() -> Vec<(Ipv4Addr, String)> {
    let ssdp = std::thread::spawn(announced);
    let mut candidates: BTreeSet<Ipv4Addr> = own_addresses()
        .into_iter()
        .flat_map(listening_neighbours)
        .collect();
    candidates.extend(ssdp.join().unwrap_or_default());
    let asks: Vec<_> = candidates
        .into_iter()
        .map(|ip| {
            std::thread::spawn(move || {
                let version = offpixel_ssap::webos_version(ip, Duration::from_secs(4)).ok()?;
                Some((ip, version))
            })
        })
        .collect();
    asks.into_iter()
        .filter_map(|t| t.join().ok().flatten())
        .collect()
}

pub fn port_open(ip: Ipv4Addr, port: u16, timeout: Duration) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from((ip, port)), timeout).is_ok()
}

/// TVs that answer an SSDP search.
fn announced() -> Vec<Ipv4Addr> {
    let mut found = Vec::new();
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        return found;
    };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(300)));
    let _ = socket.send_to(SEARCH.as_bytes(), (Ipv4Addr::new(239, 255, 255, 250), 1900));
    let end = Instant::now() + Duration::from_millis(2500);
    let mut buf = [0u8; 2048];
    while Instant::now() < end {
        if let Ok((n, from)) = socket.recv_from(&mut buf) {
            if let (IpAddr::V4(ip), true) = (from.ip(), is_lg(&buf[..n])) {
                found.push(ip);
            }
        }
    }
    found
}

/// Routers, printers and speakers answer too.
fn is_lg(reply: &[u8]) -> bool {
    let reply = String::from_utf8_lossy(reply).to_ascii_lowercase();
    reply.contains("lge-com") || reply.contains("webos")
}

/// This computer's addresses in private networks.
fn own_addresses() -> Vec<Ipv4Addr> {
    let Ok(out) = std::process::Command::new("/sbin/ifconfig")
        .arg("-a")
        .output()
    else {
        return Vec::new();
    };
    addresses(&String::from_utf8_lossy(&out.stdout))
}

fn addresses(ifconfig: &str) -> Vec<Ipv4Addr> {
    ifconfig
        .lines()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("inet ")?
                .split(' ')
                .next()?
                .parse()
                .ok()
        })
        .filter(Ipv4Addr::is_private)
        .collect()
}

/// Neighbours in the same /24 with an open control port.
fn listening_neighbours(own: Ipv4Addr) -> Vec<Ipv4Addr> {
    let [a, b, c, me] = own.octets();
    let (tx, rx) = channel();
    for host in (1..255).filter(|h| *h != me) {
        let (tx, ip) = (tx.clone(), Ipv4Addr::new(a, b, c, host));
        std::thread::spawn(move || {
            let open = CONTROL
                .iter()
                .any(|p| port_open(ip, *p, Duration::from_millis(700)));
            if open {
                let _ = tx.send(ip);
            }
        });
    }
    drop(tx);
    rx.iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lg_replies_count() {
        assert!(is_lg(b"SERVER: WebOS/1.0 UPnP/1.0"));
        assert!(is_lg(b"ST: urn:lge-com:service:webos-second-screen:1"));
        assert!(!is_lg(b"SERVER: Linux/3.14 UPnP/1.0 Router/1.0"));
    }

    #[test]
    fn only_home_networks_are_searched() {
        let home = Ipv4Addr::new(172, 16, 0, 7);
        let text = format!(
            "lo0: flags=8049\n\tinet 127.0.0.1 netmask 0xff000000\n\
             en0:\n\tinet {home} netmask 0xffffff00\n\
             utun3:\n\tinet 100.64.0.2 --> 100.64.0.2\n\tinet6 fe80::1\n"
        );
        assert_eq!(addresses(&text), [home]);
    }
}
