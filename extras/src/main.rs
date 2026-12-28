use image::{ImageFormat, ImageReader, Limits};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn extension(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
fn decode(path: &Path, format: ImageFormat, out: &mut File) -> Result<()> {
    let mut r = ImageReader::open(path)?;
    r.set_format(format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(65000);
    limits.max_alloc = Some(48 << 20);
    r.limits(limits);
    let img = r.decode()?;
    let (w, h) = (img.width(), img.height());
    if w as u64 * h as u64 > 12_000_000 {
        return Err("Usar conversão externa".into());
    }
    out.write_all(b"NVR1")?;
    out.write_all(&w.to_le_bytes())?;
    out.write_all(&h.to_le_bytes())?;
    if let Some(buf) = img.as_rgba8() {
        out.write_all(buf.as_raw())?
    } else {
        use image::GenericImageView;
        let mut row = Vec::with_capacity(w as usize * 4);
        for y in 0..h {
            row.clear();
            for x in 0..w {
                row.extend_from_slice(&img.get_pixel(x, y).0)
            }
            out.write_all(&row)?
        }
    }
    Ok(())
}
fn convert(p: &Path, out: &mut File) -> Result<bool> {
    let ext = extension(p);
    let fmt = match ext.as_str() {
        "jpg" => "jpeg",
        "tif" => "tiff",
        "jpeg" | "tiff" | "bmp" | "svg" | "webp" | "png" | "gif" => &ext,
        _ => return Ok(false),
    };
    out.set_len(0)?;
    out.rewind()?;
    Ok(Command::new("timeout")
        .args([
            "40",
            "convert",
            "-limit",
            "memory",
            "48MiB",
            "-limit",
            "map",
            "96MiB",
            "-limit",
            "disk",
            "256MiB",
            &format!("{fmt}:-[0]"),
            "-auto-orient",
            "-resize",
            "8192x65000>",
            "-interlace",
            "none",
            "png32:-",
        ])
        .stdin(File::open(p)?)
        .stdout(out.try_clone()?)
        .status()?
        .success())
}
fn main() -> Result<()> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME")?);
    let bin = home.join(".local/bin");
    let mut args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if args.is_empty() {
        let picker = bin.join("nitro-dialog");
        let r = Command::new(if picker.is_file() {
            picker
        } else {
            "kdialog".into()
        })
        .arg("--getopenfilename")
        .arg(&home)
        .arg("Imagens (*.jpg *.jpeg *.png *.webp *.gif *.bmp *.tif *.tiff *.svg);;Todos (*)")
        .output()?;
        if !r.status.success() {
            return Ok(());
        }
        args.push(String::from_utf8(r.stdout)?.trim_end_matches('\n').into())
    }
    let mut paths = vec![];
    for p in args {
        if p.is_dir() {
            let mut items: Vec<_> = fs::read_dir(p)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    matches!(
                        extension(p).as_str(),
                        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "svg"
                    )
                })
                .collect();
            items.sort();
            paths.extend(items)
        } else {
            paths.push(p)
        }
    }
    let mut files = Vec::new();
    let mut handles = Vec::new();
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".cache"));
    for p in paths.into_iter().take(2048).filter(|p| p.is_file()) {
        let mut h = vec![];
        File::open(&p)?.take(65536).read_to_end(&mut h)?;
        let format = image::guess_format(&h).ok();
        let contains = |v: &[u8]| h.windows(v.len()).any(|b| b == v);
        if (h.starts_with(b"\x89PNG") && h.get(28) == Some(&0))
            || (format == Some(ImageFormat::Jpeg)
                && contains(&[255, 192])
                && !contains(&[255, 194]))
        {
            files.push(p);
            continue;
        }
        if handles.len() >= 256 {
            return Err("Até 256 conversões".into());
        }
        let mut out = tempfile::tempfile_in(&cache).or_else(|_| tempfile::tempfile())?;
        let native = match format {
            Some(f @ (ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Jpeg))
                if f != ImageFormat::Jpeg || !contains(b"Exif") =>
            {
                decode(&p, f, &mut out).is_ok()
            }
            _ => false,
        };
        if native || convert(&p, &mut out)? {
            out.rewind()?;
            files.push(format!("/proc/self/fd/{}", out.as_raw_fd()).into());
            handles.push(out)
        }
    }
    if files.is_empty() {
        return Err("Nenhuma imagem compatível".into());
    }
    // Only the viewer inherits the anonymous files, never the converters.
    for file in &handles {
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, 0) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Err(Command::new(bin.join("nitroview"))
        .args(files)
        .env("NITROVIEW_DECODED", "1")
        .exec()
        .into())
}
