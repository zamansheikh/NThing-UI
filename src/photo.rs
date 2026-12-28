//! Choosing, fitting and turning photos. Decoding the files is done by Windows.

use std::fs;
use std::path::{Path, PathBuf};
use tiny_skia::{IntSize, Pixmap};

/// More than anyone's slideshow needs, and quick to list.
const MAX_PHOTOS: usize = 20_000;

fn is_photo(path: &Path) -> bool {
    const KINDS: [&str; 13] =
        ["jpg", "jpeg", "jfif", "png", "bmp", "gif", "webp", "heic", "heif", "avif", "tif", "tiff", "jxl"];
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| KINDS.iter().any(|k| k.eq_ignore_ascii_case(e)))
}

/// All photos in a folder and its subfolders for which `wanted` agrees.
/// Links to other folders are not followed, so the search cannot run in circles.
pub fn find(folder: &Path, wanted: impl Fn(&fs::DirEntry) -> bool) -> Vec<PathBuf> {
    let mut folders = vec![folder.to_owned()];
    let mut photos = vec![];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() && is_photo(&entry.path()) && wanted(&entry) {
                photos.push(entry.path());
                if photos.len() == MAX_PHOTOS {
                    return photos;
                }
            }
        }
    }
    photos
}

/// Random order (Fisher-Yates with a small xorshift generator).
pub fn shuffle<T>(list: &mut [T], seed: u64) {
    let mut state = seed | 1;
    for i in (1..list.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        list.swap(i, (state % (i as u64 + 1)) as usize);
    }
}

/// Size a photo must be scaled to so that it just covers a square of `side`.
pub fn cover(width: u32, height: u32, side: u32) -> (u32, u32) {
    let shorter = width.min(height).max(1) as u64;
    let fit = |v: u32| ((v as u64 * side as u64 / shorter) as u32).max(side);
    (fit(width), fit(height))
}

/// The EXIF orientation (1-8) near the start of a JPEG file, if it has one.
pub fn exif_orientation(jpeg: &[u8]) -> Option<u16> {
    let mut rest = jpeg.strip_prefix(&[0xFF, 0xD8])?;
    loop {
        // Each segment: FF, its kind, then its length including the length field.
        let &[0xFF, kind, high, low, ..] = rest else { return None };
        let length = u16::from_be_bytes([high, low]) as usize;
        let content = rest.get(4..2 + length)?;
        match kind {
            0xE1 if content.starts_with(b"Exif\0\0") => return tiff_orientation(&content[6..]),
            0xDA => return None, // the picture itself starts here
            _ => rest = &rest[2 + length..],
        }
    }
}

fn tiff_orientation(tiff: &[u8]) -> Option<u16> {
    let little = match tiff.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let bytes = [*tiff.get(at)?, *tiff.get(at + 1)?];
        Some(if little { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) })
    };
    let long = |at: usize| {
        let (a, b) = (short(at)? as usize, short(at + 2)? as usize);
        Some(if little { b << 16 | a } else { a << 16 | b })
    };
    let directory = long(4)?;
    const ORIENTATION: u16 = 0x112;
    (0..short(directory)? as usize)
        .map(|i| directory + 2 + i * 12)
        .find(|&entry| short(entry) == Some(ORIENTATION))
        .and_then(|entry| short(entry + 8))
}

/// Builds the picture from square premultiplied RGBA pixels, turned upright
/// according to the EXIF orientation (1-8) that cameras store.
pub fn upright(pixels: &[u8], side: u32, orientation: u16) -> Option<Pixmap> {
    let n = side as usize;
    if n == 0 || pixels.len() != n * n * 4 {
        return None;
    }
    let last = n - 1;
    let mut out = vec![0; pixels.len()];
    for y in 0..n {
        for x in 0..n {
            // Where the pixel at (x, y) of the upright picture is stored.
            let (sx, sy) = match orientation {
                2 => (last - x, y),
                3 => (last - x, last - y),
                4 => (x, last - y),
                5 => (y, x),
                6 => (y, last - x),
                7 => (last - y, last - x),
                8 => (last - y, x),
                _ => (x, y),
            };
            let (to, from) = ((y * n + x) * 4, (sy * n + sx) * 4);
            out[to..to + 4].copy_from_slice(&pixels[from..from + 4]);
        }
    }
    Pixmap::from_vec(out, IntSize::from_wh(side, side)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_photos_in_subfolders_only() {
        let root = std::env::temp_dir().join(format!("nthing-photos-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a/b")).unwrap();
        for f in ["one.JPG", "notes.txt", "a/two.png", "a/b/ছবি.heic", "a/b/skip.png", "noextension"] {
            fs::write(root.join(f), "x").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("a/loop")).unwrap();
        let mut names: Vec<_> = find(&root, |e| e.file_name() != "skip.png")
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["one.JPG", "two.png", "ছবি.heic"]);
        assert!(find(&root.join("missing"), |_| true).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shuffling_keeps_every_photo() {
        let mut list: Vec<_> = (0..100).collect();
        shuffle(&mut list, 42);
        assert_ne!(list, (0..100).collect::<Vec<_>>());
        list.sort();
        assert_eq!(list, (0..100).collect::<Vec<_>>());
        shuffle::<u8>(&mut [], 1);
    }

    #[test]
    fn photos_always_cover_the_square() {
        assert_eq!(cover(4000, 3000, 180), (240, 180));
        assert_eq!(cover(3000, 4000, 180), (180, 240));
        assert_eq!(cover(10, 10, 180), (180, 180));
        assert_eq!(cover(100_000, 3, 270).1, 270);
        for (w, h) in [(1, 1), (4031, 3023), (7, 9999)] {
            let (a, b) = cover(w, h, 225);
            assert!(a >= 225 && b >= 225, "{w}x{h} -> {a}x{b}");
        }
    }

    #[test]
    fn reads_the_orientation_of_a_jpeg() {
        let segment = |kind: u8, content: &[u8]| {
            let mut s = vec![0xFF, kind];
            s.extend((content.len() as u16 + 2).to_be_bytes());
            s.extend(content);
            s
        };
        // One directory with two entries: a width, then orientation 6.
        let little =
            b"Exif\0\0II*\0\x08\0\0\0\x02\0\x00\x01\x03\0\x01\0\0\0\x09\0\0\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0";
        let big = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x08\0\0";
        let jpeg = |parts: &[Vec<u8>]| [vec![0xFF, 0xD8], parts.concat()].concat();
        let header = segment(0xE0, b"JFIF\0");
        assert_eq!(exif_orientation(&jpeg(&[header.clone(), segment(0xE1, little)])), Some(6));
        assert_eq!(exif_orientation(&jpeg(&[segment(0xE1, b"http://ns.adobe.com/"), segment(0xE1, big)])), Some(8));
        assert_eq!(exif_orientation(&jpeg(&[header, segment(0xDA, b""), segment(0xE1, little)])), None);
        assert_eq!(exif_orientation(b"\x89PNG"), None);
        // Cut off or damaged files must never cause a crash.
        let whole = jpeg(&[segment(0xE1, little)]);
        for end in 0..whole.len() {
            exif_orientation(&whole[..end]);
            let mut damaged = whole.clone();
            damaged[end] = 0xFF;
            exif_orientation(&damaged);
        }
    }

    #[test]
    fn turns_photos_upright() {
        // A 2x2 picture:  1 2
        //                 3 4
        let pixels: Vec<u8> = [1u8, 2, 3, 4].iter().flat_map(|&v| [v, v, v, 255]).collect();
        let turned = |o| upright(&pixels, 2, o).unwrap().pixels().iter().map(|p| p.red()).collect::<Vec<_>>();
        assert_eq!(turned(1), [1, 2, 3, 4]);
        assert_eq!(turned(2), [2, 1, 4, 3]);
        assert_eq!(turned(3), [4, 3, 2, 1]);
        assert_eq!(turned(4), [3, 4, 1, 2]);
        assert_eq!(turned(5), [1, 3, 2, 4]);
        assert_eq!(turned(6), [3, 1, 4, 2]); // stored lying on its side: turn 90° clockwise
        assert_eq!(turned(7), [4, 2, 3, 1]);
        assert_eq!(turned(8), [2, 4, 1, 3]);
        assert_eq!(turned(99), [1, 2, 3, 4]);
        assert!(upright(&pixels, 3, 1).is_none());
    }
}
