//! The slice of SDL2, SDL_image and SDL_ttf we use. All three are the TV's own system libraries;
//! LG's SDL2 also speaks the webOS Wayland shell and registers the app with the system.

use std::ffi::{c_char, c_int, c_long, c_void};

pub type Ptr = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct IRect {
    pub x: c_int,
    pub y: c_int,
    pub w: c_int,
    pub h: c_int,
}

#[repr(C)]
pub struct Surface {
    pub flags: u32,
    pub format: Ptr,
    pub w: c_int,
    pub h: c_int,
    pub pitch: c_int,
    pub pixels: *mut u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

extern "C" {
    pub fn SDL_Init(flags: u32) -> c_int;
    pub fn SDL_RWFromConstMem(data: *const c_void, size: c_int) -> Ptr;
    pub fn SDL_GetError() -> *const c_char;
    pub fn SDL_GetWindowWMInfo(window: Ptr, info: Ptr) -> c_int;
    pub fn SDL_SetHint(name: *const c_char, value: *const c_char) -> c_int;
    pub fn SDL_GL_SetAttribute(attr: c_int, value: c_int) -> c_int;
    pub fn SDL_CreateWindow(
        title: *const c_char,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        flags: u32,
    ) -> Ptr;
    pub fn SDL_ShowWindow(window: Ptr);
    pub fn SDL_RaiseWindow(window: Ptr);
    pub fn SDL_SetWindowFullscreen(window: Ptr, flags: u32) -> c_int;
    pub fn SDL_CreateRenderer(window: Ptr, index: c_int, flags: u32) -> Ptr;
    pub fn SDL_SetRenderDrawColor(r: Ptr, red: u8, green: u8, blue: u8, alpha: u8) -> c_int;
    pub fn SDL_SetRenderDrawBlendMode(r: Ptr, mode: u32) -> c_int;
    pub fn SDL_SetRenderTarget(r: Ptr, tex: Ptr) -> c_int;
    pub fn SDL_RenderClear(r: Ptr) -> c_int;
    pub fn SDL_RenderFillRectF(r: Ptr, rect: *const Rect) -> c_int;
    pub fn SDL_RenderCopyF(r: Ptr, tex: Ptr, src: *const IRect, dst: *const Rect) -> c_int;
    pub fn SDL_RenderSetClipRect(r: Ptr, rect: *const IRect) -> c_int;
    pub fn SDL_RenderPresent(r: Ptr);
    pub fn SDL_CreateTexture(r: Ptr, format: u32, access: c_int, w: c_int, h: c_int) -> Ptr;
    pub fn SDL_UpdateTexture(t: Ptr, rect: *const IRect, px: *const c_void, pitch: c_int) -> c_int;
    pub fn SDL_SetTextureBlendMode(t: Ptr, mode: u32) -> c_int;
    pub fn SDL_SetTextureAlphaMod(t: Ptr, alpha: u8) -> c_int;
    pub fn SDL_SetTextureColorMod(t: Ptr, r: u8, g: u8, b: u8) -> c_int;
    pub fn SDL_DestroyTexture(t: Ptr);
    pub fn SDL_ComposeCustomBlendMode(
        sc: c_int,
        dc: c_int,
        co: c_int,
        sa: c_int,
        da: c_int,
        ao: c_int,
    ) -> u32;
    pub fn SDL_ConvertSurfaceFormat(s: *mut Surface, format: u32, flags: u32) -> *mut Surface;
    pub fn SDL_FreeSurface(surface: *mut Surface);
    pub fn SDL_WaitEventTimeout(event: Ptr, ms: c_int) -> c_int;
    pub fn SDL_PollEvent(event: Ptr) -> c_int;
    pub fn SDL_PushEvent(event: Ptr) -> c_int;

    pub fn SDL_webOSCursorVisibility(visible: c_int) -> c_int;
    pub fn SDL_webOSCreateExportedWindow(kind: c_int) -> *const c_char;
    pub fn SDL_webOSSetExportedWindow(
        id: *const c_char,
        src: *const IRect,
        dst: *const IRect,
    ) -> c_int;

    pub fn IMG_Init(flags: c_int) -> c_int;
    pub fn IMG_Load(file: *const c_char) -> *mut Surface;
    pub fn IMG_Load_RW(from: Ptr, close: c_int) -> *mut Surface;

    pub fn TTF_Init() -> c_int;
    pub fn TTF_OpenFont(file: *const c_char, px: c_int) -> Ptr;
    pub fn TTF_SetFontHinting(font: Ptr, hinting: c_int);
    pub fn TTF_FontAscent(font: Ptr) -> c_int;
    pub fn TTF_RenderUTF8_Blended(font: Ptr, text: *const c_char, fg: Rgba8) -> *mut Surface;

    // libc: SAM's polite kill must not end the home screen, or the daemon would relaunch it in a loop.
    pub fn signal(signum: c_int, handler: usize) -> usize;
    pub fn time(t: *mut c_long) -> c_long;
    pub fn localtime_r(t: *const c_long, out: *mut Tm) -> *mut Tm;
}

#[repr(C)]
pub struct Tm {
    pub sec: c_int,
    pub min: c_int,
    pub hour: c_int,
    pub date: [c_int; 6],
    pub gmtoff: c_long,
    pub zone: *const c_char,
}

pub const INIT_VIDEO: u32 = 0x20;
pub const WINDOW_FULLSCREEN_OPENGL: u32 = 0x3;
pub const WINDOW_OPENGL: u32 = 0x2;
pub const RENDERER_ACCELERATED_VSYNC: u32 = 0x2 | 0x4;
pub const GL_ALPHA_SIZE: c_int = 3;
pub const BLEND: u32 = 1;
/// `R, G, B, A` byte order on the TV's little-endian CPU.
pub const RGBA32: u32 = 0x1676_2004;
pub const ACCESS_STATIC: c_int = 0;
pub const ACCESS_TARGET: c_int = 2;

pub fn error() -> String {
    unsafe { std::ffi::CStr::from_ptr(SDL_GetError()) }
        .to_string_lossy()
        .into_owned()
}
