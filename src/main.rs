mod display;
use display::*;
use std::{
    env,
    ffi::{c_char, c_ulong, c_void, CString},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};
use x11_dl::{keysym::*, xlib::*};

#[link(name = "libImlib2.so.1", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn preview(
        path: *const c_char,
        w: i32,
        h: i32,
        original: *mut i32,
        crop: *const i32,
    ) -> *mut c_void;
    fn imlib_context_set_display(d: *mut Display);
    fn imlib_context_set_visual(v: *mut Visual);
    fn imlib_context_set_colormap(c: c_ulong);
    fn imlib_context_set_drawable(w: c_ulong);
    fn imlib_context_set_image(i: *mut c_void);
    fn imlib_load_image_immediately_without_cache(p: *const c_char) -> *mut c_void;
    fn imlib_free_image_and_decache();
    #[cfg(target_env = "gnu")]
    fn malloc_trim(pad: usize) -> i32;
    fn imlib_image_get_width() -> i32;
    fn imlib_image_get_height() -> i32;
    fn imlib_image_orientate(n: i32);
    fn imlib_render_image_on_drawable_at_size(x: i32, y: i32, w: i32, h: i32);
}

struct Tile {
    step: i32,
    image: *mut c_void,
    rect: [i32; 4],
    base: *mut c_void,
}
impl Tile {
    unsafe fn clear(slot: &mut Option<Self>) {
        if let Some(old) = slot.take() {
            imlib_context_set_image(old.image);
            imlib_free_image_and_decache();
            imlib_context_set_image(old.base);
            // glibc can retain a large freed crop in the heap after zooming.
            #[cfg(target_env = "gnu")]
            malloc_trim(0);
        }
    }
}
// Transform a rectangle in rotated display coordinates back to file coordinates.
fn source_rect([x, y, w, h]: [i32; 4], (a, b): (i32, i32), turns: i32) -> [i32; 4] {
    match turns {
        1 => [y, a - x - w, h, w],
        2 => [a - x - w, b - y - h, w, h],
        3 => [b - y - h, x, h, w],
        _ => [x, y, w, h],
    }
}

#[derive(Default)]
struct View {
    zoom: Option<f64>,
    dx: i32,
    dy: i32,
}
impl View {
    fn scale(&self, (w, h): (i32, i32), (a, b): (i32, i32)) -> f64 {
        self.zoom
            .unwrap_or((w as f64 / a as f64).min(h as f64 / b as f64).min(1.))
    }
    fn axis(size: i32, image: i32, offset: &mut i32) -> i32 {
        let excess = (image - size).max(0);
        *offset = (*offset).clamp(-(excess + 1) / 2, excess / 2);
        (size - image) / 2 + *offset
    }
}

fn main() {
    let mut files = Vec::new();
    for arg in env::args_os().skip(1) {
        if arg == "--help" || arg == "-h" {
            println!("nitroview ARQUIVO... ou PASTA\nn/p avançar/voltar | +/- zoom | 0 ajustar | 1 original | setas mover | r girar | q sair");
            return;
        }
        let path = PathBuf::from(arg);
        if path.is_dir() {
            let start = files.len();
            match path.read_dir() {
                Ok(entries) => {
                    for e in entries.flatten() {
                        let p = e.path();
                        if p.extension().is_some_and(|ext| {
                            [
                                "png", "jpg", "jpeg", "webp", "bmp", "gif", "avif", "tif", "tiff",
                                "ppm", "jxl", "heif", "heic", "svg", "ico",
                            ]
                            .iter()
                            .any(|s| ext.eq_ignore_ascii_case(s))
                        }) && e
                            .file_type()
                            .is_ok_and(|t| t.is_file() || (t.is_symlink() && p.is_file()))
                        {
                            files.push(p)
                        }
                    }
                }
                Err(e) => eprintln!("{}: {e}", path.display()),
            }
            files[start..].sort_unstable()
        } else {
            files.push(path)
        }
    }
    if env::args_os().len() == 1 {
        use std::os::unix::ffi::OsStringExt;
        match std::process::Command::new("kdialog")
            .args(["--title", "NitroView Ultra Lite", "--getopenfilename"])
            .stdout(std::process::Stdio::piped())
            .spawn()
        {
            Ok(mut child) => {
                use std::io::Read;
                let mut out = Vec::new();
                let result = child.stdout.take().unwrap().read_to_end(&mut out);
                if !child.wait().is_ok_and(|status| status.success()) || result.is_err() {
                    return;
                }
                if out.last() == Some(&10) {
                    out.pop();
                }
                if out.is_empty() {
                    return;
                }
                files.push(PathBuf::from(std::ffi::OsString::from_vec(out)));
            }

            Err(_) => eprintln!("Instale kdialog ou indique uma imagem no terminal."),
        }
    }
    if files.is_empty() {
        eprintln!("Uso: nitroview ARQUIVO... ou PASTA");
        std::process::exit(2)
    }
    // Xlib and the current Imlib2 context are confined to this thread.
    if let Err(e) = unsafe { run(files) } {
        eprintln!("nitroview: {e}");
        std::process::exit(1)
    }
}

#[allow(non_upper_case_globals)]
unsafe fn run(mut files: Vec<PathBuf>) -> Result<(), String> {
    let d = XOpenDisplay(std::ptr::null());
    if d.is_null() {
        return Err("DISPLAY X11 indisponível".into());
    }
    let s = XDefaultScreen(d);
    let win = XCreateSimpleWindow(d, XRootWindow(d, s), 0, 0, 900, 650, 0, 0, 0x161616);
    let mut close = XInternAtom(d, c"WM_DELETE_WINDOW".as_ptr(), 0);
    XSetWMProtocols(d, win, &mut close, 1);
    XSelectInput(
        d,
        win,
        ExposureMask | StructureNotifyMask | KeyPressMask | ButtonPressMask,
    );
    imlib_context_set_display(d);
    imlib_context_set_visual(XDefaultVisual(d, s));
    imlib_context_set_colormap(XDefaultColormap(d, s));
    imlib_context_set_drawable(win);
    let mut size = (900, 650);
    let mut idx = 0;
    let mut back = false;
    let mut mapped = false;
    'images: loop {
        let path = CString::new(files[idx].as_os_str().as_bytes()).unwrap();
        let mut original = [0; 2];
        let can_preview = files[idx].extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("jpg")
                || ext.eq_ignore_ascii_case("jpeg")
                || ext.eq_ignore_ascii_case("png")
        });
        let mut img = if can_preview {
            preview(
                path.as_ptr(),
                size.0,
                size.1,
                original.as_mut_ptr(),
                std::ptr::null(),
            )
        } else {
            std::ptr::null_mut()
        };
        let mut reduced = !img.is_null();
        if !reduced {
            img = imlib_load_image_immediately_without_cache(path.as_ptr());
        }
        if img.is_null() {
            eprintln!("Falha ao abrir {}", files[idx].display());
            files.remove(idx);
            if files.is_empty() {
                return Err("nenhuma imagem legível".into());
            }
            idx = (idx + files.len() - usize::from(back)) % files.len();
            continue;
        }
        imlib_context_set_image(img);
        if !mapped {
            XMapWindow(d, win);
            mapped = true
        }
        let mut tile = None::<Tile>;
        let mut turns = 0;
        let mut dims = if reduced {
            (original[0], original[1])
        } else {
            (imlib_image_get_width(), imlib_image_get_height())
        };
        let mut v = View::default();
        let mut last_percent = None;
        let mut dirty = true;
        loop {
            let scale = v.scale(size, dims);
            if dirty && XPending(d) == 0 {
                let w = ((dims.0 as f64 * scale).round() as i32).max(1);
                let h = ((dims.1 as f64 * scale).round() as i32).max(1);
                let left = View::axis(size.0, w, &mut v.dx);
                let top = View::axis(size.1, h, &mut v.dy);
                // Decode in a reduced grid below 100%, then map its edges to
                // the window. Round outward so every visible pixel is covered.
                let mut step = 1;
                while step < 8 && scale * (step * 2) as f64 <= 1.0 {
                    step *= 2;
                }
                let grid = ((dims.0 + step - 1) / step, (dims.1 + step - 1) / step);
                let screen = |v: i32, total: i32, n: i32| {
                    ((v as f64 * total as f64 / n as f64).round()) as i32
                };
                if reduced && (w > imlib_image_get_width() || h > imlib_image_get_height()) {
                    let bounds = |offset: i32, window: i32, total: i32, n: i32| {
                        let ratio = n as f64 / total as f64;
                        (
                            ((-offset).max(0) as f64 * ratio).floor() as i32,
                            (((window - offset).min(total) as f64 * ratio).ceil() as i32).min(n),
                        )
                    };
                    let (x, right) = bounds(left, size.0, w, grid.0);
                    let (y, bottom) = bounds(top, size.1, h, grid.1);
                    if !tile.as_ref().is_some_and(|t| {
                        let [a, b, c, d] = t.rect;
                        t.step == step && a <= x && b <= y && a + c >= right && b + d >= bottom
                    }) {
                        Tile::clear(&mut tile);
                        let margin = (128.0 / (scale * step as f64)).ceil() as i32;
                        let a = (x - margin).max(0);
                        let b = (y - margin).max(0);
                        let rect = [
                            a,
                            b,
                            (right + margin).min(grid.0) - a,
                            (bottom + margin).min(grid.1) - b,
                        ];
                        let [cx, cy, cw, ch] = source_rect(rect, grid, turns);
                        let crop = [cx, cy, cw, ch, step];
                        let mut actual = [0; 2];
                        let part = preview(
                            path.as_ptr(),
                            size.0,
                            size.1,
                            actual.as_mut_ptr(),
                            crop.as_ptr(),
                        );
                        if !part.is_null() {
                            imlib_context_set_image(part);
                            if turns != 0 {
                                imlib_image_orientate(turns);
                            }
                            tile = Some(Tile {
                                step,
                                image: part,
                                rect,
                                base: img,
                            });
                        }
                        imlib_context_set_image(img);
                    }
                } else {
                    Tile::clear(&mut tile);
                }
                if tile.is_none()
                    && reduced
                    && (w > imlib_image_get_width() || h > imlib_image_get_height())
                {
                    let full = imlib_load_image_immediately_without_cache(path.as_ptr());
                    if !full.is_null() {
                        imlib_free_image_and_decache();
                        img = full;
                        imlib_context_set_image(img);
                        if turns != 0 {
                            imlib_image_orientate(turns);
                        }
                        reduced = false;
                        dims = (imlib_image_get_width(), imlib_image_get_height());
                        continue;
                    }
                }
                let percent = (scale * 1000.).round() as u32;
                if last_percent != Some(percent) {
                    last_percent = Some(percent);
                    let title = CString::new(format!(
                        "NitroView Ultra Lite  [{}/{}]  {}  {}.{}%",
                        idx + 1,
                        files.len(),
                        files[idx].file_name().unwrap_or_default().to_string_lossy(),
                        percent / 10,
                        percent % 10
                    ))
                    .unwrap();
                    XStoreName(d, win, title.as_ptr());
                }
                XClearWindow(d, win);
                if let Some(t) = &tile {
                    let [x, y, tw, th] = t.rect;
                    imlib_context_set_image(t.image);
                    let sx = screen(x, w, grid.0);
                    let sy = screen(y, h, grid.1);
                    imlib_render_image_on_drawable_at_size(
                        left + sx,
                        top + sy,
                        screen(x + tw, w, grid.0) - sx,
                        screen(y + th, h, grid.1) - sy,
                    );
                    imlib_context_set_image(img);
                } else {
                    imlib_render_image_on_drawable_at_size(left, top, w, h);
                }
                dirty = false
            }
            let mut event: XEvent = std::mem::zeroed();
            XNextEvent(d, &mut event);
            let k = match event.get_type() {
                Expose => {
                    dirty = true;
                    continue;
                }
                ConfigureNotify => {
                    if size == (event.configure.width, event.configure.height) {
                        continue;
                    }
                    size = (event.configure.width, event.configure.height);
                    dirty = true;
                    continue;
                }
                ClientMessage if event.client_message.data.get_long(0) == close as _ => XK_q,
                ButtonPress => match event.button.button {
                    1 => XK_n,
                    3 => XK_p,
                    4 => XK_plus,
                    5 => XK_minus,
                    _ => continue,
                },
                KeyPress => XLookupKeysym(&mut event.key, 0) as u32,
                _ => continue,
            };
            if (k == XK_0 && v.zoom.is_none() || k == XK_1 && v.zoom == Some(1.))
                && v.dx == 0
                && v.dy == 0
            {
                continue;
            }
            if matches!(k, XK_Left | XK_Right | XK_Up | XK_Down) {
                let horizontal = matches!(k, XK_Left | XK_Right);
                let (len, viewport, offset) = if horizontal {
                    (dims.0, size.0, v.dx)
                } else {
                    (dims.1, size.1, v.dy)
                };
                let excess = ((len as f64 * scale).round() as i32 - viewport).max(0);
                let at_edge = if matches!(k, XK_Left | XK_Up) {
                    offset >= excess / 2
                } else {
                    offset <= -(excess + 1) / 2
                };
                if at_edge {
                    continue;
                }
            }
            match k {
                XK_q | XK_Escape => {
                    Tile::clear(&mut tile);
                    imlib_free_image_and_decache();
                    break 'images;
                }
                XK_n | XK_space | XK_p | XK_BackSpace => {
                    if files.len() == 1 {
                        continue;
                    }
                    Tile::clear(&mut tile);
                    // Consecutive navigation events already queued have no visible
                    // intermediate frame. Stop at the first unrelated event.
                    let mut action = k;
                    loop {
                        back = matches!(action, XK_p | XK_BackSpace);
                        idx = if back {
                            (idx + files.len() - 1) % files.len()
                        } else {
                            (idx + 1) % files.len()
                        };
                        if XPending(d) == 0 {
                            break;
                        }
                        XPeekEvent(d, &mut event);
                        action = match event.get_type() {
                            KeyPress => XLookupKeysym(&mut event.key, 0) as u32,
                            ButtonPress => match event.button.button {
                                1 => XK_n,
                                3 => XK_p,
                                _ => break,
                            },
                            _ => break,
                        };
                        if !matches!(action, XK_n | XK_space | XK_p | XK_BackSpace) {
                            break;
                        }
                        XNextEvent(d, &mut event);
                    }
                    imlib_free_image_and_decache();
                    continue 'images;
                }
                XK_0 | XK_1 => {
                    if k == XK_0 {
                        Tile::clear(&mut tile);
                    }
                    v = View::default();
                    if can_preview && !reduced {
                        let (w, h) = if turns % 2 == 0 {
                            size
                        } else {
                            (size.1, size.0)
                        };
                        let small =
                            preview(path.as_ptr(), w, h, original.as_mut_ptr(), std::ptr::null());
                        // preview selects the new image in Imlib2, so restore the old one before freeing it.
                        imlib_context_set_image(img);
                        if !small.is_null() {
                            imlib_free_image_and_decache();
                            img = small;
                            imlib_context_set_image(img);
                            if turns != 0 {
                                imlib_image_orientate(turns);
                            }
                            dims = if turns % 2 == 0 {
                                (original[0], original[1])
                            } else {
                                (original[1], original[0])
                            };
                            reduced = true;
                        }
                    }
                    if k == XK_1 {
                        v = View {
                            zoom: Some(1.),
                            ..View::default()
                        }
                    }
                }
                XK_r => {
                    Tile::clear(&mut tile);
                    imlib_image_orientate(1);
                    turns = (turns + 1) % 4;
                    dims = (dims.1, dims.0);
                    v = View::default()
                }
                XK_plus | XK_equal | XK_minus | XK_KP_Add | XK_KP_Subtract => {
                    let factor = if matches!(k, XK_minus | XK_KP_Subtract) {
                        0.8
                    } else {
                        1.25
                    };
                    let z = (scale * factor)
                        .max(0.0001)
                        .min(32.)
                        .min(32767. / dims.0.max(dims.1) as f64);
                    if z == scale {
                        continue;
                    }
                    v.dx = (v.dx as f64 * z / scale) as i32;
                    v.dy = (v.dy as f64 * z / scale) as i32;
                    v.zoom = Some(z)
                }
                XK_Left => v.dx += 64,
                XK_Right => v.dx -= 64,
                XK_Up => v.dy += 64,
                XK_Down => v.dy -= 64,
                _ => continue,
            }
            dirty = true
        }
    }
    XCloseDisplay(d);
    Ok(())
}
