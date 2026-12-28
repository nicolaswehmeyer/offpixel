//! The direct way for a remote screen (docs/remote-screen.md): pictures and sound go from the socket straight into the
//! decoder of the TV, and what comes in on stdin (keys, pointer) goes back through the same connection. The media player
//! of webOS always stays most of a second behind, whatever it is told.
//!
//! The decoder is reached through `libNDL_directmedia`, part of webOS since 5. LG's library ends the whole program when
//! something displeases it, so it gets a program of its own, started by the daemon:
//!
//!   offpixel-decoder <address of the stream> <exported window>
//!
//! It says `live` with the first picture and `over` when the sender has said goodbye. Anything else is a failure.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::Duration;

const APP_ID: &str = "org.webosbrew.offpixel";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let [_, url, window] = &args[..] else {
        eprintln!("usage: offpixel-decoder <address> <window>");
        return ExitCode::from(2);
    };
    let Some(mut socket) = connect(url) else {
        eprintln!("no connection");
        return ExitCode::FAILURE;
    };
    let Some(decoder) = Decoder::load(window) else {
        eprintln!("no decoder");
        return ExitCode::FAILURE;
    };
    if let Ok(mut back) = socket.try_clone() {
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut std::io::stdin().lock(), &mut back);
            // Nobody holds the other end any more.
            let _ = back.shutdown(Shutdown::Both);
        });
    }
    let mut live = false;
    let mut first = None;
    let goodbye = loop {
        let Some((kind, at, mut data)) = packet(&mut socket) else {
            break false;
        };
        let at = at.saturating_sub(*first.get_or_insert(at));
        match kind {
            0 => break true,
            1 => {
                if decoder.picture(&mut data, at) && !live {
                    live = true;
                    say("live");
                }
            }
            2 => decoder.sound(&mut data, at),
            _ => {}
        }
    };
    drop(decoder);
    if goodbye {
        say("over");
    }
    ExitCode::from(u8::from(!goodbye))
}

/// LG's library writes to stdout as well and does not always end its lines.
fn say(what: &str) {
    println!("\n{what}");
}

fn connect(url: &str) -> Option<TcpStream> {
    let (host, path) = url.strip_prefix("http://")?.split_once('/')?;
    let to = host.to_socket_addrs().ok()?.next()?;
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(4)).ok()?;
    s.set_nodelay(true).ok()?;
    // There is always sound, so silence means that nobody is there.
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let ask = format!(
        "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: Upgrade\r\nUpgrade: offpixel-direct\r\n\r\n"
    );
    s.write_all(ask.as_bytes()).ok()?;
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 2048 {
            return None;
        }
        s.read_exact(&mut byte).ok()?;
        head.push(byte[0]);
    }
    head.starts_with(b"HTTP/1.1 101").then_some(s)
}

/// Kind, microseconds, data.
fn packet(from: &mut impl Read) -> Option<(u8, u64, Vec<u8>)> {
    let mut head = [0; 13];
    from.read_exact(&mut head).ok()?;
    let len = u32::from_be_bytes(head[..4].try_into().unwrap()) as usize;
    if len > 8 << 20 {
        return None;
    }
    let mut data = vec![0; len];
    from.read_exact(&mut data).ok()?;
    let at = u64::from_be_bytes(head[5..].try_into().unwrap());
    Some((head[4], at, data))
}

// ---- the decoder ----------------------------------------------------------------------------------

extern "C" {
    fn dlopen(name: *const c_char, how: c_int) -> *mut c_void;
    fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// What is to be decoded. The library reads 48 bytes on a 32-bit TV.
#[repr(C)]
struct Media {
    width: c_int,
    height: c_int,
    video: c_int,
    _a: c_int,
    audio: c_int,
    _b: c_int,
    format: *const c_char,
    layout: *const c_char,
    mode: *const c_char,
    rate: c_int,
    _rest: [c_int; 2],
}

type Told = extern "C" fn(c_int, i64, *const c_char);
type Play = unsafe extern "C" fn(*mut c_void, u32, i64) -> c_int;
type Plain = unsafe extern "C" fn() -> c_int;

struct Decoder {
    picture: Play,
    sound: Play,
    unload: Plain,
    quit: Plain,
}

extern "C" fn told(what: c_int, number: i64, text: *const c_char) {
    let text = if text.is_null() {
        "".into()
    } else {
        unsafe { CStr::from_ptr(text) }.to_string_lossy()
    };
    eprintln!("decoder: {what} {number} {text}");
}

extern "C" fn taken(_: *const c_char) {}

impl Decoder {
    fn load(window: &str) -> Option<Decoder> {
        unsafe {
            let lib = dlopen(c"libNDL_directmedia.so.1".as_ptr(), 2);
            if lib.is_null() {
                return None;
            }
            let find = |name: &CStr| Some(dlsym(lib, name.as_ptr())).filter(|p| !p.is_null());
            // Whatever can be missing is asked for before anything is started.
            let init: unsafe extern "C" fn(*const c_char, extern "C" fn(*const c_char)) -> c_int =
                std::mem::transmute(find(c"NDL_DirectMediaInit")?);
            let load: unsafe extern "C" fn(*const Media, Told) -> c_int =
                std::mem::transmute(find(c"NDL_DirectMediaLoad")?);
            let decoder = Decoder {
                picture: std::mem::transmute::<*mut c_void, Play>(find(c"NDL_DirectVideoPlay")?),
                sound: std::mem::transmute::<*mut c_void, Play>(find(c"NDL_DirectAudioPlay")?),
                unload: std::mem::transmute::<*mut c_void, Plain>(find(c"NDL_DirectMediaUnload")?),
                quit: std::mem::transmute::<*mut c_void, Plain>(find(c"NDL_DirectMediaQuit")?),
            };
            let why: unsafe extern "C" fn() -> *const c_char =
                std::mem::transmute(find(c"NDL_DirectMediaGetError")?);
            let why = || CStr::from_ptr(why()).to_string_lossy();
            let app = CString::new(APP_ID).ok()?;
            if let Some(set) = find(c"NDL_DirectMediaSetWindowId") {
                let set: unsafe extern "C" fn(*const c_char) -> c_int = std::mem::transmute(set);
                if set(CString::new(window).ok()?.as_ptr()) != 0 {
                    eprintln!("window: {}", why());
                }
            }
            if init(app.as_ptr(), taken) != 0 {
                eprintln!("init: {}", why());
                return None;
            }
            let media = Media {
                width: 1920,
                height: 1080,
                video: 1, // H.264
                _a: 0,
                audio: 1, // PCM
                _b: 0,
                format: c"S16LE".as_ptr(),
                layout: c"interleaved".as_ptr(),
                mode: c"stereo".as_ptr(),
                rate: 1, // 48 kHz
                _rest: [0; 2],
            };
            // The video behind the home screen may still be on its way out.
            for _ in 0..10 {
                if load(&media, told) == 0 {
                    return Some(decoder);
                }
                eprintln!("load: {}", why());
                std::thread::sleep(Duration::from_millis(200));
            }
            (decoder.quit)();
            std::mem::forget(decoder);
            None
        }
    }

    fn picture(&self, data: &mut [u8], at: u64) -> bool {
        unsafe { (self.picture)(data.as_mut_ptr().cast(), data.len() as u32, at as i64) == 0 }
    }

    fn sound(&self, data: &mut [u8], at: u64) {
        unsafe { (self.sound)(data.as_mut_ptr().cast(), data.len() as u32, at as i64) };
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            (self.unload)();
            (self.quit)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_are_read_one_after_the_other() {
        let mut wire: &[u8] = &[
            0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 0, 1, 0, 7, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(packet(&mut wire), Some((1, 256, vec![7, 8])));
        assert_eq!(packet(&mut wire), Some((0, 0, vec![])));
        assert_eq!(packet(&mut wire), None);
        let mut absurd: &[u8] = &[255; 20];
        assert_eq!(packet(&mut absurd), None);
    }
}
