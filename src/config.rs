//! The settings file: `%APPDATA%\PasteHistory\config.toml` (or beside the program when a
//! `portable.txt` file sits next to it).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub shortcuts: Shortcuts,
    pub popup: Popup,
    pub appearance: Appearance,
    pub history: History,
    pub privacy: Privacy,
    pub updates: Updates,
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
        Self { start_with_windows: false, start_hidden: false, close_to_tray: true, translate_to: "en".into() }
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
}
impl Default for Shortcuts {
    fn default() -> Self {
        Self { popup: "Ctrl+Shift+V".into(), paste_plain: String::new(), library: String::new(), screenshot: String::new() }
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
        Self { theme: ThemeMode::System, glass: Glass::Acrylic, tint: 42, accent: "#5B8CFF".into(), font_size: 14.0 }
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
        Self { max_items: 1000, keep_days: 0, text: true, images: true, files: true, max_image_mb: 16 }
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
impl Default for Privacy {
    fn default() -> Self {
        Self {
            incognito: false,
            honour_private: true,
            excluded_apps: ["keepass.exe", "keepassxc.exe", "1password.exe", "bitwarden.exe"].map(String::from).to_vec(),
            clear_on_exit: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    pub automatic: bool,
    /// "owner/name" on GitHub.
    pub repository: String,
    pub prereleases: bool,
    pub last_check: i64,
}
impl Default for Updates {
    fn default() -> Self {
        Self {
            automatic: true,
            // Release builds made by the GitHub workflow know where they came from.
            repository: option_env!("PASTEHISTORY_REPO").unwrap_or("").to_string(),
            prereleases: false,
            last_check: 0,
        }
    }
}

pub fn data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable.txt").exists() {
                return dir.to_path_buf();
            }
        }
    }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_else(|| ".".into())).join("PasteHistory")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.toml")
}

impl Config {
    /// Reads the file; a missing one gives the defaults, a broken one an error to show.
    pub fn load(path: &Path) -> Result<Config, String> {
        match std::fs::read_to_string(path) {
            Ok(t) => toml::from_str::<Config>(t.trim_start_matches('\u{feff}'))
                .map(Config::cleaned)
                .map_err(|e| e.message().to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn cleaned(mut self) -> Config {
        self.popup.width = self.popup.width.clamp(360, 1400);
        self.popup.height = self.popup.height.clamp(320, 1200);
        self.appearance.tint = self.appearance.tint.min(100);
        self.appearance.font_size = self.appearance.font_size.clamp(11.0, 20.0);
        self.history.max_items = self.history.max_items.clamp(20, 20000);
        self.history.max_image_mb = self.history.max_image_mb.clamp(1, 200);
        self
    }

    /// Writes to a temporary file first, so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        let text = format!("# PasteHistory settings. Changes saved here are picked up while PasteHistory runs.\n\n{body}");
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_partial() {
        let dir = std::env::temp_dir().join(format!("pastehistory-cfg-{}", std::process::id()));
        let p = dir.join("config.toml");
        assert_eq!(Config::load(&p).unwrap(), Config::default());
        let mut c = Config::default();
        c.shortcuts.popup = "Ctrl+Alt+V".into();
        c.appearance.glass = Glass::Mica;
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p).unwrap(), c);
        std::fs::write(&p, "[popup]\ncompact = true\n").unwrap();
        let c = Config::load(&p).unwrap();
        assert!(c.popup.compact);
        assert_eq!(c.shortcuts.popup, "Ctrl+Shift+V");
        std::fs::write(&p, "nonsense = [").unwrap();
        assert!(Config::load(&p).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
