//! Global shortcuts: reading and writing their names, asking Windows for them, and the
//! keyboard hook for the ones Windows keeps to itself, such as Win+V.

use super::{h, key};
use crate::engine::config::{Action, MAX_OPEN_KEYS, QUICK_SLOTS, Shortcuts};
use crate::engine::shared::Shared;
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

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
pub const PASTE_PLAIN_KEY: i32 = 2;
pub const LIBRARY_KEY: i32 = 3;
pub const SNIP_KEY: i32 = 4;
pub const EMOJI_KEY: i32 = 5;
const QUICK_KEY: i32 = 20;
pub const QUICK_KEYS: std::ops::Range<i32> = QUICK_KEY..QUICK_KEY + QUICK_SLOTS as i32;
const OPEN_KEY: i32 = 10;
pub const OPEN_KEYS: std::ops::Range<i32> = OPEN_KEY..OPEN_KEY + MAX_OPEN_KEYS as i32;

/// The timer that tries again for keys another program holds, and how often it does.
const RETRY_TIMER: usize = 1;
const RETRY_MS: u32 = 5000;

/// Every hotkey number this app may have registered.
fn hotkey_ids() -> impl Iterator<Item = i32> {
    (1..=EMOJI_KEY).chain(OPEN_KEYS).chain(QUICK_KEYS)
}

/// The hotkey number for each set shortcut, with its keys; a repeat of earlier keys is left
/// out, because Settings already warns about it and Windows would refuse it anyway. So are
/// the keys of quick slots that aren't `filled`, which other programs may need.
fn hotkeys(c: &Shortcuts, filled: &[usize]) -> Vec<(i32, String)> {
    c.all()
        .into_iter()
        .filter(|&(slot, _)| !c.repeats(slot))
        .filter(|(slot, _)| slot.action != Action::Quick || filled.contains(&slot.n))
        .map(|(slot, keys)| {
            let id = match slot.action {
                Action::Open => OPEN_KEY + slot.n as i32,
                Action::PastePlain => PASTE_PLAIN_KEY,
                Action::Library => LIBRARY_KEY,
                Action::Screenshot => SNIP_KEY,
                Action::Emoji => EMOJI_KEY,
                Action::Quick => QUICK_KEY + slot.n as i32,
            };
            (id, keys.to_string())
        })
        .collect()
}

/// Asks Windows for every set shortcut, and tells Settings which ones it can't have.
pub fn register_keys(hwnd: HWND, s: &Shared) {
    let c = s.cfg().shortcuts.clone();
    let mut bad = vec![];
    let mut taken = vec![];
    let mut caught = vec![];
    for id in hotkey_ids() {
        // SAFETY: called on the thread that owns `hwnd`; no pointers are passed.
        unsafe { UnregisterHotKey(hwnd, id) };
    }
    for (id, keys) in hotkeys(&c, &s.filled_slots()) {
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
            KillTimer(hwnd, RETRY_TIMER);
        } else {
            SetTimer(hwnd, RETRY_TIMER, RETRY_MS, None);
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

/// How often the hook is set afresh. Windows removes a hook that answered too slowly a few
/// times and tells nobody, which would leave Win+V to Windows until the next start.
const RENEW_MS: u32 = 30_000;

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

/// A caught key that is down, so its repeats and release are swallowed too.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Held {
    vk: u16,
    /// Another key went down since. A keyboard only repeats the last key pressed, so if this
    /// one goes down again it is a new press, and its release was missed.
    passed: bool,
}

impl Held {
    fn new(vk: u16) -> Self {
        Self { vk, passed: false }
    }
}

struct Catcher {
    keys: Vec<Caught>,
    held: Option<Held>,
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

/// True when this is a repeat or the release of the caught key. The release can be missed,
/// for example when a program run as administrator comes to the front; the next press must
/// not pass for a repeat then, or it would do nothing and Windows would open Start.
fn still_held(held: &mut Option<Held>, vk: u16, down: bool) -> bool {
    let Some(h) = held else { return false };
    if h.vk != vk {
        h.passed |= down;
        return false;
    }
    let new_press = down && h.passed;
    if !down || new_press {
        *held = None;
    }
    !new_press
}

/// Decides about `vk` going down or up while exactly `mods` are held.
fn judge(keys: &[Caught], held: &mut Option<Held>, vk: u16, down: bool, mods: u32) -> Verdict {
    if still_held(held, vk, down) {
        return Verdict::Swallow;
    }
    if !down {
        return Verdict::Pass;
    }
    match keys.iter().find(|k| k.vk == vk && k.mods == mods) {
        Some(k) => {
            *held = Some(Held::new(vk));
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
fn judge_recording(held: &mut Option<Held>, vk: u16, down: bool, mods: u32) -> Verdict {
    if still_held(held, vk, down) {
        return Verdict::Swallow;
    }
    let shortcut = mods & (MOD_WIN | MOD_ALT) != 0 && !is_modifier(vk) && key_name(vk).is_some();
    if !down || !shortcut {
        return Verdict::Pass;
    }
    *held = Some(Held::new(vk));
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

/// Lets go of every shortcut while Settings records one, until the next `register_keys`.
pub fn pause_keys(hwnd: HWND) {
    // SAFETY: called on the thread that owns `hwnd`; no pointers are passed.
    unsafe {
        KillTimer(hwnd, RETRY_TIMER);
        for id in hotkey_ids() {
            UnregisterHotKey(hwnd, id);
        }
    }
    record_keys(hwnd);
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
            // On a busy PC the hook must still answer in time, or Windows acts on the key itself.
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            let mut m: MSG = std::mem::zeroed();
            // Makes the message queue now, so the quit message can't arrive before it exists.
            PeekMessageW(&mut m, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
            let set =
                || SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), GetModuleHandleW(null()), 0);
            let mut hook = set();
            let _ = tx.send((!hook.is_null()).then(|| GetCurrentThreadId()));
            if hook.is_null() {
                return;
            }
            let timer = SetTimer(null_mut(), 0, RENEW_MS, None);
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                if m.message != WM_TIMER {
                    continue;
                }
                // The new hook is set before the old one goes, so no key slips between them.
                let new = set();
                if !new.is_null() {
                    UnhookWindowsHookEx(hook);
                    hook = new;
                }
            }
            KillTimer(null_mut(), timer);
            UnhookWindowsHookEx(hook);
        }
    });
    rx.recv().ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::config::Config;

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
    fn a_caught_shortcut_fires_again_after_its_release_was_missed() {
        let mut held = None;
        let keys = [WIN_V];
        let fire = Verdict::Fire { id: 1, mask: true };
        assert_eq!(judge(&keys, &mut held, 0x56, true, MOD_WIN), fire);
        // V's release never arrives; then Win+V is pressed again.
        assert_eq!(judge(&keys, &mut held, VK_LWIN, false, 0), Verdict::Pass);
        assert_eq!(judge(&keys, &mut held, VK_LWIN, true, 0), Verdict::Pass);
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
    }

    #[test]
    fn a_plain_letter_is_typed_after_a_missed_release() {
        let mut held = None;
        judge(&[WIN_V], &mut held, 0x56, true, MOD_WIN);
        judge(&[WIN_V], &mut held, 0x43, true, 0);
        assert_eq!(judge(&[WIN_V], &mut held, 0x56, true, 0), Verdict::Pass);
        assert_eq!(judge(&[WIN_V], &mut held, 0x56, false, 0), Verdict::Pass);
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
        let ids = hotkeys(&c, &[]);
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
    fn a_quick_slot_takes_its_keys_only_while_it_holds_a_clip() {
        let mut c = Config::default().shortcuts;
        c.quick[1] = "Ctrl+Alt+F2".into();
        c.quick[4] = String::new();
        let ids = |filled: &[usize]| {
            let mut v = hotkeys(&c, filled);
            v.retain(|(id, _)| QUICK_KEYS.contains(id));
            v
        };
        assert!(ids(&[]).is_empty());
        assert_eq!(
            ids(&[0, 1, 4]),
            [
                (QUICK_KEY, "Ctrl+Alt+1".to_string()),
                (QUICK_KEY + 1, "Ctrl+Alt+F2".to_string()),
            ]
        );
        assert!(
            QUICK_KEYS
                .chain(OPEN_KEYS)
                .all(|k| hotkey_ids().any(|x| x == k))
        );
        for keys in Config::default().shortcuts.quick {
            assert!(parse_keys(&keys).is_some(), "{keys}");
        }
    }
}
