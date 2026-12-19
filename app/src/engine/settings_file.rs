//! Reading and saving the settings file without losing what others wrote in it.
//!
//! Preferences live in `settings.json`; usage data the app keeps for itself (recent emoji,
//! where the popup was, when updates were last checked) lives in `state.json` beside it.

use super::config::Config;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Keys that older versions used, and the shared names that replaced them.
const RENAMED: [(&str, &str); 2] = [
    ("/updates/automatic", "/updates/check"),
    ("/library/narrow_side", "/library/side_icons_only"),
];

/// Usage data, not preferences: saved to `state.json`, not the settings file.
const STATE: [&str; 4] = [
    "/emoji/recent",
    "/popup/last_x",
    "/popup/last_y",
    "/updates/last_check",
];

const STATE_FILE: &str = "state.json";
/// Where version 0.1 kept its settings.
const OLDER_FILE: &str = "config.json";
/// What the older file is renamed to once its settings are in the new one.
const RETIRED_FILE: &str = "config.old.json";

/// The file as it was last read or written.
pub struct SettingsFile {
    path: PathBuf,
    known: Value,
}

impl SettingsFile {
    pub fn new(path: PathBuf) -> SettingsFile {
        SettingsFile {
            path,
            known: Value::Null,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn state_path(&self) -> PathBuf {
        self.path.with_file_name(STATE_FILE)
    }

    /// A missing file gives the defaults, a broken one an error to show.
    pub fn load(&mut self) -> Result<Config, String> {
        self.known = self.read()?;
        let state = read_state(&self.state_path());
        Ok(understand(&with_state(&self.known, &state)))
    }

    /// Writes our changes into whatever the file holds now, and returns the outcome.
    pub fn save(&mut self, ours: &Config) -> Result<Config, String> {
        let base = serde_json::to_value(understand(&self.known)).map_err(|e| e.to_string())?;
        let ours = serde_json::to_value(ours).map_err(|e| e.to_string())?;
        // A file broken by a half-done edit is left alone.
        let mut merged = merge(Some(&base), &ours, Some(&self.read()?));
        let state = split_state(&mut merged, &ours);
        write(&self.path, &merged)?;
        write(&self.state_path(), &state)?;
        self.retire_older();
        let cfg = understand(&with_state(&merged, &state));
        self.known = merged;
        Ok(cfg)
    }

    fn read(&self) -> Result<Value, String> {
        let v = match read_json(&self.path)? {
            Some(v) => v,
            None => self.read_older()?,
        };
        Ok(renamed(v))
    }

    /// Version 0.1 used config.json, and the first beta config.toml.
    fn read_older(&self) -> Result<Value, String> {
        if let Some(v) = read_json(&self.path.with_file_name(OLDER_FILE))? {
            return Ok(v);
        }
        match std::fs::read_to_string(self.path.with_file_name("config.toml")) {
            Ok(t) => {
                Ok(toml::from_str(t.trim_start_matches('\u{feff}')).unwrap_or_else(|_| empty()))
            }
            Err(_) => Ok(empty()),
        }
    }

    /// Once the settings are saved under the new name, the older file would only mislead
    /// someone editing it by hand.
    fn retire_older(&self) {
        let older = self.path.with_file_name(OLDER_FILE);
        if older != self.path && older.exists() {
            let _ = std::fs::rename(&older, self.path.with_file_name(RETIRED_FILE));
        }
    }
}

/// `None` when there is no file; an error when it isn't one JSON object.
fn read_json(path: &Path) -> Result<Option<Value>, String> {
    match std::fs::read_to_string(path) {
        Ok(t) => {
            let v: Value = serde_json::from_str(t.trim_start_matches('\u{feff}'))
                .map_err(|e| e.to_string())?;
            if v.is_object() {
                Ok(Some(v))
            } else {
                Err("it should be one { … } block".into())
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Usage data is never worth an error: a damaged file starts over.
fn read_state(path: &Path) -> Value {
    read_json(path).ok().flatten().unwrap_or_else(empty)
}

/// Moves values from older key names to the shared ones; a value already under the new
/// name wins.
fn renamed(mut v: Value) -> Value {
    for (old, new) in RENAMED {
        if let Some(x) = remove_at(&mut v, old)
            && v.pointer(new).is_none()
        {
            set_at(&mut v, new, x);
        }
    }
    v
}

/// The settings with the usage data laid over them. Values still in the settings file
/// (from an older version) count until `state.json` has its own.
fn with_state(settings: &Value, state: &Value) -> Value {
    let mut out = settings.clone();
    for p in STATE {
        if let Some(x) = state.pointer(p) {
            set_at(&mut out, p, x.clone());
        }
    }
    out
}

/// Takes the usage data out of `settings`, and returns ours.
fn split_state(settings: &mut Value, ours: &Value) -> Value {
    let mut state = empty();
    for p in STATE {
        remove_at(settings, p);
        if let Some(x) = ours.pointer(p) {
            set_at(&mut state, p, x.clone());
        }
    }
    state
}

fn set_at(v: &mut Value, pointer: &str, x: Value) {
    let mut at = v;
    let mut keys = pointer.split('/').skip(1).peekable();
    while let Some(k) = keys.next() {
        let Value::Object(m) = at else {
            return;
        };
        if keys.peek().is_none() {
            m.insert(k.to_string(), x);
            return;
        }
        at = m.entry(k).or_insert_with(empty);
    }
}

fn remove_at(v: &mut Value, pointer: &str) -> Option<Value> {
    let (parent, key) = pointer.rsplit_once('/')?;
    v.pointer_mut(parent)?.as_object_mut()?.remove(key)
}

fn empty() -> Value {
    Value::Object(Default::default())
}

/// Takes every value that makes sense; the rest keep their defaults.
fn understand(file: &Value) -> Config {
    let mut v = serde_json::to_value(Config::default()).unwrap_or_default();
    take(&mut v, &[], file);
    serde_json::from_value::<Config>(v)
        .unwrap_or_default()
        .cleaned()
}

fn take(all: &mut Value, at: &[&str], file: &Value) {
    let pointer: String = at.iter().map(|k| format!("/{k}")).collect();
    match (all.pointer(&pointer), file) {
        (Some(Value::Object(_)), Value::Object(m)) => {
            for (k, v) in m {
                take(all, &[at, &[k.as_str()]].concat(), v);
            }
        }
        (Some(old), new) if !old.is_object() => {
            let old = old.clone();
            put(all, &pointer, new.clone());
            if serde_json::from_value::<Config>(all.clone()).is_err() {
                put(all, &pointer, old);
            }
        }
        _ => {}
    }
}

fn put(all: &mut Value, pointer: &str, v: Value) {
    if let Some(slot) = all.pointer_mut(pointer) {
        *slot = v;
    }
}

/// What we changed wins; everything else stays as the file has it.
fn merge(base: Option<&Value>, ours: &Value, file: Option<&Value>) -> Value {
    if let (Value::Object(o), Some(Value::Object(f))) = (ours, file) {
        let mut out = f.clone();
        for (k, v) in o {
            out.insert(k.clone(), merge(base.and_then(|b| b.get(k)), v, f.get(k)));
        }
        return Value::Object(out);
    }
    match file {
        Some(f) if base == Some(ours) => f.clone(),
        _ => ours.clone(),
    }
}

/// Writes to a temporary file first, so a crash never leaves half a file.
fn write(path: &Path, v: &Value) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::config::Glass;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let d =
                std::env::temp_dir().join(format!("pastehistory-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&d).unwrap();
            Folder(d)
        }
        fn file(&self) -> PathBuf {
            self.0.join("settings.json")
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn settings_survive_the_round_trip() {
        let d = Folder::new("round");
        let mut f = SettingsFile::new(d.file());
        let mut c = f.load().unwrap();
        assert_eq!(c, Config::default());
        c.shortcuts.popup = vec!["Ctrl+Alt+V".into(), "Win+V".into()];
        c.appearance.glass = Glass::Mica;
        c.categories.hidden = vec!["files".into()];
        f.save(&c).unwrap();
        assert_eq!(SettingsFile::new(d.file()).load().unwrap(), c);
    }

    #[test]
    fn the_old_single_shortcut_format_still_loads() {
        let d = Folder::new("onekey");
        std::fs::write(
            d.file(),
            r#"{"shortcuts":{"popup":"Win+V","library":"Ctrl+L"}}"#,
        )
        .unwrap();
        let mut f = SettingsFile::new(d.file());
        let mut c = f.load().unwrap();
        assert_eq!(c.shortcuts.popup, ["Win+V"]);
        assert_eq!(c.shortcuts.library, "Ctrl+L");
        c.shortcuts.popup.push("Ctrl+Shift+V".into());
        f.save(&c).unwrap();
        assert_eq!(SettingsFile::new(d.file()).load().unwrap(), c);
    }

    #[test]
    fn a_damaged_shortcut_list_keeps_the_default() {
        let d = Folder::new("badkeys");
        std::fs::write(d.file(), r#"{"shortcuts":{"popup":7,"emoji":"Win+;"}}"#).unwrap();
        let c = SettingsFile::new(d.file()).load().unwrap();
        assert_eq!(c.shortcuts.popup, Config::default().shortcuts.popup);
        assert_eq!(c.shortcuts.emoji, "Win+;");
    }

    #[test]
    fn damaged_values_keep_their_defaults() {
        let d = Folder::new("damaged");
        std::fs::write(d.file(), r##"{"popup":{"compact":true,"width":"wide","place":"moon"},"history":7,"unknown":[1]}"##).unwrap();
        let c = SettingsFile::new(d.file()).load().unwrap();
        assert!(c.popup.compact);
        assert_eq!(
            (c.popup.width, c.popup.place),
            (Config::default().popup.width, Config::default().popup.place)
        );
        assert_eq!(c.history, Config::default().history);
    }

    #[test]
    fn a_broken_file_is_reported_and_left_alone() {
        let d = Folder::new("broken");
        let mut f = SettingsFile::new(d.file());
        f.load().unwrap();
        std::fs::write(d.file(), "{ half").unwrap();
        assert!(f.load().is_err());
        assert!(f.save(&Config::default()).is_err());
        assert_eq!(std::fs::read_to_string(d.file()).unwrap(), "{ half");
    }

    #[test]
    fn outside_edits_and_unknown_values_stay() {
        let d = Folder::new("outside");
        let mut f = SettingsFile::new(d.file());
        let mut c = f.load().unwrap();
        std::fs::write(d.file(), r#"{"mine":{"a":1},"history":{"max_items":50}}"#).unwrap();
        c.popup.compact = true;
        let c = f.save(&c).unwrap();
        assert!(c.popup.compact);
        assert_eq!(c.history.max_items, 50);
        assert!(std::fs::read_to_string(d.file()).unwrap().contains("mine"));
    }

    #[test]
    fn older_settings_move_to_the_new_file_and_names() {
        let d = Folder::new("older");
        let old = r#"{"updates":{"automatic":false},"library":{"narrow_side":true},"emoji":{"recent":["x"]}}"#;
        std::fs::write(d.0.join("config.json"), old).unwrap();
        let mut f = SettingsFile::new(d.file());
        let c = f.load().unwrap();
        assert!(!c.updates.check && c.library.side_icons_only);
        assert_eq!(c.emoji.recent, ["x"]);
        f.save(&c).unwrap();
        let saved = std::fs::read_to_string(d.file()).unwrap();
        assert!(!saved.contains("automatic") && !saved.contains("narrow_side"));
        assert!(!d.0.join("config.json").exists() && d.0.join("config.old.json").exists());
        assert_eq!(SettingsFile::new(d.file()).load().unwrap(), c);
    }

    #[test]
    fn usage_data_is_kept_apart_from_the_settings() {
        let d = Folder::new("state");
        let mut f = SettingsFile::new(d.file());
        let mut c = f.load().unwrap();
        c.emoji.recent = vec!["y".into()];
        c.popup.last_x = 321;
        c.updates.last_check = 99;
        f.save(&c).unwrap();
        let settings = std::fs::read_to_string(d.file()).unwrap();
        assert!(!settings.contains("recent") && !settings.contains("last_"));
        let state = std::fs::read_to_string(d.0.join("state.json")).unwrap();
        assert!(state.contains("recent") && state.contains("last_x"));
        assert_eq!(SettingsFile::new(d.file()).load().unwrap(), c);
    }

    #[test]
    fn a_damaged_state_file_only_forgets_the_usage_data() {
        let d = Folder::new("badstate");
        std::fs::write(d.file(), r#"{"popup":{"compact":true}}"#).unwrap();
        std::fs::write(d.0.join("state.json"), "{ half").unwrap();
        let c = SettingsFile::new(d.file()).load().unwrap();
        assert!(c.popup.compact);
        assert!(c.emoji.recent.is_empty());
    }

    #[test]
    fn a_new_name_already_in_the_file_wins_over_the_old_one() {
        let v = renamed(serde_json::json!({"updates":{"automatic":true,"check":false}}));
        assert_eq!(v, serde_json::json!({"updates":{"check":false}}));
    }

    #[test]
    fn the_first_betas_settings_still_load() {
        let d = Folder::new("toml");
        std::fs::write(
            d.0.join("config.toml"),
            "# old\n[popup]\ncompact = true\nwidth = \"x\"\n",
        )
        .unwrap();
        let mut f = SettingsFile::new(d.file());
        let c = f.load().unwrap();
        assert!(c.popup.compact);
        f.save(&c).unwrap();
        assert!(SettingsFile::new(d.file()).load().unwrap().popup.compact);
    }
}
