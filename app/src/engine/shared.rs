//! What the windows and the background threads share.

use crate::engine::config::Config;
use crate::engine::settings_file::SettingsFile;
use crate::engine::store::{Clip, Folder, Store};
use crate::engine::update::UpdateState;
use crate::engine::vault::Method;
use parking_lot::{Mutex, RwLock};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// How long a short message stays.
pub const TOAST_SECONDS: f32 = 3.2;

pub struct Shared {
    cfg: RwLock<Arc<Config>>,
    /// Goes up with every change to the settings.
    pub cfg_rev: AtomicU64,
    cfg_dirty: AtomicBool,
    pub cfg_error: Mutex<Option<String>>,
    pub store: Mutex<Store>,
    clips: RwLock<Arc<Vec<Clip>>>,
    folders: RwLock<Arc<Vec<Folder>>>,
    /// What a search looks through; made by the first search after a change.
    searchable: Mutex<Option<Searchable>>,
    /// Goes up with every change to the clips.
    pub rev: AtomicU64,
    /// Redraws the windows; the engine itself knows nothing about them.
    redraw: OnceLock<Box<dyn Fn() + Send + Sync>>,
    file: Mutex<SettingsFile>,
    /// Preview mode: nothing is listened to, read or saved.
    pub demo: bool,
    pub hidden_hwnd: AtomicIsize,
    pub main_hwnd: AtomicIsize,
    pub popup_hwnd: AtomicIsize,
    pub menu_hwnd: AtomicIsize,
    /// The window to paste into.
    pub target_hwnd: AtomicIsize,
    pub popup_open: AtomicBool,
    /// Pinned with its button, the popup stays open while other windows are used.
    pub popup_pinned: AtomicBool,
    pub popup_gen: AtomicU64,
    /// The popup opens next on its emoji list.
    pub popup_emoji: AtomicBool,
    pub menu_open: AtomicBool,
    pub menu_gen: AtomicU64,
    /// Asks the main window to show a page.
    pub goto: Mutex<Option<Goto>>,
    pub hotkey_problems: Mutex<Vec<String>>,
    toast: Mutex<Option<(String, Instant)>>,
    pub update: Mutex<UpdateState>,
    pub quit: AtomicBool,
    /// When the popup or library was last used, in milliseconds; for locking when idle.
    last_use: AtomicI64,
}

/// Clips and, in the same order, their words in lower case.
struct Searchable {
    clips: Arc<Vec<Clip>>,
    texts: Arc<Vec<String>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Goto {
    Library,
    Settings,
    Updates,
    Clip(i64),
}

impl Shared {
    pub fn new(cfg: Config, store: Store, demo: bool) -> Arc<Shared> {
        let s = Arc::new(Shared {
            cfg: RwLock::new(Arc::new(cfg)),
            cfg_rev: AtomicU64::new(1),
            cfg_dirty: AtomicBool::new(false),
            cfg_error: Mutex::new(None),
            store: Mutex::new(store),
            clips: Default::default(),
            folders: Default::default(),
            searchable: Mutex::new(None),
            rev: AtomicU64::new(1),
            redraw: OnceLock::new(),
            file: Mutex::new(SettingsFile::new(crate::engine::config::config_path())),
            demo,
            hidden_hwnd: AtomicIsize::new(0),
            main_hwnd: AtomicIsize::new(0),
            popup_hwnd: AtomicIsize::new(0),
            menu_hwnd: AtomicIsize::new(0),
            target_hwnd: AtomicIsize::new(0),
            popup_open: AtomicBool::new(false),
            popup_pinned: AtomicBool::new(false),
            popup_gen: AtomicU64::new(0),
            popup_emoji: AtomicBool::new(false),
            menu_open: AtomicBool::new(false),
            menu_gen: AtomicU64::new(0),
            goto: Mutex::new(None),
            hotkey_problems: Mutex::new(vec![]),
            toast: Mutex::new(None),
            update: Mutex::new(UpdateState::Idle),
            quit: AtomicBool::new(false),
            last_use: AtomicI64::new(now_ms()),
        });
        s.reload();
        s
    }

    pub fn cfg(&self) -> Arc<Config> {
        self.cfg.read().clone()
    }

    pub fn change_cfg(&self, f: impl FnOnce(&mut Config)) {
        let mut c = (*self.cfg()).clone();
        f(&mut c);
        self.set_cfg(c, true);
    }

    fn set_cfg(&self, c: Config, save: bool) {
        let old = self.cfg();
        if *old == c {
            return;
        }
        let keys = old.shortcuts != c.shortcuts;
        let keep = old.history != c.history;
        let lock = old.lock != c.lock;
        *self.cfg.write() = Arc::new(c);
        self.cfg_rev.fetch_add(1, SeqCst);
        if save {
            self.cfg_dirty.store(true, SeqCst);
        }
        if self.demo {
            return;
        }
        if keys {
            crate::win::post(self, crate::win::WM_REKEY);
        }
        if keep {
            self.trim();
        }
        if lock {
            self.keep_key();
        }
        self.repaint_all();
    }

    // ------------------------------------------------------------ lock and encryption

    pub fn method(&self) -> Method {
        self.store.lock().method()
    }

    pub fn locked(&self) -> bool {
        self.store.lock().locked()
    }

    /// The popup or library was used: the idle lock starts counting again.
    pub fn used_now(&self) {
        self.last_use.store(now_ms(), SeqCst);
    }

    pub fn unlock(&self, password: &str) -> Result<(), String> {
        self.store
            .lock()
            .unlock(password)
            .map_err(|e| e.to_string())?;
        self.unlocked();
        Ok(())
    }

    /// At start: a key remembered earlier in this Windows session unlocks without asking.
    pub fn unlock_remembered(&self) {
        if self.demo || self.cfg().lock.on_restart || !self.locked() {
            return;
        }
        let Some(sealed) = crate::win::remembered_key() else {
            return;
        };
        if self.store.lock().unlock_remembered(&sealed).is_ok() {
            self.unlocked();
        }
    }

    fn unlocked(&self) {
        self.used_now();
        self.keep_key();
        self.reload();
    }

    /// Locks a password-protected history now; the Windows lock has nothing to lock.
    pub fn lock_now(&self) {
        let mut st = self.store.lock();
        if st.method() != Method::Password || st.locked() {
            return;
        }
        st.lock();
        drop(st);
        self.reload();
    }

    /// Turns encryption on or off, or changes the password.
    pub fn protect(&self, method: Method, password: Option<&str>) -> Result<(), String> {
        if self.demo {
            return Err("Not in the preview".into());
        }
        self.store.lock().protect(method, password)?;
        self.used_now();
        self.keep_key();
        self.reload();
        Ok(())
    }

    /// Remembers the key for this Windows session only when asked to, and forgets it otherwise.
    fn keep_key(&self) {
        if self.demo {
            return;
        }
        let st = self.store.lock();
        let remember = st.method() == Method::Password && !self.cfg().lock.on_restart;
        match st.remember().filter(|_| remember) {
            Some(sealed) => crate::win::remember_key(&sealed),
            None => crate::win::forget_key(),
        }
    }

    /// Locks after the chosen time without use.
    fn check_idle(&self) {
        let mins = self.cfg().lock.after_minutes;
        let idle = now_ms() - self.last_use.load(SeqCst);
        if mins > 0 && idle > mins as i64 * 60_000 {
            self.lock_now();
        }
    }

    pub fn on_change(&self, redraw: impl Fn() + Send + Sync + 'static) {
        let _ = self.redraw.set(Box::new(redraw));
    }

    /// Reads the settings file; a broken one is shown and leaves the settings as they are.
    pub fn load_settings(&self) {
        let read = self.file.lock().load();
        match read {
            Ok(c) => self.set_cfg(c, false),
            Err(e) => *self.cfg_error.lock() = Some(e),
        }
    }

    /// Saves now, so that there is a file to open.
    pub fn save_settings(&self) {
        self.cfg_dirty.store(true, SeqCst);
        self.flush_cfg();
    }

    pub fn trim(&self) {
        let h = self.cfg().history.clone();
        let _ = self.store.lock().trim(h.max_items, h.keep_days);
        self.reload();
    }

    pub fn flush_cfg(&self) {
        if self.demo || !self.cfg_dirty.swap(false, SeqCst) {
            return;
        }
        let ours = self.cfg();
        let saved = self.file.lock().save(&ours);
        match saved {
            Ok(c) => {
                *self.cfg_error.lock() = None;
                // A change made meanwhile is saved by the next round.
                if Arc::ptr_eq(&ours, &self.cfg()) {
                    self.set_cfg(c, false);
                }
            }
            Err(e) => {
                *self.cfg_error.lock() = Some(e);
                self.repaint_all();
            }
        }
    }

    /// Saves changes shortly after they happen, and picks up edits made to the file by hand.
    pub fn watch_config(self: &Arc<Self>) {
        let s = self.clone();
        std::thread::spawn(move || {
            let path = s.file.lock().path().to_path_buf();
            let stamp = || std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let mut seen = stamp();
            while !s.quit.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(600));
                s.check_idle();
                if s.cfg_dirty.load(SeqCst) {
                    s.flush_cfg();
                    seen = stamp();
                    continue;
                }
                let t = stamp();
                if t.is_some() && t != seen {
                    seen = t;
                    let read = s.file.lock().load();
                    match read {
                        Ok(c) => {
                            *s.cfg_error.lock() = None;
                            s.set_cfg(c, false);
                        }
                        Err(e) => {
                            *s.cfg_error.lock() = Some(e);
                            s.repaint_all();
                        }
                    }
                }
            }
        });
    }

    pub fn clips(&self) -> Arc<Vec<Clip>> {
        self.clips.read().clone()
    }

    pub fn searchable(&self, clips: &Arc<Vec<Clip>>) -> Arc<Vec<String>> {
        let mut kept = self.searchable.lock();
        match &*kept {
            Some(x) if Arc::ptr_eq(&x.clips, clips) => x.texts.clone(),
            _ => {
                let texts: Arc<Vec<String>> = Arc::new(
                    clips
                        .iter()
                        .map(crate::engine::listing::searchable)
                        .collect(),
                );
                *kept = Some(Searchable {
                    clips: clips.clone(),
                    texts: texts.clone(),
                });
                texts
            }
        }
    }

    pub fn folders(&self) -> Arc<Vec<Folder>> {
        self.folders.read().clone()
    }

    pub fn reload(&self) {
        let (c, f) = {
            let st = self.store.lock();
            (
                st.list().unwrap_or_default(),
                st.folders().unwrap_or_default(),
            )
        };
        let slots = |c: &[Clip]| {
            let mut v: Vec<_> = c.iter().filter_map(|c| c.slot).collect();
            v.sort_unstable();
            v
        };
        let filled = slots(&c);
        let refilled = filled != slots(&self.clips());
        *self.clips.write() = Arc::new(c);
        // The keys of a slot belong to other programs while it is empty.
        if refilled && !self.demo {
            crate::win::post(self, crate::win::WM_REKEY);
        }
        *self.folders.write() = Arc::new(f);
        *self.searchable.lock() = None;
        self.rev.fetch_add(1, SeqCst);
        self.repaint_all();
    }

    /// The quick slots that hold a clip.
    pub fn filled_slots(&self) -> Vec<usize> {
        self.clips().iter().filter_map(|c| c.slot).collect()
    }

    /// Runs a change on the store and refreshes every window.
    pub fn with_store<T>(
        &self,
        f: impl FnOnce(&Store) -> crate::engine::sql::Result<T>,
    ) -> Option<T> {
        let r = f(&self.store.lock());
        match r {
            Ok(v) => {
                self.reload();
                Some(v)
            }
            Err(e) => {
                self.toast(format!("Couldn't save that: {e}"));
                None
            }
        }
    }

    pub fn repaint_all(&self) {
        if let Some(f) = self.redraw.get() {
            f();
        }
    }

    pub fn toast(&self, s: impl Into<String>) {
        *self.toast.lock() = Some((s.into(), Instant::now()));
        self.repaint_all();
    }

    pub fn current_toast(&self) -> Option<(String, f32)> {
        let mut t = self.toast.lock();
        match &*t {
            Some((s, at)) if at.elapsed().as_secs_f32() < TOAST_SECONDS => {
                Some((s.clone(), at.elapsed().as_secs_f32()))
            }
            Some(_) => {
                *t = None;
                None
            }
            None => None,
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}
