//! The picture behind the clock widget: a small sky that looks like the weather outside. Painted once when the
//! weather or the time of day changes, so it costs nothing in between.

use crate::gfx::Image;

pub const W: i32 = 440;
pub const H: i32 = 236;
const RADIUS: f32 = 36.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scene {
    Clear,
    Broken,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

/// A weather code of the WMO as a scene.
pub fn scene(code: i64) -> Scene {
    match code {
        0 | 1 => Scene::Clear,
        2 => Scene::Broken,
        45 | 48 => Scene::Fog,
        51..=67 | 80..=82 => Scene::Rain,
        71..=77 | 85 | 86 => Scene::Snow,
        95..=99 => Scene::Storm,
        _ => Scene::Cloudy,
    }
}

type Rgb = [f32; 3];

fn rgb(hex: u32) -> Rgb {
    let part = |shift: u32| ((hex >> shift) & 0xff) as f32 / 255.0;
    [part(16), part(8), part(0)]
}

/// Colours of the sky from top to bottom.
fn sky(scene: Scene, day: bool) -> (Rgb, Rgb) {
    let (top, bottom) = match (scene, day) {
        (Scene::Clear, true) => (0x1f6fcf, 0x7fbcf0),
        (Scene::Broken, true) => (0x3b7bc0, 0x93bbdf),
        (Scene::Cloudy, true) => (0x5d6f83, 0x93a2b1),
        (Scene::Fog, true) => (0x7b858f, 0xa5aeb6),
        (Scene::Rain, true) => (0x3d4d60, 0x6d7f92),
        (Scene::Snow, true) => (0x71859b, 0xaebdcc),
        (Scene::Clear | Scene::Broken, false) => (0x080f2a, 0x2a3f78),
        (Scene::Cloudy | Scene::Fog, false) => (0x141a28, 0x3a4458),
        (Scene::Rain, false) => (0x0e131d, 0x2d3849),
        (Scene::Snow, false) => (0x1b2436, 0x4b5a72),
        (Scene::Storm, _) => (0x1c2230, 0x4a5468),
    };
    (rgb(top), rgb(bottom))
}

/// Round heads on a flat base: x and y of the base, size, opacity.
type Cloud = (f32, f32, f32, f32);

fn clouds(scene: Scene) -> &'static [Cloud] {
    match scene {
        Scene::Clear => &[],
        Scene::Broken => &[(318.0, 118.0, 1.0, 0.95)],
        Scene::Fog => &[(300.0, 92.0, 1.2, 0.45)],
        _ => &[
            (196.0, 84.0, 0.9, 0.35),
            (396.0, 96.0, 1.0, 0.55),
            (302.0, 108.0, 1.25, 0.9),
        ],
    }
}

/// Distance to a cloud, negative inside.
fn cloud(x: f32, y: f32, (cx, base, size, _): Cloud) -> f32 {
    let (x, y) = ((x - cx) / size, (y - base) / size);
    let heads = [
        (-40.0, -18.0, 18.0),
        (-14.0, -36.0, 27.0),
        (20.0, -28.0, 23.0),
        (44.0, -15.0, 15.0),
    ];
    let round = heads
        .iter()
        .map(|(hx, hy, r)| (x - hx).hypot(y - hy) - r)
        .fold(f32::MAX, f32::min);
    // Between the heads the base closes the gaps.
    let floor = (x.abs() - 44.0).max((y + 9.0).abs() - 9.0);
    round.min(floor).max(y) * size
}

/// The same scattered numbers every time.
fn chance(i: usize, salt: f32) -> f32 {
    ((i as f32 * 12.9898 + salt * 78.233).sin() * 43758.547)
        .fract()
        .abs()
}

/// Distance to the line from `a` to `b`.
fn line(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
}

/// How much of a pixel something covers whose edge is `d` away.
fn cover(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

pub fn paint(scene: Scene, day: bool) -> Image {
    let (top, bottom) = sky(scene, day);
    let (sun, moon) = (rgb(0xffe08a), rgb(0xf4f1e2));
    let dim = if day { 1.0 } else { 0.45 };
    let (wide, high) = (W as f32, H as f32);
    let light = (346.0, 74.0);
    // x, y, size and opacity of everything small, scattered once and not for every pixel.
    let spot = |i: usize, w: f32, h: f32| (chance(i, 5.0) * w, chance(i, 6.0) * h * 1.05);
    // Nothing falls above the clouds.
    let below = |y: f32| ((y - 84.0) / 50.0).clamp(0.0, 1.0);
    let small: Vec<(f32, f32, f32, f32)> = match scene {
        Scene::Clear | Scene::Broken if !day => (0..34)
            .map(|i| {
                let (x, y) = (chance(i, 1.0) * wide, chance(i, 2.0) * high * 0.8);
                (x, y, 0.4 + chance(i, 3.0), 0.3 + 0.6 * chance(i, 4.0))
            })
            .collect(),
        Scene::Rain | Scene::Storm => (0..46)
            .map(|i| {
                let (x, y) = spot(i, wide + 60.0, high);
                (x, y, 12.0 + 12.0 * chance(i, 7.0), 0.5 * below(y))
            })
            .collect(),
        Scene::Snow => (0..44)
            .map(|i| {
                let (x, y) = spot(i, wide, high);
                (x, y, 1.2 + 2.0 * chance(i, 7.0), 0.85 * below(y))
            })
            .collect(),
        _ => Vec::new(),
    };
    let near = |x: f32, y: f32| {
        let close =
            move |s: &&(f32, f32, f32, f32)| (x - s.0).abs() < 10.0 && (y - s.1).abs() < 26.0;
        small.iter().filter(close)
    };
    Image::paint(W, H, |x, y| {
        let t = y / high;
        let mut c: Rgb = std::array::from_fn(|i| top[i] + (bottom[i] - top[i]) * t);
        let mut over = |color: Rgb, a: f32| {
            for i in 0..3 {
                c[i] += (color[i] - c[i]) * a.clamp(0.0, 1.0);
            }
        };
        if matches!(scene, Scene::Clear | Scene::Broken) {
            let d = (x - light.0).hypot(y - light.1);
            if day {
                over(sun, 0.55 * (-d / 58.0).exp());
                over([1.0, 0.95, 0.76], cover(d - 34.0));
            } else {
                for (sx, sy, size, a) in near(x, y) {
                    over([1.0; 3], a * cover((x - sx).hypot(y - sy) - size));
                }
                let bite = (x - light.0 + 13.0).hypot(y - light.1 + 7.0) - 25.0;
                over(moon, 0.14 * (-d / 46.0).exp());
                over(moon, cover((d - 28.0).max(-bite)));
            }
        }
        for each in clouds(scene) {
            if y > each.1 + 1.0 || (x - each.0).abs() > 64.0 * each.2 {
                continue;
            }
            // Lit from above.
            let shade = dim * (1.0 - 0.22 * ((y - each.1) / (62.0 * each.2) + 1.0).clamp(0.0, 1.0));
            let dark = matches!(scene, Scene::Rain | Scene::Storm);
            let shade = if dark { shade * 0.8 } else { shade };
            over([shade; 3], each.3 * cover(cloud(x, y, *each)));
        }
        match scene {
            Scene::Rain | Scene::Storm => {
                for (dx, dy, long, a) in near(x, y) {
                    let d = line(x, y, (*dx, *dy), (dx - long * 0.32, dy + long));
                    over([0.82, 0.9, 1.0], a * cover(d - 0.6));
                }
            }
            Scene::Snow => {
                for (fx, fy, size, a) in near(x, y) {
                    over([1.0; 3], a * cover((x - fx).hypot(y - fy) - size));
                }
            }
            Scene::Fog => {
                for (i, at) in [112.0, 146.0, 182.0, 214.0].iter().enumerate() {
                    let wave = (x / 70.0 + i as f32 * 1.7).sin() * 5.0;
                    let d = (y - at - wave).abs();
                    over([dim; 3], 0.3 * (1.0 - d / 15.0).max(0.0));
                }
            }
            _ => {}
        }
        if scene == Scene::Storm {
            let bolt = [
                (376.0, 108.0),
                (354.0, 146.0),
                (372.0, 146.0),
                (348.0, 192.0),
            ];
            let d = bolt
                .windows(2)
                .map(|w| line(x, y, w[0], w[1]))
                .fold(f32::MAX, f32::min);
            over([1.0, 0.9, 0.5], 0.4 * (-d / 12.0).exp());
            over([1.0, 0.93, 0.62], cover(d - 2.6));
        }
        // The time stands on the left; keep that side calm.
        over([0.0; 3], 0.24 * (1.0 - x / (wide * 0.8)).max(0.0) * t);
        c
    })
    .round(RADIUS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Scene; 7] = [
        Scene::Clear,
        Scene::Broken,
        Scene::Cloudy,
        Scene::Fog,
        Scene::Rain,
        Scene::Snow,
        Scene::Storm,
    ];

    #[test]
    fn every_weather_has_a_picture_of_its_own() {
        for day in [true, false] {
            let all: Vec<Image> = ALL.iter().map(|s| paint(*s, day)).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(all[..i].iter().all(|b| !a.same_as(b)), "{:?}", ALL[i]);
            }
        }
    }

    #[test]
    fn codes_that_do_not_exist_are_just_grey() {
        assert_eq!(scene(12), Scene::Cloudy);
        assert_eq!((scene(0), scene(63)), (Scene::Clear, Scene::Rain));
    }

    /// `SKIES=<dir> cargo test -p offpixel-ui skies -- --ignored` writes all pictures as raw RGBA to look at.
    #[test]
    #[ignore = "a tool for looking at the pictures"]
    fn skies() {
        let dir = std::env::var("SKIES").unwrap();
        for scene in ALL {
            for day in [true, false] {
                let name = format!("{dir}/{scene:?}-{day}.raw");
                std::fs::write(name, paint(scene, day).bytes()).unwrap();
            }
        }
    }
}
