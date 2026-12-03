//! Reading and saving the settings file without losing what others wrote in it.

use super::config::Config;
use serde_json::Value;
use std::path::{Path, PathBuf};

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

    /// A missing file gives the defaults, a broken one an error to show.
    pub fn load(&mut self) -> Result<Config, String> {
        self.known = self.read()?;
        Ok(understand(&self.known))
    }

    /// Writes our changes into whatever the file holds now, and returns the outcome.
    pub fn save(&mut self, ours: &Config) -> Result<Config, String> {
        let base = serde_json::to_value(understand(&self.known)).map_err(|e| e.to_string())?;
        let ours = serde_json::to_value(ours).map_err(|e| e.to_string())?;
        // A file broken by a half-done edit is left alone.
        let merged = merge(Some(&base), &ours, Some(&self.read()?));
        write(&self.path, &merged)?;
        let cfg = understand(&merged);
        self.known = merged;
        Ok(cfg)
    }

    fn read(&self) -> Result<Value, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(t) => {
                let v: Value = serde_json::from_str(t.trim_start_matches('\u{feff}'))
                    .map_err(|e| e.to_string())?;
                if v.is_object() {
                    Ok(v)
                } else {
                    Err("it should be one { … } block".into())
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => self.read_older(),
            Err(e) => Err(e.to_string()),
        }
    }

    /// The first beta kept its settings in config.toml.
    fn read_older(&self) -> Result<Value, String> {
        match std::fs::read_to_string(self.path.with_extension("toml")) {
            Ok(t) => {
                Ok(toml::from_str(t.trim_start_matches('\u{feff}')).unwrap_or_else(|_| empty()))
            }
            Err(_) => Ok(empty()),
        }
    }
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
            self.0.join("config.json")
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
        c.shortcuts.popup = "Ctrl+Alt+V".into();
        c.appearance.glass = Glass::Mica;
        c.categories.hidden = vec!["files".into()];
        f.save(&c).unwrap();
        assert_eq!(SettingsFile::new(d.file()).load().unwrap(), c);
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
