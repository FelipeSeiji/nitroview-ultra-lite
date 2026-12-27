use super::*;
fn u16at(p: &[u8], i: usize) -> usize {
    u16::from_le_bytes([p[i], p[i + 1]]) as _
}
fn num(p: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(p[i..i + 4].try_into().unwrap())
}
fn put(p: &mut [u8], i: usize, n: u32) {
    p[i..i + 4].copy_from_slice(&n.to_le_bytes())
}
fn pair(a: i32, b: i32) -> u32 {
    a as u16 as u32 | (b as u32) << 16
}
fn auth<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u16::from_be_bytes(b.get(..2)?.try_into().ok()?) as usize;
    let val = b.get(2..2 + n)?;
    *b = &b[2 + n..];
    Some(val)
}
fn cookie(env: &dyn Fn(&[u8]) -> &'static [u8], display: &[u8]) -> Option<[u8; 16]> {
    let mut path = [0; 4096];
    let mut name = env(b"XAUTHORITY=");
    if name.is_empty() {
        let home = env(b"HOME=");
        let n = home.len().checked_sub(1)?;
        path.get_mut(..n)?.copy_from_slice(&home[..n]);
        path.get_mut(n..n + 12)?.copy_from_slice(b"/.Xauthority");
        name = &path;
    }
    let f = File::open(name)?;
    let mut buf = [0; 16384];
    let n = f.get(&mut buf);
    let mut s = &buf[..n];
    while s.len() > 2 {
        s = &s[2..];
        auth(&mut s)?;
        let id = auth(&mut s)?;
        let kind = auth(&mut s)?;
        let key = auth(&mut s)?;
        if id == display && kind == b"MIT-MAGIC-COOKIE-1" {
            return key.try_into().ok();
        }
    }
    None
}
pub struct X {
    fd: File,
    win: u32,
    keys: [u32; 256],
    del: u32,
    pub w: i32,
    pub h: i32,
    buf: [u8; 32768],
    used: usize,
    pending: Option<[u8; 32]>,
}
impl X {
    pub fn connect(env: &dyn Fn(&[u8]) -> &'static [u8]) -> Option<Self> {
        let d = env(b"DISPLAY=")
            .strip_prefix(b":")?
            .split(|&b| b == 0 || b == 46)
            .next()?;
        if d.is_empty() || d.len() > 8 || !d.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let mut a = [0u8; 110];
        a[0] = 1;
        let path = b"/tmp/.X11-unix/X";
        a[2..2 + path.len()].copy_from_slice(path);
        a[2 + path.len()..2 + path.len() + d.len()].copy_from_slice(d);
        let sock = unsafe { sys(41, 1, 1, 0) };
        if sock < 0 {
            return None;
        }
        let fd = File(sock as _);
        if unsafe { sys(42, fd.0, a.as_ptr() as _, a.len()) } < 0 {
            return None;
        }
        let mut hello = [0u8; 48];
        hello[0] = 108;
        hello[2] = 11;
        if let Some(key) = cookie(env, d) {
            hello[6] = 18;
            hello[8] = 16;
            hello[12..30].copy_from_slice(b"MIT-MAGIC-COOKIE-1");
            hello[32..].copy_from_slice(&key);
            send(fd.0, &hello)
        } else {
            send(fd.0, &hello[..12])
        }
        let mut head = [0; 8];
        fd.exact(&mut head)?;
        if head[0] != 1 {
            return None;
        }
        let mut b = [0; 32768];
        fd.exact(b.get_mut(..4 * u16at(&head, 6))?)?;
        let off = 32 + ((u16at(&b, 16) + 3) & !3) + 8 * b[21] as usize;
        if off + 40 > b.len() || b[off + 38] != 24 || b[22] != 0 {
            return None;
        }
        let win = num(&b, 4);
        let root = num(&b, off);
        let first = b[26];
        let count = b[27] - first + 1;
        let mut x = X {
            fd,
            win,
            keys: [0; 256],
            del: 0,
            w: 900,
            h: 650,
            buf: [0; 32768],
            used: 0,
            pending: None,
        };
        let protocols = x.atom(b"WM_PROTOCOLS")?;
        x.del = x.atom(b"WM_DELETE_WINDOW")?;
        send(x.fd.0, &[101, 0, 2, 0, first, count, 0, 0]);
        let mut reply = [0; 32];
        x.fd.exact(&mut reply)?;
        let len = num(&reply, 4) as usize * 4;
        x.fd.exact(b.get_mut(..len)?)?;
        for i in 0..count as usize {
            x.keys[first as usize + i] = num(&b, i * 4 * reply[1] as usize)
        }
        x.req(&[
            1 | 10 << 16,
            win,
            root,
            0,
            pair(900, 650),
            1 << 16,
            0,
            2050,
            0x161616,
            1 | 4 | 32768 | 131072,
        ]);
        x.req(&[18 | 7 << 16, win, protocols, 4, 32, 1, x.del]);
        x.req(&[55 | 4 << 16, win + 1, win, 0]);
        x.req(&[8 | 2 << 16, win]);
        x.flush();
        Some(x)
    }
    fn atom(&self, name: &[u8]) -> Option<u32> {
        let mut b = [0; 32];
        b[0] = 16;
        b[2] = (2 + name.len().div_ceil(4)) as u8;
        b[4] = name.len() as u8;
        b[8..8 + name.len()].copy_from_slice(name);
        send(self.fd.0, &b[..4 * b[2] as usize]);
        self.fd.exact(&mut b)?;
        Some(num(&b, 8))
    }
    fn flush(&mut self) {
        send(self.fd.0, &self.buf[..self.used]);
        self.used = 0
    }
    fn req(&mut self, fields: &[u32]) {
        if self.used + fields.len() * 4 > self.buf.len() {
            self.flush()
        }
        for &v in fields {
            put(&mut self.buf, self.used, v);
            self.used += 4
        }
    }
    pub fn clear(&mut self) {
        self.req(&[61 | 4 << 16, self.win, 0, 0])
    }
    pub fn title(&mut self, text: &[u8]) {
        let n = text.len().div_ceil(4);
        self.req(&[
            18 | ((6 + n) as u32) << 16,
            self.win,
            39,
            31,
            8,
            text.len() as u32,
        ]);
        self.flush();
        send(self.fd.0, text);
        send(self.fd.0, &[0; 3][..4 * n - text.len()])
    }
    pub fn line(&mut self, x: i32, y: i32, n: i32, vertical: bool) -> &mut [u8] {
        let size = n as usize * 4;
        if self.used + 24 + size > self.buf.len() {
            self.flush()
        }
        self.req(&[
            72 | 512 | ((6 + n) as u32) << 16,
            self.win,
            self.win + 1,
            if vertical { pair(1, n) } else { pair(n, 1) },
            pair(x, y),
            24 << 8,
        ]);
        self.used += size;
        &mut self.buf[self.used - size..self.used]
    }
    pub fn event(&mut self) -> u32 {
        self.flush();
        // Collapse adjacent resize/expose events before decoding the image.
        let mut dirty = false;
        let mut budget = 32;
        loop {
            if dirty {
                let mut f = [self.fd.0 as u32, 1];
                if budget == 0 || unsafe { sys(7, f.as_mut_ptr() as _, 1, 0) } != 1 {
                    return 0;
                }
                budget -= 1;
            }
            let mut e = [0; 32];
            if let Some(saved) = self.pending.take() {
                e = saved;
            } else if self.fd.exact(&mut e).is_none() {
                exit(0)
            }
            if dirty && !matches!(e[0] & 127, 12 | 22) {
                self.pending = Some(e);
                return 0;
            }
            match e[0] & 127 {
                0 => exit(1),
                2 => return self.keys[e[1] as usize],
                4 => return *b" n p+-".get(e[1] as usize).unwrap_or(&0) as u32,
                12 if u16at(&e, 16) == 0 => dirty = true,
                22 => {
                    let (w, h) = (u16at(&e, 20) as i32, u16at(&e, 22) as i32);
                    if (w, h) != (self.w, self.h) {
                        if w > 8000 || h > 8000 {
                            exit(1)
                        }
                        self.w = w;
                        self.h = h;
                        dirty = true;
                    }
                }
                33 if num(&e, 12) == self.del => return 113,
                _ => (),
            }
        }
    }
}
