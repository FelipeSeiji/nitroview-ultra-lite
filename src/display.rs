// Direct linkage avoids resolving the entire Xlib API at startup.
use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong};
use x11_dl::xlib::{Atom, Display, Visual, Window, XEvent, XKeyEvent};
#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    pub fn XOpenDisplay(name: *const c_char) -> *mut Display;
    pub fn XCloseDisplay(d: *mut Display) -> c_int;
    pub fn XDefaultScreen(d: *mut Display) -> c_int;
    pub fn XDefaultVisual(d: *mut Display, s: c_int) -> *mut Visual;
    pub fn XDefaultColormap(d: *mut Display, s: c_int) -> c_ulong;
    pub fn XRootWindow(d: *mut Display, s: c_int) -> Window;
    pub fn XCreateSimpleWindow(
        d: *mut Display,
        parent: Window,
        x: c_int,
        y: c_int,
        width: c_uint,
        height: c_uint,
        border: c_uint,
        edge: c_ulong,
        bg: c_ulong,
    ) -> Window;
    pub fn XInternAtom(d: *mut Display, name: *const c_char, only: c_int) -> Atom;
    pub fn XSetWMProtocols(d: *mut Display, w: Window, atoms: *mut Atom, n: c_int) -> c_int;
    pub fn XSelectInput(d: *mut Display, w: Window, mask: c_long) -> c_int;
    pub fn XMapWindow(d: *mut Display, w: Window) -> c_int;
    pub fn XPending(d: *mut Display) -> c_int;
    pub fn XStoreName(d: *mut Display, w: Window, name: *const c_char) -> c_int;
    pub fn XClearWindow(d: *mut Display, w: Window) -> c_int;
    pub fn XNextEvent(d: *mut Display, event: *mut XEvent) -> c_int;
    pub fn XPeekEvent(d: *mut Display, event: *mut XEvent) -> c_int;
    pub fn XLookupKeysym(event: *mut XKeyEvent, index: c_int) -> c_ulong;
}
