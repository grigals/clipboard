//! The screen snip: a still picture of every screen, a box dragged over it, and a magnifier
//! that shows the pixels under the pointer. The chosen part goes on the clipboard as a picture.

use crate::engine::clipboard;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "PasteHistory.Snip";
/// Pixels shown across the magnifier; odd, so one sits in the middle.
const LENS_CELLS: i32 = 15;
/// How large one screen pixel is drawn in the magnifier at 100 % scaling.
const LENS_CELL: f32 = 8.0;
/// Space between the pointer and the magnifier, at 100 % scaling.
const LENS_GAP: f32 = 24.0;
/// The line under the magnifier with the position and colour.
const INFO_HEIGHT: f32 = 24.0;
const FONT_SIZE: f32 = 12.0;
/// How much of the screen's brightness is kept outside the box, out of 256.
const DIM: u16 = 128;
/// Lets a menu that has just closed leave the screen before the picture is taken.
const SETTLE: Duration = Duration::from_millis(150);
/// How far an arrow key moves the pointer with Shift held.
const BIG_STEP: i32 = 10;
const PANEL: COLORREF = rgb(32, 32, 32);
const WHITE: COLORREF = rgb(255, 255, 255);
const BLACK: COLORREF = rgb(0, 0, 0);

static RUNNING: AtomicBool = AtomicBool::new(false);

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

/// "#5B8CFF" as a GDI colour; anything else gives the default accent.
fn accent_colour(hex: &str) -> COLORREF {
    let v = hex
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .unwrap_or(0x5B8CFF);
    rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// A box on the screen: left, top and size in pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Area {
    /// The box between two pixels, both of them inside it.
    fn between(a: (i32, i32), b: (i32, i32)) -> Area {
        let (x, y) = (a.0.min(b.0), a.1.min(b.1));
        Area {
            x,
            y,
            w: a.0.max(b.0) - x + 1,
            h: a.1.max(b.1) - y + 1,
        }
    }

    fn rect(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }

    fn grow(self, by: i32) -> Area {
        Area {
            x: self.x - by,
            y: self.y - by,
            w: self.w + 2 * by,
            h: self.h + 2 * by,
        }
    }
}

/// Where a box of `size` goes beside the pointer: below and right, flipped to stay inside `bounds`.
fn beside(p: (i32, i32), size: (i32, i32), bounds: Area, gap: i32) -> (i32, i32) {
    let along = |p: i32, len: i32, lo: i32, hi: i32| {
        if p + gap + len <= hi {
            p + gap
        } else if p - gap - len >= lo {
            p - gap - len
        } else {
            (hi - len).max(lo)
        }
    };
    (
        along(p.0, size.0, bounds.x, bounds.x + bounds.w),
        along(p.1, size.1, bounds.y, bounds.y + bounds.h),
    )
}

/// The part of `area` inside a `w` × `h` picture as top-down RGBA, from top-down BGRX pixels.
fn crop(px: &[u8], w: i32, h: i32, area: Area) -> Option<(u32, u32, Vec<u8>)> {
    let x0 = area.x.max(0);
    let y0 = area.y.max(0);
    let x1 = (area.x + area.w).min(w);
    let y1 = (area.y + area.h).min(h);
    if x1 <= x0 || y1 <= y0 || px.len() < (w * h * 4) as usize {
        return None;
    }
    let mut out = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
    for y in y0..y1 {
        let row = &px[((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize];
        for &[b, g, r, _] in row.as_chunks::<4>().0 {
            out.extend([r, g, b, 255]);
        }
    }
    Some(((x1 - x0) as u32, (y1 - y0) as u32, out))
}

fn colour_name(b: u8, g: u8, r: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn png(w: u32, h: u32, rgba: Vec<u8>) -> Option<Vec<u8>> {
    let img = image::RgbaImage::from_raw(w, h, rgba)?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

// ---------------------------------------------------------------- GDI pieces

/// A top-down 32-bit picture held by a memory device context.
struct Canvas {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Option<Canvas> {
        if w <= 0 || h <= 0 {
            return None;
        }
        // SAFETY: `info` is a plain structure with its size set; the handles are checked and freed by Drop.
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp);
            Some(Canvas {
                dc,
                bmp,
                old,
                bits: bits as *mut u8,
                w,
                h,
            })
        }
    }

    fn pixels(&self) -> &[u8] {
        // SAFETY: the section holds w × h four-byte pixels and lives as long as `self`.
        unsafe { std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize) }
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in `pixels`, and `&mut self` keeps the slice unique.
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize) }
    }

    fn pixel(&self, x: i32, y: i32) -> Option<(u8, u8, u8)> {
        if !(0..self.w).contains(&x) || !(0..self.h).contains(&y) {
            return None;
        }
        let i = ((y * self.w + x) * 4) as usize;
        let p = &self.pixels()[i..i + 4];
        Some((p[0], p[1], p[2]))
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the handles were made in `new` and are freed once, the bitmap after it leaves the DC.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

/// A GDI object deleted when dropped.
struct Gdi(HGDIOBJ);
impl Drop for Gdi {
    fn drop(&mut self) {
        // SAFETY: the object is ours, made by one of the Create calls, and no longer selected.
        unsafe { DeleteObject(self.0) };
    }
}

fn fill(dc: HDC, a: Area, c: COLORREF) {
    // SAFETY: the brush lives for the call and is freed by `Gdi`.
    unsafe {
        let b = Gdi(CreateSolidBrush(c));
        FillRect(dc, &a.rect(), b.0);
    }
}

/// A frame `t` pixels thick just inside `a`.
fn frame(dc: HDC, a: Area, t: i32, c: COLORREF) {
    for side in [
        Area { h: t, ..a },
        Area {
            y: a.y + a.h - t,
            h: t,
            ..a
        },
        Area { w: t, ..a },
        Area {
            x: a.x + a.w - t,
            w: t,
            ..a
        },
    ] {
        fill(dc, side, c);
    }
}

fn text(dc: HDC, a: Area, s: &str, c: COLORREF) {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    let mut r = a.rect();
    // SAFETY: `v` and `r` outlive the call, and the length is that of `v`.
    unsafe {
        SetTextColor(dc, c);
        SetBkMode(dc, TRANSPARENT as _);
        DrawTextW(
            dc,
            v.as_mut_ptr(),
            v.len() as i32,
            &mut r,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
}

fn font(scale: f32) -> Gdi {
    let face = crate::win::w("Segoe UI");
    // SAFETY: the face name ends with NUL and outlives the call.
    Gdi(unsafe {
        CreateFontW(
            -(FONT_SIZE * scale).round() as i32,
            0,
            0,
            0,
            FW_SEMIBOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            0,
            face.as_ptr(),
        )
    })
}

// ---------------------------------------------------------------- the overlay

struct Overlay {
    hwnd: HWND,
    shot: Canvas,
    dim: Canvas,
    /// The top-left corner of all screens together, in screen coordinates.
    origin: (i32, i32),
    /// The pointer, in the overlay's own coordinates.
    at: (i32, i32),
    anchor: Option<(i32, i32)>,
    /// The screen the pointer is on, in the overlay's coordinates, and its scaling.
    screen: Area,
    scale: f32,
    accent: COLORREF,
    chosen: Option<Area>,
}

/// What a message leads to once the overlay is no longer borrowed.
enum Then {
    Nothing,
    Close,
}

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
}

impl Overlay {
    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn selection(&self) -> Option<Area> {
        self.anchor.map(|a| Area::between(a, self.at))
    }

    fn lens(&self) -> (Area, Area) {
        let side = LENS_CELLS * self.px(LENS_CELL);
        let info = self.px(INFO_HEIGHT);
        let (x, y) = beside(self.at, (side, side + info), self.screen, self.px(LENS_GAP));
        (
            Area {
                x,
                y,
                w: side,
                h: side,
            },
            Area {
                x,
                y: y + side,
                w: side,
                h: info,
            },
        )
    }

    fn size_label(&self, sel: Area) -> Area {
        let (w, h) = (self.px(96.0), self.px(INFO_HEIGHT));
        let y = if sel.y - h - self.px(6.0) >= self.screen.y {
            sel.y - h - self.px(6.0)
        } else {
            sel.y + self.px(6.0)
        };
        Area { x: sel.x, y, w, h }
    }

    /// Everything drawn over the still picture; it is redrawn when it moves.
    fn marks(&self) -> Vec<Area> {
        let (lens, info) = self.lens();
        let mut v = vec![lens.grow(self.px(2.0)), info.grow(self.px(2.0))];
        if let Some(sel) = self.selection() {
            v.push(sel.grow(self.px(2.0)));
            v.push(self.size_label(sel));
        }
        v
    }

    fn update(&mut self, change: impl FnOnce(&mut Overlay)) {
        let before = self.marks();
        change(self);
        let (m, scale) = monitor(self.at.0 + self.origin.0, self.at.1 + self.origin.1);
        self.screen = Area {
            x: m.x - self.origin.0,
            y: m.y - self.origin.1,
            ..m
        };
        self.scale = scale;
        for a in before.into_iter().chain(self.marks()) {
            // SAFETY: the rectangle is a local that outlives the call.
            unsafe { InvalidateRect(self.hwnd, &a.rect(), 0) };
        }
    }

    fn paint(&self, dc: HDC, r: RECT) {
        let area = Area {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        };
        let Some(back) = Canvas::new(area.w, area.h) else {
            return;
        };
        let b = back.dc;
        // SAFETY: every DC is valid for this call, and the origin shift lets drawing use overlay coordinates.
        unsafe {
            SetViewportOrgEx(b, -area.x, -area.y, null_mut());
            BitBlt(
                b,
                area.x,
                area.y,
                area.w,
                area.h,
                self.dim.dc,
                area.x,
                area.y,
                SRCCOPY,
            );
            if let Some(sel) = self.selection() {
                BitBlt(
                    b,
                    sel.x,
                    sel.y,
                    sel.w,
                    sel.h,
                    self.shot.dc,
                    sel.x,
                    sel.y,
                    SRCCOPY,
                );
                frame(b, sel.grow(self.px(2.0)), self.px(2.0), self.accent);
                let label = self.size_label(sel);
                fill(b, label, PANEL);
                let f = font(self.scale);
                let old = SelectObject(b, f.0);
                text(b, label, &format!("{} × {}", sel.w, sel.h), WHITE);
                SelectObject(b, old);
            }
            self.paint_lens(b);
            BitBlt(
                dc, area.x, area.y, area.w, area.h, b, area.x, area.y, SRCCOPY,
            );
        }
    }

    fn paint_lens(&self, b: HDC) {
        let (lens, info) = self.lens();
        let cell = self.px(LENS_CELL);
        let half = LENS_CELLS / 2;
        let (sx, sy) = (self.at.0 - half, self.at.1 - half);
        // Only the part of the source inside the picture; the rest stays dark.
        let x0 = sx.max(0);
        let y0 = sy.max(0);
        let x1 = (sx + LENS_CELLS).min(self.shot.w);
        let y1 = (sy + LENS_CELLS).min(self.shot.h);
        fill(b, lens, PANEL);
        // SAFETY: both DCs are valid for this call.
        unsafe {
            if x1 > x0 && y1 > y0 {
                SetStretchBltMode(b, COLORONCOLOR);
                StretchBlt(
                    b,
                    lens.x + (x0 - sx) * cell,
                    lens.y + (y0 - sy) * cell,
                    (x1 - x0) * cell,
                    (y1 - y0) * cell,
                    self.shot.dc,
                    x0,
                    y0,
                    x1 - x0,
                    y1 - y0,
                    SRCCOPY,
                );
            }
        }
        let middle = Area {
            x: lens.x + half * cell,
            y: lens.y + half * cell,
            w: cell,
            h: cell,
        };
        let t = self.px(1.0).max(1);
        frame(b, middle.grow(t), t, BLACK);
        frame(b, middle, t, WHITE);
        frame(b, lens.grow(self.px(2.0)), self.px(2.0), self.accent);
        fill(b, info.grow(self.px(2.0)), self.accent);
        fill(b, info, PANEL);
        let (sx, sy) = (self.at.0 + self.origin.0, self.at.1 + self.origin.1);
        let colour = self
            .shot
            .pixel(self.at.0, self.at.1)
            .map(|(b, g, r)| colour_name(b, g, r))
            .unwrap_or_default();
        let f = font(self.scale);
        // SAFETY: the font lives until after it is unselected.
        unsafe {
            let old = SelectObject(b, f.0);
            text(b, info, &format!("{sx}, {sy}   {colour}"), WHITE);
            SelectObject(b, old);
        }
    }

    fn key(&mut self, vk: u16) -> Then {
        // SAFETY: plain call without pointers.
        let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
        let step = if shift { BIG_STEP } else { 1 };
        let (dx, dy) = match vk {
            VK_ESCAPE => return Then::Close,
            VK_RETURN | VK_SPACE => return self.press(),
            VK_LEFT => (-step, 0),
            VK_RIGHT => (step, 0),
            VK_UP => (0, -step),
            VK_DOWN => (0, step),
            _ => return Then::Nothing,
        };
        let (x, y) = (self.at.0 + dx, self.at.1 + dy);
        // Moving the real pointer keeps mouse and keys in step; WM_MOUSEMOVE follows.
        // SAFETY: plain call without pointers.
        unsafe { SetCursorPos(x + self.origin.0, y + self.origin.1) };
        Then::Nothing
    }

    /// Enter or a click: the first sets one corner, the second takes the box.
    fn press(&mut self) -> Then {
        match self.anchor {
            None => {
                let at = self.at;
                self.update(|o| o.anchor = Some(at));
                Then::Nothing
            }
            Some(_) => self.take(),
        }
    }

    fn take(&mut self) -> Then {
        self.chosen = self.selection();
        Then::Close
    }
}

/// The screen holding a point, in screen coordinates, and its scaling.
fn monitor(x: i32, y: i32) -> (Area, f32) {
    // SAFETY: `info` is a plain structure with its size set, and all pointers are to locals.
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut info);
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r = info.rcMonitor;
        (
            Area {
                x: r.left,
                y: r.top,
                w: r.right - r.left,
                h: r.bottom - r.top,
            },
            dx as f32 / 96.0,
        )
    }
}

fn point(lp: LPARAM) -> (i32, i32) {
    (
        (lp & 0xFFFF) as i16 as i32,
        ((lp >> 16) & 0xFFFF) as i16 as i32,
    )
}

fn with<R>(f: impl FnOnce(&mut Overlay) -> R) -> Option<R> {
    OVERLAY.with(|o| o.borrow_mut().as_mut().map(f))
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a valid window on the thread that made it; the overlay is
    // never borrowed across a call that could send a message back here.
    unsafe {
        let then = match msg {
            WM_MOUSEMOVE => with(|o| {
                let at = point(lp);
                o.update(|o| o.at = at);
                Then::Nothing
            }),
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                with(|o| {
                    let at = point(lp);
                    o.update(|o| {
                        o.at = at;
                        o.anchor = Some(at);
                    });
                    Then::Nothing
                })
            }
            WM_LBUTTONUP => {
                ReleaseCapture();
                with(|o| {
                    let at = point(lp);
                    o.update(|o| o.at = at);
                    // A click without a drag starts over instead of taking one pixel.
                    match o.anchor {
                        Some(a) if a != at => o.take(),
                        _ => Then::Nothing,
                    }
                })
            }
            // The right button lets go of the box, or leaves when there is none.
            WM_RBUTTONUP => with(|o| {
                if o.anchor.is_some() {
                    o.update(|o| o.anchor = None);
                    Then::Nothing
                } else {
                    Then::Close
                }
            }),
            WM_KEYDOWN => with(|o| o.key(wp as u16)),
            WM_KILLFOCUS => Some(Then::Close),
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                with(|o| o.paint(dc, ps.rcPaint));
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return 0;
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        };
        if let Some(Then::Close) = then {
            DestroyWindow(hwnd);
        }
        0
    }
}

/// Takes a still picture of all screens together.
fn grab(origin: (i32, i32), w: i32, h: i32) -> Option<Canvas> {
    let shot = Canvas::new(w, h)?;
    // SAFETY: the screen DC is released after the copy, and the canvas DC is valid.
    unsafe {
        let screen = GetDC(null_mut());
        let ok = BitBlt(
            shot.dc,
            0,
            0,
            w,
            h,
            screen,
            origin.0,
            origin.1,
            SRCCOPY | CAPTUREBLT,
        );
        ReleaseDC(null_mut(), screen);
        (ok != 0).then_some(shot)
    }
}

fn dimmed(shot: &Canvas) -> Option<Canvas> {
    let mut dim = Canvas::new(shot.w, shot.h)?;
    for (d, s) in dim.pixels_mut().iter_mut().zip(shot.pixels()) {
        *d = ((*s as u16 * DIM) >> 8) as u8;
    }
    Some(dim)
}

/// Shows the overlay and waits for a box; `None` when the person leaves without one.
fn choose(accent: COLORREF) -> Option<(u32, u32, Vec<u8>)> {
    // SAFETY: the class name and structures outlive the calls that use them, and the window and
    // its message loop stay on this thread.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let origin = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        let (w, h) = (
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        let shot = grab(origin, w, h)?;
        let dim = dimmed(&shot)?;
        let inst = GetModuleHandleW(null());
        let class = crate::win::w(CLASS);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(overlay_proc);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_CROSS);
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            crate::win::w("Screen snip").as_ptr(),
            WS_POPUP,
            origin.0,
            origin.1,
            w,
            h,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        let (screen, scale) = monitor(p.x, p.y);
        OVERLAY.with(|o| {
            *o.borrow_mut() = Some(Overlay {
                hwnd,
                shot,
                dim,
                origin,
                at: (p.x - origin.0, p.y - origin.1),
                anchor: None,
                screen: Area {
                    x: screen.x - origin.0,
                    y: screen.y - origin.1,
                    ..screen
                },
                scale,
                accent,
                chosen: None,
            })
        });
        ShowWindow(hwnd, SW_SHOW);
        crate::win::front(hwnd);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let o = OVERLAY.with(|o| o.borrow_mut().take())?;
        let area = o.chosen?;
        crop(o.shot.pixels(), o.shot.w, o.shot.h, area)
    }
}

/// Opens the snip on a thread of its own, unless one is already open. The picture is put on
/// the clipboard for `owner`, so the history keeps it like any other copied picture.
pub fn start(owner: isize, accent: &str) {
    if RUNNING.swap(true, SeqCst) {
        return;
    }
    let accent = accent_colour(accent);
    std::thread::spawn(move || {
        std::thread::sleep(SETTLE);
        run(owner as HWND, accent);
        RUNNING.store(false, SeqCst);
    });
}

/// For checks (`--snip`): the snip on its own, returning once it closes.
pub fn alone() {
    run(null_mut(), accent_colour(""));
}

fn run(owner: HWND, accent: COLORREF) {
    if let Some((w, h, rgba)) = choose(accent)
        && let Some(png) = png(w, h, rgba)
    {
        clipboard::write_picture(owner, &png);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_holds_both_corner_pixels_whichever_way_it_is_dragged() {
        let a = Area::between((10, 20), (12, 25));
        assert_eq!(a, Area::between((12, 25), (10, 20)));
        assert_eq!(
            a,
            Area {
                x: 10,
                y: 20,
                w: 3,
                h: 6
            }
        );
    }

    #[test]
    fn the_magnifier_sits_below_right_of_the_pointer() {
        let screen = Area {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        assert_eq!(beside((100, 100), (120, 144), screen, 24), (124, 124));
    }

    #[test]
    fn the_magnifier_flips_at_the_screen_edge() {
        let screen = Area {
            x: 1920,
            y: 0,
            w: 1920,
            h: 1080,
        };
        assert_eq!(
            beside((3830, 1070), (120, 144), screen, 24),
            (3830 - 24 - 120, 1070 - 24 - 144)
        );
    }

    #[test]
    fn a_crop_turns_bgr_into_solid_rgba() {
        // A 2 × 2 picture: blue, green / red, white.
        let px = [
            255, 0, 0, 0, 0, 255, 0, 0, //
            0, 0, 255, 0, 255, 255, 255, 0,
        ];
        let area = Area {
            x: 1,
            y: 0,
            w: 1,
            h: 2,
        };
        let (w, h, rgba) = crop(&px, 2, 2, area).unwrap();
        assert_eq!((w, h), (1, 2));
        assert_eq!(rgba, vec![0, 255, 0, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn a_crop_outside_the_picture_gives_nothing() {
        let px = [0u8; 16];
        let area = Area {
            x: 5,
            y: 5,
            w: 2,
            h: 2,
        };
        assert!(crop(&px, 2, 2, area).is_none());
    }

    #[test]
    fn colours_read_as_hex() {
        assert_eq!(colour_name(0xFF, 0x8C, 0x5B), "#5B8CFF");
        assert_eq!(accent_colour("#5B8CFF"), rgb(0x5B, 0x8C, 0xFF));
        assert_eq!(accent_colour("nonsense"), rgb(0x5B, 0x8C, 0xFF));
    }
}
