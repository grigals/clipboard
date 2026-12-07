//! Installing and removing Clipboard. The program is its own setup: no administrator needed,
//! everything goes into the person's own folders.

use crate::win;
use std::path::{Path, PathBuf};

const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Clipboard";
/// Where versions before the rename registered; removed so Installed apps lists one entry.
const LEGACY_UNINSTALL_KEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\PasteHistory";
const EXE: &str = "Clipboard.exe";
/// Installed beside the program.
const LICENCES: [(&str, &str); 2] = [
    ("LICENSE.txt", include_str!("../../LICENSE")),
    (
        "THIRD-PARTY-LICENSES.txt",
        include_str!("../../THIRD-PARTY-LICENSES.txt"),
    ),
];

#[derive(Clone, Debug)]
pub struct Options {
    pub desktop: bool,
    pub autostart: bool,
    pub launch: bool,
}

pub fn install_dir() -> PathBuf {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into()));
    install_dir_under(&local.join("Programs"))
}

// Keep upgrades in place, including subsequent updates after the executable was renamed.
fn install_dir_under(programs: &Path) -> PathBuf {
    let legacy = programs.join("PasteHistory");
    if legacy.join("PasteHistory.exe").is_file() || legacy.join(EXE).is_file() {
        legacy
    } else {
        programs.join("Clipboard")
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn start_menu_link() -> PathBuf {
    folder(
        "APPDATA",
        "Microsoft\\Windows\\Start Menu\\Programs\\Clipboard.lnk",
    )
}
fn desktop_link() -> PathBuf {
    // The desktop may have been moved (OneDrive), so Windows is asked first.
    let moved = win::read_string(
        windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders",
        "Desktop",
    );
    moved
        .map(PathBuf::from)
        .unwrap_or_else(|| folder("USERPROFILE", "Desktop"))
        .join("Clipboard.lnk")
}

/// Was an earlier version installed here?
pub fn installed() -> bool {
    install_dir().join(EXE).exists() || install_dir().join("PasteHistory.exe").is_file()
}

fn autostart_on() -> bool {
    win::read_string(
        windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        "PasteHistory",
    )
    .is_some()
}

/// What an update keeps: the choices made the first time.
pub fn kept_options() -> Options {
    Options {
        desktop: desktop_link().exists()
            || (install_dir().join("PasteHistory.exe").is_file()
                && desktop_link().with_file_name("PasteHistory.lnk").exists()),
        autostart: autostart_on(),
        launch: true,
    }
}

/// Copies the program. A running old copy can be renamed but not overwritten, so it steps aside.
pub fn copy_program(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create the folder: {e}"))?;
    let to = dir.join(EXE);
    let same = matches!((from.canonicalize(), to.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if same {
        return Ok(to);
    }
    let old = dir.join("Clipboard.old.exe");
    let new = dir.join("Clipboard.new.exe");
    std::fs::copy(from, &new).map_err(|e| format!("Couldn't copy the program: {e}"))?;
    let _ = std::fs::remove_file(&old);
    if to.exists() {
        std::fs::rename(&to, &old).map_err(|e| format!("Couldn't replace the old version: {e}"))?;
    }
    if let Err(e) = std::fs::rename(&new, &to) {
        // Put the old version back rather than leave nothing.
        let _ = std::fs::rename(&old, &to);
        return Err(format!("Couldn't put the new version in place: {e}"));
    }
    let _ = std::fs::remove_file(&old);
    Ok(to)
}

fn shortcut(link: &Path, target: &Path) -> Result<(), String> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};
    // SAFETY: COM is started on this thread, and the objects are released before it ends.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let run = || -> windows::core::Result<()> {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&HSTRING::from(target.as_os_str()))?;
            if let Some(d) = target.parent() {
                l.SetWorkingDirectory(&HSTRING::from(d.as_os_str()))?;
            }
            l.SetDescription(&HSTRING::from("Clipboard history and saved clips"))?;
            let f: IPersistFile = l.cast()?;
            f.Save(&HSTRING::from(link.as_os_str()), true)
        };
        run().map_err(|e| format!("Couldn't create a shortcut: {}", e.message()))
    }
}

fn register(exe: &Path) {
    let kb = std::fs::metadata(exe)
        .map(|m| (m.len() / 1024) as u32)
        .unwrap_or(0);
    let exe_s = exe.display().to_string();
    let dir = exe
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    for (n, v) in [
        ("DisplayName", "Clipboard".to_string()),
        ("DisplayVersion", crate::engine::update::VERSION.to_string()),
        ("DisplayIcon", exe_s.clone()),
        ("Publisher", "Clipboard".to_string()),
        ("InstallLocation", dir),
        ("UninstallString", format!("\"{exe_s}\" --uninstall")),
        (
            "QuietUninstallString",
            format!("\"{exe_s}\" --uninstall --silent"),
        ),
    ] {
        win::write_string(UNINSTALL_KEY, n, &v);
    }
    win::write_number(UNINSTALL_KEY, "NoModify", 1);
    win::write_number(UNINSTALL_KEY, "NoRepair", 1);
    win::write_number(UNINSTALL_KEY, "EstimatedSize", kb);
    win::delete_key(LEGACY_UNINSTALL_KEY);
}

pub fn install(o: &Options) -> Result<PathBuf, String> {
    if !win::close_running() {
        return Err("Clipboard is still running. Close it and try again.".into());
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = copy_program(&me, &install_dir())?;
    for (name, text) in LICENCES {
        std::fs::write(install_dir().join(name), text)
            .map_err(|e| format!("Couldn't copy the licences: {e}"))?;
    }
    if let Some(d) = start_menu_link().parent() {
        let _ = std::fs::create_dir_all(d);
    }
    shortcut(&start_menu_link(), &exe)?;
    if o.desktop {
        shortcut(&desktop_link(), &exe)?;
    }
    if o.autostart {
        win::autostart_at(&exe);
        remember_autostart();
    }
    register(&exe);
    let legacy = install_dir().join("PasteHistory.exe");
    if legacy.is_file() {
        for link in [start_menu_link(), desktop_link()] {
            let _ = std::fs::remove_file(link.with_file_name("PasteHistory.lnk"));
        }
        let _ = std::fs::remove_file(legacy);
    }
    Ok(exe)
}

/// Keeps the switch in Settings true to what the setup did.
fn remember_autostart() {
    let p = crate::engine::config::config_path();
    let mut file = crate::engine::settings_file::SettingsFile::new(p);
    if let Ok(mut c) = file.load() {
        c.general.start_with_windows = true;
        let _ = file.save(&c);
    }
}

pub fn launch(exe: &Path) {
    let _ = std::process::Command::new(exe).spawn();
}

/// Deletes only files Clipboard itself made; the folders go only when that leaves them empty.
pub fn remove_data(dir: &Path) {
    for f in [
        "settings.json",
        "settings.json.tmp",
        "state.json",
        "state.json.tmp",
        "config.json",
        "config.json.tmp",
        "config.old.json",
        "config.toml",
        "config.toml.tmp",
        "error.txt",
        "clips.db",
        "clips.db-wal",
        "clips.db-shm",
    ] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    crate::crash::remove_all(dir);
    let up = dir.join("updates");
    if let Ok(list) = std::fs::read_dir(&up) {
        for e in list.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n == "download.part"
                || ((n.starts_with("Clipboard-Setup-") || n.starts_with("PasteHistory-Setup-"))
                    && n.ends_with(".exe"))
            {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let _ = std::fs::remove_dir(&up);
    let _ = std::fs::remove_dir(dir);
}

pub fn uninstall(delete_clips: bool) -> Result<(), String> {
    if !win::close_running() {
        return Err("Clipboard is still running. Close it and try again.".into());
    }
    let _ = std::fs::remove_file(start_menu_link());
    let _ = std::fs::remove_file(desktop_link());
    win::autostart(false);
    win::delete_key(UNINSTALL_KEY);
    win::delete_key(LEGACY_UNINSTALL_KEY);
    if delete_clips {
        remove_data(&crate::engine::config::data_dir());
    }
    Ok(())
}

/// A running program can't delete itself; a short hidden command does it once this one ends.
pub fn remove_self() {
    use std::os::windows::process::CommandExt;
    let dir = install_dir();
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    if me.parent().and_then(|p| p.canonicalize().ok()) != dir.canonicalize().ok() {
        return;
    }
    for (name, _) in LICENCES {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let exe = dir.join(EXE);
    let cmd = format!(
        "/d /c ping -n 4 127.0.0.1 >nul & del /f /q \"{}\" & rmdir \"{}\"",
        exe.display(),
        dir.display()
    );
    let _ = std::process::Command::new("cmd.exe")
        .raw_arg(cmd)
        .current_dir(std::env::temp_dir())
        .creation_flags(0x0800_0000)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_keep_the_original_install_folder() {
        let root = std::env::temp_dir().join(format!("clipboard-upgrade-{}", std::process::id()));
        let legacy = root.join("PasteHistory");
        std::fs::create_dir_all(&legacy).unwrap();
        assert_eq!(install_dir_under(&root), root.join("Clipboard"));
        let old = legacy.join("PasteHistory.exe");
        std::fs::write(&old, b"old").unwrap();
        assert_eq!(install_dir_under(&root), legacy);
        std::fs::rename(old, legacy.join(EXE)).unwrap();
        assert_eq!(install_dir_under(&root), legacy);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn installing_replaces_and_removing_cleans_up() {
        let t = std::env::temp_dir().join(format!("pastehistory-inst-{}", std::process::id()));
        let dir = t.join("prog");
        std::fs::create_dir_all(&t).unwrap();
        let a = t.join("a.exe");
        std::fs::write(&a, b"one").unwrap();
        let exe = copy_program(&a, &dir).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"one");
        std::fs::write(&a, b"two").unwrap();
        copy_program(&a, &dir).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"two");
        assert!(copy_program(&exe, &dir).is_ok());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let data = t.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("clips.db"), b"x").unwrap();
        std::fs::write(data.join("mine.txt"), b"x").unwrap();
        remove_data(&data);
        assert!(!data.join("clips.db").exists() && data.join("mine.txt").exists());
        let _ = std::fs::remove_dir_all(t);
    }
}
