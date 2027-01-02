//! The Magic Remote: its microphone key, and the microphone itself.
//!
//! The key is read from the remote's own input device and from nowhere else. Keys that programs or phones send arrive on
//! other devices, so nothing in the network can press this one. There is no request, socket or setting that opens the
//! microphone.
//!
//! The remote sends its sound as reports of 124 bytes over Bluetooth, which the kernel passes on through `/dev/hidraw*`. It
//! starts and stops when told so by a feature report; LG's Bluetooth service delivers that. How it is done was found out by
//! others: https://github.com/arcataroger/webos-voice-search and https://github.com/xrogers/lgvoiceassist (both MIT).

use super::msbc;
use offpixel_json::Value;
use std::ffi::{c_int, c_short, c_ulong, c_void};
use std::fs::File;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

/// `KEY_VOICECOMMAND` of LG's remotes.
pub const MICROPHONE: u16 = 428;
const KEYS: &str = "LGE M-RCU";
const NONBLOCK: i32 = 0o4000;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}
const POLLIN: c_short = 1;

extern "C" {
    fn poll(fds: *mut PollFd, n: c_ulong, ms: c_int) -> c_int;
    fn ioctl(fd: c_int, request: c_ulong, arg: *mut c_void) -> c_int;
}

/// Waits until one of them has something to say. True for those that have, or that are broken.
pub fn wait(files: &[&File], time: Duration) -> Vec<bool> {
    let mut fds: Vec<PollFd> = files
        .iter()
        .map(|f| PollFd {
            fd: f.as_raw_fd(),
            events: POLLIN,
            revents: 0,
        })
        .collect();
    unsafe {
        poll(
            fds.as_mut_ptr(),
            fds.len() as c_ulong,
            time.as_millis() as c_int,
        )
    };
    fds.iter().map(|f| f.revents != 0).collect()
}

fn open(path: &str) -> std::io::Result<File> {
    File::options().read(true).custom_flags(NONBLOCK).open(path)
}

// ---- keys ------------------------------------------------------------------------------------------------

/// The kernel's `input_event`; two words of time, whose size depends on the program.
const EVENT: usize = 2 * size_of::<usize>() + 8;
const EV_KEY: u16 = 1;
/// `EVIOCGKEY` for 128 bytes, and `EVIOCSMASK`.
const GET_KEYS: c_ulong = 0x8080_4518;
const SET_MASK: c_ulong = 0x4010_4593;

#[repr(C)]
struct Mask {
    kind: u32,
    size: u32,
    codes: u64,
}

pub struct Keys(Vec<File>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    pub code: u16,
    pub down: bool,
}

impl Keys {
    /// The devices of the Magic Remote. They are there all the time, whether or not a remote is connected.
    pub fn open() -> Keys {
        let all = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
        let files = nodes(&all).into_iter().filter_map(|n| open(&n).ok());
        Keys(files.inspect(only_keys).collect())
    }

    pub fn files(&self) -> impl Iterator<Item = &File> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What has happened since the last time. An error means that the devices have to be opened again.
    pub fn read(&self) -> std::io::Result<Vec<Press>> {
        let mut all = Vec::new();
        for mut file in &self.0 {
            let mut buf = [0; EVENT * 32];
            loop {
                match file.read(&mut buf) {
                    Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                    Ok(n) => all.extend(buf[..n].as_chunks().0.iter().filter_map(press)),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(all)
    }

    /// Whether the key is down right now, whatever events came or got lost. Unknown counts as no.
    pub fn is_down(&self, code: u16) -> bool {
        self.0.iter().any(|f| {
            let mut bits = [0u8; 128];
            let done = unsafe { ioctl(f.as_raw_fd(), GET_KEYS, bits.as_mut_ptr().cast()) };
            done >= 0 && bits[usize::from(code) / 8] >> (code % 8) & 1 == 1
        })
    }
}

/// The pointer reports its place a hundred times a second. None of our business: let the kernel keep it.
fn only_keys(file: &File) {
    const POINTER: [u32; 3] = [2, 3, 4]; // EV_REL, EV_ABS, EV_MSC
    let none = [0u8; 8];
    for kind in POINTER {
        let mut mask = Mask {
            kind,
            size: none.len() as u32,
            codes: none.as_ptr() as u64,
        };
        unsafe { ioctl(file.as_raw_fd(), SET_MASK, (&raw mut mask).cast()) };
    }
}

fn nodes(devices: &str) -> Vec<String> {
    devices
        .split("\n\n")
        .filter(|d| d.contains(&format!("N: Name=\"{KEYS}")))
        .filter_map(|d| d.lines().find_map(|l| l.strip_prefix("H: Handlers=")))
        .filter_map(|h| h.split_whitespace().find(|w| w.starts_with("event")))
        .map(|e| format!("/dev/input/{e}"))
        .collect()
}

fn press(event: &[u8; EVENT]) -> Option<Press> {
    let at = EVENT - 8;
    let kind = u16::from_ne_bytes([event[at], event[at + 1]]);
    let code = u16::from_ne_bytes([event[at + 2], event[at + 3]]);
    let value = i32::from_ne_bytes(event[at + 4..at + 8].try_into().ok()?);
    // 2 is a key that is being held.
    (kind == EV_KEY && value != 2).then_some(Press {
        code,
        down: value == 1,
    })
}

// ---- microphone ------------------------------------------------------------------------------------------

const SOUND: u8 = 0xfe;

/// A remote that is awake and connected.
pub struct Remote {
    pub file: File,
    address: String,
}

impl Remote {
    pub fn find() -> Option<Remote> {
        std::fs::read_dir("/sys/class/hidraw")
            .ok()?
            .flatten()
            .find_map(|d| {
                let about = std::fs::read_to_string(d.path().join("device/uevent")).ok()?;
                let address = paired(addresses(&about)?)?;
                let node = Path::new("/dev").join(d.file_name());
                let file = open(node.to_str()?).ok()?;
                Some(Remote { file, address })
            })
    }

    /// Opens or closes the microphone. True if the remote has taken it.
    pub fn microphone(&self, on: bool) -> bool {
        let report = if on { 3 } else { 4 };
        let ask = format!(
            r#"{{"reportType":"feature","reportData":[249,{report}],"address":"{}"}}"#,
            self.address
        );
        let reply = crate::luna::call(
            "luna://com.webos.service.bluetooth2/hid/internal/setReport",
            &ask,
        );
        reply.and_then(|r| r.get("returnValue")?.as_bool()) == Some(true)
    }

    /// The reports that have arrived. Everything else the remote says is ignored.
    pub fn sound(&self) -> std::io::Result<Vec<[u8; 124]>> {
        let mut all = Vec::new();
        let mut buf = [0; 256];
        loop {
            match (&self.file).read(&mut buf) {
                Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(124) if buf[0] == SOUND => {
                    let mut report = [0; 124];
                    report.copy_from_slice(&buf[..124]);
                    all.push(report);
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(all),
                Err(e) => return Err(e),
            }
        }
    }

    /// Closes the microphone and makes sure of it: as long as sound keeps coming, it asks again.
    pub fn silence(&self) -> bool {
        for _ in 0..5 {
            self.microphone(false);
            std::thread::sleep(Duration::from_millis(60));
            let _ = self.sound(); // what was on its way
            std::thread::sleep(Duration::from_millis(150));
            match self.sound() {
                Ok(more) if !more.is_empty() => {}
                _ => return true, // quiet, or the remote is gone and with it the microphone
            }
        }
        false
    }
}

/// The addresses in the kernel's description of a Bluetooth device, if it is one of LG's remotes. One is the remote's, the
/// other belongs to the TV, and which is which differs: on webOS 6 `HID_PHYS` is the remote.
fn addresses(uevent: &str) -> Option<Vec<String>> {
    let value = |key: &str| uevent.lines().find_map(|l| l.strip_prefix(key));
    let bluetooth = value("HID_ID=")?.starts_with("0005:");
    let lg = value("HID_NAME=")?.starts_with("LGE MR");
    let good = |a: &String| {
        a.len() == 17
            && a.split(':').count() == 6
            && a.bytes().all(|b| b.is_ascii_hexdigit() || b == b':')
    };
    let all = ["HID_PHYS=", "HID_UNIQ="].into_iter().filter_map(value);
    let all: Vec<String> = all
        .map(|a| a.trim().to_ascii_lowercase())
        .filter(good)
        .collect();
    (bluetooth && lg && !all.is_empty()).then_some(all)
}

/// The one of them webOS knows as a paired device.
fn paired(addresses: Vec<String>) -> Option<String> {
    static KNOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap();
    let mut pick = |refresh: bool| {
        if refresh {
            *known = devices();
        }
        addresses.iter().find(|a| known.contains(a)).cloned()
    };
    pick(false).or_else(|| pick(true))
}

fn devices() -> Vec<String> {
    let reply = crate::luna::call("luna://com.webos.service.bluetooth2/device/getStatus", "{}");
    let Some(Value::Arr(all)) = reply.as_ref().and_then(|r| r.get("devices")) else {
        return Vec::new();
    };
    let address = |d: &Value| Some(d.get("address")?.as_str()?.to_ascii_lowercase());
    all.iter().filter_map(address).collect()
}

/// The frames are where their first byte says so: two in each report.
pub fn samples(report: &[u8], decoder: &mut msbc::Decoder, to: &mut Vec<i16>) {
    let mut at = 1;
    while at + msbc::FRAME <= report.len() {
        let frame = (report[at] == msbc::SYNC)
            .then(|| decoder.frame(&report[at..]))
            .flatten();
        match frame {
            Some(samples) => {
                to.extend(samples);
                at += msbc::FRAME;
            }
            None => at += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_remotes_own_keys_count() {
        let all = "I: Bus=0000\nN: Name=\"LGE RCU\"\nH: Handlers=kbd event1 \n\n\
                   I: Bus=0000\nN: Name=\"LGE M-RCU - Builtin [0]\"\nH: Handlers=kbd mouse0 js0 event3 \n\n\
                   I: Bus=0000\nN: Name=\"LGE Network Input\"\nH: Handlers=kbd mouse6 event10 \n";
        assert_eq!(nodes(all), ["/dev/input/event3"]);
    }

    #[test]
    fn events_are_read_as_the_kernel_writes_them() {
        let event = |kind: u16, code: u16, value: i32| {
            let mut e = [0; EVENT];
            e[EVENT - 8..EVENT - 6].copy_from_slice(&kind.to_ne_bytes());
            e[EVENT - 6..EVENT - 4].copy_from_slice(&code.to_ne_bytes());
            e[EVENT - 4..].copy_from_slice(&value.to_ne_bytes());
            e
        };
        let down = Press {
            code: MICROPHONE,
            down: true,
        };
        assert_eq!(press(&event(1, 428, 1)), Some(down));
        assert_eq!(
            press(&event(1, 428, 0)),
            Some(Press {
                down: false,
                ..down
            })
        );
        assert_eq!(press(&event(1, 428, 2)), None, "held");
        assert_eq!(press(&event(3, 0, 1)), None, "pointer");
    }

    #[test]
    fn addresses_come_from_a_remote_only() {
        // Put together here, so that no address stands in the source.
        let (remote, tv) = (["0A"; 6].join(":"), ["0b"; 6].join(":"));
        let about = |bus: &str, name: &str| {
            format!("DRIVER=hid-generic\nHID_ID={bus}:0000000F:00003412\nHID_NAME={name}\nHID_PHYS={remote}\nHID_UNIQ={tv}\n")
        };
        let both = Some(vec![remote.to_lowercase(), tv.clone()]);
        assert_eq!(addresses(&about("0005", "LGE MR21")), both);
        assert_eq!(addresses(&about("0003", "LGE MR21")), None, "USB");
        assert_eq!(addresses(&about("0005", "Keyboard")), None);
        let bad = "HID_ID=0005:1\nHID_NAME=LGE MR21\nHID_PHYS=\nHID_UNIQ=\"}\n";
        assert_eq!(addresses(bad), None);
    }

    #[test]
    fn sound_is_found_in_a_report() {
        let tone = include_bytes!("../../tests/tone.msbc");
        let mut report = vec![0xfe, 7, 0, 0, 1, 8];
        report.extend(&tone[..57]);
        report.extend([0, 1, 0x38]);
        report.extend(&tone[57..114]);
        report.push(0);
        assert_eq!(report.len(), 124);
        let mut out = Vec::new();
        samples(&report, &mut msbc::Decoder::new(), &mut out);
        assert_eq!(out.len(), 240);
        out.clear();
        samples(&[0xfe; 124], &mut msbc::Decoder::new(), &mut out);
        assert!(out.is_empty());
    }
}
