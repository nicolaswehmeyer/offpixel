//! `offpixel-voice`: speech to text, entirely on the TV. The daemon starts it while the remote is in use and ends it
//! afterwards. A process of its own, because only the end of a process really gives its memory back, and because a crash in
//! here must not take the daemon with it.
//!
//!   offpixel-voice <model> <voice detector> <language> <threads>
//!   offpixel-voice --probe      ends with 0 if the processor can run this build
//!
//! On stdin come messages: one letter, the length as four bytes (little endian), and the data.
//!
//!   `w`  words to expect, one per line: names of apps, commands
//!   `n`  a new recording begins
//!   `a`  sound of it: 16 kHz, mono, signed 16 bit
//!   `t`  what has been said so far? The data comes back with the answer
//!
//! On stdout it says `ready` once, and `text <data> <what was said>` for each `t`. It writes nothing to a file and nothing
//! to a log.

use std::io::{Read, Write};
use std::process::ExitCode;

const RATE: usize = 16_000;
/// Nobody holds the key longer than the daemon allows (15 s); this is only the last line of defence.
const LONGEST: usize = 20 * RATE;
const BEAM: usize = 4;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().map(String::as_str).eq(["--probe"]) {
        return probe();
    }
    let [model, vad, language, threads] = &args[..] else {
        eprintln!("usage: offpixel-voice <model> <voice detector> <language> <threads>");
        return ExitCode::from(2);
    };
    let mut models = match tinyasr::Models::load_file(model, vad) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("model: {e}");
            return ExitCode::FAILURE;
        }
    };
    models.set_threads(threads.parse().unwrap_or(2));
    // A wrong language shows now and not at the first word.
    if let Err(e) = tinyasr::Transcription::new(&models, language, BEAM) {
        eprintln!("language: {e}");
        return ExitCode::FAILURE;
    }
    match listen(&models, language) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// One instruction of the kind this build is made of. An older processor ends the process with SIGILL here.
fn probe() -> ExitCode {
    #[cfg(all(target_arch = "aarch64", target_feature = "dotprod"))]
    unsafe {
        std::arch::asm!("sdot v0.4s, v1.16b, v2.16b", out("v0") _, options(nomem, nostack));
    }
    ExitCode::SUCCESS
}

fn listen(models: &tinyasr::Models, language: &str) -> std::io::Result<()> {
    let mut from = std::io::stdin().lock();
    let mut to = std::io::stdout().lock();
    writeln!(to, "ready")?;
    to.flush()?;
    let (mut words, mut sound) = (String::new(), Vec::new());
    while let Some((kind, data)) = message(&mut from)? {
        match kind {
            b'w' => words = String::from_utf8_lossy(&data).into_owned(),
            b'n' => sound.clear(),
            b'a' => {
                let room = LONGEST.saturating_sub(sound.len());
                let samples = data.as_chunks::<2>().0.iter().take(room);
                sound.extend(samples.map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0));
            }
            b't' => {
                let text = recognise(models, language, &words, &sound);
                writeln!(to, "text {} {text}", String::from_utf8_lossy(&data))?;
                to.flush()?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// The next message, or nothing when the daemon has closed the pipe.
fn message(from: &mut impl Read) -> std::io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0; 5];
    if from.read(&mut head[..1])? == 0 {
        return Ok(None);
    }
    from.read_exact(&mut head[1..])?;
    let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if length > 1 << 20 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; length];
    from.read_exact(&mut data)?;
    Ok(Some((head[0], data)))
}

fn recognise(models: &tinyasr::Models, language: &str, words: &str, sound: &[f32]) -> String {
    let Ok(mut pass) = tinyasr::Transcription::new(models, language, BEAM) else {
        return String::new();
    };
    let words: Vec<&str> = words.lines().filter(|w| !w.trim().is_empty()).collect();
    if !words.is_empty() {
        pass.set_context_phrases(&words, tinyasr::DEFAULT_CONTEXT_SCORE);
    }
    pass.push(sound);
    pass.finish();
    let mut text = String::new();
    for word in pass.flatten() {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    text.replace(['\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_end_with_the_pipe() {
        let mut pipe: &[u8] = b"t\x02\0\0\0ab";
        assert_eq!(message(&mut pipe).unwrap(), Some((b't', b"ab".to_vec())));
        assert_eq!(message(&mut pipe).unwrap(), None);
        let mut cut: &[u8] = b"t\x02\0\0\0a";
        assert!(message(&mut cut).is_err());
        let mut huge: &[u8] = b"a\xff\xff\xff\xff";
        assert!(message(&mut huge).is_err());
    }
}
