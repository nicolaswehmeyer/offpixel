//! Drawing. Every shape is a small antialiased texture made once on the CPU and stretched by the GPU
//! (nine-slice), so rounded corners and soft shadows are smooth at any sub-pixel position and cost a
//! handful of quads instead of a blur pass. Text and icons are cached white textures, tinted on draw.

use crate::sdl::{self, IRect, Ptr, Rect, Surface};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::CString;

pub const W: f32 = 1920.0;
pub const H: f32 = 1080.0;

/// Colour with straight alpha, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub f32, pub f32, pub f32, pub f32);

pub const WHITE: Color = Color(1.0, 1.0, 1.0, 1.0);
pub const BLACK: Color = Color(0.0, 0.0, 0.0, 1.0);

pub const fn rgb(hex: u32) -> Color {
    Color(
        (hex >> 16 & 255) as f32 / 255.0,
        (hex >> 8 & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
        1.0,
    )
}

impl Color {
    pub fn a(self, alpha: f32) -> Self {
        Color(self.0, self.1, self.2, self.3 * alpha)
    }

    pub fn mix(self, to: Color, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t.clamp(0.0, 1.0);
        Color(
            m(self.0, to.0),
            m(self.1, to.1),
            m(self.2, to.2),
            m(self.3, to.3),
        )
    }
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn grow(self, d: f32) -> Rect {
        rect(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }

    pub fn down(self, dy: f32) -> Rect {
        Rect {
            y: self.y + dy,
            ..self
        }
    }

    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    /// What this and `other` have in common.
    fn within(self, other: Rect) -> Rect {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let right = self.right().min(other.right());
        let bottom = (self.y + self.h).min(other.y + other.h);
        rect(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn mid(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// Text styles: HIG "tvOS built-in text styles" sizes. Weight, optical size and tracking are baked
/// into each font file by `build/fonts/build.py`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Style {
    Title2,
    Title3,
    Headline,
    Row,
    /// Between groups of rows.
    Section,
    Body,
    BodyEm,
    Caption1,
    Clock,
    Icon(u8),
}

impl Style {
    fn file(self) -> (&'static str, i32) {
        match self {
            Style::Title2 => ("title2", 57),
            Style::Title3 => ("title3", 48),
            Style::Headline => ("headline", 38),
            Style::Row => ("row", 38),
            Style::Section => ("body-em", 25),
            Style::Body => ("body", 29),
            Style::BodyEm => ("body-em", 29),
            Style::Caption1 => ("caption1", 25),
            Style::Clock => ("clock", 104),
            Style::Icon(px) => ("icons", px as i32),
        }
    }
}

/// Icon glyphs, in the order of `build/fonts/icons.json`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Picture,
    Sound,
    General,
    Network,
    Perf,
    Launcher,
    Cameras,
    Homebrew,
    System,
    Input,
    LiveTv,
    Sun,
    Moon,
    Gear,
    Chevron,
    Check,
    Minus,
    Plus,
    Power,
    Cloud,
    Rain,
    Snow,
    Storm,
    Fog,
    Offline,
    Microphone,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Tex {
    ptr: Ptr,
    pub w: f32,
    pub h: f32,
}

impl Drop for Tex {
    fn drop(&mut self) {
        unsafe { sdl::SDL_DestroyTexture(self.ptr) }
    }
}

/// Pixels decoded off the main thread, ready to upload.
pub struct Image {
    w: i32,
    h: i32,
    px: Vec<u8>,
}

impl Image {
    pub fn load(path: &str) -> Option<Image> {
        let file = CString::new(path).ok()?;
        unsafe {
            let raw = sdl::IMG_Load(file.as_ptr());
            if raw.is_null() {
                return None;
            }
            let s = sdl::SDL_ConvertSurfaceFormat(raw, sdl::RGBA32, 0);
            sdl::SDL_FreeSurface(raw);
            Self::take(s)
        }
    }

    /// The same for a picture that came over the network.
    pub fn decode(file: &[u8]) -> Option<Image> {
        unsafe {
            let from = sdl::SDL_RWFromConstMem(file.as_ptr().cast(), file.len() as i32);
            let raw = sdl::IMG_Load_RW(from, 1);
            if raw.is_null() {
                return None;
            }
            let s = sdl::SDL_ConvertSurfaceFormat(raw, sdl::RGBA32, 0);
            sdl::SDL_FreeSurface(raw);
            Self::take(s)
        }
    }

    unsafe fn take(s: *mut Surface) -> Option<Image> {
        let sf = s.as_ref()?;
        let (w, h, pitch) = (sf.w as usize, sf.h as usize, sf.pitch as usize);
        let mut px = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            px.extend_from_slice(std::slice::from_raw_parts(sf.pixels.add(y * pitch), w * 4));
        }
        sdl::SDL_FreeSurface(s);
        Some(Image {
            w: w as i32,
            h: h as i32,
            px,
        })
    }

    /// With what can be seen in the middle. The TV's text library leaves icons a pixel or two beside it.
    fn centred(self) -> Image {
        let (w, h) = (self.w as usize, self.h as usize);
        let seen = |x: usize, y: usize| self.px[(y * w + x) * 4 + 3] > 40;
        let columns: Vec<usize> = (0..w).filter(|x| (0..h).any(|y| seen(*x, y))).collect();
        let rows: Vec<usize> = (0..h).filter(|y| (0..w).any(|x| seen(x, *y))).collect();
        let (Some(left), Some(top)) = (columns.first(), rows.first()) else {
            return self;
        };
        let (right, bottom) = (columns[columns.len() - 1] + 1, rows[rows.len() - 1] + 1);
        // One empty pixel around it, for the soft edge.
        let (nw, nh) = (right - left + 2, bottom - top + 2);
        let mut px = vec![0; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                let (from_x, from_y) = (left + x, top + y);
                if (1..=w).contains(&from_x) && (1..=h).contains(&from_y) {
                    let from = ((from_y - 1) * w + from_x - 1) * 4;
                    px[(y * nw + x) * 4..][..4].copy_from_slice(&self.px[from..from + 4]);
                }
            }
        }
        Image {
            w: nw as i32,
            h: nh as i32,
            px,
        }
    }

    /// Area-average down to `w` x `h`: what keeps logos crisp instead of shimmering.
    pub fn shrink(self, w: i32, h: i32) -> Image {
        if w >= self.w || h >= self.h {
            return self;
        }
        let (sx, sy) = (self.w as f32 / w as f32, self.h as f32 / h as f32);
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let (y0, y1) = (y as f32 * sy, (y + 1) as f32 * sy);
            for x in 0..w {
                let (x0, x1) = (x as f32 * sx, (x + 1) as f32 * sx);
                let (mut sum, mut area) = ([0f32; 4], 0f32);
                for yy in y0 as i32..(y1.ceil() as i32).min(self.h) {
                    let cy = (y1.min(yy as f32 + 1.0) - y0.max(yy as f32)).max(0.0);
                    for xx in x0 as i32..(x1.ceil() as i32).min(self.w) {
                        let c = cy * (x1.min(xx as f32 + 1.0) - x0.max(xx as f32)).max(0.0);
                        let i = ((yy * self.w + xx) * 4) as usize;
                        for (s, p) in sum.iter_mut().zip(&self.px[i..i + 4]) {
                            *s += c * *p as f32;
                        }
                        area += c;
                    }
                }
                px.extend(sum.map(|s| (s / area + 0.5) as u8));
            }
        }
        Image { w, h, px }
    }

    /// A black picture, to be stretched over the screen.
    pub fn black() -> Image {
        let (w, h) = (32, 18);
        Image {
            w,
            h,
            px: [0, 0, 0, 255].repeat((w * h) as usize),
        }
    }

    /// Turned clockwise by this many quarters.
    pub fn turned(self, quarters: u8) -> Image {
        let (w, h) = (self.w as usize, self.h as usize);
        let from: Box<dyn Fn(usize, usize) -> (usize, usize)> = match quarters {
            1 => Box::new(move |x, y| (y, h - 1 - x)),
            2 => Box::new(move |x, y| (w - 1 - x, h - 1 - y)),
            3 => Box::new(move |x, y| (w - 1 - y, x)),
            _ => return self,
        };
        let (nw, nh) = if quarters == 2 { (w, h) } else { (h, w) };
        let mut px = Vec::with_capacity(self.px.len());
        for y in 0..nh {
            for x in 0..nw {
                let (sx, sy) = from(x, y);
                let i = (sy * w + sx) * 4;
                px.extend_from_slice(&self.px[i..i + 4]);
            }
        }
        Image {
            w: nw as i32,
            h: nh as i32,
            px,
        }
    }

    /// As a picture for the whole screen. A wide one is cut to its shape; an upright one stands in front of a blurred
    /// version of itself, because cutting would leave too little of it.
    pub fn fill_screen(self) -> Image {
        let (sw, sh) = (W as i32, H as i32);
        let (w, h) = (self.w, self.h);
        // The largest part with the proportions of the screen, from the middle.
        let (cw, ch) = if w * sh > h * sw {
            (h * sw / sh, h)
        } else {
            (w, w * sh / sw)
        };
        let (x, y) = ((w - cw) / 2, (h - ch.max(1)) / 2);
        if cw as i64 * ch as i64 * 3 >= w as i64 * h as i64 * 2 {
            if (cw, ch) == (w, h) {
                return self.shrink(sw, sh);
            }
            return self.cut(x, y, x + cw, y + ch).shrink(sw, sh);
        }
        let ground = self.cut(x, y, x + cw.max(1), y + ch.max(1)).backdrop();
        let front = self.fit(sw, sh);
        let (left, top) = ((sw - front.w) / 2, (sh - front.h) / 2);
        let mut px = Vec::with_capacity((sw * sh * 4) as usize);
        for y in 0..sh {
            for x in 0..sw {
                let (fx, fy) = (x - left, y - top);
                let inside = (0..front.w).contains(&fx) && (0..front.h).contains(&fy);
                let (from, i) = if inside {
                    (&front, fy * front.w + fx)
                } else {
                    (&ground, y * ground.h / sh * ground.w + x * ground.w / sw)
                };
                let i = i as usize * 4;
                px.extend_from_slice(&from.px[i..i + 4]);
            }
        }
        Image { w: sw, h: sh, px }
    }

    /// Shrink to fit into `w` x `h`, keeping the proportions.
    pub fn fit(self, w: i32, h: i32) -> Image {
        let scale = (w as f32 / self.w as f32).min(h as f32 / self.h as f32);
        let size = |v: i32| ((v as f32 * scale) as i32).max(1);
        let (w, h) = (size(self.w), size(self.h));
        self.shrink(w, h)
    }

    /// The ground of the settings: this picture blurred until only its colours are left, dark and even, as the material
    /// of tvOS does it. Small, because it is stretched over the screen.
    pub fn backdrop(&self) -> Image {
        const W: usize = 320;
        const H: usize = 180;
        let mut px = vec![[0f32; 3]; W * H];
        for (i, p) in px.iter_mut().enumerate() {
            let (x, y) = (i % W * self.w as usize / W, i / W * self.h as usize / H);
            let at = (y * self.w as usize + x) * 4;
            for c in 0..3 {
                p[c] = self.px[at + c] as f32;
            }
        }
        // Three box blurs come close to a Gaussian.
        for _ in 0..3 {
            blur(&mut px, H, W, 1, 36);
            blur(&mut px, W, 1, W, 24);
        }
        let mut out = Vec::with_capacity(W * H * 4);
        for (i, p) in px.iter().enumerate() {
            let grey = (p[0] + p[1] + p[2]) / 3.0;
            let depth = 1.0 - 0.16 * (i / W) as f32 / H as f32;
            // So dark and wide, single steps of brightness would show as bands.
            let noise = ((i as f32 * 12.9898).sin() * 43758.547).fract();
            for v in p {
                let vivid = grey + (v - grey) * 1.7;
                out.push(((26.0 + vivid * 0.15) * depth + noise).clamp(0.0, 255.0) as u8);
            }
            out.push(255);
        }
        Image {
            w: W as i32,
            h: H as i32,
            px: out,
        }
    }

    /// A tile with light from above, so that a black one does not look like a hole.
    pub fn lit(mut self) -> Image {
        for (i, p) in self.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let y = (i / self.w as usize) as f32 / self.h as f32;
            let light = 0.13 * (1.0 - y).powi(2);
            let dark = 1.0 - 0.06 * y;
            (0..3).for_each(|c| {
                let v = p[c] as f32;
                p[c] = ((v + (255.0 - v) * light) * dark) as u8;
            });
        }
        self
    }

    /// This picture as it looks through frosted glass, small, because it is stretched over the screen.
    pub fn frost(&self) -> Image {
        const W: usize = 240;
        const H: usize = 135;
        let mut px = vec![[0f32; 3]; W * H];
        let (sw, sh) = (self.w as usize, self.h as usize);
        for (i, p) in px.iter_mut().enumerate() {
            // A few samples each; the blur takes care of the rest.
            for k in 0..4 {
                let x = ((i % W) * 2 + k % 2) * sw / (2 * W);
                let y = ((i / W) * 2 + k / 2) * sh / (2 * H);
                let at = (y * sw + x) * 4;
                (0..3).for_each(|c| p[c] += self.px[at + c] as f32 / 4.0);
            }
        }
        for _ in 0..3 {
            blur(&mut px, H, W, 1, 3);
            blur(&mut px, W, 1, W, 3);
        }
        let px = px.iter().flat_map(|p| {
            // Glass makes colours a little stronger.
            let grey = (p[0] + p[1] + p[2]) / 3.0;
            let [r, g, b] = p.map(|v| (grey + (v - grey) * 1.25 + 0.5).clamp(0.0, 255.0) as u8);
            [r, g, b, 255]
        });
        Image {
            w: W as i32,
            h: H as i32,
            px: px.collect(),
        }
    }

    /// A tile for an app that only brings an icon: its logo in the middle of its colour, or of nothing.
    /// Icons come with wide margins, some on a ground of their own; the tile then takes that colour.
    pub fn tile(icon: Image, ground: Option<Color>, w: i32, h: i32) -> Image {
        // Some have a hairline around them in nearly their own colour; look past it.
        let first = |i: &Image| [i.px[0], i.px[1], i.px[2], i.px[3]];
        let (outer, hairline) = (first(&icon), icon.w / 16);
        let inner = icon.inset(hairline);
        let same = first(&inner)
            .iter()
            .zip(outer)
            .all(|(a, b)| a.abs_diff(b) < 24);
        // Without a hairline nothing may be cut: some logos reach almost to the edge.
        let framed = same && {
            let logo = icon.cut(0, 0, icon.w, icon.h).trim(outer);
            logo.w >= icon.w - 2 && logo.h >= icon.h - 2
        };
        let corner = first(if same { &inner } else { &icon });
        let own_ground = corner[3] > 250;
        let ground = match ground {
            None => [0; 4],
            Some(_) if own_ground => corner,
            Some(c) => {
                let byte = |v: f32| (v * 255.0) as u8;
                [byte(c.0), byte(c.1), byte(c.2), 255]
            }
        };
        let logo = if framed { inner } else { icon }.trim(corner);
        // Never larger than the original, or it blurs.
        let scale = (w as f32 * 0.56 / logo.w as f32)
            .min(h as f32 * 0.5 / logo.h as f32)
            .min(1.0);
        let size = |v: i32| ((v as f32 * scale) as i32).max(1);
        let (lw, lh) = (size(logo.w), size(logo.h));
        let logo = logo.shrink(lw, lh);
        let mut px = ground.repeat((w * h) as usize);
        let (left, top) = ((w - logo.w) / 2, (h - logo.h) / 2);
        for y in 0..logo.h {
            for x in 0..logo.w {
                let from = ((y * logo.w + x) * 4) as usize;
                let to = (((top + y) * w + left + x) * 4) as usize;
                let over = &logo.px[from..from + 4];
                if ground[3] == 0 {
                    px[to..to + 4].copy_from_slice(over);
                    continue;
                }
                let a = over[3] as u32;
                for c in 0..3 {
                    let mixed = over[c] as u32 * a + px[to + c] as u32 * (255 - a);
                    px[to + c] = (mixed / 255) as u8;
                }
            }
        }
        if ground[3] > 0 {
            // A little light from above, so that a plain colour does not look flat.
            for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let light = 1.06 - 0.16 * (i as f32 / (w * h) as f32);
                (0..3).for_each(|c| p[c] = (p[c] as f32 * light).min(255.0) as u8);
            }
        }
        Image { w, h, px }
    }

    /// Cut away the margin of colour `ground` (or of nothing, if that is transparent).
    fn trim(self, ground: [u8; 4]) -> Image {
        let differs = |x: i32, y: i32| {
            let i = ((y * self.w + x) * 4) as usize;
            let p = &self.px[i..i + 4];
            if ground[3] < 8 {
                return p[3] > 8;
            }
            p.iter().zip(ground).any(|(a, b)| a.abs_diff(b) > 12)
        };
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        for y in 0..self.h {
            for x in (0..self.w).filter(|x| differs(*x, y)) {
                (x0, y0) = (x0.min(x), y0.min(y));
                (x1, y1) = (x1.max(x + 1), y1.max(y + 1));
            }
        }
        if x1 <= x0 {
            return self; // one flat colour
        }
        self.cut(x0, y0, x1, y1)
    }

    fn inset(&self, by: i32) -> Image {
        let by = by.min((self.w.min(self.h) - 1) / 2);
        self.cut(by, by, self.w - by, self.h - by)
    }

    fn cut(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> Image {
        let row = |y: i32| ((y * self.w + x0) * 4) as usize..((y * self.w + x1) * 4) as usize;
        Image {
            w: x1 - x0,
            h: y1 - y0,
            px: (y0..y1).flat_map(|y| self.px[row(y)].to_vec()).collect(),
        }
    }

    /// Cut antialiased round corners into the image itself. A transparent one-pixel margin lets the
    /// GPU's filter keep the edges smooth while the image scales.
    pub fn round(self, radius: f32) -> Image {
        self.corners(radius, round_distance)
    }

    /// The same with continuous corners.
    pub fn continuous(self, corner: f32) -> Image {
        self.corners(corner, continuous_distance)
    }

    fn corners(self, radius: f32, distance: fn(f32, f32, f32, f32, f32) -> f32) -> Image {
        let (w, h) = (self.w + 2, self.h + 2);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                // Extend the edge colour into the margin so it fades in alpha only, never to black.
                let (sx, sy) = ((x - 1).clamp(0, self.w - 1), (y - 1).clamp(0, self.h - 1));
                let s = ((sy * self.w + sx) * 4) as usize;
                let d = ((y * w + x) * 4) as usize;
                px[d..d + 4].copy_from_slice(&self.px[s..s + 4]);
                let dist = distance(
                    x as f32 + 0.5 - w as f32 / 2.0,
                    y as f32 + 0.5 - h as f32 / 2.0,
                    self.w as f32 / 2.0,
                    self.h as f32 / 2.0,
                    radius,
                );
                px[d + 3] = (px[d + 3] as f32 * (0.5 - dist).clamp(0.0, 1.0)) as u8;
            }
        }
        Image { w, h, px }
    }
}

/// Average over `reach` pixels to both sides along `count` lines, which lie `stride` apart; `step` leads to the next pixel
/// of a line.
fn blur(px: &mut [[f32; 3]], count: usize, stride: usize, step: usize, reach: usize) {
    let len = px.len() / count;
    let width = (2 * reach + 1) as f32;
    let mut row = vec![[0f32; 3]; len];
    for line in 0..count {
        let at = |k: usize| line * stride + k * step;
        (0..len).for_each(|k| row[k] = px[at(k)]);
        let pixel = |k: isize| row[k.clamp(0, len as isize - 1) as usize];
        let reach = reach as isize;
        let mut sum = [0f32; 3];
        (-reach..=reach).for_each(|k| (0..3).for_each(|c| sum[c] += pixel(k)[c]));
        for k in 0..len {
            px[at(k)] = sum.map(|v| v / width);
            let (new, old) = (pixel(k as isize + reach + 1), pixel(k as isize - reach));
            (0..3).for_each(|c| sum[c] += new[c] - old[c]);
        }
    }
}

/// Signed distance to a rounded rectangle centred on the origin with half extents `hw`, `hh`.
fn round_distance(x: f32, y: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let (qx, qy) = (x.abs() - hw + r, y.abs() - hh + r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// The same for corners that begin gently, as Apple draws them; each takes up `c` pixels of its sides. The exponent fits
/// the apps on the home screen of tvOS 27 to within half a pixel.
fn continuous_distance(x: f32, y: f32, hw: f32, hh: f32, c: f32) -> f32 {
    const N: f32 = 2.9;
    let side = |v: f32, half: f32| ((v.abs() - half + c) / c).max(0.0).powf(N);
    ((side(x, hw) + side(y, hh)).powf(1.0 / N) - 1.0) * c
}

pub enum Corner {
    Continuous(f32),
    Round(f32),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Shape {
    Fill,
    /// Corners that begin gently instead of with a circle, as Apple draws them.
    Continuous,
    /// Hairline just inside the edge, lit from above.
    Rim,
    /// The lit edge of glass with continuous corners: a fine line that fades in the two corners the light does not reach.
    Edge,
    /// The band inside the edge of clear glass where it curves away.
    Lens,
    /// Light that gathers in that band, at the top and less so at the bottom.
    Shine,
    /// Gaussian-like falloff over this many pixels.
    Shadow(u32),
}

type TextKey = (Style, String);

pub struct Gfx {
    pub win: Ptr,
    r: Ptr,
    pub window: String,
    base: String,
    shapes: RefCell<HashMap<(Shape, u32), Tex>>,
    texts: RefCell<HashMap<TextKey, (Tex, u32)>>,
    fonts: RefCell<HashMap<Style, Ptr>>,
    layer: Tex,
    /// Where frosted glass is put together, made when first needed.
    bench: std::cell::OnceCell<Tex>,
    /// What is being drawn to: the screen, or one of the two above.
    target: Cell<Ptr>,
    premultiplied: u32,
    /// Keeps of what is there only as much as the source covers.
    stencil: u32,
    ramp: Tex,
    glow: Tex,
    alpha: Cell<f32>,
    clip: Cell<Option<Rect>>,
    frame: Cell<u32>,
}

impl Gfx {
    /// Open the screen. The surface keeps an alpha channel: where nothing is drawn, the video plane
    /// below shows through.
    pub fn open(base: &str) -> Result<Gfx, String> {
        Gfx::open_window(base, (W as i32, H as i32), true)
    }

    /// A window of this size, over the whole screen or for something small above other apps.
    pub fn open_window(base: &str, size: (i32, i32), whole: bool) -> Result<Gfx, String> {
        unsafe {
            sdl::SDL_SetHint(c"SDL_RENDER_SCALE_QUALITY".as_ptr(), c"linear".as_ptr());
            // Back belongs to us; without this webOS closes the app on it.
            let back = c"SDL_WEBOS_ACCESS_POLICY_KEYS_BACK";
            sdl::SDL_SetHint(back.as_ptr(), c"true".as_ptr());
            if sdl::SDL_Init(sdl::INIT_VIDEO) != 0 {
                return Err(sdl::error());
            }
            sdl::IMG_Init(3);
            sdl::TTF_Init();
            sdl::SDL_GL_SetAttribute(sdl::GL_ALPHA_SIZE, 8);
            let win = sdl::SDL_CreateWindow(
                c"Offpixel".as_ptr(),
                0,
                0,
                size.0,
                size.1,
                if whole {
                    sdl::WINDOW_FULLSCREEN_OPENGL
                } else {
                    sdl::WINDOW_OPENGL
                },
            );
            let r = sdl::SDL_CreateRenderer(win, -1, sdl::RENDERER_ACCELERATED_VSYNC);
            if r.is_null() {
                return Err(sdl::error());
            }
            sdl::SDL_SetRenderDrawBlendMode(r, sdl::BLEND);

            // For videos under the window.
            let id = if whole {
                sdl::SDL_webOSCreateExportedWindow(0)
            } else {
                std::ptr::null()
            };
            let window = if id.is_null() {
                String::new()
            } else {
                let full = |w, h| IRect { x: 0, y: 0, w, h };
                sdl::SDL_webOSSetExportedWindow(id, &full(3840, 2160), &full(W as i32, H as i32));
                std::ffi::CStr::from_ptr(id).to_string_lossy().into_owned()
            };
            let layer = Tex {
                ptr: sdl::SDL_CreateTexture(r, sdl::RGBA32, sdl::ACCESS_TARGET, size.0, size.1),
                w: size.0 as f32,
                h: size.1 as f32,
            };
            let ramp = bake(r, 1, 256, |_, y| smooth(y / 256.0));
            // Stretched over the whole screen, a dark glow has only a few dozen steps, which show as rings on an
            // OLED. Noise of one step hides them.
            const G: i32 = 1024;
            let glow = bake(r, G, G, |x, y| {
                let half = G as f32 / 2.0;
                let d = ((x - half).hypot(y - half) / half).min(1.0);
                let noise = ((x * 12.9898 + y * 78.233).sin() * 43758.547).fract().abs() - 0.5;
                let light = (1.0 - d) * (1.0 - d) * (1.0 + 2.0 * d);
                light + if d < 1.0 { noise * 5.0 / 255.0 } else { 0.0 }
            });
            Ok(Gfx {
                win,
                r,
                window,
                base: base.into(),
                shapes: RefCell::default(),
                texts: RefCell::default(),
                fonts: RefCell::default(),
                layer,
                bench: Default::default(),
                target: Cell::new(std::ptr::null_mut()),
                stencil: sdl::SDL_ComposeCustomBlendMode(1, 5, 1, 1, 5, 1),
                premultiplied: sdl::SDL_ComposeCustomBlendMode(2, 6, 1, 2, 6, 1),
                ramp,
                glow,
                alpha: Cell::new(1.0),
                clip: Cell::new(None),
                frame: Cell::new(0),
            })
        }
    }

    /// Ask webOS to bring our window to the front.
    pub fn raise(&self) {
        unsafe {
            sdl::SDL_ShowWindow(self.win);
            sdl::SDL_RaiseWindow(self.win);
            sdl::SDL_SetWindowFullscreen(self.win, 0);
            sdl::SDL_SetWindowFullscreen(self.win, 1);
        }
    }

    pub fn upload(&self, img: &Image) -> Tex {
        upload(self.r, img)
    }

    pub fn begin(&self) {
        self.frame.set(self.frame.get().wrapping_add(1));
        self.alpha.set(1.0);
        unsafe {
            sdl::SDL_SetRenderDrawColor(self.r, 0, 0, 0, 0);
            sdl::SDL_RenderClear(self.r);
        }
    }

    pub fn present(&self) {
        unsafe { sdl::SDL_RenderPresent(self.r) }
        // Forget text that has not been on screen for a while (clocks, live values).
        let now = self.frame.get();
        if now.is_multiple_of(256) {
            self.texts
                .borrow_mut()
                .retain(|_, (_, used)| now.wrapping_sub(*used) < 256);
        }
    }

    /// Draw with everything faded by `alpha`.
    pub fn faded(&self, alpha: f32, draw: impl FnOnce()) {
        let before = self.alpha.get();
        self.alpha.set(before * alpha.clamp(0.0, 1.0));
        if self.alpha.get() > 0.002 {
            draw();
        }
        self.alpha.set(before);
    }

    /// Draw a group as one flat picture, scaled about `origin` and faded: how panels materialise. Once
    /// settled it draws straight to the screen.
    pub fn group(&self, alpha: f32, scale: (f32, f32), origin: (f32, f32), draw: impl FnOnce()) {
        if alpha <= 0.002 {
            return;
        }
        if alpha > 0.998 && (scale.0 - 1.0).abs() < 0.0005 && (scale.1 - 1.0).abs() < 0.0005 {
            return draw();
        }
        unsafe {
            self.draw_to(self.layer.ptr);
            draw();
            self.draw_to(std::ptr::null_mut());
            // What is in the layer is already multiplied by its alpha.
            sdl::SDL_SetTextureBlendMode(self.layer.ptr, self.premultiplied);
            let a = to_u8(alpha * self.alpha.get());
            sdl::SDL_SetTextureColorMod(self.layer.ptr, a, a, a);
            sdl::SDL_SetTextureAlphaMod(self.layer.ptr, a);
            let dst = rect(
                origin.0 * (1.0 - scale.0),
                origin.1 * (1.0 - scale.1),
                W * scale.0,
                H * scale.1,
            );
            sdl::SDL_RenderCopyF(self.r, self.layer.ptr, std::ptr::null(), &dst);
        }
    }

    /// Draw to a texture, which is cleared for it, or back to the screen.
    fn draw_to(&self, texture: Ptr) {
        self.target.set(texture);
        unsafe {
            sdl::SDL_SetRenderTarget(self.r, texture);
            if !texture.is_null() {
                sdl::SDL_SetRenderDrawColor(self.r, 0, 0, 0, 0);
                sdl::SDL_RenderClear(self.r);
            }
        }
    }

    /// Frosted glass: `behind` are blurred pictures of the whole screen with their opacity, of which the part below `r` is
    /// shown. `tint` draws what lies between them and the glass, shifted by the given offset, and `white` brightens it.
    pub fn frosted(
        &self,
        r: Rect,
        corner: Corner,
        behind: &[(&Tex, f32)],
        white: f32,
        tint: impl FnOnce(f32, f32),
    ) {
        let alpha = self.alpha.get();
        if alpha < 0.002 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let bench = self.bench.get_or_init(|| Tex {
            ptr: unsafe {
                let (w, h) = (W as i32, H as i32);
                sdl::SDL_CreateTexture(self.r, sdl::RGBA32, sdl::ACCESS_TARGET, w, h)
            },
            w: W,
            h: H,
        });
        let before = self.target.get();
        self.draw_to(bench.ptr);
        self.alpha.set(1.0);
        // One pixel around it for soft edges.
        let (x, y) = (1.0 - r.x, 1.0 - r.y);
        for (picture, a) in behind {
            self.copy(picture, None, rect(x, y, W, H), WHITE.a(*a));
        }
        tint(x, y);
        let whole = rect(0.0, 0.0, r.w + 2.0, r.h + 2.0);
        self.fill(whole, WHITE.a(white));
        let (shape, radius) = match corner {
            Corner::Continuous(c) => (Shape::Continuous, c),
            Corner::Round(c) => (Shape::Fill, c),
        };
        self.nine(shape, rect(1.0, 1.0, r.w, r.h), radius, WHITE, self.stencil);
        self.alpha.set(alpha);
        self.target.set(before);
        unsafe {
            sdl::SDL_SetRenderTarget(self.r, before);
            sdl::SDL_SetTextureBlendMode(bench.ptr, self.premultiplied);
            let a = to_u8(alpha);
            sdl::SDL_SetTextureColorMod(bench.ptr, a, a, a);
            sdl::SDL_SetTextureAlphaMod(bench.ptr, a);
            let part = IRect {
                x: 0,
                y: 0,
                w: whole.w as i32,
                h: whole.h as i32,
            };
            let place = rect(r.x - 1.0, r.y - 1.0, part.w as f32, part.h as f32);
            sdl::SDL_RenderCopyF(self.r, bench.ptr, &part, &place);
        }
    }

    /// The curved edge of clear glass: dark where it bends the light away, bright where it gathers.
    pub fn lens(&self, r: Rect, corner: f32, dark: f32, bright: f32) {
        self.nine(Shape::Lens, r, corner, BLACK.a(dark), sdl::BLEND);
        self.nine(Shape::Shine, r, corner, WHITE.a(bright), sdl::BLEND);
    }

    /// The light on the edge of glass.
    pub fn edge(&self, r: Rect, corner: f32, c: Color) {
        self.nine(Shape::Edge, r, corner, c, sdl::BLEND);
    }

    /// Draw only what lies inside `r`, and inside every clip around this one.
    pub fn clipped(&self, r: Rect, draw: impl FnOnce()) {
        let before = self.clip.get();
        self.set_clip(Some(before.map_or(r, |b| r.within(b))));
        draw();
        self.set_clip(before);
    }

    fn set_clip(&self, r: Option<Rect>) {
        self.clip.set(r);
        let clip = r.map(|r| IRect {
            x: r.x as i32,
            y: r.y as i32,
            w: r.w as i32,
            h: r.h as i32,
        });
        let clip = clip
            .as_ref()
            .map_or(std::ptr::null(), |c| c as *const IRect);
        unsafe { sdl::SDL_RenderSetClipRect(self.r, clip) };
    }

    pub fn fill(&self, r: Rect, c: Color) {
        unsafe {
            sdl::SDL_SetRenderDrawColor(
                self.r,
                to_u8(c.0),
                to_u8(c.1),
                to_u8(c.2),
                to_u8(c.3 * self.alpha.get()),
            );
            sdl::SDL_RenderFillRectF(self.r, &r);
        }
    }

    pub fn image(&self, tex: &Tex, r: Rect, alpha: f32) {
        self.copy(tex, None, r, WHITE.a(alpha));
    }

    /// Rounded rectangle.
    pub fn round(&self, r: Rect, radius: f32, c: Color) {
        self.nine(Shape::Fill, r, radius, c, sdl::BLEND);
    }

    /// The same with continuous corners, which take up `corner` pixels of each side.
    pub fn continuous(&self, r: Rect, corner: f32, c: Color) {
        self.nine(Shape::Continuous, r, corner, c, sdl::BLEND);
    }

    /// The faint lit edge of a glass panel.
    pub fn rim(&self, r: Rect, radius: f32, c: Color) {
        self.nine(Shape::Rim, r, radius, c, sdl::BLEND);
    }

    /// Soft drop shadow; `blur` is how far it reaches.
    pub fn shadow(&self, r: Rect, radius: f32, blur: u32, c: Color) {
        self.nine(Shape::Shadow(blur), r, radius, c, sdl::BLEND);
    }

    /// Vertical fade from transparent (top) to `c` (bottom).
    pub fn fade_down(&self, r: Rect, c: Color) {
        self.copy(&self.ramp, None, r, c);
    }

    /// Soft round glow filling `r`.
    pub fn glow(&self, r: Rect, c: Color) {
        self.copy(&self.glow, None, r, c);
    }

    pub fn icon(&self, icon: Icon, px: u8, cx: f32, cy: f32, c: Color) {
        let glyph = char::from_u32(0xE000 + icon as u32).unwrap().to_string();
        self.with_text(Style::Icon(px), &glyph, |t| {
            self.copy(t, None, rect(cx - t.w / 2.0, cy - t.h / 2.0, t.w, t.h), c);
        });
    }

    /// Text centred vertically on `cy` (by cap height, as the eye does). Returns its width.
    pub fn text(&self, style: Style, x: f32, cy: f32, align: Align, s: &str, c: Color) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        let ascent = self
            .font(style)
            .map_or(0.0, |f| unsafe { sdl::TTF_FontAscent(f) } as f32);
        let cap = style.file().1 as f32 * 0.705;
        self.with_text(style, s, |t| {
            let x = match align {
                Align::Left => x,
                Align::Center => x - t.w / 2.0,
                Align::Right => x - t.w,
            };
            let y = cy - ascent + cap / 2.0;
            self.copy(t, None, rect(x.round(), y.round(), t.w, t.h), c);
            t.w
        })
        .unwrap_or(0.0)
    }

    /// Text on a moving picture: a soft halo of its own shape keeps it readable on bright clips.
    pub fn text_over(&self, style: Style, x: f32, cy: f32, align: Align, s: &str, c: Color) {
        for (radius, alpha) in [(2.0, 0.05), (5.0, 0.035), (9.0, 0.02)] {
            for step in 0..12 {
                let (dy, dx) = (step as f32 * std::f32::consts::TAU / 12.0).sin_cos();
                let shade = BLACK.a(alpha * c.3);
                self.text(
                    style,
                    x + dx * radius,
                    cy + 1.0 + dy * radius,
                    align,
                    s,
                    shade,
                );
            }
        }
        self.text(style, x, cy, align, s, c);
    }

    pub fn text_width(&self, style: Style, s: &str) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        self.with_text(style, s, |t| t.w).unwrap_or(0.0)
    }

    /// Like `text`, cut with an ellipsis at `max` pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn text_fit(
        &self,
        style: Style,
        x: f32,
        cy: f32,
        align: Align,
        max: f32,
        s: &str,
        c: Color,
    ) {
        if self.text_width(style, s) <= max {
            self.text(style, x, cy, align, s, c);
            return;
        }
        let mut cut: Vec<char> = s.chars().collect();
        while cut.len() > 1 {
            cut.pop();
            let t = format!("{}…", cut.iter().collect::<String>().trim_end());
            if self.text_width(style, &t) <= max {
                self.text(style, x, cy, align, &t, c);
                return;
            }
        }
    }

    /// Word-wrapped, centred paragraph starting at `top`.
    #[allow(clippy::too_many_arguments)]
    pub fn paragraph(
        &self,
        style: Style,
        x: f32,
        top: f32,
        width: f32,
        leading: f32,
        s: &str,
        c: Color,
    ) {
        let mut line = String::new();
        let mut cy = top + leading / 2.0;
        for word in s.split_whitespace() {
            let longer = if line.is_empty() {
                word.into()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && self.text_width(style, &longer) > width {
                self.text(style, x, cy, Align::Center, &line, c);
                cy += leading;
                line = word.into();
            } else {
                line = longer;
            }
        }
        self.text(style, x, cy, Align::Center, &line, c);
    }

    fn font(&self, style: Style) -> Option<Ptr> {
        let font = *self.fonts.borrow_mut().entry(style).or_insert_with(|| {
            let (name, px) = style.file();
            // A locally supplied typeface wins over the bundled open one.
            ["fonts/local", "fonts/open", "fonts"]
                .iter()
                .filter_map(|dir| CString::new(format!("{}/{dir}/{name}.ttf", self.base)).ok())
                .map(|path| unsafe { sdl::TTF_OpenFont(path.as_ptr(), px) })
                .find(|f| !f.is_null())
                .inspect(|f| unsafe { sdl::TTF_SetFontHinting(*f, 3) }) // none: Apple-like shapes
                .unwrap_or(std::ptr::null_mut())
        });
        (!font.is_null()).then_some(font)
    }

    fn with_text<T>(&self, style: Style, s: &str, f: impl FnOnce(&Tex) -> T) -> Option<T> {
        let key = (style, s.to_owned());
        if !self.texts.borrow().contains_key(&key) {
            let text = CString::new(s).ok()?;
            let white = sdl::Rgba8 {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            };
            let tex = unsafe {
                let raw = sdl::TTF_RenderUTF8_Blended(self.font(style)?, text.as_ptr(), white);
                if raw.is_null() {
                    return None;
                }
                let s = sdl::SDL_ConvertSurfaceFormat(raw, sdl::RGBA32, 0);
                sdl::SDL_FreeSurface(raw);
                let image = Image::take(s)?;
                self.upload(&match style {
                    Style::Icon(_) => image.centred(),
                    _ => image,
                })
            };
            self.texts.borrow_mut().insert(key.clone(), (tex, 0));
        }
        let mut texts = self.texts.borrow_mut();
        let (tex, used) = texts.get_mut(&key)?;
        *used = self.frame.get();
        Some(f(tex))
    }

    fn copy(&self, t: &Tex, src: Option<IRect>, dst: Rect, c: Color) {
        unsafe {
            sdl::SDL_SetTextureColorMod(t.ptr, to_u8(c.0), to_u8(c.1), to_u8(c.2));
            sdl::SDL_SetTextureAlphaMod(t.ptr, to_u8(c.3 * self.alpha.get()));
            let src = src.as_ref().map_or(std::ptr::null(), |s| s as *const IRect);
            sdl::SDL_RenderCopyF(self.r, t.ptr, src, &dst);
        }
    }

    fn nine(&self, shape: Shape, r: Rect, radius: f32, c: Color, blend: u32) {
        if c.3 * self.alpha.get() < 0.002 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let radius = radius.min(r.w / 2.0).min(r.h / 2.0).round().max(1.0);
        // The texture reaches `margin` beyond the shape: one pixel for antialiasing, or the blur.
        let margin = if let Shape::Shadow(b) = shape {
            b as f32
        } else {
            1.0
        };
        let mut shapes = self.shapes.borrow_mut();
        let tex = shapes
            .entry((shape, radius as u32))
            .or_insert_with(|| bake_shape(self.r, shape, radius, margin));
        unsafe { sdl::SDL_SetTextureBlendMode(tex.ptr, blend) };
        let corner = (tex.w - 2.0) / 2.0;
        let outer = r.grow(margin);
        let (cw, ch) = (corner.min(outer.w / 2.0), corner.min(outer.h / 2.0));
        let (ci, n) = (corner as i32, tex.w as i32);
        let xs = [
            (0, ci, outer.x, cw),
            (ci, 2, outer.x + cw, outer.w - 2.0 * cw),
            (n - ci, ci, outer.right() - cw, cw),
        ];
        let ys = [
            (0, ci, outer.y, ch),
            (ci, 2, outer.y + ch, outer.h - 2.0 * ch),
            (n - ci, ci, outer.y + outer.h - ch, ch),
        ];
        for (sy, sh, dy, dh) in ys {
            for (sx, sw, dx, dw) in xs {
                if dw > 0.0 && dh > 0.0 {
                    self.copy(
                        tex,
                        Some(IRect {
                            x: sx,
                            y: sy,
                            w: sw,
                            h: sh,
                        }),
                        rect(dx, dy, dw, dh),
                        c,
                    );
                }
            }
        }
    }
}

fn bake_shape(r: Ptr, shape: Shape, radius: f32, margin: f32) -> Tex {
    // A shadow blurs inwards as well, so its corner must reach past both the radius and the blur.
    let inner = if matches!(shape, Shape::Shadow(_)) {
        radius.max(margin)
    } else {
        radius
    };
    let half = inner + 1.0;
    let size = 2.0 * (half + margin);
    bake(r, size as i32, size as i32, |x, y| {
        let (dx, dy) = (x - size / 2.0, y - size / 2.0);
        let d = round_distance(dx, dy, half, half, radius);
        match shape {
            Shape::Fill => (0.5 - d).clamp(0.0, 1.0),
            Shape::Continuous => {
                (0.5 - continuous_distance(dx, dy, half, half, radius)).clamp(0.0, 1.0)
            }
            Shape::Rim => {
                let line = (0.5 - d).clamp(0.0, 1.0) * (d + 2.0).clamp(0.0, 1.0);
                line * (0.55 - 0.45 * dy / half).clamp(0.0, 1.0)
            }
            Shape::Edge => {
                let d = continuous_distance(dx, dy, half, half, radius);
                let line = (0.5 - d).clamp(0.0, 1.0) * (d + 2.2).clamp(0.0, 1.0);
                // Light from the top left leaves at the bottom right.
                let along = (dx + dy) / (dx.abs() + dy.abs()).max(1.0);
                line * (0.4 + 0.6 * along * along)
            }
            Shape::Lens | Shape::Shine => {
                let d = continuous_distance(dx, dy, half, half, radius);
                let near = (1.0 + d / 22.0).clamp(0.0, 1.0);
                let light = match dy / half {
                    _ if shape == Shape::Lens => 1.0,
                    up if up < 0.0 => -up,
                    down => 0.45 * down,
                };
                (0.5 - d).clamp(0.0, 1.0) * near.powi(3) * light
            }
            Shape::Shadow(_) => {
                let t = smooth(((margin - d) / (2.0 * margin)).clamp(0.0, 1.0));
                t * t
            }
        }
    })
}

/// White texture whose alpha is `f` sampled at pixel centres.
fn bake(r: Ptr, w: i32, h: i32, f: impl Fn(f32, f32) -> f32) -> Tex {
    let mut px = vec![255u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            px[((y * w + x) * 4 + 3) as usize] = to_u8(f(x as f32 + 0.5, y as f32 + 0.5));
        }
    }
    upload(r, &Image { w, h, px })
}

fn upload(r: Ptr, img: &Image) -> Tex {
    unsafe {
        let ptr = sdl::SDL_CreateTexture(r, sdl::RGBA32, sdl::ACCESS_STATIC, img.w, img.h);
        sdl::SDL_UpdateTexture(ptr, std::ptr::null(), img.px.as_ptr().cast(), img.w * 4);
        sdl::SDL_SetTextureBlendMode(ptr, sdl::BLEND);
        Tex {
            ptr,
            w: img.w as f32,
            h: img.h as f32,
        }
    }
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Ease in and out (smoothstep).
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A critically damped spring: Apple's default motion. It starts from wherever it is, keeps its
/// velocity when the target changes, and never overshoots.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    pub x: f32,
    v: f32,
    pub to: f32,
}

impl Spring {
    pub fn at(x: f32) -> Self {
        Spring { x, v: 0.0, to: x }
    }

    /// Advance by `dt` seconds; `response` is Apple's spring response in seconds. True while moving.
    pub fn step(&mut self, dt: f32, response: f32) -> bool {
        let w = std::f32::consts::TAU / response;
        let (d, e) = (self.x - self.to, (-w * dt).exp());
        let k = self.v + w * d;
        self.x = self.to + (d + k * dt) * e;
        self.v = (self.v - w * k * dt) * e;
        if (self.x - self.to).abs() < 0.0008 && self.v.abs() < 0.01 {
            *self = Spring::at(self.to);
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws tiles of real icons to look at: raw RGBA in, raw RGBA out, `<name>.<width>.<tint>`.
    #[test]
    #[ignore = "a tool for looking at tiles, see docs/building.md"]
    fn tile_sheet() {
        let dir = std::env::var("TILE_SHEET").unwrap();
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let (path, name) = (f.path(), f.file_name().into_string().unwrap());
            let Some(name) = name.strip_suffix(".in") else {
                continue;
            };
            let mut parts = name.rsplitn(3, '.');
            let tint = u32::from_str_radix(parts.next().unwrap(), 16).unwrap();
            let w: i32 = parts.next().unwrap().parse().unwrap();
            let px = std::fs::read(&path).unwrap();
            let h = px.len() as i32 / 4 / w;
            let tile = Image::tile(Image { w, h, px }, Some(rgb(tint)), 572, 322).round(48.0);
            std::fs::write(path.with_extension("out"), &tile.px).unwrap();
        }
    }

    #[test]
    fn spring_settles_without_overshoot() {
        let mut s = Spring {
            x: 0.0,
            v: 0.0,
            to: 1.0,
        };
        let mut last = 0.0;
        for _ in 0..60 {
            s.step(1.0 / 60.0, 0.3);
            assert!(s.x >= last && s.x <= 1.0);
            last = s.x;
        }
        assert_eq!(s.x, 1.0);
    }

    #[test]
    fn rounded_corners_are_cut_and_edges_kept() {
        let img = Image {
            w: 40,
            h: 20,
            px: vec![200; 40 * 20 * 4],
        }
        .round(8.0);
        let alpha = |x: i32, y: i32| img.px[((y * img.w + x) * 4 + 3) as usize];
        assert_eq!((img.w, img.h), (42, 22));
        assert_eq!(alpha(1, 1), 0);
        assert_eq!(alpha(21, 1), 200);
        assert_eq!(alpha(21, 0), 0);
    }

    /// 4x4 icon with one white pixel at (2, 1) on `ground`.
    fn icon(ground: [u8; 4]) -> Image {
        let mut px = ground.repeat(16);
        px[(4 + 2) * 4..(4 + 3) * 4].copy_from_slice(&[255; 4]);
        Image { w: 4, h: 4, px }
    }

    #[test]
    fn icons_stand_in_the_middle() {
        let mut image = icon([0; 4]); // one pixel at (2, 1)
        image.px[(4 + 3) * 4..(4 + 4) * 4].copy_from_slice(&[255; 4]);
        let c = image.centred();
        assert_eq!((c.w, c.h), (4, 3));
        let seen: Vec<usize> = (0..12).filter(|i| c.px[i * 4 + 3] > 0).collect();
        assert_eq!(seen, [5, 6]);
    }

    #[test]
    fn a_tile_shows_the_logo_without_its_margin() {
        let trimmed = icon([0; 4]).trim([0; 4]);
        assert_eq!(
            (trimmed.w, trimmed.h, &trimmed.px[..]),
            (1, 1, &[255; 4][..])
        );
        let tile = Image::tile(icon([0; 4]), Some(rgb(0x102030)), 9, 5);
        assert_eq!(tile.px[..4], [16, 33, 50, 255], "lit from above");
        assert!(tile.px[(2 * 9 + 4) * 4] > 240, "logo in the middle");
    }

    #[test]
    fn an_icon_with_its_own_ground_colours_the_tile() {
        let tile = Image::tile(icon([9, 9, 9, 255]), Some(rgb(0xff0000)), 9, 5);
        assert_eq!(tile.px[..4], [9, 9, 9, 255]);
        let logo = Image::tile(icon([9, 9, 9, 255]), None, 9, 5);
        assert_eq!(logo.px[3], 0, "the logo alone stands on nothing");
    }

    #[test]
    fn the_backdrop_is_dark_and_keeps_the_colour() {
        let of = |colour: [u8; 4]| {
            let px = colour.repeat(192 * 108);
            Image { w: 192, h: 108, px }.backdrop()
        };
        let white = of([255, 255, 255, 255]);
        assert!(white.px.chunks(4).all(|p| p[0] < 70 && p[3] == 255));
        let blue = of([20, 40, 200, 255]);
        assert!(blue.px.chunks(4).all(|p| p[2] > p[0] + 20));
        let row = |y: usize| &blue.px[y * 320 * 4..(y + 1) * 320 * 4];
        let (low, high) = row(5)
            .chunks(4)
            .fold((255, 0), |(l, h), p| (p[2].min(l), p[2].max(h)));
        assert!(high - low <= 2, "one flat colour stays flat");
    }

    #[test]
    fn shrinking_averages() {
        let mut px = vec![0u8; 4 * 4 * 4];
        px[..32].fill(200);
        let img = Image { w: 4, h: 4, px }.shrink(2, 1);
        assert_eq!(img.px, vec![100; 8]);
    }
}
