//! Just enough of RFC 6455 to be a WebSocket *client*: the opening handshake and masked frames.
//! Kept tiny and dependency-free so it can be audited and cross-compiled for the TV if ever needed.
//!
//! As a client we only need to send our key and see "101 Switching Protocols"; we do not validate the
//! server's Sec-WebSocket-Accept, so no SHA-1 is required here.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const FIN: u8 = 0x80;
pub const TEXT: u8 = 0x1;
pub const BINARY: u8 = 0x2;
pub const CLOSE: u8 = 0x8;
pub const PING: u8 = 0x9;
pub const PONG: u8 = 0xA;

/// Standard base64 (used for the Sec-WebSocket-Key).
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = ((b0 as u32) << 16) | ((b1 as u32) << 8) | b2 as u32;
        out.push(T[(n >> 18 & 63) as usize] as char);
        out.push(T[(n >> 12 & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6 & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// The client opening-handshake request for `host` (e.g. "tv-host:3000") and `path`.
pub fn handshake_request(host: &str, path: &str, key_b64: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {key_b64}\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n"
    )
}

/// True if the server's handshake response accepted the upgrade.
pub fn handshake_accepted(response: &str) -> bool {
    let head = response.split("\r\n").next().unwrap_or("");
    head.contains(" 101 ") && response.to_ascii_lowercase().contains("upgrade: websocket")
}

/// Encode one client frame. Clients MUST mask (RFC 6455 §5.1); the mask is XORed over the payload.
pub fn encode_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut f = Vec::with_capacity(payload.len() + 14);
    f.push(FIN | opcode);
    let len = payload.len();
    if len < 126 {
        f.push(0x80 | len as u8);
    } else if len <= u16::MAX as usize {
        f.push(0x80 | 126);
        f.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        f.push(0x80 | 127);
        f.extend_from_slice(&(len as u64).to_be_bytes());
    }
    f.extend_from_slice(&mask);
    f.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    f
}

/// A decoded frame and how many bytes of the input it consumed.
#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub opcode: u8,
    pub payload: Vec<u8>,
    pub consumed: usize,
}

/// Parse one frame from the front of `buf`, or `None` if `buf` does not hold a whole frame yet.
/// Server-to-client frames are not masked; a masked one is rejected as a protocol error.
pub fn parse_frame(buf: &[u8]) -> io::Result<Option<Frame>> {
    if buf.len() < 2 {
        return Ok(None);
    }
    let opcode = buf[0] & 0x0F;
    let masked = buf[1] & 0x80 != 0;
    if masked {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "server frame must not be masked",
        ));
    }
    let short = (buf[1] & 0x7F) as usize;
    let (len, mut off) = match short {
        126 => {
            if buf.len() < 4 {
                return Ok(None);
            }
            (u16::from_be_bytes([buf[2], buf[3]]) as usize, 4)
        }
        127 => {
            if buf.len() < 10 {
                return Ok(None);
            }
            let mut b = [0u8; 8];
            b.copy_from_slice(&buf[2..10]);
            (u64::from_be_bytes(b) as usize, 10)
        }
        n => (n, 2),
    };
    if buf.len() < off + len {
        return Ok(None);
    }
    let payload = buf[off..off + len].to_vec();
    off += len;
    Ok(Some(Frame {
        opcode,
        payload,
        consumed: off,
    }))
}

/// What a connection runs over: TCP, or TLS on top of it.
pub trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// A WebSocket client connection.
pub struct WsConn {
    stream: Box<dyn Stream>,
    inbox: Vec<u8>,
    mask_seed: u32,
}

impl WsConn {
    /// Open a connection and complete the handshake. `addr` is "ip:port"; `path` is usually "/". TVs sign
    /// their own certificate, so with `tls` the line is encrypted but the TV is not proven to be the TV.
    pub fn connect(addr: &str, path: &str, tls: bool, timeout: Duration) -> io::Result<Self> {
        let target = addr
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "addr must be ip:port"))?;
        let tcp = TcpStream::connect_timeout(&target, timeout)?;
        tcp.set_read_timeout(Some(timeout))?;
        tcp.set_write_timeout(Some(timeout))?;
        let mut stream: Box<dyn Stream> = if tls {
            let connector = native_tls::TlsConnector::builder()
                .danger_accept_invalid_certs(true)
                .danger_accept_invalid_hostnames(true)
                .use_sni(false)
                .build()
                .map_err(io::Error::other)?;
            Box::new(connector.connect("tv", tcp).map_err(io::Error::other)?)
        } else {
            Box::new(tcp)
        };
        let seed = seed();
        let key = base64(
            &seed
                .to_be_bytes()
                .iter()
                .cycle()
                .take(16)
                .copied()
                .collect::<Vec<_>>(),
        );
        stream.write_all(handshake_request(addr, path, &key).as_bytes())?;

        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "closed during handshake",
                ));
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(end) = find(&buf, b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..end]).into_owned();
                if !handshake_accepted(&head) {
                    return Err(io::Error::new(
                        io::ErrorKind::ConnectionRefused,
                        "handshake refused",
                    ));
                }
                let inbox = buf[end + 4..].to_vec();
                return Ok(WsConn {
                    stream,
                    inbox,
                    mask_seed: seed,
                });
            }
            if buf.len() > 16 * 1024 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "handshake too large",
                ));
            }
        }
    }

    /// Send a text message as one masked frame.
    pub fn send_text(&mut self, text: &str) -> io::Result<()> {
        self.mask_seed = self
            .mask_seed
            .wrapping_mul(1664525)
            .wrapping_add(1013904223);
        let frame = encode_frame(TEXT, text.as_bytes(), self.mask_seed.to_be_bytes());
        self.stream.write_all(&frame)
    }

    /// Receive the next text message, answering control frames (ping, close) as it goes.
    pub fn recv_text(&mut self) -> io::Result<String> {
        loop {
            if let Some(frame) = parse_frame(&self.inbox)? {
                self.inbox.drain(..frame.consumed);
                match frame.opcode {
                    TEXT | BINARY => {
                        return Ok(String::from_utf8_lossy(&frame.payload).into_owned())
                    }
                    PING => {
                        self.mask_seed = self
                            .mask_seed
                            .wrapping_mul(1664525)
                            .wrapping_add(1013904223);
                        let pong = encode_frame(PONG, &frame.payload, self.mask_seed.to_be_bytes());
                        self.stream.write_all(&pong)?;
                    }
                    CLOSE => {
                        return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "closed"))
                    }
                    _ => {}
                }
                continue;
            }
            let mut chunk = [0u8; 2048];
            let n = self.stream.read(&mut chunk)?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed"));
            }
            self.inbox.extend_from_slice(&chunk[..n]);
        }
    }
}

fn seed() -> u32 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (t.as_nanos() as u32) | 1
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn a_client_frame_is_masked_and_parses_back_when_unmasked() {
        let mask = [0x37, 0xfa, 0x21, 0x3d];
        let f = encode_frame(TEXT, b"Hello", mask);
        assert_eq!(f[0], FIN | TEXT);
        assert_eq!(f[1] & 0x80, 0x80, "mask bit set");
        assert_eq!(f[1] & 0x7F, 5);
        // Unmask by hand and confirm the payload survived.
        let body: Vec<u8> = f[6..]
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ mask[i % 4])
            .collect();
        assert_eq!(&body, b"Hello");
    }

    /// Build an unmasked server frame the way a TV would, to test the length-class parsing.
    fn server_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let len = payload.len();
        let mut f = vec![FIN | opcode];
        if len < 126 {
            f.push(len as u8);
        } else if len <= u16::MAX as usize {
            f.push(126);
            f.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            f.push(127);
            f.extend_from_slice(&(len as u64).to_be_bytes());
        }
        f.extend_from_slice(payload);
        f
    }

    #[test]
    fn frames_of_each_length_class_parse() {
        for len in [10usize, 200, 70000] {
            let payload = vec![0xAB; len];
            let server = server_frame(BINARY, &payload);
            let frame = parse_frame(&server).unwrap().expect("whole frame");
            assert_eq!(frame.opcode, BINARY);
            assert_eq!(frame.payload, payload);
            assert_eq!(frame.consumed, server.len());
            // One byte short: not yet a whole frame.
            assert_eq!(parse_frame(&server[..server.len() - 1]).unwrap(), None);
        }
    }

    #[test]
    fn parse_frame_waits_for_the_rest() {
        assert_eq!(parse_frame(&[0x81]).unwrap(), None);
        assert_eq!(parse_frame(&[0x81, 0x05, b'H']).unwrap(), None);
    }

    #[test]
    fn a_masked_server_frame_is_rejected() {
        assert!(parse_frame(&[0x81, 0x80, 0, 0, 0, 0]).is_err());
    }

    #[test]
    fn two_frames_are_consumed_one_at_a_time() {
        let mut buf = Vec::new();
        for p in [b"aa".as_slice(), b"bbbb".as_slice()] {
            let mut server = vec![0x81, p.len() as u8];
            server.extend_from_slice(p);
            buf.extend(server);
        }
        let first = parse_frame(&buf).unwrap().unwrap();
        assert_eq!(first.payload, b"aa");
        let rest = &buf[first.consumed..];
        assert_eq!(parse_frame(rest).unwrap().unwrap().payload, b"bbbb");
    }

    #[test]
    fn handshake_request_and_accept_check() {
        let req = handshake_request("tv:3000", "/", "abc==");
        assert!(req.starts_with("GET / HTTP/1.1\r\n"));
        assert!(req.contains("Sec-WebSocket-Key: abc=="));
        assert!(req.ends_with("\r\n\r\n"));
        assert!(handshake_accepted(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n"
        ));
        assert!(!handshake_accepted("HTTP/1.1 400 Bad Request\r\n"));
        assert!(!handshake_accepted("HTTP/1.1 101 Switching Protocols\r\n")); // no upgrade header
    }
}
