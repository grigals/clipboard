//! Everything Windows: the background listener, shortcuts, tray icon, glass and pasting.

use crate::engine::clipboard;
use crate::engine::config::{Action, Config, Glass, MAX_OPEN_KEYS, Place, Shortcuts};
use crate::engine::shared::{Goto, Shared};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardOwner, RemoveClipboardFormatListener,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, SetDllDirectoryW};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "PasteHistory.Background";
pub const POPUP_TITLE: &str = "Clipboard Popup";
pub const MENU_TITLE: &str = "Clipboard Menu";

pub const WM_REKEY: u32 = WM_APP + 1;
pub const WM_SHOW: u32 = WM_APP + 2;
pub const WM_PAUSE_KEYS: u32 = WM_APP + 3;
pub const WM_QUIT_ALL: u32 = WM_APP + 4;
/// The icon's number in the program (see build.rs).
const ICON: usize = 1;
const WM_TRAY: u32 = WM_APP + 10;

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();
static CAPTURES: OnceLock<parking_lot::Mutex<mpsc::Sender<(clipboard::Raw, String)>>> =
    OnceLock::new();

/// Libraries never come from the current folder.
pub fn safe_loading() {
    let none = w("");
    // SAFETY: an empty, NUL-ended string that outlives the call.
    unsafe { SetDllDirectoryW(none.as_ptr()) };
}

pub fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn h(v: isize) -> HWND {
    v as HWND
}

pub fn post(s: &Shared, msg: u32) {
    let hw = s.hidden_hwnd.load(SeqCst);
    if hw != 0 {
        // SAFETY: the window may be gone by now; Windows then only reports an error.
        unsafe { PostMessageW(h(hw), msg, 0, 0) };
    }
}

// ---------------------------------------------------------------- shortcuts

const NAMED: &[(&str, u16)] = &[
    ("Space", VK_SPACE),
    ("Tab", VK_TAB),
    ("Enter", VK_RETURN),
    ("Insert", VK_INSERT),
    ("Delete", VK_DELETE),
    ("Home", VK_HOME),
    ("End", VK_END),
    ("PageUp", VK_PRIOR),
    ("PageDown", VK_NEXT),
    ("Up", VK_UP),
    ("Down", VK_DOWN),
    ("Left", VK_LEFT),
    ("Right", VK_RIGHT),
    ("`", VK_OEM_3),
    ("-", VK_OEM_MINUS),
    ("=", VK_OEM_PLUS),
    (",", VK_OEM_COMMA),
    (".", VK_OEM_PERIOD),
];

fn key_name(vk: u16) -> Option<String> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some((vk as u8 as char).to_string()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        _ => NAMED.iter().find(|n| n.1 == vk).map(|n| n.0.to_string()),
    }
}

fn key_code(name: &str) -> Option<u16> {
    let up = name.to_ascii_uppercase();
    if up.len() == 1 && up.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(up.as_bytes()[0] as u16);
    }
    if let Some(n) = up.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    NAMED
        .iter()
        .find(|n| n.0.eq_ignore_ascii_case(name))
        .map(|n| n.1)
}

/// "Ctrl+Shift+C" as modifiers and a key. A bare key is only allowed for F1–F24.
pub fn parse_keys(s: &str) -> Option<(u32, u16)> {
    let mut mods = 0;
    let mut key = None;
    for p in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "alt" => mods |= MOD_ALT,
            "win" => mods |= MOD_WIN,
            _ if key.is_none() => key = Some(key_code(p)?),
            _ => return None,
        }
    }
    let key = key?;
    let function = (0x70..=0x87).contains(&key);
    (function || mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) != 0).then_some((mods, key))
}

/// The shortcut being held down right now, for the recorder in Settings.
pub fn held_keys() -> Option<String> {
    // Keys Windows keeps, such as Win+V, never reach the window: the hook took them.
    if let Some((mods, vk)) = CATCHER.lock().recorded.take() {
        return keys_text(mods, vk);
    }
    // SAFETY: plain call without pointers.
    let down = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } < 0;
    let key = (0x20u16..=0xDF).find(|&v| !is_modifier(v) && down(v) && key_name(v).is_some())?;
    keys_text(mods_down(), key)
}

/// Modifiers and a key as "Ctrl+Shift+Alt+Win+V", when they make a usable shortcut.
fn keys_text(mods: u32, vk: u16) -> Option<String> {
    let mut parts: Vec<String> = [
        (MOD_CONTROL, "Ctrl"),
        (MOD_SHIFT, "Shift"),
        (MOD_ALT, "Alt"),
        (MOD_WIN, "Win"),
    ]
    .into_iter()
    .filter(|&(m, _)| mods & m != 0)
    .map(|(_, name)| name.to_string())
    .collect();
    parts.push(key_name(vk)?);
    let s = parts.join("+");
    parse_keys(&s).map(|_| s)
}

fn is_modifier(vk: u16) -> bool {
    matches!(
        vk,
        VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN | VK_LSHIFT..=VK_RMENU
    )
}

/// Hotkey numbers: one for each single shortcut, then a run for the open shortcuts.
const PASTE_PLAIN_KEY: i32 = 2;
const LIBRARY_KEY: i32 = 3;
const SNIP_KEY: i32 = 4;
const EMOJI_KEY: i32 = 5;
const OPEN_KEY: i32 = 10;
const OPEN_KEYS: std::ops::Range<i32> = OPEN_KEY..OPEN_KEY + MAX_OPEN_KEYS as i32;

/// Every hotkey number this app may have registered.
fn hotkey_ids() -> impl Iterator<Item = i32> {
    (1..=EMOJI_KEY).chain(OPEN_KEYS)
}

/// The hotkey number for each set shortcut, with its keys; a repeat of earlier keys is left
/// out, because Settings already warns about it and Windows would refuse it anyway.
fn hotkeys(c: &Shortcuts) -> Vec<(i32, String)> {
    c.all()
        .into_iter()
        .filter(|&(slot, _)| !c.repeats(slot))
        .map(|(slot, keys)| {
            let id = match slot.action {
                Action::Open => OPEN_KEY + slot.n as i32,
                Action::PastePlain => PASTE_PLAIN_KEY,
                Action::Library => LIBRARY_KEY,
                Action::Screenshot => SNIP_KEY,
                Action::Emoji => EMOJI_KEY,
            };
            (id, keys.to_string())
        })
        .collect()
}

fn register_keys(hwnd: HWND, s: &Shared) {
    let c = s.cfg().shortcuts.clone();
    let mut bad = vec![];
    let mut taken = vec![];
    let mut caught = vec![];
    for id in hotkey_ids() {
        // SAFETY: called on the thread that owns `hwnd`; no pointers are passed.
        unsafe { UnregisterHotKey(hwnd, id) };
    }
    for (id, keys) in hotkeys(&c) {
        // "Ctrl+V" and "Control+V" are the same keys, though spelled differently.
        let Some((mods, vk)) = parse_keys(&keys).filter(|k| !taken.contains(k)) else {
            bad.push(keys);
            continue;
        };
        taken.push((mods, vk));
        // SAFETY: as above.
        if unsafe { RegisterHotKey(hwnd, id, mods | MOD_NOREPEAT, vk as u32) } == 0 {
            // Windows keeps keys such as Win+V for itself; the keyboard hook still gets them first.
            let id = id as usize;
            caught.push((Caught { id, mods, vk }, keys));
        }
    }
    let (caught, names): (Vec<_>, Vec<_>) = caught.into_iter().unzip();
    if !catch_keys(hwnd, caught) {
        bad.extend(names);
    }
    // Retry for as long as one of them can't be set up.
    // SAFETY: a timer on this thread's own window; no pointers.
    unsafe {
        if bad.is_empty() {
            KillTimer(hwnd, 1);
        } else {
            SetTimer(hwnd, 1, 5000, None);
        }
    }
    let mut p = s.hotkey_problems.lock();
    if *p != bad {
        *p = bad;
        drop(p);
        s.repaint_all();
    }
}

// ---------------------------------------------------------------- shortcuts Windows keeps

/// A key code no keyboard has. Pressed between Win going down and up, it stops Windows
/// taking the lone Win press as "open Start" (and a lone Alt as "open the menu bar").
const MASK_KEY: u16 = 0xE8;

/// A shortcut that `RegisterHotKey` can't have, caught by the keyboard hook instead.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Caught {
    id: usize,
    mods: u32,
    vk: u16,
}

/// What the hook does with one key event.
#[derive(PartialEq, Debug)]
enum Verdict {
    Pass,
    Swallow,
    Fire {
        id: usize,
        mask: bool,
    },
    /// Taken for the shortcut recorder in Settings.
    Record {
        mask: bool,
    },
}

struct Catcher {
    keys: Vec<Caught>,
    /// The caught key while it is down, so its repeats and release are swallowed too.
    held: Option<u16>,
    hwnd: isize,
    /// The hook's thread, or 0 when no hook is set.
    thread: u32,
    /// Settings is recording a shortcut: the hook takes the next Win or Alt shortcut for it.
    recording: bool,
    recorded: Option<(u32, u16)>,
}

static CATCHER: parking_lot::Mutex<Catcher> = parking_lot::Mutex::new(Catcher {
    keys: Vec::new(),
    held: None,
    hwnd: 0,
    thread: 0,
    recording: false,
    recorded: None,
});

/// Decides about `vk` going down or up while exactly `mods` are held.
fn judge(keys: &[Caught], held: &mut Option<u16>, vk: u16, down: bool, mods: u32) -> Verdict {
    if *held == Some(vk) {
        if !down {
            *held = None;
        }
        return Verdict::Swallow;
    }
    if !down {
        return Verdict::Pass;
    }
    match keys.iter().find(|k| k.vk == vk && k.mods == mods) {
        Some(k) => {
            *held = Some(vk);
            Verdict::Fire {
                id: k.id,
                mask: mods & (MOD_WIN | MOD_ALT) != 0,
            }
        }
        None => Verdict::Pass,
    }
}

/// Decides about a key while a shortcut is being recorded. Win and Alt shortcuts are taken
/// here, because Windows acts on some of them (Win+V opens its own clipboard) and moves
/// the focus away before Settings could read them; the rest Settings reads itself.
fn judge_recording(held: &mut Option<u16>, vk: u16, down: bool, mods: u32) -> Verdict {
    if *held == Some(vk) {
        if !down {
            *held = None;
        }
        return Verdict::Swallow;
    }
    let shortcut = mods & (MOD_WIN | MOD_ALT) != 0 && !is_modifier(vk) && key_name(vk).is_some();
    if !down || !shortcut {
        return Verdict::Pass;
    }
    *held = Some(vk);
    Verdict::Record { mask: true }
}

fn mods_down() -> u32 {
    // SAFETY: plain call without pointers.
    let down = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } < 0;
    [
        (VK_CONTROL, MOD_CONTROL),
        (VK_SHIFT, MOD_SHIFT),
        (VK_MENU, MOD_ALT),
        (VK_LWIN, MOD_WIN),
        (VK_RWIN, MOD_WIN),
    ]
    .into_iter()
    .filter(|&(vk, _)| down(vk))
    .fold(0, |m, (_, f)| m | f)
}

unsafe extern "system" fn key_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: for HC_ACTION, `lp` points to a key event that Windows keeps alive for this call.
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(lp as *const KBDLLHOOKSTRUCT);
            // Typed keys only: the mask key and pasting come back through here too.
            if k.flags & LLKHF_INJECTED == 0 {
                let down = matches!(wp as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let (vk, mods) = (k.vkCode as u16, mods_down());
                let (verdict, hwnd) = {
                    let mut c = CATCHER.lock();
                    let c = &mut *c;
                    let v = if c.recording {
                        judge_recording(&mut c.held, vk, down, mods)
                    } else {
                        judge(&c.keys, &mut c.held, vk, down, mods)
                    };
                    if let Verdict::Record { .. } = v {
                        c.recorded = Some((mods, vk));
                    }
                    (v, c.hwnd)
                };
                let mask = |on: bool| {
                    if on {
                        let mut m = [key(MASK_KEY, false), key(MASK_KEY, true)];
                        SendInput(2, m.as_mut_ptr(), std::mem::size_of::<INPUT>() as i32);
                    }
                };
                match verdict {
                    Verdict::Pass => {}
                    Verdict::Swallow => return 1,
                    Verdict::Record { mask: on } => {
                        mask(on);
                        return 1;
                    }
                    Verdict::Fire { id, mask: on } => {
                        mask(on);
                        PostMessageW(h(hwnd), WM_HOTKEY, id, 0);
                        return 1;
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

/// Gives `keys` to the hook: it is set with the first and removed with the last.
fn catch_keys(hwnd: HWND, keys: Vec<Caught>) -> bool {
    set_hook(hwnd, keys, false)
}

/// Keeps the hook while Settings records a shortcut, so keys Windows keeps can be recorded.
fn record_keys(hwnd: HWND) -> bool {
    set_hook(hwnd, vec![], true)
}

fn set_hook(hwnd: HWND, keys: Vec<Caught>, recording: bool) -> bool {
    let mut c = CATCHER.lock();
    c.hwnd = hwnd as isize;
    c.held = None;
    c.recording = recording;
    c.recorded = None;
    if keys.is_empty() && !recording {
        c.keys.clear();
        if c.thread != 0 {
            // SAFETY: plain call without pointers.
            unsafe { PostThreadMessageW(c.thread, WM_QUIT, 0, 0) };
            c.thread = 0;
        }
        return true;
    }
    c.keys = keys;
    if c.thread != 0 {
        return true;
    }
    drop(c);
    let thread = start_hook();
    let mut c = CATCHER.lock();
    match thread {
        Some(t) => c.thread = t,
        None => {
            c.keys.clear();
            c.recording = false;
        }
    }
    thread.is_some()
}

/// The hook gets a thread of its own, so a slow clipboard read never holds up the keyboard
/// (Windows also drops a hook that answers too slowly).
fn start_hook() -> Option<u32> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: `m` outlives the calls that fill it, and the hook is removed on the thread that set it.
        unsafe {
            let mut m: MSG = std::mem::zeroed();
            // Makes the message queue now, so the quit message can't arrive before it exists.
            PeekMessageW(&mut m, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
            let hook =
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), GetModuleHandleW(null()), 0);
            let _ = tx.send((!hook.is_null()).then(|| GetCurrentThreadId()));
            if hook.is_null() {
                return;
            }
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {}
            UnhookWindowsHookEx(hook);
        }
    });
    rx.recv().ok().flatten()
}

// ---------------------------------------------------------------- background window

fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) {
    // SAFETY: `d` is a plain structure for which zero is valid, and it outlives the call.
    unsafe {
        let mut d: NOTIFYICONDATAW = std::mem::zeroed();
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = hwnd;
        d.uID = 1;
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = LoadIconW(GetModuleHandleW(null()), std::ptr::without_provenance(ICON));
        if d.hIcon.is_null() {
            d.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
        }
        for (i, c) in "Clipboard".encode_utf16().enumerate() {
            d.szTip[i] = c;
        }
        Shell_NotifyIconW(action, &d);
    }
}

fn exe_of(hwnd: HWND) -> Option<String> {
    if hwnd.is_null() {
        return None;
    }
    // SAFETY: every pointer is to a local that outlives its call, `buf` is as long as `n` says, and the handle is closed once.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(p);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        path.rsplit('\\').next().map(String::from)
    }
}

/// "EXCEL.EXE" reads better as "Excel".
pub fn friendly(exe: &str) -> String {
    let stem = exe
        .strip_suffix(".exe")
        .or_else(|| exe.strip_suffix(".EXE"))
        .unwrap_or(exe);
    let known = [
        ("code", "VS Code"),
        ("msedge", "Edge"),
        ("chrome", "Chrome"),
        ("winword", "Word"),
        ("powerpnt", "PowerPoint"),
        ("windowsterminal", "Terminal"),
        ("ms-teams", "Teams"),
        ("snippingtool", "Snipping Tool"),
    ];
    if let Some(k) = known.iter().find(|k| k.0 == stem.to_lowercase()) {
        return k.1.into();
    }
    let body = if stem.chars().all(|c| !c.is_lowercase()) {
        stem.to_lowercase()
    } else {
        stem.to_string()
    };
    let mut c = body.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn captured(hwnd: HWND, s: &Shared) {
    // SAFETY: plain calls without pointers.
    unsafe {
        let cfg = s.cfg();
        if cfg.privacy.incognito {
            return;
        }
        let exe = exe_of(GetClipboardOwner())
            .or_else(|| exe_of(GetForegroundWindow()))
            .unwrap_or_default();
        if cfg
            .privacy
            .excluded_apps
            .iter()
            .any(|a| !a.trim().is_empty() && a.trim().eq_ignore_ascii_case(&exe))
        {
            return;
        }
        let want = clipboard::Wanted {
            text: cfg.history.text,
            images: cfg.history.images,
            files: cfg.history.files,
            honour_private: cfg.privacy.honour_private,
            max_image: cfg.history.max_image_mb as usize * 1024 * 1024,
        };
        if let Some(raw) = clipboard::read(hwnd, &want)
            && let Some(tx) = CAPTURES.get()
        {
            let _ = tx.lock().send((raw, friendly(&exe)));
        }
    }
}

unsafe extern "system" fn background_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a valid window on the thread that created it; unknown messages go back untouched.
    unsafe {
        let Some(s) = SHARED.get() else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_CLIPBOARDUPDATE => captured(hwnd, s),
            WM_HOTKEY => match wp as i32 {
                id if OPEN_KEYS.contains(&id) => toggle_popup(s),
                PASTE_PLAIN_KEY => paste_plain(s.clone()),
                LIBRARY_KEY => show_main(s, Goto::Library),
                SNIP_KEY => snip(),
                EMOJI_KEY => toggle_emoji(s),
                _ => {}
            },
            WM_REKEY | WM_TIMER => register_keys(hwnd, s),
            WM_PAUSE_KEYS => {
                KillTimer(hwnd, 1);
                for id in hotkey_ids() {
                    UnregisterHotKey(hwnd, id);
                }
                record_keys(hwnd);
            }
            WM_SHOW => show_main(s, Goto::Library),
            WM_WTSSESSION_CHANGE if wp as u32 == WTS_SESSION_LOCK => {
                if s.cfg().lock.on_windows_lock {
                    s.lock_now();
                }
            }
            WM_QUIT_ALL => quit(s),
            WM_TRAY => match lp as u32 {
                WM_LBUTTONUP => show_main(s, Goto::Library),
                WM_RBUTTONUP => show_menu(s),
                _ => {}
            },
            WM_DESTROY => {
                RemoveClipboardFormatListener(hwnd);
                tray(hwnd, NIM_DELETE);
                PostQuitMessage(0);
            }
            _ => {
                // Explorer restarted: the tray is empty again.
                static TASKBAR: OnceLock<u32> = OnceLock::new();
                if msg
                    == *TASKBAR.get_or_init(|| RegisterWindowMessageW(w("TaskbarCreated").as_ptr()))
                {
                    tray(hwnd, NIM_ADD);
                }
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
        }
        0
    }
}

/// Starts listening: clipboard, shortcuts and tray icon.
pub fn start(s: Arc<Shared>) {
    let _ = SHARED.set(s.clone());
    let (tx, rx) = mpsc::channel::<(clipboard::Raw, String)>();
    let _ = CAPTURES.set(parking_lot::Mutex::new(tx));
    let saver = s.clone();
    std::thread::spawn(move || {
        for (raw, app) in rx {
            let mut c = raw.content;
            if let Some(p) = raw.picture {
                match clipboard::to_png(p) {
                    Some(png)
                        if png.len() <= saver.cfg().history.max_image_mb as usize * 1024 * 1024 =>
                    {
                        c.png = Some(png)
                    }
                    _ => continue,
                }
            }
            let hist = saver.cfg().history.clone();
            saver.with_store(|st| {
                let id = st.add(&c, &app)?;
                st.trim(hist.max_items, hist.keep_days)?;
                Ok(id)
            });
        }
    });
    // SAFETY: the class name and structures outlive the calls that use them, and the window stays on this thread.
    std::thread::spawn(move || unsafe {
        let inst = GetModuleHandleW(null());
        let class = w(CLASS);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(background_proc);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            w("Clipboard Background").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        s.hidden_hwnd.store(hwnd as isize, SeqCst);
        AddClipboardFormatListener(hwnd);
        // Tells when Windows locks, so an encrypted history can lock with it.
        windows_sys::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(
            hwnd,
            windows_sys::Win32::System::RemoteDesktop::NOTIFY_FOR_THIS_SESSION,
        );
        register_keys(hwnd, &s);
        tray(hwnd, NIM_ADD);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    });
}

/// True when this is the only Clipboard; otherwise the other one is asked to show itself.
pub fn only_one() -> bool {
    // SAFETY: the strings and `pid` outlive the calls; a missing window is checked for.
    unsafe {
        // Kept until the program ends.
        CreateMutexW(null(), 0, w("Local\\PasteHistory.Running").as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        let other = FindWindowW(w(CLASS).as_ptr(), null());
        if !other.is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(other, &mut pid);
            AllowSetForegroundWindow(pid);
            PostMessageW(other, WM_SHOW, 0, 0);
        }
        false
    }
}

#[cfg(feature = "installer")]
/// Asks a running Clipboard to close and waits for it.
pub fn close_running() -> bool {
    // A copy that has only just started holds the mutex before its window exists, so wait a little for it.
    let until = Instant::now() + Duration::from_secs(10);
    // SAFETY: the strings and `pid` outlive the calls, and each handle is closed once.
    unsafe {
        let other = loop {
            let o = FindWindowW(w(CLASS).as_ptr(), null());
            if !o.is_null() {
                break o;
            }
            let m = OpenMutexW(0x0010_0000, 0, w("Local\\PasteHistory.Running").as_ptr()); // SYNCHRONIZE
            if m.is_null() {
                return true;
            }
            CloseHandle(m);
            if Instant::now() > until {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let mut pid = 0;
        GetWindowThreadProcessId(other, &mut pid);
        let p = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        PostMessageW(other, WM_QUIT_ALL, 0, 0);
        if p.is_null() {
            std::thread::sleep(Duration::from_millis(1500));
            return true;
        }
        let r = WaitForSingleObject(p, 10_000);
        CloseHandle(p);
        r == WAIT_OBJECT_0
    }
}

pub fn quit(s: &Shared) {
    if s.quit.swap(true, SeqCst) {
        return;
    }
    if s.cfg().privacy.clear_on_exit {
        let _ = s.store.lock().clear_history();
    }
    s.flush_cfg();
    let hidden = s.hidden_hwnd.load(SeqCst);
    if hidden != 0 {
        tray(h(hidden), NIM_DELETE);
    }
    std::process::exit(0);
}

// ---------------------------------------------------------------- windows

/// One of this program's own windows, by title.
pub fn own_window(title: &str) -> isize {
    // SAFETY: the title outlives the loop, and `pid` the call that fills it.
    unsafe {
        let t = w(title);
        let mut at = null_mut();
        loop {
            at = FindWindowExW(null_mut(), at, null(), t.as_ptr());
            if at.is_null() {
                return 0;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(at, &mut pid);
            if pid == GetCurrentProcessId() {
                return at as isize;
            }
        }
    }
}

fn monitor_at(p: POINT) -> (RECT, f32) {
    // SAFETY: `info` is a plain structure with its size set, and all pointers are to locals.
    unsafe {
        let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut info);
        let (mut x, mut y) = (96, 96);
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (info.rcWork, x as f32 / 96.0)
    }
}

pub fn front(hwnd: HWND) {
    // SAFETY: `k` holds as many entries as the call is told.
    unsafe {
        if SetForegroundWindow(hwnd) == 0 {
            // Windows refuses now and then; tapping Alt lifts the block.
            let mut k = [key(VK_MENU, false), key(VK_MENU, true)];
            SendInput(2, k.as_mut_ptr(), std::mem::size_of::<INPUT>() as i32);
            SetForegroundWindow(hwnd);
        }
    }
}

fn is_own(hwnd: HWND) -> bool {
    // SAFETY: `pid` outlives the call.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid == GetCurrentProcessId()
    }
}

/// Is this window in front? `None` while Windows is between two windows.
pub fn in_front(hwnd: isize) -> Option<bool> {
    // SAFETY: plain call without pointers.
    let f = unsafe { GetForegroundWindow() };
    (!f.is_null()).then_some(f as isize == hwnd)
}

/// The window in front, if it belongs to another program.
pub fn other_in_front() -> Option<isize> {
    // SAFETY: plain call without pointers.
    let f = unsafe { GetForegroundWindow() };
    (!f.is_null() && !is_own(f)).then_some(f as isize)
}

pub fn popup_size(c: &Config) -> (f32, f32) {
    let wd = if c.popup.show_preview {
        c.popup.width.max(560)
    } else {
        c.popup.width.min(440)
    };
    (wd as f32, c.popup.height as f32)
}

pub fn toggle_popup(s: &Shared) {
    if s.popup_open.load(SeqCst) {
        hide_popup(s, true);
    } else {
        show_popup(s);
    }
}

/// Like `toggle_popup`, but the popup opens on its emoji list.
fn toggle_emoji(s: &Shared) {
    if s.popup_open.load(SeqCst) {
        hide_popup(s, true);
    } else {
        s.popup_emoji.store(true, SeqCst);
        show_popup(s);
    }
}

/// Where the popup goes: beside the pointer, but always fully on the screen.
pub fn place_in(area: (i32, i32, i32, i32), p: (i32, i32), size: (i32, i32)) -> (i32, i32) {
    let fit = |v: i32, lo: i32, hi: i32| v.min(hi).max(lo);
    let y = if p.1 + 14 + size.1 <= area.3 {
        p.1 + 14
    } else {
        p.1 - 14 - size.1
    };
    (
        fit(p.0 - 24, area.0 + 8, area.2 - size.0 - 8),
        fit(y, area.1 + 8, area.3 - size.1 - 8),
    )
}

pub fn show_popup(s: &Shared) {
    let hwnd = s.popup_hwnd.load(SeqCst);
    if hwnd == 0 {
        return;
    }
    // SAFETY: a window of this program, and pointers only to locals.
    unsafe {
        let fg = GetForegroundWindow();
        // Opened over Clipboard itself there is nothing to paste into; the clip is only copied.
        s.target_hwnd.store(
            if fg.is_null() || is_own(fg) {
                0
            } else {
                fg as isize
            },
            SeqCst,
        );
        let cfg = s.cfg();
        let mut cur = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cur);
        let probe = if cfg.popup.place == Place::Last {
            POINT {
                x: cfg.popup.last_x,
                y: cfg.popup.last_y,
            }
        } else {
            cur
        };
        let (a, scale) = monitor_at(probe);
        let (pw, ph) = popup_size(&cfg);
        let size = (
            ((pw * scale) as i32).min(a.right - a.left - 16),
            ((ph * scale) as i32).min(a.bottom - a.top - 16),
        );
        let area = (a.left, a.top, a.right, a.bottom);
        let (x, y) = match cfg.popup.place {
            Place::Cursor => place_in(area, (cur.x, cur.y), size),
            Place::Center => (
                (a.left + a.right - size.0) / 2,
                (a.top + a.bottom - size.1) / 2,
            ),
            Place::Last => (
                cfg.popup.last_x.min(a.right - size.0).max(a.left),
                cfg.popup.last_y.min(a.bottom - size.1).max(a.top),
            ),
        };
        s.popup_gen.fetch_add(1, SeqCst);
        s.popup_open.store(true, SeqCst);
        // Twice: moving to a screen with another scale resizes the window on the way.
        for _ in 0..2 {
            SetWindowPos(h(hwnd), HWND_TOPMOST, x, y, size.0, size.1, SWP_NOACTIVATE);
        }
        ShowWindow(h(hwnd), SW_SHOW);
        front(h(hwnd));
        s.repaint_all();
    }
}

/// `back` returns to the program the person came from.
pub fn hide_popup(s: &Shared, back: bool) {
    let hwnd = s.popup_hwnd.load(SeqCst);
    if hwnd == 0 || !s.popup_open.swap(false, SeqCst) {
        return;
    }
    // A pin holds this opening only; the next one closes as usual.
    s.popup_pinned.store(false, SeqCst);
    // SAFETY: a window of this program, and `r` outlives the call that fills it.
    unsafe {
        if s.cfg().popup.place == Place::Last {
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(h(hwnd), &mut r) != 0
                && (r.left, r.top) != (s.cfg().popup.last_x, s.cfg().popup.last_y)
            {
                s.change_cfg(|c| {
                    c.popup.last_x = r.left;
                    c.popup.last_y = r.top;
                });
            }
        }
        let t = s.target_hwnd.load(SeqCst);
        if back && t != 0 {
            SetForegroundWindow(h(t));
        }
        ShowWindow(h(hwnd), SW_HIDE);
    }
    s.repaint_all();
}

pub fn show_menu(s: &Shared) {
    let hwnd = s.menu_hwnd.load(SeqCst);
    if hwnd == 0 {
        return;
    }
    // SAFETY: a window of this program, and pointers only to locals.
    unsafe {
        let mut cur = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cur);
        let (a, scale) = monitor_at(cur);
        let size = (
            (crate::ui::traymenu::WIDTH * scale) as i32,
            (crate::ui::traymenu::HEIGHT * scale) as i32,
        );
        let x = (cur.x - size.0 / 2)
            .min(a.right - size.0 - 8)
            .max(a.left + 8);
        let y = (cur.y - size.1 - 12)
            .min(a.bottom - size.1 - 8)
            .max(a.top + 8);
        s.menu_gen.fetch_add(1, SeqCst);
        s.menu_open.store(true, SeqCst);
        for _ in 0..2 {
            SetWindowPos(h(hwnd), HWND_TOPMOST, x, y, size.0, size.1, SWP_NOACTIVATE);
        }
        ShowWindow(h(hwnd), SW_SHOW);
        front(h(hwnd));
        s.repaint_all();
    }
}

pub fn hide_menu(s: &Shared) {
    let hwnd = s.menu_hwnd.load(SeqCst);
    if hwnd != 0 && s.menu_open.swap(false, SeqCst) {
        // SAFETY: a window of this program; no pointers.
        unsafe { ShowWindow(h(hwnd), SW_HIDE) };
    }
}

pub fn show_main(s: &Shared, page: Goto) {
    let hwnd = s.main_hwnd.load(SeqCst);
    if hwnd == 0 {
        return;
    }
    *s.goto.lock() = Some(page);
    // SAFETY: a window of this program; no pointers.
    unsafe {
        cloak(hwnd, false);
        ShowWindow(
            h(hwnd),
            if IsIconic(h(hwnd)) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        front(h(hwnd));
    }
    s.repaint_all();
}

pub fn hide_main(s: &Shared) {
    let hwnd = s.main_hwnd.load(SeqCst);
    if hwnd != 0 {
        // SAFETY: a window of this program; no pointers.
        unsafe { ShowWindow(h(hwnd), SW_HIDE) };
    }
}

/// A cloaked window draws but isn't seen: used to start in the tray without a flash.
pub fn cloak(hwnd: isize, on: bool) {
    let v: i32 = on as i32;
    // SAFETY: `v` is the four bytes the call is told, and outlives it.
    unsafe { DwmSetWindowAttribute(h(hwnd), DWMWA_CLOAK as u32, &v as *const _ as _, 4) };
}

pub fn build_number() -> u32 {
    read_string(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
        "CurrentBuildNumber",
    )
    .and_then(|s| s.parse().ok())
    .unwrap_or(0)
}

/// Can this Windows blur what is behind a window?
pub fn can_glass() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| build_number() >= 22621)
}

/// Windows draws its own title buttons into the glass unless the system menu is off.
pub fn tidy(hwnd: isize) {
    // SAFETY: a window of this program; no pointers.
    unsafe {
        let st = GetWindowLongPtrW(h(hwnd), GWL_STYLE);
        if hwnd != 0 && st & WS_SYSMENU as isize != 0 {
            SetWindowLongPtrW(h(hwnd), GWL_STYLE, st & !(WS_SYSMENU as isize));
            SetWindowPos(
                h(hwnd),
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

pub fn glass(hwnd: isize, kind: Glass, dark: bool) {
    if hwnd == 0 {
        return;
    }
    tidy(hwnd);
    // SAFETY: a window of this program; `v` and `m` outlive the calls that read them.
    unsafe {
        let set = |attr: u32, v: i32| {
            DwmSetWindowAttribute(h(hwnd), attr, &v as *const _ as _, 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE as u32, dark as i32);
        set(DWMWA_WINDOW_CORNER_PREFERENCE as u32, DWMWCP_ROUND);
        if can_glass() {
            let m = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            DwmExtendFrameIntoClientArea(h(hwnd), &m);
            set(
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                match kind {
                    Glass::Off => 1,
                    Glass::Mica => 2,
                    Glass::Acrylic => 3,
                    Glass::Tabbed => 4,
                },
            );
        }
    }
}

// ---------------------------------------------------------------- pasting

fn key(vk: u16, up: bool) -> INPUT {
    // SAFETY: zero is valid for every field, and `ki` matches the type that is set.
    unsafe {
        let mut i: INPUT = std::mem::zeroed();
        i.r#type = INPUT_KEYBOARD;
        i.Anonymous.ki = KEYBDINPUT {
            wVk: vk,
            wScan: 0,
            dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
            time: 0,
            dwExtraInfo: 0,
        };
        i
    }
}

fn press_paste() {
    // SAFETY: `keys` holds as many entries as the call is told.
    unsafe {
        let mut keys = vec![];
        // The shortcut may still be held down; it would turn Ctrl+V into something else.
        for vk in [
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LMENU,
            VK_RMENU,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_LWIN,
            VK_RWIN,
        ] {
            if GetAsyncKeyState(vk as i32) < 0 {
                keys.push(key(vk, true));
            }
        }
        keys.extend([
            key(VK_CONTROL, false),
            key(0x56, false),
            key(0x56, true),
            key(VK_CONTROL, true),
        ]);
        SendInput(
            keys.len() as u32,
            keys.as_mut_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}

fn paste_into(target: isize) {
    // SAFETY: plain calls without pointers.
    unsafe {
        if target != 0 {
            let t0 = Instant::now();
            while GetForegroundWindow() != h(target) && t0.elapsed() < Duration::from_millis(400) {
                SetForegroundWindow(h(target));
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        std::thread::sleep(Duration::from_millis(50));
        // Never type into a window the person didn't come from.
        if target == 0 || GetForegroundWindow() == h(target) {
            press_paste();
        }
    }
}

/// Puts clips on the clipboard (several are joined, one per line) and, if asked, pastes them.
pub fn use_clips(s: &Arc<Shared>, ids: &[i64], plain: bool, paste: bool) {
    if s.demo || ids.is_empty() {
        return;
    }
    let content = {
        let st = s.store.lock();
        let mut all: Vec<_> = ids
            .iter()
            .filter_map(|&id| st.content(id).ok().flatten())
            .collect();
        if all.len() > 1 {
            all.retain(|c| c.png.is_none());
            let text = all
                .iter()
                .map(|c| c.text.clone())
                .collect::<Vec<_>>()
                .join("\n");
            Some(crate::engine::store::Content {
                text,
                ..Default::default()
            })
        } else {
            all.pop()
        }
    };
    let Some(content) = content else { return };
    deliver(s, content, plain, paste, ids.to_vec());
}

/// Puts text that isn't a clip, such as an emoji, on the clipboard and, if asked, pastes it.
/// The listener knows our own copies, so it stays out of the history.
pub fn use_text(s: &Arc<Shared>, text: String, paste: bool) {
    if s.demo {
        return;
    }
    let content = crate::engine::store::Content {
        text,
        ..Default::default()
    };
    deliver(s, content, true, paste, vec![]);
}

/// Counts a use of each of `ids` once the clipboard has the content.
fn deliver(
    s: &Arc<Shared>,
    content: crate::engine::store::Content,
    plain: bool,
    paste: bool,
    ids: Vec<i64>,
) {
    if content.png.is_none() && content.text.is_empty() && content.files.is_empty() {
        return;
    }
    let target = s.target_hwnd.load(SeqCst);
    // A pinned popup stays in sight; the paste still goes to the window in use.
    if paste && !s.popup_pinned.load(SeqCst) {
        hide_popup(s, true);
    }
    let s = s.clone();
    std::thread::spawn(move || {
        if !clipboard::write(h(s.hidden_hwnd.load(SeqCst)), &content, plain) {
            s.toast("Another program is using the clipboard. Try again.");
            return;
        }
        s.with_store(|st| ids.iter().try_for_each(|&id| st.count_use(id)));
        if paste && target != 0 {
            paste_into(target);
        } else {
            s.toast("Copied");
        }
    });
}

fn paste_plain(s: Arc<Shared>) {
    std::thread::spawn(move || {
        let owner = h(s.hidden_hwnd.load(SeqCst));
        if let Some(t) = clipboard::current_text(owner) {
            let c = crate::engine::store::Content {
                text: t,
                ..Default::default()
            };
            if clipboard::write(owner, &c, true) {
                // Give the shortcut's keys a moment to come up.
                std::thread::sleep(Duration::from_millis(80));
                paste_into(0);
            }
        }
    });
}

pub fn open(what: &str) {
    // SAFETY: the strings end with NUL and outlive the call.
    unsafe {
        ShellExecuteW(
            null_mut(),
            w("open").as_ptr(),
            w(what).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

/// Opens a folder with the file marked.
pub fn reveal(path: &str) {
    let args = format!("/select,\"{path}\"");
    // SAFETY: the strings end with NUL and outlive the call.
    unsafe {
        ShellExecuteW(
            null_mut(),
            w("open").as_ptr(),
            w("explorer.exe").as_ptr(),
            w(&args).as_ptr(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

/// The screen snip with its magnifier; the picture arrives through the clipboard.
pub fn snip() {
    let Some(s) = SHARED.get() else { return };
    crate::snip::start(s.hidden_hwnd.load(SeqCst), &s.cfg().appearance.accent);
}

// ---------------------------------------------------------------- registry

pub fn read_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    // SAFETY: the strings end with NUL, and `n` is the size of `buf` in bytes.
    unsafe {
        let mut buf = [0u16; 1024];
        let mut n = (buf.len() * 2) as u32;
        let r = RegGetValueW(
            root,
            w(path).as_ptr(),
            w(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr() as _,
            &mut n,
        );
        (r == 0).then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
    }
}

pub fn write_string(path: &str, name: &str, value: &str) -> bool {
    // SAFETY: the strings end with NUL and outlive the call; the length is theirs in bytes.
    unsafe {
        let v = w(value);
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w(path).as_ptr(),
            w(name).as_ptr(),
            REG_SZ,
            v.as_ptr() as _,
            (v.len() * 2) as u32,
        ) == 0
    }
}

#[cfg(feature = "installer")]
pub fn write_number(path: &str, name: &str, value: u32) -> bool {
    // SAFETY: the strings end with NUL, and `value` is the four bytes the call is told.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w(path).as_ptr(),
            w(name).as_ptr(),
            REG_DWORD,
            &value as *const _ as _,
            4,
        ) == 0
    }
}

pub fn delete_value(path: &str, name: &str) {
    // SAFETY: the strings end with NUL and outlive the call.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, w(path).as_ptr(), w(name).as_ptr()) };
}

#[cfg(feature = "installer")]
pub fn delete_key(path: &str) {
    // SAFETY: the string ends with NUL and outlives the call.
    unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, w(path).as_ptr()) };
}

/// A volatile key: Windows forgets it at sign-out and restart, never writing it to disk.
const SESSION: &str = "Software\\PasteHistory\\Session";
const REMEMBERED: &str = "Key";

/// Keeps the clip key (already locked with the Windows account) until this Windows
/// session ends, so restarting Clipboard doesn't ask for the password.
pub fn remember_key(sealed: &[u8]) {
    let hex: String = sealed.iter().map(|b| format!("{b:02x}")).collect();
    // SAFETY: the strings end with NUL and outlive the calls; the key is closed again.
    unsafe {
        let mut key: HKEY = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w(SESSION).as_ptr(),
            0,
            null(),
            REG_OPTION_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        ) != 0
        {
            return;
        }
        let v = w(&hex);
        RegSetValueExW(
            key,
            w(REMEMBERED).as_ptr(),
            0,
            REG_SZ,
            v.as_ptr() as _,
            (v.len() * 2) as u32,
        );
        RegCloseKey(key);
    }
}

pub fn remembered_key() -> Option<Vec<u8>> {
    let hex = read_string(HKEY_CURRENT_USER, SESSION, REMEMBERED)?;
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect()
}

pub fn forget_key() {
    delete_value(SESSION, REMEMBERED);
}

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn autostart(on: bool) {
    if !on {
        delete_value(RUN, "PasteHistory");
    } else if let Ok(exe) = std::env::current_exe() {
        autostart_at(&exe);
    }
}

pub fn autostart_at(exe: &std::path::Path) {
    write_string(
        RUN,
        "PasteHistory",
        &format!("\"{}\" --hidden", exe.display()),
    );
}

// ---------------------------------------------------------------- file dialogs

pub fn pick_file(save: bool, name: &str, kind: &str, ext: &str) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    // SAFETY: the structure has its size set, and every buffer in it outlives the call.
    unsafe {
        let mut buf = vec![0u16; 2048];
        for (i, c) in name.encode_utf16().enumerate() {
            buf[i] = c;
        }
        let filter: Vec<u16> = format!("{kind}\0*.{ext}\0\0").encode_utf16().collect();
        let ext = w(ext);
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = buf.as_mut_ptr();
        o.nMaxFile = buf.len() as u32;
        o.lpstrDefExt = ext.as_ptr();
        o.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            };
        let ok = if save {
            GetSaveFileNameW(&mut o)
        } else {
            GetOpenFileNameW(&mut o)
        };
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        (ok != 0 && n > 0).then(|| String::from_utf16_lossy(&buf[..n]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_read_and_a_bare_letter_is_refused() {
        assert_eq!(
            parse_keys("Ctrl+Shift+C"),
            Some((MOD_CONTROL | MOD_SHIFT, 0x43))
        );
        assert_eq!(parse_keys("win+alt+f12"), Some((MOD_WIN | MOD_ALT, 0x7B)));
        assert_eq!(parse_keys("F9"), Some((0, 0x78)));
        assert_eq!(parse_keys("C"), None);
        assert_eq!(parse_keys("Shift+C"), None);
        assert_eq!(parse_keys("Ctrl+"), None);
        assert_eq!(parse_keys("Ctrl+A+B"), None);
        assert_eq!(key_name(0x43).as_deref(), Some("C"));
    }

    const WIN_V: Caught = Caught {
        id: 1,
        mods: MOD_WIN,
        vk: 0x56,
    };

    #[test]
    fn a_caught_shortcut_fires_once_and_its_repeats_and_release_are_swallowed() {
        let mut held = None;
        let keys = [WIN_V];
        let fire = Verdict::Fire { id: 1, mask: true };
        assert_eq!(judge(&keys, &mut held, 0x56, true, MOD_WIN), fire);
        assert_eq!(
            judge(&keys, &mut held, 0x56, true, MOD_WIN),
            Verdict::Swallow
        );
        assert_eq!(
            judge(&keys, &mut held, 0x56, false, MOD_WIN),
            Verdict::Swallow
        );
        assert_eq!(held, None);
        assert_eq!(judge(&keys, &mut held, 0x56, true, MOD_WIN), fire);
    }

    #[test]
    fn other_keys_and_other_modifiers_pass_through() {
        let mut held = None;
        let keys = [WIN_V];
        assert_eq!(judge(&keys, &mut held, 0x56, true, 0), Verdict::Pass);
        assert_eq!(
            judge(&keys, &mut held, 0x56, true, MOD_WIN | MOD_SHIFT),
            Verdict::Pass
        );
        assert_eq!(judge(&keys, &mut held, 0x43, true, MOD_WIN), Verdict::Pass);
        assert_eq!(judge(&keys, &mut held, 0x56, false, MOD_WIN), Verdict::Pass);
        assert_eq!(held, None);
    }

    #[test]
    fn win_v_is_taken_for_the_recorder_with_its_repeats_and_release() {
        let mut held = None;
        let take = Verdict::Record { mask: true };
        assert_eq!(judge_recording(&mut held, 0x56, true, MOD_WIN), take);
        assert_eq!(
            judge_recording(&mut held, 0x56, true, MOD_WIN),
            Verdict::Swallow
        );
        assert_eq!(
            judge_recording(&mut held, 0x56, false, MOD_WIN),
            Verdict::Swallow
        );
        assert_eq!(held, None);
        assert_eq!(keys_text(MOD_WIN, 0x56).as_deref(), Some("Win+V"));
    }

    #[test]
    fn win_period_opens_the_emoji_list_in_place_of_windows_panel() {
        let keys = Config::default().shortcuts.emoji;
        let (mods, vk) = parse_keys(&keys).unwrap();
        assert_eq!((mods, vk), (MOD_WIN, VK_OEM_PERIOD));
        let caught = [Caught {
            id: EMOJI_KEY as usize,
            mods,
            vk,
        }];
        let mut held = None;
        assert_eq!(
            judge(&caught, &mut held, vk, true, MOD_WIN),
            Verdict::Fire {
                id: EMOJI_KEY as usize,
                mask: true
            }
        );
        assert_eq!(
            judge(&caught, &mut held, vk, false, MOD_WIN),
            Verdict::Swallow
        );
        assert_eq!(keys_text(MOD_WIN, VK_OEM_PERIOD).as_deref(), Some("Win+."));
    }

    #[test]
    fn the_recorder_leaves_modifiers_and_plain_keys_to_settings() {
        let mut held = None;
        for (vk, mods) in [
            (VK_LWIN, MOD_WIN),
            (VK_LMENU, MOD_ALT),
            (0x56, 0),
            (0x56, MOD_CONTROL | MOD_SHIFT),
            (VK_ESCAPE, 0),
        ] {
            assert_eq!(judge_recording(&mut held, vk, true, mods), Verdict::Pass);
        }
        assert_eq!(held, None);
    }

    #[test]
    fn recorded_keys_are_written_in_a_fixed_order() {
        let all = MOD_WIN | MOD_ALT | MOD_SHIFT | MOD_CONTROL;
        assert_eq!(
            keys_text(all, 0x7B).as_deref(),
            Some("Ctrl+Shift+Alt+Win+F12")
        );
        assert_eq!(keys_text(MOD_SHIFT, 0x56), None);
    }

    #[test]
    fn only_win_and_alt_shortcuts_need_the_mask_key() {
        let keys = [Caught {
            id: 2,
            mods: MOD_CONTROL | MOD_SHIFT,
            vk: 0x56,
        }];
        let v = judge(&keys, &mut None, 0x56, true, MOD_CONTROL | MOD_SHIFT);
        assert_eq!(v, Verdict::Fire { id: 2, mask: false });
    }

    #[test]
    fn every_open_shortcut_gets_its_own_hotkey_and_repeats_get_none() {
        let mut c = Config::default().shortcuts;
        c.popup = vec!["Ctrl+Shift+V".into(), "Win+V".into(), "ctrl+shift+v".into()];
        c.library = "Win+V".into();
        let ids = hotkeys(&c);
        assert_eq!(
            ids,
            [
                (OPEN_KEY, "Ctrl+Shift+V".to_string()),
                (OPEN_KEY + 1, "Win+V".to_string()),
                (EMOJI_KEY, "Win+.".to_string()),
            ]
        );
        assert!(ids.iter().all(|&(id, _)| hotkey_ids().any(|x| x == id)));
    }

    #[test]
    fn the_popup_stays_on_screen() {
        let a = (0, 0, 1920, 1040);
        assert_eq!(place_in(a, (500, 300), (760, 520)), (476, 314));
        let (x, y) = place_in(a, (1910, 1030), (760, 520));
        assert!(x + 760 <= 1920 && y >= 0 && y + 520 <= 1040);
        let (x, _) = place_in((-1920, 0, 0, 1040), (-1919, 5), (760, 520));
        assert!(x >= -1920);
    }

    #[test]
    fn program_names_read_well() {
        assert_eq!(friendly("EXCEL.EXE"), "Excel");
        assert_eq!(friendly("notepad.exe"), "Notepad");
    }
}
