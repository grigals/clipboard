//! Crash reports: small text files that stay on this PC.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const KEEP: usize = 5;
const MAX_AGE: Duration = Duration::from_secs(30 * 86_400);
/// A message may quote a clip, so only its start is kept.
const MAX_MESSAGE: usize = 200;

fn folder() -> PathBuf {
    crate::engine::config::data_dir().join("crashes")
}

/// Writes a report when the program fails.
pub fn watch() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string());
        let what = what
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let place = info.location().map(|l| l.to_string()).unwrap_or_default();
        let _ = write(&folder(), &report(&place, &what), SystemTime::now());
        usual(info);
    }));
    std::thread::spawn(|| tidy(&folder(), SystemTime::now()));
}

fn report(place: &str, what: &str) -> String {
    let what: String = what.chars().take(MAX_MESSAGE).collect();
    format!(
        "PasteHistory {}\n{place}\n{what}\n",
        env!("CARGO_PKG_VERSION")
    )
}

fn write(dir: &Path, text: &str, at: SystemTime) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let t = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    std::fs::write(dir.join(format!("crash-{t}.txt")), text)?;
    tidy(dir, at);
    Ok(())
}

/// Keeps the newest few, and none that are old.
fn tidy(dir: &Path, now: SystemTime) {
    let Ok(list) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = list
        .flatten()
        .filter(|e| is_report(&e.file_name().to_string_lossy()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    files.reverse();
    for (i, (at, path)) in files.iter().enumerate() {
        if i >= KEEP || now.duration_since(*at).is_ok_and(|age| age > MAX_AGE) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn is_report(name: &str) -> bool {
    name.starts_with("crash-") && name.ends_with(".txt")
}

/// Removes the reports and their folder.
#[cfg(feature = "installer")]
pub fn remove_all(data: &Path) {
    let dir = data.join("crashes");
    let Ok(list) = std::fs::read_dir(&dir) else {
        return;
    };
    for e in list
        .flatten()
        .filter(|e| is_report(&e.file_name().to_string_lossy()))
    {
        let _ = std::fs::remove_file(e.path());
    }
    let _ = std::fs::remove_dir(dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_reports_stay() {
        let d = std::env::temp_dir().join(format!("pastehistory-crash-{}", std::process::id()));
        for i in 0..8 {
            write(&d, "x", SystemTime::UNIX_EPOCH + Duration::from_secs(i)).unwrap();
        }
        std::fs::write(d.join("mine.txt"), "x").unwrap();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), KEEP + 1);
        tidy(&d, SystemTime::now() + MAX_AGE * 2);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_report_is_short() {
        assert!(report("a.rs:1:1", &"long ".repeat(500)).len() < 300);
    }
}
