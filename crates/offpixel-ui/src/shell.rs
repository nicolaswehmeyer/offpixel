//! What SDL does not offer: a small window that floats above other apps and leaves them the remote. webOS wants it to be told
//! before the first picture, through its own extension of Wayland.
//!
//! The libraries are part of webOS and looked up while running, so nothing has to be linked and other systems simply do
//! without. The numbers of the requests differ between versions of webOS and are looked up by name.

use crate::sdl::{self, Ptr};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr::null_mut;

#[repr(C)]
struct Interface {
    name: *const c_char,
    version: c_int,
    method_count: c_int,
    methods: *const Message,
    event_count: c_int,
    events: *const Message,
}

#[repr(C)]
struct Message {
    name: *const c_char,
    signature: *const c_char,
    types: *const Ptr,
}

/// `union wl_argument`
#[repr(C)]
#[derive(Clone, Copy)]
union Arg {
    u: u32,
    s: *const c_char,
    o: Ptr,
}

/// `SDL_SysWMinfo` with its Wayland part.
#[repr(C)]
struct WmInfo {
    version: [u8; 4],
    subsystem: c_int,
    display: Ptr,
    surface: Ptr,
    rest: [usize; 16],
}
const WAYLAND: c_int = 6;

extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> Ptr;
    fn dlsym(library: Ptr, name: *const c_char) -> Ptr;
}
const RTLD_NOW: c_int = 2;

type New = unsafe extern "C" fn(Ptr, u32, *mut Arg, *const Interface) -> Ptr;
type NewVersioned = unsafe extern "C" fn(Ptr, u32, *mut Arg, *const Interface, u32) -> Ptr;
type Marshal = unsafe extern "C" fn(Ptr, u32, *mut Arg);
type Listen = unsafe extern "C" fn(Ptr, *const [*const c_void; 2], Ptr) -> c_int;
type OfDisplay = unsafe extern "C" fn(Ptr) -> c_int;
type Destroy = unsafe extern "C" fn(Ptr);

/// A function or a table of a library, as `T`.
unsafe fn find<T: Copy>(library: Ptr, name: &CStr) -> Option<T> {
    const { assert!(size_of::<T>() == size_of::<Ptr>()) };
    let at = dlsym(library, name.as_ptr());
    (!at.is_null()).then(|| std::mem::transmute_copy(&at))
}

unsafe fn library(name: &CStr) -> Option<Ptr> {
    let l = dlopen(name.as_ptr(), RTLD_NOW);
    (!l.is_null()).then_some(l)
}

unsafe fn request(interface: *const Interface, name: &CStr) -> Option<u32> {
    (0..(*interface).method_count)
        .find(|i| CStr::from_ptr((*(*interface).methods.add(*i as usize)).name) == name)
        .map(|i| i as u32)
}

/// Our window as the compositor sees it.
pub struct Shell {
    display: Ptr,
    surface: Ptr,
    set_property: u32,
    marshal: Marshal,
    flush: OfDisplay,
}

struct Registry {
    shell: Ptr,
    interface: *const Interface,
    bind: NewVersioned,
}

unsafe extern "C" fn appeared(
    data: Ptr,
    registry: Ptr,
    name: u32,
    interface: *const c_char,
    _version: u32,
) {
    if CStr::from_ptr(interface) != c"wl_webos_shell" {
        return;
    }
    let found = &mut *data.cast::<Registry>();
    let mut args = [
        Arg { u: name },
        Arg {
            s: (*found.interface).name,
        },
        Arg { u: 1 },
        Arg { o: null_mut() },
    ];
    found.shell = (found.bind)(registry, 0, args.as_mut_ptr(), found.interface, 1);
}

unsafe extern "C" fn went(_data: Ptr, _registry: Ptr, _name: u32) {}

impl Shell {
    pub fn of(window: Ptr) -> Option<Shell> {
        unsafe {
            let mut info = WmInfo {
                version: [2, 0, 9, 0],
                subsystem: 0,
                display: null_mut(),
                surface: null_mut(),
                rest: [0; 16],
            };
            let known = sdl::SDL_GetWindowWMInfo(window, (&raw mut info).cast());
            if known == 0 || info.subsystem != WAYLAND {
                return None;
            }
            let wayland = library(c"libwayland-client.so.0")?;
            let webos = library(c"libwayland-webos-client.so.1")?;
            let new: New = find(wayland, c"wl_proxy_marshal_array_constructor")?;
            let bind = find(wayland, c"wl_proxy_marshal_array_constructor_versioned")?;
            let listen: Listen = find(wayland, c"wl_proxy_add_listener")?;
            let roundtrip: OfDisplay = find(wayland, c"wl_display_roundtrip")?;
            let destroy: Destroy = find(wayland, c"wl_proxy_destroy")?;
            let registry: *const Interface = find(wayland, c"wl_registry_interface")?;
            let shell: *const Interface = find(webos, c"wl_webos_shell_interface")?;
            let ours: *const Interface = find(webos, c"wl_webos_shell_surface_interface")?;

            let mut found = Registry {
                shell: null_mut(),
                interface: shell,
                bind,
            };
            let mut args = [Arg { o: null_mut() }];
            let registry = new(info.display, 1, args.as_mut_ptr(), registry);
            let table = [appeared as *const c_void, went as *const c_void];
            listen(registry, &table, (&raw mut found).cast());
            roundtrip(info.display);
            // `table` and `found` live only here, so nobody may call back any more.
            destroy(registry);
            if found.shell.is_null() {
                return None;
            }
            let get = request(shell, c"get_shell_surface")?;
            let mut args = [Arg { o: null_mut() }, Arg { o: info.surface }];
            Some(Shell {
                display: info.display,
                surface: new(found.shell, get, args.as_mut_ptr(), ours),
                set_property: request(ours, c"set_property")?,
                marshal: find(wayland, c"wl_proxy_marshal_array")?,
                flush: find(wayland, c"wl_display_flush")?,
            })
        }
    }

    fn set(&self, name: &CStr, value: &str) {
        let Ok(value) = CString::new(value) else {
            return;
        };
        let mut args = [Arg { s: name.as_ptr() }, Arg { s: value.as_ptr() }];
        unsafe {
            (self.marshal)(self.surface, self.set_property, args.as_mut_ptr());
            (self.flush)(self.display);
        }
    }

    /// Lets the window float at this place, without taking the keys from the app below.
    pub fn float(&self, x: i32, y: i32, w: i32, h: i32) {
        self.set(c"_WEBOS_WINDOW_TYPE", "_WEBOS_WINDOW_TYPE_FLOATING");
        self.set(c"needFocus", "false");
        // Without an id webOS ignores the place.
        let place = format!(
            r#"[{{"x":{x},"y":{y},"w":{w},"h":{h},"id":"voice","punchX":0,"punchY":0,"punchW":0,"punchH":0}}]"#
        );
        self.set(c"windowPosition", &place);
    }
}

/// Tells the app manager that we are here. SDL would do it too, but then as an app that wants the whole screen.
pub fn register(app: &str) {
    #[repr(C)]
    struct Context {
        callback: unsafe extern "C" fn(Ptr, Ptr, Ptr) -> bool,
        data: Ptr,
        unknown: Ptr,
        many: c_int,
        public: c_int,
        token: usize,
    }
    unsafe extern "C" fn ignore(_: Ptr, _: Ptr, _: Ptr) -> bool {
        true
    }
    type Call = unsafe extern "C" fn(*const c_char, *const c_char, *mut Context) -> c_int;
    let Ok(payload) = CString::new(format!("{{\"id\":\"{app}\"}}")) else {
        return;
    };
    unsafe {
        let call = library(c"libhelpers.so.2").and_then(|l| find::<Call>(l, c"HLunaServiceCall"));
        let Some(call) = call else { return };
        // Answers may come for as long as we live.
        let context = Box::leak(Box::new(Context {
            callback: ignore,
            data: null_mut(),
            unknown: null_mut(),
            many: 1,
            public: 1,
            token: 0,
        }));
        let uri = c"luna://com.webos.applicationManager/registerNativeApp";
        call(uri.as_ptr(), payload.as_ptr(), context);
    }
}
