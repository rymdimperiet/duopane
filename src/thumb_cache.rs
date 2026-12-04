//! The thumbnails file managers and picture viewers share (the freedesktop
//! thumbnail standard): `~/.cache/thumbnails/large/<md5 of the file's URI>.png`,
//! tagged with the file's URI and modification time. The picture strip uses one
//! that's there and current, and saves the ones it makes, so Dolphin, Nautilus,
//! Gwenview and Duopane each benefit from what the others have made.
//!
//! MD5 is written out here rather than pulled in as a crate (as SHA-256 is in
//! `checksum.rs`): it's short, and tested against the standard's own examples.

use std::path::{Path, PathBuf};

/// The size Duopane saves ("large": at most 256 pixels on the longer side).
pub const SIDE: u32 = 256;

/// Where the shared thumbnails are. Tests use none, so they never write there.
pub fn base() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    dirs::cache_dir().map(|c| c.join("thumbnails"))
}

/// A current thumbnail of `path` made by any program, the sharper sizes first.
pub fn read(base: &Path, path: &Path) -> Option<image::RgbaImage> {
    let (uri, mtime) = key(path)?;
    // Gwenview names its thumbnails after the address unescaped ("my file.jpg"): found too.
    let plain = format!("file://{}", std::fs::canonicalize(path).ok()?.to_string_lossy());
    let names: Vec<(String, &str)> = [&uri, &plain].iter().map(|u| (format!("{}.png", md5_hex(u.as_bytes())), u.as_str())).collect();
    ["large", "x-large", "xx-large", "normal"].iter().flat_map(|size| names.iter().map(move |(n, u)| (base.join(size).join(n), *u))).find_map(|(f, u)| {
        current(&f, u, mtime).then(|| image::open(&f).ok().map(|i| i.to_rgba8())).flatten()
    })
}

/// Saves a thumbnail Duopane made, for everyone. Quietly does nothing if it can't.
pub fn write(base: &Path, path: &Path, thumb: &image::RgbaImage) {
    let Some((uri, mtime)) = key(path) else { return };
    // Thumbnails of thumbnails would never end.
    if std::fs::canonicalize(path).is_ok_and(|p| p.starts_with(base)) {
        return;
    }
    let dir = base.join("large");
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    if b.create(&dir).is_err() {
        return;
    }
    let name = format!("{}.png", md5_hex(uri.as_bytes()));
    // Written in full under another name first, so nobody reads half of one.
    let tmp = dir.join(format!(".{name}.duopane-{}", std::process::id()));
    let ok = (|| -> Option<()> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let file = opts.open(&tmp).ok()?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), thumb.width(), thumb.height());
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.add_text_chunk("Thumb::URI".into(), uri.clone()).ok()?;
        enc.add_text_chunk("Thumb::MTime".into(), mtime.to_string()).ok()?;
        enc.add_text_chunk("Software".into(), "Duopane".into()).ok()?;
        let mut w = enc.write_header().ok()?;
        w.write_image_data(thumb.as_raw()).ok()?;
        w.finish().ok()
    })();
    if ok.is_none() || std::fs::rename(&tmp, dir.join(&name)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// The file's URI and modification time (whole seconds), as the standard keys them.
fn key(path: &Path) -> Option<(String, i64)> {
    let real = std::fs::canonicalize(path).ok()?;
    let m = std::fs::metadata(&real).ok()?;
    let secs = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((uri(&real), secs))
}

/// Whether the thumbnail at `f` is of this file as it is now.
fn current(f: &Path, uri: &str, mtime: i64) -> bool {
    let Ok(file) = std::fs::File::open(f) else { return false };
    let Ok(r) = png::Decoder::new(std::io::BufReader::new(file)).read_info() else { return false };
    let text = |k: &str| r.info().uncompressed_latin1_text.iter().find(|t| t.keyword == k).map(|t| t.text.clone());
    // Some programs write the time with decimals.
    let same_time = text("Thumb::MTime").and_then(|t| t.trim().parse::<f64>().ok()).is_some_and(|t| t.trunc() as i64 == mtime);
    same_time && text("Thumb::URI").is_none_or(|u| u == uri)
}

/// `file://` and the path, escaped as GLib does it (which the others match):
/// letters, digits and `-_.!~*'()/$&+,:=@` stay, everything else becomes %XX.
pub fn uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()/$&+,:=@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn md5_hex(data: &[u8]) -> String {
    md5(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// MD5 (RFC 1321).
fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4,
        11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    // K[i] = floor(abs(sin(i + 1)) * 2^32)
    let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_le_bytes());
    let mut h: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    for chunk in msg.chunks(64) {
        let m: Vec<u32> = chunk.chunks(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 16];
    for (i, w) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_as_in_the_standard() {
        let cases = [
            ("", "d41d8cd98f00b204e9800998ecf8427e"),
            ("a", "0cc175b9c0f1b6a831c399e269772661"),
            ("abc", "900150983cd24fb0d6963f7d28e17f72"),
            ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
            ("abcdefghijklmnopqrstuvwxyz", "c3fcd3d76192e4007dfb496cca67e13b"),
            ("12345678901234567890123456789012345678901234567890123456789012345678901234567890", "57edf4a22be3c955ac49da2e2107b67a"),
        ];
        for (text, want) in cases {
            assert_eq!(md5_hex(text.as_bytes()), want, "{text:?}");
        }
    }

    #[test]
    fn uris_as_glib_writes_them() {
        assert_eq!(uri(Path::new("/home/ann/My Pictures/räv (1)#2.jpg")), "file:///home/ann/My%20Pictures/r%C3%A4v%20(1)%232.jpg");
        // The standard's own example.
        assert_eq!(md5_hex(uri(Path::new("/home/jens/photos/me.png")).as_bytes()), "c6ee772d9e49320e97ec29a7eb5b1697");
    }

    /// One saved is read back; one for an older version of the file isn't.
    #[test]
    fn saved_thumbnails_are_found_while_current() {
        let dir = std::env::temp_dir().join(format!("duopane-thumbcache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("cache");
        let pic = dir.join("pic.png");
        std::fs::write(&pic, b"stands in for a picture").unwrap();
        assert!(read(&cache, &pic).is_none());
        let thumb = image::RgbaImage::from_pixel(256, 192, image::Rgba([10, 20, 30, 255]));
        write(&cache, &pic, &thumb);
        let back = read(&cache, &pic).expect("found");
        assert_eq!((back.width(), back.height(), back.get_pixel(5, 5).0), (256, 192, [10, 20, 30, 255]));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let f = std::fs::read_dir(cache.join("large")).unwrap().flatten().next().unwrap().path();
            assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600, "only yours");
        }
        // The file changes: its old thumbnail no longer counts.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(100);
        std::fs::File::options().write(true).open(&pic).unwrap().set_modified(later).unwrap();
        assert!(read(&cache, &pic).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
