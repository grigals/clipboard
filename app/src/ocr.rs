//! Reading the words in a picture with the text recognition built into Windows. It works
//! offline: no picture leaves this PC.

use image::{RgbaImage, imageops};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

/// Letters in screenshots are small; pictures up to this size are read at twice the size.
const SMALL: u32 = 1600;

#[derive(Debug, PartialEq)]
pub enum OcrError {
    /// Windows has no recognition for any of the languages in use.
    NoLanguage,
    BadPicture,
    System(String),
}

impl std::fmt::Display for OcrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OcrError::NoLanguage => write!(
                f,
                "Windows can't read text in your languages yet. Add one with text recognition in Windows Settings › Language"
            ),
            OcrError::BadPicture => write!(f, "That picture can't be read"),
            OcrError::System(e) => write!(f, "Windows couldn't read the picture: {e}"),
        }
    }
}

impl From<windows::core::Error> for OcrError {
    fn from(e: windows::core::Error) -> Self {
        OcrError::System(e.message())
    }
}

/// The words in a PNG, one line of the picture on each line; empty when there are none.
/// Slow, up to seconds for a large picture: never call it on a window's thread.
pub fn read(png: &[u8]) -> Result<String, OcrError> {
    let img = image::load_from_memory(png)
        .map_err(|_| OcrError::BadPicture)?
        .to_rgba8();
    crate::win::keep_com();
    let engine =
        OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| OcrError::NoLanguage)?;
    let img = resized(img, OcrEngine::MaxImageDimension()?);
    let (w, h) = img.dimensions();
    let writer = DataWriter::new()?;
    writer.WriteBytes(&bgra_on_white(img))?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        w as i32,
        h as i32,
    )?;
    let found = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut lines = vec![];
    for line in found.Lines()? {
        lines.push(line.Text()?.to_string_lossy());
    }
    Ok(lines.join("\n"))
}

/// Twice the size for a small picture, and never larger than Windows takes.
fn resized(img: RgbaImage, max: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let longest = w.max(h).max(1);
    let k = if longest <= SMALL { 2.0 } else { 1.0_f64 };
    let k = k.min(f64::from(max) / f64::from(longest));
    if k == 1.0 {
        return img;
    }
    let side = |n: u32| ((f64::from(n) * k) as u32).clamp(1, max);
    imageops::resize(&img, side(w), side(h), imageops::FilterType::CatmullRom)
}

/// The bytes Windows wants. See-through parts become white, as black would hide dark text.
fn bgra_on_white(img: RgbaImage) -> Vec<u8> {
    let mut v = img.into_raw();
    for px in v.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        let over = |c: u8| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8;
        *px = [over(px[2]), over(px[1]), over(px[0]), 255];
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_pictures_grow_and_huge_ones_shrink_to_the_limit() {
        let size = |w, h, max| resized(RgbaImage::new(w, h), max).dimensions();
        assert_eq!(size(300, 100, 10_000), (600, 200));
        assert_eq!(size(2000, 100, 10_000), (2000, 100));
        assert_eq!(size(2000, 100, 1000), (1000, 50));
        assert_eq!(size(900, 1, 1000), (1000, 1));
    }

    #[test]
    fn see_through_parts_turn_white_and_colours_change_places() {
        let img = RgbaImage::from_raw(2, 1, vec![10, 20, 30, 255, 0, 0, 0, 0]).unwrap();
        assert_eq!(bgra_on_white(img), [30, 20, 10, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn something_that_is_no_picture_is_refused() {
        assert_eq!(read(b"not a picture"), Err(OcrError::BadPicture));
    }

    /// Block letters, large enough to read like print.
    fn block_text() -> Vec<u8> {
        const LETTERS: [[&str; 7]; 4] = [
            [
                "#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#..",
            ],
            [
                "#####", "#....", "#....", "####.", "#....", "#....", "#####",
            ],
            [
                "#...#", "#...#", ".#.#.", "..#..", ".#.#.", "#...#", "#...#",
            ],
            [
                "#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#..",
            ],
        ];
        let img = image::RgbImage::from_fn(220, 80, |x, y| {
            let (cx, cy) = (x.wrapping_sub(20) / 6, y.wrapping_sub(20) / 6);
            let ink = LETTERS
                .get((cx / 7) as usize)
                .and_then(|l| l.get(cy as usize))
                .and_then(|row| row.as_bytes().get((cx % 7) as usize))
                .is_some_and(|&b| b == b'#');
            image::Rgb(if ink { [0; 3] } else { [255; 3] })
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn windows_reads_a_word_where_it_has_a_language_for_it() {
        match read(&block_text()) {
            Ok(t) => assert_eq!(t.trim(), "TEXT"),
            // A PC without recognition says so instead of failing.
            Err(e) => assert_eq!(e, OcrError::NoLanguage),
        }
    }
}
