//! Updates from GitHub releases: look, download, check, install.

use crate::engine::shared::Shared;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

/// Without the setup inside, a new version is only shown.
pub const CAN_INSTALL: bool = cfg!(feature = "installer");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The repository the release workflow built this program from; empty in local builds.
pub const HOME_REPOSITORY: &str = match option_env!("APP_REPO") {
    Some(r) => r,
    None => "",
};

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release, f32),
    Ready(Release, PathBuf),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub url: String,
    pub size: u64,
    pub sha256: Option<String>,
    /// False for releases from any other address: those are only shown, never run.
    pub can_install: bool,
}

/// A checksum only proves a file matches its own release, so anyone who talks the user into
/// another address could have their setup run. Only the program's own repository installs.
pub fn installs_from(repo: &str, home: &str) -> bool {
    !home.is_empty() && repo.eq_ignore_ascii_case(home)
}

/// Repositories that were renamed, old name first. GitHub redirects the old address, but the
/// setup files it then lists carry the new one, so an old name would never install an update.
const MOVED: &[(&str, &str)] = &[("grigals/paste-history", "grigals/clipboard")];

/// The repository's current name, for a saved address that was renamed since.
pub fn moved_to(repo: &str) -> Option<&'static str> {
    let repo = clean_repository(repo)?;
    MOVED
        .iter()
        .find(|(old, _)| repo.eq_ignore_ascii_case(old))
        .map(|&(_, new)| new)
}

/// Accepts "owner/name" and a pasted GitHub address.
pub fn clean_repository(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches('/');
    let s = s.strip_prefix("https://").unwrap_or(s);
    let s = s
        .strip_prefix("github.com/")
        .unwrap_or(s)
        .trim_end_matches(".git");
    let mut p = s.split('/');
    let (owner, name) = (p.next()?, p.next()?);
    let ok = |x: &str| {
        !x.is_empty()
            && x.len() <= 100
            && x.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            && !x.starts_with('.')
    };
    (ok(owner) && ok(name)).then(|| format!("{owner}/{name}"))
}

fn agent() -> ureq::Agent {
    // Windows' own secure connections and certificates.
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn get(url: &str) -> Result<String, String> {
    let r = agent()
        .get(url)
        .header("User-Agent", "Clipboard")
        .header("Accept", "application/vnd.github+json")
        .call();
    match r {
        Ok(mut r) => r.body_mut().read_to_string().map_err(|e| e.to_string()),
        Err(ureq::Error::StatusCode(404)) => {
            Err("No releases were found at that GitHub address".into())
        }
        Err(ureq::Error::StatusCode(403 | 429)) => {
            Err("GitHub is busy. Try again in a little while.".into())
        }
        Err(e) => Err(format!("Couldn't reach GitHub ({e})")),
    }
}

/// The newest release in GitHub's list, if it has a setup file and is newer than `current`.
pub fn newest(json: &str, current: &str, pre: bool, repo: &str) -> Result<Option<Release>, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|_| "GitHub sent something unexpected".to_string())?;
    let list = v.as_array().ok_or("GitHub sent something unexpected")?;
    let here = semver::Version::parse(current).map_err(|e| e.to_string())?;
    let home = format!("https://github.com/{repo}/releases/download/").to_lowercase();
    let mut best: Option<(semver::Version, Release)> = None;
    for r in list {
        if r["draft"].as_bool() == Some(true) || (r["prerelease"].as_bool() == Some(true) && !pre) {
            continue;
        }
        let tag = r["tag_name"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches(['v', 'V']);
        let Ok(ver) = semver::Version::parse(tag) else {
            continue;
        };
        if ver <= here || best.as_ref().is_some_and(|b| ver <= b.0) {
            continue;
        }
        let Some(assets) = r["assets"].as_array() else {
            continue;
        };
        let setup = assets.iter().find(|a| {
            let n = a["name"].as_str().unwrap_or("").to_lowercase();
            n.contains("setup") && n.ends_with(".exe")
        });
        let Some(a) = setup else { continue };
        let url = a["browser_download_url"].as_str().unwrap_or("");
        if !url.to_lowercase().starts_with(&home) {
            continue;
        }
        let sha256 = a["digest"]
            .as_str()
            .and_then(|d| d.strip_prefix("sha256:"))
            .map(str::to_lowercase)
            .filter(|d| d.len() == 64);
        let rel = Release {
            version: ver.to_string(),
            notes: r["body"].as_str().unwrap_or("").to_string(),
            page: format!("https://github.com/{repo}/releases"),
            url: url.to_string(),
            size: a["size"].as_u64().unwrap_or(0),
            sha256,
            can_install: false,
        };
        best = Some((ver, rel));
    }
    Ok(best.map(|b| b.1))
}

/// Shows an invented update, for a picture of the update card.
pub fn show_demo(s: &Shared) {
    let notes = "## What's Changed\n\
        * **Quick paste:** give a clip keys of its own, such as `Ctrl+Alt+1`, and paste it \
        in any program without opening the list first by @someone in https://github.com/someone/app/pull/1\n\
        * Search inside pictures by @someone in https://github.com/someone/app/pull/2\n\
        * Release v99.0.0 by @someone in https://github.com/someone/app/pull/3\n\n\
        **Full Changelog**: https://github.com/someone/app/compare/v98.0.0...v99.0.0";
    *s.update.lock() = UpdateState::Available(Release {
        version: "99.0.0".into(),
        notes: notes.into(),
        page: String::new(),
        url: String::new(),
        size: 0,
        sha256: None,
        can_install: true,
    });
}

fn set(s: &Shared, u: UpdateState) {
    *s.update.lock() = u;
    s.repaint_all();
}

pub fn check(s: &Arc<Shared>, by_hand: bool) {
    if s.demo {
        return;
    }
    let repo = clean_repository(&s.cfg().updates.repository);
    let Some(repo) = repo else {
        if by_hand {
            set(
                s,
                UpdateState::Failed("Enter the GitHub address first, as owner/name".into()),
            );
        }
        return;
    };
    {
        let mut u = s.update.lock();
        if matches!(
            *u,
            UpdateState::Checking | UpdateState::Downloading(..) | UpdateState::Ready(..)
        ) {
            return;
        }
        *u = UpdateState::Checking;
    }
    let s = s.clone();
    std::thread::spawn(move || {
        let pre = s.cfg().updates.prereleases;
        let r = get(&format!(
            "https://api.github.com/repos/{repo}/releases?per_page=20"
        ))
        .and_then(|j| newest(&j, VERSION, pre, &repo))
        .map(|found| {
            found.map(|rel| Release {
                can_install: CAN_INSTALL && installs_from(&repo, HOME_REPOSITORY),
                ..rel
            })
        });
        s.change_cfg(|c| c.updates.last_check = crate::engine::store::now());
        match r {
            Ok(Some(rel)) => {
                if !by_hand {
                    s.toast(format!("Clipboard {} is available", rel.version));
                }
                set(&s, UpdateState::Available(rel));
            }
            Ok(None) => set(&s, UpdateState::UpToDate),
            Err(e) if by_hand => set(&s, UpdateState::Failed(e)),
            Err(_) => set(&s, UpdateState::Idle),
        }
    });
}

/// Looks once a day while automatic checks are on.
pub fn watch(s: &Arc<Shared>) {
    let s = s.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        while !s.quit.load(SeqCst) {
            let u = s.cfg().updates.clone();
            if u.check && crate::engine::store::now() - u.last_check > 86_400 {
                check(&s, false);
            }
            std::thread::sleep(Duration::from_secs(1800));
        }
    });
}

pub fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

const NOT_HOME: &str =
    "Only Clipboard's own releases install automatically. Download this one from GitHub instead.";

pub fn download(s: &Arc<Shared>) {
    let rel = match &*s.update.lock() {
        UpdateState::Available(r) => r.clone(),
        _ => return,
    };
    if !rel.can_install {
        set(s, UpdateState::Failed(NOT_HOME.into()));
        return;
    }
    if rel.sha256.is_none() {
        set(s, UpdateState::Failed("This release has no checksum, so it can't be installed automatically. Download it from GitHub instead.".into()));
        return;
    }
    set(s, UpdateState::Downloading(rel.clone(), 0.0));
    let s = s.clone();
    std::thread::spawn(move || match fetch(&s, &rel) {
        Ok(p) => set(&s, UpdateState::Ready(rel, p)),
        Err(e) => set(&s, UpdateState::Failed(e)),
    });
}

fn fetch(s: &Arc<Shared>, rel: &Release) -> Result<PathBuf, String> {
    let dir = crate::engine::config::data_dir().join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = dir.join("download.part");
    let r = agent()
        .get(&rel.url)
        .header("User-Agent", "Clipboard")
        .call()
        .map_err(|e| format!("The download failed ({e})"))?;
    let mut body = r.into_body().into_reader().take(300 << 20);
    let mut f = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let (mut done, mut buf, mut shown) = (0u64, vec![0u8; 1 << 16], 0.0);
    loop {
        let n = body
            .read(&mut buf)
            .map_err(|e| format!("The download stopped ({e})"))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        let p = if rel.size > 0 {
            done as f32 / rel.size as f32
        } else {
            0.0
        };
        if p - shown > 0.01 {
            shown = p;
            set(s, UpdateState::Downloading(rel.clone(), p.min(1.0)));
        }
    }
    drop(f);
    let sum = sha256_of(&part).map_err(|e| e.to_string())?;
    if Some(&sum) != rel.sha256.as_ref() {
        let _ = std::fs::remove_file(&part);
        return Err("The download didn't match its checksum and was thrown away".into());
    }
    let exe = dir.join(format!("Clipboard-Setup-{}.exe", rel.version));
    std::fs::rename(&part, &exe).map_err(|e| e.to_string())?;
    Ok(exe)
}

/// Starts the downloaded setup, which waits for this program to close.
pub fn install(s: &Arc<Shared>) {
    let (rel, path) = match &*s.update.lock() {
        UpdateState::Ready(r, p) => (r.clone(), p.clone()),
        _ => return,
    };
    if !rel.can_install {
        set(s, UpdateState::Failed(NOT_HOME.into()));
        return;
    }
    // The file may have been swapped since it was downloaded.
    if sha256_of(&path).ok() != rel.sha256 {
        set(
            s,
            UpdateState::Failed("The downloaded file changed. Please download it again.".into()),
        );
        return;
    }
    match std::process::Command::new(&path)
        .args(["--install", "--silent"])
        .spawn()
    {
        Ok(_) => crate::win::quit(s),
        Err(e) => set(
            s,
            UpdateState::Failed(format!("Couldn't start the update: {e}")),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_repository_name_moves_to_clipboard() {
        assert_eq!(moved_to("grigals/paste-history"), Some("grigals/clipboard"));
        assert_eq!(
            moved_to("https://github.com/Grigals/Paste-History"),
            Some("grigals/clipboard")
        );
    }

    #[test]
    fn other_repositories_stay_where_they_are() {
        assert_eq!(moved_to("grigals/clipboard"), None);
        assert_eq!(moved_to("someone/paste-history"), None);
        assert_eq!(moved_to(""), None);
    }

    #[test]
    fn only_real_repository_addresses_are_accepted() {
        assert_eq!(
            clean_repository("me/paste-history").as_deref(),
            Some("me/paste-history")
        );
        assert_eq!(
            clean_repository(" https://github.com/me/app.git/ ").as_deref(),
            Some("me/app")
        );
        assert_eq!(clean_repository("justme"), None);
        assert_eq!(clean_repository("me/../x"), None);
        assert_eq!(clean_repository("me/a b"), None);
        assert_eq!(clean_repository(""), None);
    }

    #[test]
    fn only_the_programs_own_repository_installs() {
        assert!(installs_from(
            "grigals/paste-history",
            "grigals/paste-history"
        ));
        assert!(installs_from(
            "Grigals/Paste-History",
            "grigals/paste-history"
        ));
        assert!(!installs_from(
            "someone/paste-history",
            "grigals/paste-history"
        ));
        assert!(!installs_from("grigals/paste-history", ""));
    }

    #[test]
    fn found_releases_are_not_installable_by_themselves() {
        let u = "https://github.com/me/app/releases/download/x/setup.exe";
        let j = format!("[{}]", release("v0.2.0", false, u));
        let r = newest(&j, "0.1.0", false, "me/app").unwrap().unwrap();
        assert!(!r.can_install);
    }

    fn release(tag: &str, pre: bool, url: &str) -> String {
        let d = "a".repeat(64);
        format!(
            r#"{{"tag_name":"{tag}","draft":false,"prerelease":{pre},"body":"notes","assets":[{{"name":"Clipboard-Setup-{tag}.exe","browser_download_url":"{url}","size":5,"digest":"sha256:{d}"}}]}}"#
        )
    }

    #[test]
    fn the_newest_release_is_offered() {
        let u = "https://github.com/me/app/releases/download/x/setup.exe";
        let j = format!(
            "[{},{},{}]",
            release("v0.2.0", false, u),
            release("v0.10.0", false, u),
            release("v1.0.0-beta.1", true, u)
        );
        let r = newest(&j, "0.1.0", false, "me/app").unwrap().unwrap();
        assert_eq!(r.version, "0.10.0");
        assert_eq!(r.sha256.as_ref().unwrap().len(), 64);
        assert_eq!(
            newest(&j, "0.1.0", true, "me/app")
                .unwrap()
                .unwrap()
                .version,
            "1.0.0-beta.1"
        );
        assert_eq!(newest(&j, "0.10.0", false, "me/app").unwrap(), None);
        let evil = format!(
            "[{}]",
            release("v9.0.0", false, "https://example.com/setup.exe")
        );
        assert_eq!(newest(&evil, "0.1.0", false, "me/app").unwrap(), None);
        assert!(newest("{}", "0.1.0", false, "me/app").is_err());
    }
}
