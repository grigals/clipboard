//! Reading from and writing to the Windows clipboard.

use crate::engine::store::Content;
use crate::win::w;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows_sys::Win32::UI::Shell::DragQueryFileW;

const ORIGIN: &str = "PasteHistory.Origin";
const PRIVATE: [&str; 2] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "Clipboard Viewer Ignore",
];
const HISTORY_FLAG: &str = "CanIncludeInClipboardHistory";

fn format_id(name: &str) -> u32 {
    // SAFETY: the name ends with NUL and outlives the call.
    unsafe { RegisterClipboardFormatW(w(name).as_ptr()) }
}

/// Opens the clipboard for as long as it lives.
struct Open;
impl Open {
    fn new(owner: HWND) -> Option<Open> {
        // Another program may be holding it for a moment.
        for _ in 0..20 {
            // SAFETY: no pointers besides the owner window, which may be null.
            if unsafe { OpenClipboard(owner) } != 0 {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        None
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this value exists only while the clipboard is open.
        unsafe { CloseClipboard() };
    }
}

fn has(format: u32) -> bool {
    // SAFETY: plain call without pointers.
    unsafe { IsClipboardFormatAvailable(format) != 0 }
}

fn bytes(format: u32) -> Option<Vec<u8>> {
    // SAFETY: the clipboard is open, so the block stays valid; it is locked while its full size is copied.
    unsafe {
        let h = GetClipboardData(format);
        if h.is_null() {
            return None;
        }
        let n = GlobalSize(h);
        let p = GlobalLock(h) as *const u8;
        if p.is_null() || n == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts(p, n).to_vec();
        GlobalUnlock(h);
        Some(v)
    }
}

fn utf16(b: &[u8]) -> String {
    let u: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&c| c != 0)
        .collect();
    String::from_utf16_lossy(&u)
}

fn until_nul(mut v: Vec<u8>) -> Vec<u8> {
    if let Some(i) = v.iter().position(|&b| b == 0) {
        v.truncate(i);
    }
    v
}

/// Raw pictures are turned into PNG later, off the thread that listens to the keyboard.
pub enum Picture {
    Png(Vec<u8>),
    Dib(Vec<u8>),
}

pub struct Raw {
    pub content: Content,
    pub picture: Option<Picture>,
}

pub struct Wanted {
    pub text: bool,
    pub images: bool,
    pub files: bool,
    pub honour_private: bool,
    pub max_image: usize,
}

/// `None` when there is nothing for us: our own copy, something private, or a kind that is off.
pub fn read(owner: HWND, want: &Wanted) -> Option<Raw> {
    let _open = Open::new(owner)?;
    if has(format_id(ORIGIN)) {
        return None;
    }
    if want.honour_private {
        if PRIVATE.iter().any(|f| has(format_id(f))) {
            return None;
        }
        let flag = format_id(HISTORY_FLAG);
        if has(flag) && bytes(flag).is_some_and(|b| b.iter().take(4).all(|&x| x == 0)) {
            return None;
        }
    }
    let mut content = Content::default();
    if has(CF_HDROP as u32) {
        if !want.files {
            return None;
        }
        // SAFETY: the clipboard is open, and each buffer is as long as the call is told.
        unsafe {
            let h = GetClipboardData(CF_HDROP as u32);
            if !h.is_null() {
                let n = DragQueryFileW(h, u32::MAX, null_mut(), 0);
                for i in 0..n {
                    let len = DragQueryFileW(h, i, null_mut(), 0) as usize;
                    let mut buf = vec![0u16; len + 1];
                    DragQueryFileW(h, i, buf.as_mut_ptr(), buf.len() as u32);
                    content.files.push(String::from_utf16_lossy(&buf[..len]));
                }
            }
        }
        return (!content.files.is_empty()).then_some(Raw {
            content,
            picture: None,
        });
    }
    if has(CF_UNICODETEXT as u32) {
        if let Some(b) = bytes(CF_UNICODETEXT as u32) {
            content.text = utf16(&b).replace("\r\n", "\n");
        }
        if !content.text.trim().is_empty() {
            if !want.text {
                return None;
            }
            content.html = bytes(format_id("HTML Format")).map(until_nul);
            content.rtf = bytes(format_id("Rich Text Format")).map(until_nul);
            return Some(Raw {
                content,
                picture: None,
            });
        }
    }
    if want.images {
        let png = format_id("PNG");
        let picture = if has(png) {
            bytes(png).map(Picture::Png)
        } else {
            None
        }
        .or_else(|| {
            has(CF_DIB as u32)
                .then(|| bytes(CF_DIB as u32))
                .flatten()
                .map(Picture::Dib)
        });
        if let Some(p) = picture {
            let n = match &p {
                Picture::Png(b) | Picture::Dib(b) => b.len(),
            };
            // An uncompressed picture is several times its PNG.
            if n <= want.max_image * 8 {
                return Some(Raw {
                    content: Content::default(),
                    picture: Some(p),
                });
            }
        }
    }
    None
}

pub fn to_png(p: Picture) -> Option<Vec<u8>> {
    match p {
        Picture::Png(b) => image::load_from_memory_with_format(&b, image::ImageFormat::Png)
            .ok()
            .map(|_| b),
        Picture::Dib(b) => {
            let dec =
                image::codecs::bmp::BmpDecoder::new_without_file_header(std::io::Cursor::new(b))
                    .ok()?;
            let img = image::DynamicImage::from_decoder(dec).ok()?;
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).ok()?;
            Some(out.into_inner())
        }
    }
}

/// A 32-bit, bottom-up picture as programs expect it on the clipboard.
pub fn to_dib(png: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let (wd, h) = img.dimensions();
    let mut v = Vec::with_capacity(40 + (wd * h * 4) as usize);
    v.extend(40u32.to_le_bytes());
    v.extend((wd as i32).to_le_bytes());
    v.extend((h as i32).to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(32u16.to_le_bytes());
    v.extend(0u32.to_le_bytes());
    v.extend((wd * h * 4).to_le_bytes());
    v.extend([0u8; 16]);
    for y in (0..h).rev() {
        for x in 0..wd {
            let p = img.get_pixel(x, y).0;
            v.extend([p[2], p[1], p[0], p[3]]);
        }
    }
    Some(v)
}

fn put(format: u32, data: &[u8]) -> bool {
    // SAFETY: the block is as large as the copy, is locked meanwhile, and is freed only if Windows did not take it.
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1));
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        GlobalUnlock(h);
        if SetClipboardData(format, h as HANDLE).is_null() {
            GlobalFree(h);
            return false;
        }
        true
    }
}

fn wide_bytes(s: &str) -> Vec<u8> {
    w(s).iter().flat_map(|c| c.to_le_bytes()).collect()
}

pub fn drop_files(files: &[String]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend(20u32.to_le_bytes());
    v.extend([0u8; 12]);
    v.extend(1u32.to_le_bytes());
    for f in files {
        v.extend(wide_bytes(f));
    }
    v.extend([0, 0]);
    v
}

/// Puts a clip back. `plain` leaves the formatting out.
pub fn write(owner: HWND, c: &Content, plain: bool) -> bool {
    let dib = c.png.as_deref().and_then(to_dib);
    let Some(_open) = Open::new(owner) else {
        return false;
    };
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() };
    put(format_id(ORIGIN), &[1]);
    if let Some(png) = &c.png {
        let a = put(format_id("PNG"), png);
        let b = dib.is_some_and(|d| put(CF_DIB as u32, &d));
        return a || b;
    }
    if !c.files.is_empty() && !plain {
        return put(CF_HDROP as u32, &drop_files(&c.files));
    }
    if !plain {
        for (name, data) in [("HTML Format", &c.html), ("Rich Text Format", &c.rtf)] {
            if let Some(d) = data {
                let mut d = d.clone();
                d.push(0);
                put(format_id(name), &d);
            }
        }
    }
    put(
        CF_UNICODETEXT as u32,
        &wide_bytes(&c.text.replace("\r\n", "\n").replace('\n', "\r\n")),
    )
}

/// Puts a new picture, such as a screen snip, on the clipboard. Unlike `write` it isn't
/// marked as our own, so the history keeps it.
pub fn write_picture(owner: HWND, png: &[u8]) -> bool {
    let dib = to_dib(png);
    let Some(_open) = Open::new(owner) else {
        return false;
    };
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() };
    let a = put(format_id("PNG"), png);
    let b = dib.is_some_and(|d| put(CF_DIB as u32, &d));
    a || b
}

/// The text on the clipboard right now.
pub fn current_text(owner: HWND) -> Option<String> {
    let _open = Open::new(owner)?;
    if !has(CF_UNICODETEXT as u32) {
        return None;
    }
    bytes(CF_UNICODETEXT as u32).map(|b| utf16(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_survives_the_round_trip() {
        let img = image::RgbaImage::from_fn(7, 5, |x, y| {
            image::Rgba([x as u8 * 30, y as u8 * 50, 90, 255])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        let dib = to_dib(out.get_ref()).unwrap();
        assert_eq!(dib.len(), 40 + 7 * 5 * 4);
        let png = to_png(Picture::Dib(dib)).unwrap();
        let back = image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!(back.dimensions(), (7, 5));
        assert_eq!(back.get_pixel(3, 4).0, [90, 200, 90]);
    }

    #[test]
    fn copied_files_are_laid_out_as_windows_expects() {
        let v = drop_files(&["C:\\a".into(), "D:\\b".into()]);
        assert_eq!(&v[..4], &20u32.to_le_bytes());
        assert_eq!(utf16(&v[20..]), "C:\\a");
        assert_eq!(&v[v.len() - 4..], &[0, 0, 0, 0]);
    }
}
