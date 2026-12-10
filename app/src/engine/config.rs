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
    /// Opens the paste popup.
    pub popup: String,
    /// Pastes whatever is on the clipboard as plain text.
    pub paste_plain: String,
    /// Opens the library window.
    pub library: String,
    /// Starts the Windows screen snip.
    pub screenshot: String,
    /// Opens the popup on its emoji list, in place of Windows' own emoji panel.
    pub emoji: String,
}
impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            popup: "Ctrl+Shift+V".into(),
            paste_plain: String::new(),
            library: String::new(),
            screenshot: String::new(),
            emoji: "Win+.".into(),
        }
    }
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: ThemeMode,
    pub glass: Glass,
    /// 0 = clearest glass, 100 = solid.
    pub tint: u32,
    pub accent: String,
    pub font_size: f32,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            glass: Glass::Acrylic,
            tint: 42,
            accent: "#5B8CFF".into(),
            font_size: 14.0,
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

/// The text sizes to choose from.
pub const FONT_SIZES: std::ops::RangeInclusive<f32> = 11.0..=20.0;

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
        self.appearance.font_size = self
            .appearance
            .font_size
            .clamp(*FONT_SIZES.start(), *FONT_SIZES.end());
        self.history.max_items = self.history.max_items.clamp(20, 20000);
        self.history.max_image_mb = self.history.max_image_mb.clamp(1, 200);
        self.emoji.tone = self.emoji.tone.min(5);
        self.emoji.recent.truncate(super::emoji::RECENT_MAX);
        if let Some(new) = super::update::moved_to(&self.updates.repository) {
            self.updates.repository = new.to_string();
        }
        self
    }
}
