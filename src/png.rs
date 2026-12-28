use super::*;
use miniz_oxide::{
    inflate::stream::{inflate, InflateState},
    DataFormat, MZFlush, MZStatus,
};
fn number(b: &[u8]) -> usize {
    u32::from_be_bytes(b[..4].try_into().unwrap()) as usize
}
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let da = b as i32 - c as i32;
    let db = a as i32 - c as i32;
    let dc = (da + db).abs();
    if da.abs() <= db.abs() && da.abs() <= dc {
        a
    } else if db.abs() <= dc {
        b
    } else {
        c
    }
}
#[inline(never)]
pub fn decode(f: File, x: &mut x::X, v: &mut View) -> Option<()> {
    let mut h = [0; 33];
    f.exact(&mut h)?;
    if &h[..16] != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR" || h[26..29] != [0, 0, 0] {
        return None;
    }
    v.layout(x, number(&h[16..]) as _, number(&h[20..]) as _)?;
    let w = v.iw as usize;
    let depth = h[24] as usize;
    let kind = h[25];
    let nc = match kind {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    if !matches!(depth, 1 | 2 | 4 | 8 | 16) || depth < 8 && nc > 1 || kind == 3 && depth == 16 {
        return None;
    }
    let stride = (nc * depth).div_ceil(8);
    let len = (w * nc * depth).div_ceil(8) + 1;
    let mut scratch = Scratch::new(2 * len + 4 * w)?;
    let (mut prev, rest) = scratch.bytes().split_at_mut(len);
    let (mut row, rgba) = rest.split_at_mut(len);
    let mut palette = [0; 768];
    let mut alpha = [255; 256];
    let mut key = [0; 6];
    let mut keyed = false;
    let mut buf = [0; 8192];
    let mut state = InflateState::new(DataFormat::Zlib);
    let (mut fill, mut y) = (0, 0);
    loop {
        let mut header = [0; 8];
        f.exact(&mut header)?;
        let mut n = number(&header);
        match &header[4..] {
            b"PLTE" => f.exact(palette.get_mut(..n)?)?,
            b"tRNS" if kind == 3 => f.exact(alpha.get_mut(..n)?)?,
            b"tRNS" => {
                f.exact(key.get_mut(..n)?)?;
                keyed = true
            }
            b"IEND" => return None,
            b"IDAT" => {
                while n > 0 {
                    let size = n.min(buf.len());
                    n -= size;
                    f.exact(&mut buf[..size])?;
                    let mut input = &buf[..size];
                    loop {
                        let res = inflate(&mut state, input, &mut row[fill..len], MZFlush::None);
                        input = &input[res.bytes_consumed..];
                        fill += res.bytes_written;
                        if fill == len {
                            if row[0] != 0 {
                                for i in 1..len {
                                    let a = if i > stride { row[i - stride] } else { 0 };
                                    let b = prev[i];
                                    let c = if i > stride { prev[i - stride] } else { 0 };
                                    row[i] = row[i].wrapping_add(match row[0] {
                                        0 => 0,
                                        1 => a,
                                        2 => b,
                                        3 => ((a as u16 + b as u16) / 2) as u8,
                                        4 => paeth(a, b, c),
                                        _ => return None,
                                    })
                                }
                            }
                            // Plain RGB/RGBA scanlines already match the renderer.
                            if depth == 8 && (kind == 6 || (kind == 2 && !keyed)) {
                                v.line(x, y, &row[1..], nc);
                            } else {
                                for j in 0..w {
                                    let p = &row[1 + j * depth * nc / 8..];
                                    let q = &mut rgba[4 * j..4 * j + 4];
                                    let step = if depth == 16 { 2 } else { 1 };
                                    let s = if depth < 8 {
                                        (p[0] >> (8 - depth - j * depth % 8)) & ((1 << depth) - 1)
                                    } else {
                                        p[0]
                                    };
                                    if kind == 3 {
                                        let k = s as usize;
                                        q[..3].copy_from_slice(&palette[3 * k..3 * k + 3]);
                                        q[3] = alpha[k];
                                        continue;
                                    }
                                    if kind == 0 || kind == 4 {
                                        q[..3].fill(if depth < 8 {
                                            s * (255 / ((1 << depth) - 1))
                                        } else {
                                            s
                                        })
                                    } else {
                                        for k in 0..3 {
                                            q[k] = p[k * step]
                                        }
                                    }
                                    q[3] = if kind >= 4 {
                                        p[(nc - 1) * step]
                                    } else if keyed
                                        && (0..nc).all(|k| {
                                            if depth == 16 {
                                                p[k * 2..k * 2 + 2] == key[k * 2..k * 2 + 2]
                                            } else {
                                                key[2 * k + 1] == if depth < 8 { s } else { p[k] }
                                            }
                                        })
                                    {
                                        0
                                    } else {
                                        255
                                    };
                                }
                                v.line(x, y, rgba, 4);
                            }
                            y += 1;
                            if y == v.ih {
                                return Some(());
                            }
                            core::mem::swap(&mut prev, &mut row);
                            fill = 0;
                        }
                        if res.status == Ok(MZStatus::StreamEnd) {
                            return None;
                        }
                        if input.is_empty() && res.bytes_written == 0 {
                            break;
                        }
                        if res.bytes_consumed + res.bytes_written == 0 {
                            return None;
                        }
                    }
                }
            }
            _ => {
                if unsafe { sys(8, f.0, n, 1) } < 0 {
                    return None;
                }
            }
        }
        f.exact(&mut header[..4])?;
    }
}
