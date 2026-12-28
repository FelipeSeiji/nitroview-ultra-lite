#![no_std]
#![no_main]
mod adaptive;
mod batch;
use core::ffi::c_void;
use core::{
    arch::{asm, global_asm},
    ffi::CStr,
};
mod files;
mod png;
mod x;
global_asm!(
    ".global _start",
    "_start:",
    "mov rdi,rsp",
    "call start",
    "ud2"
);
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    msg(b"NitroView: erro interno\n");
    exit(1)
}
unsafe fn sys(n: usize, a: usize, b: usize, c: usize) -> isize {
    let r: isize;
    asm!("syscall",inlateout("rax") n=>r,in("rdi") a,in("rsi") b,in("rdx") c,out("rcx") _,out("r11") _,options(nostack));
    r
}
fn exit(code: usize) -> ! {
    unsafe {
        sys(60, code, 0, 0);
        core::hint::unreachable_unchecked()
    }
}
fn send(fd: usize, mut bytes: &[u8]) {
    while !bytes.is_empty() {
        let n = unsafe { sys(1, fd, bytes.as_ptr() as _, bytes.len()) };
        if n <= 0 {
            exit(1)
        }
        bytes = &bytes[n as usize..]
    }
}
fn msg(b: &[u8]) {
    send(2, b)
}
// One short-lived, zero-filled Linux mapping per decode. Drop the rows
// immediately on success or error instead of retaining max-width stack pages.
struct Scratch(*mut u8, usize);
impl Scratch {
    fn new(bytes: usize) -> Option<Self> {
        if bytes == 0 || bytes > 8192 * 16 * 3 {
            return None;
        }
        let address: isize;
        unsafe {
            asm!("syscall",inlateout("rax") 9usize=>address, in("rdi") 0usize,
                in("rsi") bytes,in("rdx") 3usize,in("r10") 0x22usize,in("r8") usize::MAX,
                in("r9")0usize,lateout("rcx")_,lateout("r11")_,options(nostack));
        }
        (address > 0).then(|| Self(address as *mut u8, bytes))
    }
    fn bytes(&mut self) -> &mut [u8] {
        // Exclusive owner; the mapping lives at least as long as this borrow.
        unsafe { core::slice::from_raw_parts_mut(self.0, self.1) }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        unsafe {
            sys(11, self.0 as _, self.1, 0);
        }
    }
}
struct File(usize);
impl Drop for File {
    fn drop(&mut self) {
        unsafe {
            sys(3, self.0, 0, 0);
        }
    }
}
impl File {
    fn open(path: &[u8]) -> Option<Self> {
        if path.last() != Some(&0) {
            return None;
        }
        let n = unsafe { sys(2, path.as_ptr() as _, 0, 0) };
        (n >= 0).then(|| File(n as _))
    }
    fn get(&self, b: &mut [u8]) -> usize {
        unsafe { sys(0, self.0, b.as_mut_ptr() as _, b.len()).max(0) as _ }
    }
    fn exact(&self, mut b: &mut [u8]) -> Option<()> {
        while !b.is_empty() {
            let n = self.get(b);
            if n == 0 {
                return None;
            }
            b = &mut b[n..]
        }
        Some(())
    }
}
impl embedded_io::ErrorType for File {
    type Error = core::convert::Infallible;
}
impl embedded_io::Read for File {
    fn read(&mut self, b: &mut [u8]) -> Result<usize, Self::Error> {
        Ok(self.get(b))
    }
}
#[no_mangle]
unsafe extern "C" fn memcpy(p: *mut c_void, q: *const c_void, n: usize) -> *mut c_void {
    asm!("rep movsb",inout("rdi") p=>_,inout("rsi") q=>_,inout("rcx") n=>_,options(nostack));
    p
}
#[no_mangle]
unsafe extern "C" fn memset(p: *mut c_void, v: i32, n: usize) -> *mut c_void {
    asm!("rep stosb",inout("rdi") p=>_,in("al") v as u8,inout("rcx") n=>_,options(nostack));
    p
}
#[no_mangle]
unsafe extern "C" fn memmove(p: *mut c_void, q: *const c_void, n: usize) -> *mut c_void {
    if n != 0 && p as usize > q as usize {
        asm!("std","rep movsb","cld",inout("rdi") p.cast::<u8>().add(n-1)=>_,inout("rsi") q.cast::<u8>().add(n-1)=>_,inout("rcx") n=>_,options(nostack));
        p
    } else {
        memcpy(p, q, n)
    }
}
#[no_mangle]
unsafe extern "C" fn bcmp(p: *const c_void, q: *const c_void, n: usize) -> i32 {
    for i in 0..n {
        let d = p.cast::<u8>().add(i).read_volatile() as i32
            - q.cast::<u8>().add(i).read_volatile() as i32;
        if d != 0 {
            return d;
        }
    }
    0
}
#[no_mangle]
unsafe extern "C" fn memcmp(p: *const c_void, q: *const c_void, n: usize) -> i32 {
    bcmp(p, q, n)
}
#[derive(Default)]
struct View {
    rot: i32,
    zoom: f64,
    dx: i32,
    dy: i32,
    scale: f64,
    iw: i32,
    ih: i32,
    w: i32,
    h: i32,
    l: i32,
    t: i32,
}
impl View {
    fn layout(&mut self, x: &mut x::X, a: i32, b: i32) -> Option<()> {
        if !(1..=8192).contains(&a) || !(1..=65000).contains(&b) {
            return None;
        }
        self.iw = a;
        self.ih = b;
        let (a, b) = if self.rot % 2 == 0 { (a, b) } else { (b, a) };
        self.scale = if self.zoom > 0. {
            self.zoom
        } else {
            1f64.min(x.w as f64 / a as f64).min(x.h as f64 / b as f64)
        };
        self.w = ((a as f64 * self.scale + 0.5) as i32).max(1);
        self.h = ((b as f64 * self.scale + 0.5) as i32).max(1);
        fn pos(v: i32, d: i32, o: &mut i32) -> i32 {
            let e = (d - v).max(0);
            *o = (*o).clamp(-(e + 1) / 2, e / 2);
            (v - d) / 2 + *o
        }
        self.l = pos(x.w, self.w, &mut self.dx);
        self.t = pos(x.h, self.h, &mut self.dy);
        x.clear();
        Some(())
    }
    fn line(&self, x: &mut x::X, mut i: i32, p: &[u8], step: usize) {
        let vertical = self.rot % 2 != 0;
        let (u, v, a, b, m, n) = if vertical {
            (self.t, self.l, self.h, self.w, x.h, x.w)
        } else {
            (self.l, self.t, self.w, self.h, x.w, x.h)
        };
        if self.rot == 1 || self.rot == 2 {
            i = self.ih - 1 - i
        }
        let edge = |k: i32| (v + (k as i64 * b as i64 / self.ih as i64) as i32).clamp(0, n);
        let l = u.max(0);
        let r = (u + a).min(m);
        for y in edge(i)..edge(i + 1) {
            let out = if vertical {
                x.line(y, l, r - l, true)
            } else {
                x.line(l, y, r - l, false)
            };
            for (j, q) in out.chunks_exact_mut(4).enumerate() {
                let mut k =
                    ((2 * (l + j as i32 - u) + 1) as i64 * self.iw as i64 / (2 * a) as i64) as i32;
                if self.rot >= 2 {
                    k = self.iw - 1 - k
                }
                let src = &p[k as usize * step..];
                let alpha = if step == 4 { src[3] as u32 } else { 255 };
                for c in 0..3 {
                    q[c] = ((src[2 - c] as u32 * alpha + 22 * (255 - alpha) + 127) / 255) as u8
                }
                q[3] = 0
            }
        }
    }
}
#[inline(never)]
fn jpeg(f: File, x: &mut x::X, v: &mut View) -> Option<()> {
    use tjpgd_rs::*;
    let mut pool = [0u8; 16384];
    let mut d = JpegDecoder::new(&mut pool[..], f).ok()?;
    v.layout(x, d.width() as _, d.height() as _)?;
    let scale = if v.scale <= 0.125 {
        Scale::Eighth
    } else if v.scale <= 0.25 {
        Scale::Quarter
    } else if v.scale <= 0.5 {
        Scale::Half
    } else {
        Scale::None
    };
    v.iw >>= scale.shift();
    v.ih >>= scale.shift();
    if v.ih == 0 || v.iw == 0 {
        return None;
    }
    let stride = v.iw as usize * 3;
    let mut storage = Scratch::new(stride * 16)?;
    let stripe = storage.bytes();
    d.decode(scale, PixelFormat::RGB888, &mut |data: &[u8], r: &Rect| {
        let width = (r.right - r.left + 1) as usize * 3;
        for (k, row) in data.chunks_exact(width).enumerate() {
            let a = k * stride + 3 * r.left as usize;
            stripe[a..a + width].copy_from_slice(row)
        }
        if r.right as i32 + 1 == v.iw {
            for j in r.top..=r.bottom {
                v.line(x, j as i32, &stripe[(j - r.top) as usize * stride..], 3)
            }
        }
        true
    })
    .ok()
}
#[inline(never)]
fn raster(f: File, x: &mut x::X, v: &mut View) -> Option<()> {
    let mut h = [0u8; 12];
    f.exact(&mut h)?;
    if &h[..4] != b"NVR1" {
        return None;
    }
    let w = i32::from_le_bytes(h[4..8].try_into().ok()?);
    let height = i32::from_le_bytes(h[8..].try_into().ok()?);
    v.layout(x, w, height)?;
    let mut row = Scratch::new(v.iw as usize * 4)?;
    let line = &mut row.bytes()[..w as usize * 4];
    for y in 0..height {
        f.exact(line)?;
        v.line(x, y, line, 4);
    }
    Some(())
}
fn draw(path: &[u8], x: &mut x::X, v: &mut View) -> Option<()> {
    let f = File::open(path)?;
    let mut sig = [0; 2];
    f.exact(&mut sig)?;
    unsafe {
        sys(8, f.0, 0, 0);
    }
    match sig {
        [255, 216] => jpeg(f, x, v)?,
        [137, 80] => png::decode(f, x, v)?,
        [78, 86] => raster(f, x, v)?,
        _ => return None,
    }
    use core::fmt::Write;
    struct Title([u8; 512], usize);
    impl Write for Title {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let n = s.len().min(512 - self.1);
            self.0[self.1..self.1 + n].copy_from_slice(&s.as_bytes()[..n]);
            self.1 += n;
            Ok(())
        }
    }
    let mut t = Title([0; 512], 0);
    let name = path[..path.len() - 1].rsplit(|&b| b == 47).next()?;
    let _ = write!(
        t,
        "NitroView Ultra Lite {} {}%",
        core::str::from_utf8(name).unwrap_or("?"),
        (v.scale * 100. + 0.5) as i32
    );
    x.title(&t.0[..t.1]);
    Some(())
}
#[no_mangle]
unsafe extern "C" fn start(stack: *const usize) -> ! {
    let argc = *stack;
    let args = stack.add(1) as *const *const i8;
    let arg = |i: usize| CStr::from_ptr(*args.add(i)).to_bytes_with_nul();
    let env = |key: &[u8]| {
        let mut i = argc + 1;
        while !(*args.add(i)).is_null() {
            if let Some(val) = arg(i).strip_prefix(key) {
                return val;
            }
            i += 1
        }
        &[][..]
    };
    // Run the converter only for formats the native decoder cannot read.
    // The helper returns converted PNGs via inherited file descriptors.
    let needs_helper = argc < 2
        || (env(b"NITROVIEW_DECODED=") != b"1\0"
            && (1..argc).any(|i| {
                let path = arg(i);
                if path == b"--help\0" || path.starts_with(b"/proc/self/fd/") {
                    return false;
                }
                let Some(f) = File::open(path) else {
                    return false;
                };
                let mut header = [0u8; 4096];
                let n = f.get(&mut header);
                let h = &header[..n];
                if h.starts_with(b"\x89PNG") {
                    return h.get(28) != Some(&0);
                }
                if h.starts_with(b"\xff\xd8") {
                    return h.windows(2).any(|b| b == [255, 194]);
                }
                true
            }));
    if needs_helper {
        let home = env(b"HOME=");
        for suffix in [
            b"/.local/bin/nitroview-codecs\0".as_slice(),
            b"/.local/bin/nitroview-plus\0",
        ] {
            let mut path = [0u8; 4096];
            if home.len() > 1 && home.len() + suffix.len() < path.len() {
                let n = home.len() - 1;
                path[..n].copy_from_slice(&home[..n]);
                path[n..n + suffix.len()].copy_from_slice(suffix);
                sys(59, path.as_ptr() as _, args as _, args.add(argc + 1) as _);
            }
        }
    }
    // Linux x86-64: cap this process’s address space at 1020 KiB.
    let limit = [1020usize * 1024; 2];
    if sys(160, 9, limit.as_ptr() as _, 0) != 0 {
        exit(1)
    }
    if argc < 2 || arg(1) == b"--help\0" {
        msg(b"nitroview FOTO... | n/p +/- 0 1 r setas q\n");
        exit(0)
    }
    let mut files = files::Files::new();
    for i in 1..argc {
        if !files.append(arg(i)) {
            msg(b"Limite de arquivos atingido\n");
            break;
        }
    }
    if files.len == 0 {
        msg(b"Nenhuma imagem\n");
        exit(1)
    }
    let argc = files.len + 1;
    let arg = |i: usize| files.path(i - 1);
    let Some(mut x) = x::X::connect(&env) else {
        msg(b"X11 indisponivel\n");
        exit(1)
    };
    let mut v = View::default();
    let mut i = 1;
    let mut dir = 1;
    let mut redraw = false;
    loop {
        if redraw {
            let mut fails = 0;
            while draw(arg(i), &mut x, &mut v).is_none() {
                msg(b"Falha ao abrir ");
                msg(arg(i));
                msg(b"\n");
                fails += 1;
                if fails >= argc - 1 {
                    exit(1)
                }
                i = 1 + (i - 1 + dir) % (argc - 1);
                v = View::default()
            }
        }
        redraw = true;
        match x.event() {
            0 => (),
            113 | 65307 => exit(0),
            k @ (110 | 32 | 112 | 65288) => {
                dir = if k == 112 || k == 65288 { argc - 2 } else { 1 };
                i = 1 + (i - 1 + dir) % (argc - 1);
                v = View::default()
            }
            114 => {
                v = View {
                    rot: (v.rot + 1) % 4,
                    ..View::default()
                }
            }
            k @ (48 | 49) => {
                v = View {
                    zoom: (k - 48) as f64,
                    rot: v.rot,
                    ..View::default()
                }
            }
            k @ (43 | 61 | 45 | 65451 | 65453) => {
                let f = if k == 45 || k == 65453 { 0.8 } else { 1.25 };
                v.zoom = (v.scale * f).clamp(0.0001, 32.);
                v.dx = (v.dx as f64 * f) as i32;
                v.dy = (v.dy as f64 * f) as i32
            }
            key @ 65361..=65364 => {
                // Do not decode the image again if the viewport cannot move.
                let (offset, extent) = if key == 65361 || key == 65363 {
                    (&mut v.dx, v.w - x.w)
                } else {
                    (&mut v.dy, v.h - x.h)
                };
                let span = extent.max(0);
                let delta = if key <= 65362 { 64 } else { -64 };
                let new = (*offset + delta).clamp(-(span + 1) / 2, span / 2);
                redraw = new != *offset;
                *offset = new;
            }
            _ => redraw = false,
        }
    }
}
#[no_mangle]
unsafe extern "C" fn strlen(p: *const i8) -> usize {
    let mut n = 0;
    while p.add(n).read_volatile() != 0 {
        n += 1
    }
    n
}
