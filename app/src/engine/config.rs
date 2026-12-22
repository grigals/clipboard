//! The settings file: `%APPDATA%\PasteHistory\settings.json` (or beside the program when a
//! `portable.txt` file sits next to it).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub shortcuts: Shortcuts,
    pub popup: Popup,
    pub library: LibraryView,
    pub appearance: Appearance,
    pub history: History,
    pub privacy: Privacy,
    pub lock: Lock,
    pub updates: Updates,
    pub categories: Categories,
    pub emoji: Emoji,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub start_with_windows: bool,
    pub start_hidden: bool,
    pub close_to_tray: bool,
    pub translate_to: String,
}
impl Default for General {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_hidden: false,
            close_to_tray: true,
            translate_to: "en".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcuts {
    /// Each of these opens the paste popup. Older files hold one string here.
    #[serde(deserialize_with = "one_or_more")]
    pub popup: Vec<String>,
    /// Pastes whatever is on the clipboard as plain text.
    pub paste_plain: String,
    /// Opens the library window.
    pub library: String,
    /// Starts the screen snip.
    pub screenshot: String,
    /// Opens the popup on its emoji list, in place of Windows' own emoji panel.
    pub emoji: String,
    /// Keys that paste the clip in each quick slot; Windows only gets those of filled slots.
    pub quick: Vec<String>,
}
impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            popup: vec!["Ctrl+Shift+V".into()],
            paste_plain: String::new(),
            library: String::new(),
            screenshot: String::new(),
            emoji: "Win+.".into(),
            quick: (1..=QUICK_SLOTS).map(|n| format!("Ctrl+Alt+{n}")).collect(),
        }
    }
}

/// How many clips can have a shortcut of their own.
pub const QUICK_SLOTS: usize = 9;

/// How many shortcuts can open the popup.
pub const MAX_OPEN_KEYS: usize = 8;

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    PastePlain,
    Library,
    Screenshot,
    Emoji,
    /// Pastes the clip kept in a quick slot.
    Quick,
}

/// One shortcut's place: its action, and for `Open` and `Quick` which of its shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub action: Action,
    pub n: usize,
}

impl Slot {
    pub const fn of(action: Action) -> Slot {
        Slot { action, n: 0 }
    }

    /// The shortcut of quick slot `n`, counted from 0.
    pub const fn quick(n: usize) -> Slot {
        Slot {
            action: Action::Quick,
            n,
        }
    }
}

impl Shortcuts {
    /// Every shortcut that is set, with its place, in the order Settings shows them.
    pub fn all(&self) -> Vec<(Slot, &str)> {
        let quick = self.quick.iter().take(QUICK_SLOTS).enumerate();
        let quick = quick.map(|(n, k)| (Slot::quick(n), k.as_str()));
        let open = self.popup.iter().enumerate().map(|(n, k)| {
            let slot = Slot {
                action: Action::Open,
                n,
            };
            (slot, k.as_str())
        });
        let single = [
            (Action::PastePlain, &self.paste_plain),
            (Action::Library, &self.library),
            (Action::Screenshot, &self.screenshot),
            (Action::Emoji, &self.emoji),
        ]
        .map(|(a, k)| (Slot::of(a), k.as_str()));
        open.chain(single)
            .chain(quick)
            .filter(|(_, k)| !k.trim().is_empty())
            .collect()
    }

    /// The keys in `slot`, or "" when it has none.
    pub fn get(&self, slot: Slot) -> &str {
        let k = match slot.action {
            Action::Open => self.popup.get(slot.n),
            Action::PastePlain => Some(&self.paste_plain),
            Action::Library => Some(&self.library),
            Action::Screenshot => Some(&self.screenshot),
            Action::Emoji => Some(&self.emoji),
            Action::Quick => self.quick.get(slot.n),
        };
        k.map_or("", String::as_str)
    }

    /// Puts `keys` in `slot`; empty keys remove it. An `Open` slot past the end adds one.
    pub fn set(&mut self, slot: Slot, keys: String) {
        let single = match slot.action {
            Action::Open => {
                let list = &mut self.popup;
                match (slot.n < list.len(), keys.is_empty()) {
                    (true, true) => _ = list.remove(slot.n),
                    (true, false) => list[slot.n] = keys,
                    (false, false) if list.len() < MAX_OPEN_KEYS => list.push(keys),
                    (false, _) => {}
                }
                return;
            }
            Action::Quick => {
                if slot.n < QUICK_SLOTS {
                    let len = self.quick.len().max(slot.n + 1);
                    self.quick.resize(len, String::new());
                    self.quick[slot.n] = keys;
                }
                return;
            }
            Action::PastePlain => &mut self.paste_plain,
            Action::Library => &mut self.library,
            Action::Screenshot => &mut self.screenshot,
            Action::Emoji => &mut self.emoji,
        };
        *single = keys;
    }

    /// The place, other than `slot`, that already uses `keys`.
    pub fn used_by(&self, keys: &str, slot: Slot) -> Option<Slot> {
        let same = |k: &str| k.trim().eq_ignore_ascii_case(keys.trim());
        self.all()
            .into_iter()
            .find(|&(s, k)| s != slot && same(k))
            .map(|(s, _)| s)
    }

    /// Whether the keys in `slot` repeat ones set earlier, so they do nothing of their own.
    pub fn repeats(&self, slot: Slot) -> bool {
        let keys = self.get(slot);
        let all = self.all();
        let at = all.iter().position(|&(s, _)| s == slot);
        let earlier = &all[..at.unwrap_or(0)];
        earlier
            .iter()
            .any(|(_, k)| k.trim().eq_ignore_ascii_case(keys.trim()))
    }
}

/// Reads one shortcut (as older versions wrote it) or a list of them.
fn one_or_more<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Keys {
        One(String),
        More(Vec<String>),
    }
    Ok(match Keys::deserialize(d)? {
        Keys::One(k) => vec![k],
        Keys::More(v) => v,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Cursor,
    Center,
    Last,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Popup {
    pub place: Place,
    pub width: u32,
    pub height: u32,
    pub show_preview: bool,
    pub compact: bool,
    pub pinned_first: bool,
    /// Off: choosing a clip only copies it.
    pub paste_on_select: bool,
    pub plain_by_default: bool,
    /// Window position remembered for `place = "last"` (physical pixels).
    pub last_x: i32,
    pub last_y: i32,
}
impl Default for Popup {
    fn default() -> Self {
        Self {
            place: Place::Cursor,
            width: 760,
            height: 520,
            show_preview: true,
            compact: false,
            pinned_first: true,
            paste_on_select: true,
            plain_by_default: false,
            last_x: 200,
            last_y: 200,
        }
    }
}

/// How the main window looks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryView {
    pub compact: bool,
    /// The side menu shows icons only.
    pub side_icons_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Glass {
    Acrylic,
    Mica,
    Tabbed,
    Off,
}

/// The colours JSON, XML and code are shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeColours {
    Soft,
    Bright,
    Warm,
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: ThemeMode,
    pub glass: Glass,
    /// 0 = clearest glass, 100 = solid.
    pub tint: u32,
    pub accent: String,
    pub code_colours: CodeColours,
    /// Everything in the window (text and spacing), in percent.
    pub size: u32,
    /// Old files kept a text size in points. It is read once, turned into `size`, and
    /// never written again.
    #[serde(skip_serializing)]
    pub font_size: f32,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            glass: Glass::Acrylic,
            tint: 42,
            accent: "#5B8CFF".into(),
            code_colours: CodeColours::Soft,
            size: 100,
            font_size: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub max_items: u32,
    /// 0 keeps clips for ever.
    pub keep_days: u32,
    pub text: bool,
    pub images: bool,
    /// Read the words in new pictures, so a search finds them.
    pub read_images: bool,
    pub files: bool,
    pub max_image_mb: u32,
}
impl Default for History {
    fn default() -> Self {
        Self {
            max_items: 1000,
            keep_days: 0,
            text: true,
            images: true,
            read_images: true,
            files: true,
            max_image_mb: 16,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Privacy {
    pub incognito: bool,
    /// Skip what password managers mark as private.
    pub honour_private: bool,
    pub excluded_apps: Vec<String>,
    pub clear_on_exit: bool,
    /// Passwords, card numbers and API keys show as dots until revealed.
    pub hide_secrets: bool,
}
/// When an encrypted history locks again. Whether it is encrypted, and how, is kept with the
/// clips themselves, not here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lock {
    /// Minutes without opening the popup or library; 0 means never.
    pub after_minutes: u32,
    pub on_windows_lock: bool,
    /// Off: the key is remembered for this Windows session, until sign-out or restart.
    pub on_restart: bool,
}
impl Default for Lock {
    fn default() -> Self {
        Self {
            after_minutes: 15,
            on_windows_lock: true,
            on_restart: true,
        }
    }
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            incognito: false,
            honour_private: true,
            excluded_apps: [
                "keepass.exe",
                "keepassxc.exe",
                "1password.exe",
                "bitwarden.exe",
            ]
            .map(String::from)
            .to_vec(),
            clear_on_exit: false,
            hide_secrets: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    pub check: bool,
    /// "owner/name" on GitHub.
    pub repository: String,
    pub prereleases: bool,
    pub last_check: i64,
}
impl Default for Updates {
    fn default() -> Self {
        Self {
            check: true,
            // Release builds made by the GitHub workflow know where they came from.
            repository: option_env!("APP_REPO").unwrap_or("").to_string(),
            prereleases: false,
            last_check: 0,
        }
    }
}

/// How the categories are arranged; see `engine::categories`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Categories {
    pub order: Vec<String>,
    pub hidden: Vec<String>,
}

/// The popup's emoji list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Emoji {
    /// Most recent first, as pasted (with its skin tone).
    pub recent: Vec<String>,
    /// 0 is none, 1–5 lightest to darkest.
    pub tone: u8,
}

/// The window size to choose from, in percent, and the step between choices.
pub const SIZE_PERCENT: std::ops::RangeInclusive<u32> = 70..=200;
pub const SIZE_STEP: u32 = 10;
/// The text size, in points, that 100 % stands for. It was the default of the old text setting.
pub const BASE_TEXT: f32 = 14.0;

/// The size in percent that an old text size in points stands for, clamped to the choices.
fn size_from_points(points: f32) -> u32 {
    let percent = (points / BASE_TEXT * 100.0).round();
    snap_size(if percent.is_finite() {
        percent as u32
    } else {
        100
    })
}

/// The nearest step inside the choices.
pub fn snap_size(percent: u32) -> u32 {
    let stepped = (percent + SIZE_STEP / 2) / SIZE_STEP * SIZE_STEP;
    stepped.clamp(*SIZE_PERCENT.start(), *SIZE_PERCENT.end())
}

pub fn data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.join("portable.txt").exists()
    {
        return dir.to_path_buf();
    }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_else(|| ".".into())).join("PasteHistory")
}

pub fn config_path() -> PathBuf {
    data_dir().join("settings.json")
}

impl Config {
    pub fn cleaned(mut self) -> Config {
        self.popup.width = self.popup.width.clamp(360, 1400);
        self.popup.height = self.popup.height.clamp(320, 1200);
        self.appearance.tint = self.appearance.tint.min(100);
        if self.appearance.font_size > 0.0 {
            self.appearance.size = size_from_points(self.appearance.font_size);
            self.appearance.font_size = 0.0;
        }
        self.appearance.size = snap_size(self.appearance.size);
        self.history.max_items = self.history.max_items.clamp(20, 20000);
        self.history.max_image_mb = self.history.max_image_mb.clamp(1, 200);
        self.emoji.tone = self.emoji.tone.min(5);
        let open = &mut self.shortcuts.popup;
        open.iter_mut().for_each(|k| *k = k.trim().to_string());
        open.retain(|k| !k.is_empty());
        open.truncate(MAX_OPEN_KEYS);
        self.emoji.recent.truncate(super::emoji::RECENT_MAX);
        if let Some(new) = super::update::moved_to(&self.updates.repository) {
            self.updates.repository = new.to_string();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(n: usize) -> Slot {
        Slot {
            action: Action::Open,
            n,
        }
    }

    #[test]
    fn open_shortcuts_are_added_changed_and_removed() {
        let mut k = Shortcuts::default();
        k.set(open(1), "Win+V".into());
        assert_eq!(k.popup, ["Ctrl+Shift+V", "Win+V"]);
        k.set(open(0), "Ctrl+Alt+V".into());
        k.set(open(1), String::new());
        assert_eq!(k.popup, ["Ctrl+Alt+V"]);
        k.set(open(5), String::new());
        assert_eq!(k.popup, ["Ctrl+Alt+V"]);
    }

    #[test]
    fn no_more_open_shortcuts_than_the_limit() {
        let mut k = Shortcuts::default();
        for i in 0..MAX_OPEN_KEYS + 2 {
            k.set(open(k.popup.len()), format!("Ctrl+F{}", i + 1));
        }
        assert_eq!(k.popup.len(), MAX_OPEN_KEYS);
    }

    #[test]
    fn keys_already_used_elsewhere_are_found_whatever_their_case() {
        let mut k = Shortcuts::default();
        k.set(open(1), "Win+V".into());
        assert_eq!(k.used_by("win+v", open(0)), Some(open(1)));
        assert_eq!(k.used_by("Win+V", open(1)), None);
        assert_eq!(k.used_by("Win+.", open(2)), Some(Slot::of(Action::Emoji)));
        assert_eq!(k.used_by("Ctrl+Q", open(2)), None);
    }

    #[test]
    fn only_the_later_of_two_equal_shortcuts_is_a_repeat() {
        let mut k = Shortcuts::default();
        k.popup.push("ctrl+shift+v".into());
        k.library = "Ctrl+Shift+V".into();
        assert!(!k.repeats(open(0)));
        assert!(k.repeats(open(1)));
        assert!(k.repeats(Slot::of(Action::Library)));
        assert!(!k.repeats(Slot::of(Action::Emoji)));
    }

    #[test]
    fn empty_and_extra_open_shortcuts_are_cleaned_away() {
        let mut c = Config::default();
        c.shortcuts.popup = vec![" Win+V ".into(), "".into()];
        c.shortcuts
            .popup
            .extend((0..20).map(|i| format!("Ctrl+F{i}")));
        let c = c.cleaned();
        assert_eq!(c.shortcuts.popup[0], "Win+V");
        assert_eq!(c.shortcuts.popup.len(), MAX_OPEN_KEYS);
    }

    fn read(json: &str) -> Config {
        serde_json::from_str::<Config>(json)
            .expect("settings parse")
            .cleaned()
    }

    #[test]
    fn an_old_text_size_becomes_a_percent_of_the_old_default() {
        let size = |pt: &str| {
            read(&format!(r#"{{"appearance":{{"font_size":{pt}}}}}"#))
                .appearance
                .size
        };
        assert_eq!(size("14.0"), 100);
        assert_eq!(size("12.0"), 90);
        assert_eq!(size("20.0"), 140);
        assert_eq!(size("11.0"), 80);
        assert_eq!(size("1.0"), 70);
        assert_eq!(size("500.0"), 200);
    }

    #[test]
    fn a_new_size_is_kept_and_snapped_to_the_steps() {
        let size = |n: u32| {
            read(&format!(r#"{{"appearance":{{"size":{n}}}}}"#))
                .appearance
                .size
        };
        assert_eq!(size(150), 150);
        assert_eq!(size(153), 150);
        assert_eq!(size(10), 70);
        assert_eq!(size(999), 200);
        assert_eq!(read("{}").appearance.size, 100);
    }

    #[test]
    fn the_old_text_size_is_not_written_back() {
        let c = read(r#"{"appearance":{"font_size":16.0}}"#);
        let json = serde_json::to_string(&c).expect("settings serialise");
        assert!(!json.contains("font_size"), "{json}");
    }

    #[test]
    fn quick_slot_keys_change_one_by_one_and_short_lists_still_load() {
        let mut c = Shortcuts::default();
        assert_eq!(c.get(Slot::quick(8)), "Ctrl+Alt+9");
        c.set(Slot::quick(1), String::new());
        assert_eq!(
            (c.get(Slot::quick(1)), c.get(Slot::quick(2))),
            ("", "Ctrl+Alt+3")
        );
        assert_eq!(
            c.used_by("ctrl+alt+3", Slot::quick(0)),
            Some(Slot::quick(2))
        );
        let mut c: Shortcuts = serde_json::from_str(r#"{"quick": ["Ctrl+Alt+Q"]}"#).unwrap();
        c.set(Slot::quick(2), "Ctrl+Alt+W".into());
        c.set(Slot::quick(QUICK_SLOTS), "Ctrl+Alt+E".into());
        assert_eq!(c.quick, ["Ctrl+Alt+Q", "", "Ctrl+Alt+W"]);
        let old: Shortcuts = serde_json::from_str("{}").unwrap();
        assert_eq!(old.quick.len(), QUICK_SLOTS);
    }
}
