//! What the windows and the background threads share.

use crate::config::Config;
use crate::store::{Clip, Folder, Store};
use crate::update::UpdateState;
use parking_lot::{Mutex, RwLock};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

pub struct Shared {
    cfg: RwLock<Arc<Config>>,
    /// Goes up with every change to the settings.
    pub cfg_rev: AtomicU64,
    cfg_dirty: AtomicBool,
    pub cfg_error: Mutex<Option<String>>,
    pub store: Mutex<Store>,
    clips: RwLock<Arc<Vec<Clip>>>,
    folders: RwLock<Arc<Vec<Folder>>>,
    /// Goes up with every change to the clips.
    pub rev: AtomicU64,
    pub ctx: OnceLock<egui::Context>,
    /// Preview mode: nothing is listened to, read or saved.
    pub demo: bool,
    pub hidden_hwnd: AtomicIsize,
    pub main_hwnd: AtomicIsize,
    pub popup_hwnd: AtomicIsize,
    pub menu_hwnd: AtomicIsize,
    /// The window to paste into.
    pub target_hwnd: AtomicIsize,
    pub popup_open: AtomicBool,
    pub popup_gen: AtomicU64,
    pub menu_open: AtomicBool,
    pub menu_gen: AtomicU64,
    /// Asks the main window to show a page.
    pub goto: Mutex<Option<Goto>>,
    pub hotkey_problems: Mutex<Vec<String>>,
    toast: Mutex<Option<(String, Instant)>>,
    pub update: Mutex<UpdateState>,
    pub quit: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Goto {
    Library,
    Settings,
    Updates,
    Clip(i64),
}

pub fn popup_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("pastehistory-popup")
}
pub fn menu_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("pastehistory-menu")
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
            rev: AtomicU64::new(1),
            ctx: OnceLock::new(),
            demo,
            hidden_hwnd: AtomicIsize::new(0),
            main_hwnd: AtomicIsize::new(0),
            popup_hwnd: AtomicIsize::new(0),
            menu_hwnd: AtomicIsize::new(0),
            target_hwnd: AtomicIsize::new(0),
            popup_open: AtomicBool::new(false),
            popup_gen: AtomicU64::new(0),
            menu_open: AtomicBool::new(false),
            menu_gen: AtomicU64::new(0),
            goto: Mutex::new(None),
            hotkey_problems: Mutex::new(vec![]),
            toast: Mutex::new(None),
            update: Mutex::new(UpdateState::Idle),
            quit: AtomicBool::new(false),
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
        self.repaint_all();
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
        if let Err(e) = self.cfg().save(&crate::config::config_path()) {
            self.toast(format!("Couldn't save the settings: {e}"));
        }
    }

    /// Saves changes shortly after they happen, and picks up edits made to the file by hand.
    pub fn watch_config(self: &Arc<Self>) {
        let s = self.clone();
        std::thread::spawn(move || {
            let path = crate::config::config_path();
            let stamp = || std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let mut seen = stamp();
            while !s.quit.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(600));
                if s.cfg_dirty.load(SeqCst) {
                    s.flush_cfg();
                    seen = stamp();
                    continue;
                }
                let t = stamp();
                if t.is_some() && t != seen {
                    seen = t;
                    match Config::load(&path) {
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
    pub fn folders(&self) -> Arc<Vec<Folder>> {
        self.folders.read().clone()
    }

    pub fn reload(&self) {
        let (c, f) = {
            let st = self.store.lock();
            (st.list().unwrap_or_default(), st.folders().unwrap_or_default())
        };
        *self.clips.write() = Arc::new(c);
        *self.folders.write() = Arc::new(f);
        self.rev.fetch_add(1, SeqCst);
        self.repaint_all();
    }

    /// Runs a change on the store and refreshes every window.
    pub fn with_store<T>(&self, f: impl FnOnce(&Store) -> crate::sql::Result<T>) -> Option<T> {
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
        if let Some(ctx) = self.ctx.get() {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            if !self.demo {
                ctx.request_repaint_of(popup_id());
                ctx.request_repaint_of(menu_id());
            }
        }
    }

    pub fn toast(&self, s: impl Into<String>) {
        *self.toast.lock() = Some((s.into(), Instant::now()));
        self.repaint_all();
    }

    pub fn current_toast(&self) -> Option<(String, f32)> {
        let mut t = self.toast.lock();
        match &*t {
            Some((s, at)) if at.elapsed().as_secs_f32() < 3.2 => Some((s.clone(), at.elapsed().as_secs_f32())),
            Some(_) => {
                *t = None;
                None
            }
            None => None,
        }
    }
}
