//! Pictures turned and made smaller, as bytes; `jobs.rs` puts them on the
//! disk. A turned JPEG keeps every pixel, as only the number that says which
//! side is up changes, and a turned PNG keeps its own kind of pixels. A
//! smaller copy keeps the colours' profile and leaves out what a camera
//! wrote, the place too: such copies are made to be sent.

use std::io::Cursor;
use std::path::Path;

use edel::pictures::{self, orientation};
use jpeg_encoder::{ColorType, Encoder};

use crate::disk::Why;

type Done<T> = Result<T, Why>;

const PNG: &[u8] = b"\x89PNG";

/// The most a PNG's pixels may take while it is turned.
const MOST: usize = 1 << 30;

/// How good a smaller JPEG is, of 100: nobody sees the difference, and a
/// photo of 1600 pixels has about half a megabyte.
const QUALITY: u8 = 85;

/// Whether it can be turned and made smaller, by its name.
pub fn reads(path: &Path) -> bool {
    pictures::reads(path)
}

pub fn read(path: &Path) -> Done<Vec<u8>> {
    std::fs::read(path).map_err(|error| Why::System(crate::trash::errno(&error)))
}

/// The same picture a quarter further round.
pub fn turned(bytes: &[u8], right: bool) -> Done<Vec<u8>> {
    if !bytes.starts_with(PNG) {
        return orientation::turned(bytes, right).ok_or(Why::NoPicture);
    }
    turned_png(bytes, right).ok_or(Why::NoPicture)
}

fn turned_png(bytes: &[u8], right: bool) -> Option<Vec<u8>> {
    let limits = png::Limits { bytes: MOST };
    let decoder = png::Decoder::new_with_limits(Cursor::new(bytes), limits);
    let mut reader = decoder.read_info().ok()?;
    // Of a moving picture only the first would be left.
    if reader.info().animation_control.is_some() {
        return None;
    }
    let length = reader.output_buffer_size().filter(|n| *n <= MOST)?;
    let mut from = vec![0; length];
    reader.next_frame(&mut from).ok()?;
    // What is written after the pixels counts too.
    reader.finish().ok()?;
    let mut info = reader.info().clone();
    let of = (info.width, info.height);
    let number = if right { 6 } else { 8 };
    (info.width, info.height) = orientation::size(number, of);
    info.interlaced = false;
    if let Some(dims) = &mut info.pixel_dims {
        (dims.xppu, dims.yppu) = (dims.yppu, dims.xppu);
    }
    let bits = info.bits_per_pixel();
    let line = |wide: u32| (wide as usize * bits).div_ceil(8);
    let (old, new) = (line(of.0), line(info.width));
    let mut into = vec![0; new * info.height as usize];
    for (y, row) in (0..info.height).zip(into.chunks_exact_mut(new)) {
        for x in 0..info.width {
            let (from_x, from_y) = orientation::from(number, of, (x, y));
            let start = from_y as usize * old;
            let (from_x, x) = (from_x as usize, x as usize);
            if bits >= 8 {
                let wide = bits / 8;
                let pixel = &from[start + from_x * wide..][..wide];
                row[x * wide..][..wide].copy_from_slice(pixel);
            } else {
                // Several in one byte, the first in its high end.
                let shift = |x: usize| 8 - bits - x * bits % 8;
                let byte = from[start + from_x * bits / 8];
                let pixel = byte >> shift(from_x) & ((1 << bits) - 1);
                row[x * bits / 8] |= pixel << shift(x);
            }
        }
    }
    written(info, &into)
}

fn written(info: png::Info<'_>, pixels: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let encoder = png::Encoder::with_info(&mut out, info).ok()?;
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(pixels).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// The picture at `path` with its longer side `side` pixels long.
pub fn smaller(path: &Path, side: u32) -> Done<Vec<u8>> {
    let bytes = read(path)?;
    let (w, h) = pictures::size(&bytes).ok_or(Why::NoPicture)?;
    if w.max(h) <= side {
        return Err(Why::SmallAlready);
    }
    let small = pictures::fit(path, (side, side)).map_err(|_| Why::NoPicture)?;
    let (w, h) = (small.width(), small.height());
    let mut rgba = small.take_demultiplied();
    let clear = rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 255);
    if !clear {
        rgba = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
    }
    let out = match bytes.starts_with(PNG) {
        true => small_png(&bytes, &rgba, (w, h), clear),
        false => small_jpeg(&bytes, &rgba, (w, h)),
    };
    out.ok_or(Why::NoPicture)
}

fn small_png(of: &[u8], pixels: &[u8], (w, h): (u32, u32), clear: bool) -> Option<Vec<u8>> {
    let reader = png::Decoder::new(Cursor::new(of)).read_info().ok()?;
    let old = reader.info();
    let mut info = png::Info::default();
    (info.width, info.height) = (w, h);
    info.color_type = match clear {
        true => png::ColorType::Rgba,
        false => png::ColorType::Rgb,
    };
    (info.srgb, info.gama_chunk) = (old.srgb, old.gama_chunk);
    info.chrm_chunk = old.chrm_chunk;
    info.icc_profile = old.icc_profile.clone();
    written(info, pixels)
}

fn small_jpeg(of: &[u8], rgb: &[u8], (w, h): (u32, u32)) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = Encoder::new(&mut out, QUALITY);
    encoder.set_optimized_huffman_tables(true);
    for (marker, at) in orientation::parts(of) {
        if marker == 0xe2 && of[at.clone()].starts_with(b"ICC_PROFILE\0") {
            encoder.add_app_segment(2, of[at].to_vec()).ok()?;
        }
    }
    let side = |n: u32| u16::try_from(n).ok();
    encoder
        .encode(rgb, side(w)?, side(h)?, ColorType::Rgb)
        .ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG of this kind whose pixels are all different where they can be.
    fn png(
        color_type: png::ColorType,
        bit_depth: png::BitDepth,
        (width, height): (u32, u32),
    ) -> Vec<u8> {
        let mut info = png::Info::default();
        (info.width, info.height) = (width, height);
        (info.color_type, info.bit_depth) = (color_type, bit_depth);
        if color_type == png::ColorType::Indexed {
            info.palette = Some((0..48).collect());
        }
        let line = (width as usize * info.bits_per_pixel()).div_ceil(8);
        let unused = line * 8 - width as usize * info.bits_per_pixel();
        let mut pixels = Vec::new();
        for y in 0..height as usize {
            pixels.extend((0..line).map(|x| (y * 37 + x * 91 + 5) as u8));
            *pixels.last_mut().unwrap() &= 0xff << unused;
        }
        written(info, &pixels).unwrap()
    }

    fn pixels(png: &[u8]) -> (png::Info<'static>, Vec<u8>) {
        let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
        let mut out = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut out).unwrap();
        (reader.info().clone(), out)
    }

    #[test]
    fn a_png_of_every_kind_turns_and_comes_back() {
        use png::{BitDepth::*, ColorType::*};
        let kinds = [
            (Grayscale, One),
            (Grayscale, Two),
            (Indexed, Four),
            (Indexed, Eight),
            (Grayscale, Sixteen),
            (Rgb, Eight),
            (Rgba, Sixteen),
        ];
        for (colour, depth) in kinds {
            let old = png(colour, depth, (13, 6));
            let right = turned(&old, true).unwrap();
            let (info, turned_pixels) = pixels(&right);
            assert_eq!((info.width, info.height), (6, 13));
            assert_eq!((info.color_type, info.bit_depth), (colour, depth));
            assert_ne!(turned_pixels, pixels(&old).1);
            let back = turned(&right, false).unwrap();
            assert_eq!(pixels(&back).1, pixels(&old).1, "{colour:?} {depth:?}");
            assert_eq!(pixels(&back).0.palette, pixels(&old).0.palette);
        }
        // Right is right: what was at the lower left is at the upper left.
        let (_, old) = pixels(&png(Rgb, Eight, (13, 6)));
        let (_, new) = pixels(&turned(&png(Rgb, Eight, (13, 6)), true).unwrap());
        assert_eq!(new[..3], old[5 * 13 * 3..][..3]);
    }
}
