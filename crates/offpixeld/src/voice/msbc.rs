//! The sound of the Magic Remote: mSBC, the speech codec of Bluetooth headsets (SBC with fixed settings: 16 kHz, mono, 15
//! blocks, 8 subbands, loudness allocation, bitpool 26). One frame of 57 bytes holds 120 samples, 7.5 ms.
//!
//! Written from the A2DP and HFP specifications; the fixed point of other decoders is not needed for a few kilobytes a
//! second.

use std::f32::consts::PI;

pub const FRAME: usize = 57;
pub const SYNC: u8 = 0xad;
const SAMPLES: usize = BLOCKS * BANDS;
const BLOCKS: usize = 15;
const BANDS: usize = 8;
const BITPOOL: i32 = 26;
/// Loudness allocation at 16 kHz, 8 subbands.
const OFFSET: [i32; BANDS] = [-2, 0, 0, 0, 0, 0, 0, 1];

/// The prototype filter of the specification for 8 subbands, its first half; the other mirrors it.
#[allow(clippy::excessive_precision)] // as printed there
const PROTO: [f32; 41] = [
    0.00000000E+00,
    1.56575398E-04,
    3.43256425E-04,
    5.54620202E-04,
    8.23919506E-04,
    1.13992507E-03,
    1.47640169E-03,
    1.78371725E-03,
    2.01182542E-03,
    2.10371989E-03,
    1.99454554E-03,
    1.61656283E-03,
    9.02154502E-04,
    -1.78805361E-04,
    -1.64973098E-03,
    -3.49717454E-03,
    5.65949473E-03,
    8.02941163E-03,
    1.04584443E-02,
    1.27472335E-02,
    1.46525263E-02,
    1.59045603E-02,
    1.62208471E-02,
    1.53184106E-02,
    1.29371806E-02,
    8.85757540E-03,
    2.92408442E-03,
    -4.91578024E-03,
    -1.46404076E-02,
    -2.61098752E-02,
    -3.90751381E-02,
    -5.31873032E-02,
    6.79989431E-02,
    8.29847578E-02,
    9.75753918E-02,
    1.11196689E-01,
    1.23264548E-01,
    1.33264415E-01,
    1.40753505E-01,
    1.45389847E-01,
    1.46955068E-01,
];

/// The second half mirrors the first; only where a group of 16 begins the sign turns.
fn window(i: usize) -> f32 {
    match i {
        0..=40 => PROTO[i],
        48 | 64 => -PROTO[80 - i],
        _ => PROTO[80 - i],
    }
}

pub struct Decoder {
    v: [f32; 160],
}

impl Decoder {
    pub fn new() -> Decoder {
        Decoder { v: [0.0; 160] }
    }

    /// The samples of one frame, or nothing if it is damaged.
    pub fn frame(&mut self, data: &[u8]) -> Option<[i16; SAMPLES]> {
        if data.len() < FRAME || data[0] != SYNC {
            return None;
        }
        let mut bits = Bits {
            data: &data[4..FRAME],
            at: 0,
        };
        let scale: [u32; BANDS] = std::array::from_fn(|_| bits.take(4));
        if crc(&data[1..3], &data[4..8]) != data[3] {
            return None;
        }
        let widths = allocate(&scale);
        let mut out = [0; SAMPLES];
        for block in out.as_chunks_mut::<BANDS>().0 {
            let bands: [f32; BANDS] = std::array::from_fn(|b| {
                if widths[b] == 0 {
                    return 0.0;
                }
                let levels = ((1u32 << widths[b]) - 1) as f32;
                let sample = bits.take(widths[b]) as f32;
                let size = (1u32 << (scale[b] + 1)) as f32;
                size * ((sample * 2.0 + 1.0) / levels - 1.0)
            });
            self.synthesise(&bands, block);
        }
        Some(out)
    }

    fn synthesise(&mut self, bands: &[f32; BANDS], out: &mut [i16; BANDS]) {
        self.v.copy_within(0..144, 16);
        for (k, v) in self.v[..16].iter_mut().enumerate() {
            let angle = |b: usize| ((b as f32 + 0.5) * (k as f32 + 4.0) * PI / 8.0).cos();
            *v = bands.iter().enumerate().map(|(b, s)| angle(b) * s).sum();
        }
        for (j, out) in out.iter_mut().enumerate() {
            let pair = |i: usize| {
                self.v[i * 32 + j] * window(i * 16 + j)
                    + self.v[i * 32 + 24 + j] * window(i * 16 + 8 + j)
            };
            let sum: f32 = (0..5).map(pair).sum();
            *out = (sum * -(BANDS as f32)).round() as i16; // `as` stops at the limits
        }
    }
}

/// How many bits each subband gets, from how loud it is.
fn allocate(scale: &[u32; BANDS]) -> [u32; BANDS] {
    let need: [i32; BANDS] = std::array::from_fn(|b| match scale[b] as i32 {
        0 => -5,
        s if s > OFFSET[b] => (s - OFFSET[b]) / 2,
        s => s - OFFSET[b],
    });
    let (mut count, mut in_slice, mut slice) = (0, 0, need.iter().max().unwrap_or(&0) + 1);
    loop {
        slice -= 1;
        count += in_slice;
        in_slice = need
            .iter()
            .map(|n| match n - slice {
                1 => 2,
                2..=15 => 1,
                _ => 0,
            })
            .sum();
        if count + in_slice >= BITPOOL {
            break;
        }
    }
    if count + in_slice == BITPOOL {
        count += in_slice;
        slice -= 1;
    }
    let mut bits = need.map(|n| {
        if n < slice + 2 {
            0
        } else {
            (n - slice).min(16)
        }
    });
    for b in 0..BANDS {
        if count >= BITPOOL {
            break;
        }
        if (2..16).contains(&bits[b]) {
            bits[b] += 1;
            count += 1;
        } else if need[b] == slice + 1 && BITPOOL > count + 1 {
            bits[b] = 2;
            count += 2;
        }
    }
    for b in &mut bits {
        if count < BITPOOL && *b < 16 {
            *b += 1;
            count += 1;
        }
    }
    bits.map(|b| b as u32)
}

fn crc(head: &[u8], scale: &[u8]) -> u8 {
    head.iter().chain(scale).fold(0x0f, |crc, byte| {
        (0..8).fold(crc ^ byte, |c, _| (c << 1) ^ (0x1d * (c >> 7)))
    })
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |value, _| {
            let byte = self.data.get(self.at / 8).copied().unwrap_or(0);
            let bit = byte >> (7 - self.at % 8) & 1;
            self.at += 1;
            value << 1 | u32::from(bit)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0.3 s of a tone of 1000 Hz at a quarter of full scale, encoded with FFmpeg.
    const TONE: &[u8] = include_bytes!("../../tests/tone.msbc");

    #[test]
    fn a_tone_stays_what_it_was() {
        let mut decoder = Decoder::new();
        let out: Vec<f32> = TONE
            .as_chunks::<FRAME>()
            .0
            .iter()
            .flat_map(|f| decoder.frame(f).expect("a good frame"))
            .map(f32::from)
            .collect();
        let out = &out[800..4000]; // 200 whole waves, after the filters have filled
        let part = |f: f32| {
            let turn = |i: usize| 2.0 * PI * f * i as f32 / 16000.0;
            let (mut a, mut b) = (0.0, 0.0);
            for (i, s) in out.iter().enumerate() {
                a += s * turn(i).cos();
                b += s * turn(i).sin();
            }
            (a * a + b * b).sqrt() * 2.0 / out.len() as f32
        };
        let level = part(1000.0);
        assert!((level - 8192.0).abs() < 250.0, "level {level}");
        let power = out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32;
        let noise = (power - level * level / 2.0).max(0.0).sqrt();
        assert!(noise < level / 50.0, "noise {noise}");
    }

    #[test]
    fn damaged_frames_are_refused() {
        let mut decoder = Decoder::new();
        let mut frame = TONE[..FRAME].to_vec();
        assert!(decoder.frame(&frame[..FRAME - 1]).is_none());
        frame[5] ^= 0x10;
        assert!(decoder.frame(&frame).is_none(), "the checksum covers this");
        frame[0] = 0;
        assert!(decoder.frame(&frame).is_none());
    }
}
