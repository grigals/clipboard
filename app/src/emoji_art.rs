//! Colour emoji pictures, drawn with Windows' own emoji font on a thread of their own.
//!
//! egui's fonts only have black-and-white emoji, so DirectWrite draws each one once into a
//! picture that the popup keeps.

use egui::ColorImage;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
    ID2D1Factory,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
    IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapCacheOnLoad,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::w;

/// The emoji's size within its square picture: the font's lines are taller than its emoji.
const FONT_SHARE: f32 = 0.78;
/// Bigger pictures than this are never asked for.
const MAX_PX: u32 = 512;

/// One emoji at one size in pixels.
pub type Key = (String, u32);
/// `None` when Windows couldn't draw it; the popup then uses its own font.
pub type Drawn = (Key, Option<ColorImage>);

pub struct Art {
    ask: Sender<Key>,
    done: Arc<Mutex<Vec<Drawn>>>,
}

impl Art {
    /// Starts the drawing thread, which wakes `ctx` after each picture.
    pub fn new(ctx: egui::Context) -> Art {
        let (ask, todo) = channel::<Key>();
        let done = Arc::new(Mutex::new(Vec::new()));
        let out = done.clone();
        // Without the thread nothing is drawn, and the popup uses its own font instead.
        let _ = std::thread::Builder::new()
            .name("emoji pictures".into())
            .spawn(move || work(todo, out, ctx));
        Art { ask, done }
    }

    pub fn ask(&self, text: &str, px: u32) {
        // A closed thread only means plain emoji from egui's font.
        let _ = self.ask.send((text.to_string(), px.clamp(1, MAX_PX)));
    }

    /// What was drawn since the last call.
    pub fn take(&self) -> Vec<Drawn> {
        std::mem::take(&mut *self.done.lock())
    }
}

fn work(todo: Receiver<Key>, done: Arc<Mutex<Vec<Drawn>>>, ctx: egui::Context) {
    let painter = Painter::new();
    for key in todo {
        let img = painter.as_ref().and_then(|p| p.draw(&key.0, key.1));
        done.lock().push((key, img));
        ctx.request_repaint();
    }
}

struct Painter {
    wic: IWICImagingFactory,
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
}

impl Painter {
    fn new() -> Option<Painter> {
        // SAFETY: COM is started once on this thread, which owns every object made here.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            Some(Painter {
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?,
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?,
                dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?,
            })
        }
    }

    /// The emoji in colour, centred in a square of `px` pixels.
    fn draw(&self, text: &str, px: u32) -> Option<ColorImage> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let side = px as f32;
        let mut pixels = vec![0u8; px as usize * px as usize * 4];
        // SAFETY: every pointer is to a local that outlives the call, and `pixels` is exactly
        // `px` rows of `px * 4` bytes, the size of the bitmap it is copied from.
        unsafe {
            let bitmap = self
                .wic
                .CreateBitmap(px, px, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
                .ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let target = self.d2d.CreateWicBitmapRenderTarget(&bitmap, &props).ok()?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let format = self
                .dw
                .CreateTextFormat(
                    w!("Segoe UI Emoji"),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    side * FONT_SHARE,
                    w!("en-us"),
                )
                .ok()?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER).ok()?;
            format
                .SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)
                .ok()?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
            let ink = D2D1_COLOR_F {
                r: 0.5,
                g: 0.5,
                b: 0.5,
                a: 1.0,
            };
            let brush = target.CreateSolidColorBrush(&ink, None).ok()?;
            let room = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: side,
                bottom: side,
            };
            target.BeginDraw();
            target.Clear(Some(&D2D1_COLOR_F::default()));
            target.DrawText(
                &wide,
                &format,
                &room,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            target.EndDraw(None, None).ok()?;
            bitmap
                .CopyPixels(std::ptr::null(), px * 4, &mut pixels)
                .ok()?;
        }
        Some(to_rgba(px as usize, pixels))
    }
}

/// Windows keeps blue first; egui wants red first. Both are premultiplied.
fn to_rgba(side: usize, mut bgra: Vec<u8>) -> ColorImage {
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    ColorImage::from_rgba_premultiplied([side, side], &bgra)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blue_and_red_change_places() {
        let img = to_rgba(1, vec![10, 20, 30, 255]);
        assert_eq!(img.as_raw(), [30, 20, 10, 255]);
    }

    #[test]
    fn windows_draws_an_emoji_in_colour() {
        let p = Painter::new().expect("DirectWrite");
        let img = p.draw("🔥", 48).expect("a picture");
        let coloured = img
            .as_raw()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|c| c[3] > 200 && c[0].abs_diff(c[1]) > 60);
        assert!(coloured, "the flame should be orange, not grey");
    }
}
