//! The settings window: its pages, search and shortcut recorder.

use crate::engine::categories as cat;
use crate::engine::config::{
    Action, CodeColours, Config, Glass, MAX_OPEN_KEYS, Place, QUICK_SLOTS, SIZE_PERCENT, SIZE_STEP,
    Slot, ThemeMode,
};
use crate::engine::languages;
use crate::engine::shared::Shared;
use crate::engine::update::{self, UpdateState};
use crate::engine::vault::Method;
use crate::ui::{self as t, ButtonLook, Pal, ic};
use crate::win;
use egui::{Align, Color32, Id, Layout, Rect, RichText, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    General,
    Shortcuts,
    Popup,
    Categories,
    Appearance,
    History,
    Privacy,
    Lock,
    Updates,
    Data,
    About,
}

/// The widest the settings column grows; wider lines are hard to follow.
const COLUMN_MAX: f32 = 720.0;
/// The least room kept at each side of the column when the window is narrow.
const COLUMN_SIDE: f32 = 32.0;
/// The content panel's distance from the window's top, right and bottom edges, and its corners.
const PANEL_INSET: f32 = 12.0;
const PANEL_RADIUS: u8 = 12;
/// Room kept free on the right for the scroll bar.
const SCROLL_GAP: f32 = 18.0;

/// Where the settings column starts and how wide it is, in `room`: as wide as it
/// may be, and centred once the window is wider than that.
fn column(room: f32) -> (f32, f32) {
    let width = room.min(COLUMN_MAX);
    (((room - width) / 2.0).floor().max(0.0), width)
}

/// The order all grigals apps share: General, Appearance, the app's own pages, Shortcuts,
/// Backup and files, Updates, About.
const PAGES: [(Page, char, &str, &str); 11] = [
    (
        Page::General,
        ic::SETTINGS,
        "General",
        "How Clipboard starts and behaves",
    ),
    (
        Page::Appearance,
        ic::BRUSH,
        "Appearance",
        "Theme, colours, glass and size",
    ),
    (
        Page::Popup,
        ic::PASTE,
        "Clipboard",
        "The window that opens with your shortcut",
    ),
    (
        Page::Categories,
        ic::ALL,
        "Categories",
        "The lists beside your clips: show, hide and arrange them",
    ),
    (
        Page::History,
        ic::HISTORY,
        "History",
        "What is recorded and for how long",
    ),
    (
        Page::Privacy,
        ic::SHIELD,
        "Privacy",
        "What Clipboard should never record",
    ),
    (
        Page::Lock,
        ic::LOCK,
        "Lock and encryption",
        "Keep saved clips unreadable without you",
    ),
    (
        Page::Shortcuts,
        ic::KEYBOARD,
        "Shortcuts",
        "Keys that work in every program",
    ),
    (
        Page::Data,
        ic::DATA,
        "Backup and files",
        "Your clips, your settings file",
    ),
    (
        Page::Updates,
        ic::SYNC,
        "Updates",
        "New versions from GitHub",
    ),
    (Page::About, ic::INFO, "About", ""),
];

impl Page {
    pub fn named(name: &str) -> Option<Page> {
        PAGES
            .iter()
            .map(|x| x.0)
            .find(|p| format!("{p:?}").eq_ignore_ascii_case(name))
    }
}

pub struct Settings {
    pub page: Page,
    recording: Option<Slot>,
    new_app: String,
    repo: Option<String>,
    search: String,
    /// What the search found the last time it was drawn.
    hits: Vec<(Page, t::Found)>,
    /// Lock and encryption: the method chosen but not yet applied, and the new password.
    want: Option<Method>,
    pw1: String,
    pw2: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            page: Page::General,
            recording: None,
            new_app: String::new(),
            repo: None,
            search: String::new(),
            hits: vec![],
            want: None,
            pw1: String::new(),
            pw2: String::new(),
        }
    }
}

impl Settings {
    pub fn at(page: Page) -> Settings {
        Settings {
            page,
            ..Default::default()
        }
    }

    /// Shows what a search finds, for a picture of it.
    pub fn searching(query: &str) -> Settings {
        Settings {
            search: query.into(),
            ..Default::default()
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// The pages by name, and the rows, that a search finds.
    pub fn find(&mut self, ui: &mut Ui, s: &Arc<Shared>, query: &str) -> Vec<(Page, t::Found)> {
        let mut hits = vec![];
        for (page, _, name, about) in PAGES {
            if t::matches(query, &[name, about]) {
                let f = t::Found {
                    title: name.into(),
                    about: about.into(),
                    group: String::new(),
                };
                hits.push((page, f));
            }
            for f in t::rows_of(ui, |ui| self.page_ui(ui, s, page)) {
                let wanted = t::matches(query, &[&f.title, &f.about, &f.group]);
                if wanted && !hits.iter().any(|(_, h)| *h == f) {
                    hits.push((page, f));
                }
            }
        }
        hits
    }

    fn page_ui(&mut self, ui: &mut Ui, s: &Arc<Shared>, page: Page) {
        match page {
            Page::General => general(ui, s),
            Page::Shortcuts => self.shortcuts(ui, s),
            Page::Popup => popup(ui, s),
            Page::Categories => categories(ui, s),
            Page::Appearance => appearance(ui, s),
            Page::History => history(ui, s),
            Page::Privacy => self.privacy(ui, s),
            Page::Lock => self.lock_page(ui, s),
            Page::Updates => self.updates(ui, s),
            Page::Data => data(ui, s),
            Page::About => about_page(ui, s),
        }
    }

    fn open(&mut self, ui: &Ui, page: Page, row: Option<&str>) {
        self.page = page;
        self.search.clear();
        t::seek(ui.ctx(), row);
    }

    /// The search box, or in the narrow menu a button that makes room for it.
    fn search_box(&mut self, ui: &mut Ui, s: &Shared) {
        let id = Id::unique("settings-search");
        let find = !self.is_recording()
            && ui
                .ctx()
                .input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F));
        if s.cfg().library.side_icons_only {
            let row = t::nav(ui, ic::SEARCH, "Find a setting", None, false, None);
            if t::nav_tip(row, "Find a setting (Ctrl+F)", None).clicked() || find {
                s.change_cfg(|c| c.library.side_icons_only = false);
                ui.memory_mut(|m| m.request_focus(id));
            }
            return;
        }
        if find {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let w = ui.available_width();
        let resp = t::field(
            ui,
            &mut self.search,
            "Find a setting",
            Some(ic::SEARCH),
            w,
            id,
        );
        // Enter opens the first thing found.
        if resp.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && let Some((page, f)) = self.hits.first().cloned()
        {
            self.open(ui, page, Some(&f.title));
        }
    }

    /// What the search found, each opening its page.
    fn results(&mut self, ui: &mut Ui) {
        let mut open = None;
        for (page, f) in &self.hits {
            let (_, ch, page_name, _) = PAGES
                .iter()
                .copied()
                .find(|x| x.0 == *page)
                .unwrap_or(PAGES[0]);
            let is_page = f.title == page_name;
            let place = if f.group.is_empty() || is_page {
                page_name.to_string()
            } else {
                format!("{page_name} \u{203a} {}", f.group)
            };
            let line = if f.about.is_empty() || is_page {
                place
            } else {
                format!("{place}  \u{b7}  {}", f.about)
            };
            if t::result(ui, ch, &f.title, &line).clicked() {
                open = Some((*page, f.title.clone()));
            }
        }
        if let Some((page, title)) = open {
            self.open(ui, page, Some(&title));
        }
    }

    /// `true` when the person goes back to the library.
    pub fn ui(&mut self, ui: &mut Ui, s: &Arc<Shared>, side: Rect, main: Rect) -> bool {
        let p = &Pal::now();
        let mut back = false;
        let before = self.page;
        ui.scope_builder(
            UiBuilder::new().max_rect(Rect::from_min_max(
                side.min + vec2(12.0, 4.0),
                side.max - vec2(8.0, 8.0),
            )),
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| t::side_head(ui, s, "Settings"));
                let row = t::nav(ui, ic::BACK, "Back to clips", None, false, None);
                if t::nav_tip(row, "Back to clips", None).clicked() {
                    back = true;
                }
                ui.add_space(6.0);
                self.search_box(ui, s);
                ui.add_space(6.0);
                let searching = !self.search.trim().is_empty();
                for (page, ch, name, _) in PAGES {
                    let on = !searching && self.page == page;
                    let row = t::nav(ui, ch, name, None, on, None);
                    if t::nav_tip(row, name, None).clicked() {
                        self.open(ui, page, None);
                    }
                }
            },
        );
        if self.recording.is_none()
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
            && ui.memory(|m| m.focused().is_none())
        {
            // A search is closed first.
            if self.search.is_empty() {
                back = true;
            } else {
                self.search.clear();
            }
        }
        if back || before != self.page {
            t::seek(ui.ctx(), None);
        }
        if (back || before != self.page) && self.recording.take().is_some() {
            win::post(s, win::WM_REKEY);
        }
        let r = Rect::from_min_max(
            main.min + vec2(4.0, PANEL_INSET),
            main.max - vec2(PANEL_INSET, PANEL_INSET),
        );
        ui.painter().rect(
            r,
            f32::from(PANEL_RADIUS),
            if p.dark {
                Color32::from_black_alpha(52)
            } else {
                Color32::from_white_alpha(120)
            },
            Stroke::new(1.0, p.line),
            egui::StrokeKind::Inside,
        );
        let query = self.search.trim().to_string();
        self.hits = if query.is_empty() {
            vec![]
        } else {
            self.find(ui, s, &query)
        };
        let found = match self.hits.len() {
            0 => format!("Nothing found for \u{201c}{query}\u{201d}"),
            1 => "1 setting".to_string(),
            n => format!("{n} settings"),
        };
        let (name, about) = if query.is_empty() {
            let page = PAGES.iter().find(|x| x.0 == self.page).unwrap_or(&PAGES[0]);
            (page.2, page.3)
        } else {
            ("Find a setting", found.as_str())
        };
        // The scroll bar's room is taken off again inside, so both sides keep COLUMN_SIDE.
        let inner = Rect::from_min_max(
            r.min + vec2(COLUMN_SIDE, 20.0),
            r.max - vec2(COLUMN_SIDE - SCROLL_GAP, 2.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("settings", name))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (left, width) = column(inner.width() - SCROLL_GAP);
                    let at = ui.cursor().min + vec2(left, 0.0);
                    let col = Rect::from_min_max(at, pos2(at.x + width, ui.max_rect().bottom()));
                    ui.scope_builder(UiBuilder::new().max_rect(col), |ui| {
                        ui.set_max_width(width);
                        ui.label(RichText::new(name).font(t::bold(p, 8.0)).color(p.text));
                        if !about.is_empty() {
                            t::dim(ui, about);
                        }
                        ui.add_space(8.0);
                        if query.is_empty() {
                            self.page_ui(ui, s, self.page);
                        } else {
                            self.results(ui);
                        }
                        ui.add_space(20.0);
                    });
                });
        });
        back
    }

    fn shortcuts(&mut self, ui: &mut Ui, s: &Arc<Shared>) {
        let p = &Pal::now();
        let cfg = s.cfg();
        let keys = &cfg.shortcuts;
        let clips = s.clips();
        let problems = s.hotkey_problems.lock().clone();
        let mut set: Option<(Slot, String)> = None;
        let mut show = |ui: &mut Ui, (slot, name, about): (Slot, &str, &str)| {
            let k = keys.get(slot);
            let warning = if k.is_empty() {
                None
            } else if keys.repeats(slot) {
                Some("These keys are already used above, so they do nothing here.")
            } else if win::parse_keys(k).is_none() {
                Some("Clipboard can't use these keys. Choose others.")
            } else if problems.iter().any(|x| x == k) {
                Some("Another program uses these keys. Clipboard takes over once they are free.")
            } else {
                None
            };
            let adding = slot.action == Action::Open && slot.n == keys.popup.len() && slot.n > 0;
            t::row(ui, name, warning.unwrap_or(about), |ui| {
                if self.recording == Some(slot) {
                    if t::button(ui, None, "Cancel", ButtonLook::Secondary).clicked() {
                        self.recording = None;
                        win::post(s, win::WM_REKEY);
                    }
                    ui.label(RichText::new("Press the keys…").color(p.accent));
                    return;
                }
                if !k.is_empty() && t::icon_button(ui, ic::CLOSE, "Remove this shortcut").clicked()
                {
                    set = Some((slot, String::new()));
                }
                let label = match (k.is_empty(), adding) {
                    (false, _) => "Change",
                    (true, true) => "Add keys",
                    (true, false) => "Set keys",
                };
                if t::button(ui, None, label, ButtonLook::Secondary).clicked() {
                    self.recording = Some(slot);
                    // The current shortcuts would fire instead of being recorded.
                    win::post(s, win::WM_PAUSE_KEYS);
                }
                if k.is_empty() {
                    return;
                }
                if warning.is_some() {
                    t::icon_at(
                        ui,
                        pos2(ui.cursor().right() - 8.0, ui.cursor().center().y),
                        ic::WARN,
                        14.0,
                        p.warn,
                    );
                    ui.add_space(24.0);
                }
                t::keycaps(ui, k);
            });
        };
        let rows = shortcut_rows(keys.popup.len());
        for (title, open) in [("Open", true), ("Actions", false)] {
            t::group(ui, title, |ui| {
                for row in rows.iter().filter(|r| (r.0.action == Action::Open) == open) {
                    show(ui, *row);
                }
            });
        }
        t::group(ui, "Quick paste", |ui| {
            t::dim(
                ui,
                "Right-click a clip and choose Quick paste; its keys then paste it into any window.",
            );
            for n in 0..QUICK_SLOTS {
                let clip = clips.iter().find(|c| c.slot == Some(n));
                let about = clip.map_or("No clip yet".into(), |c| {
                    c.headline(cfg.privacy.hide_secrets)
                });
                show(ui, (Slot::quick(n), &format!("Clip {}", n + 1), &about));
            }
        });
        if let Some(slot) = self.recording {
            ui.ctx().request_repaint_after_secs(0.03);
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.recording = None;
                win::post(s, win::WM_REKEY);
            } else if ui.input(|i| i.viewport().focused.unwrap_or(false))
                && let Some(k) = win::held_keys()
            {
                set = Some((slot, k));
            }
        }
        if let Some((slot, k)) = set {
            self.recording = None;
            match keys.used_by(&k, slot).filter(|_| !k.is_empty()) {
                Some(other) if other.action == Action::Open => {
                    s.toast(format!("{k} already opens Clipboard"));
                }
                Some(_) => s.toast(format!("{k} already does something else here")),
                None => s.change_cfg(|c| c.shortcuts.set(slot, k)),
            }
            win::post(s, win::WM_REKEY);
        }
        t::group(ui, "Inside Clipboard", |ui| {
            for (what, k) in [
                ("Paste the chosen clip", "Enter"),
                ("Paste it as plain text", "Shift+Enter"),
                ("Only copy it", "Ctrl+Enter"),
                ("Paste one of the first nine", "Ctrl+1\u{2013}9"),
                ("Next list or folder", "Tab"),
                ("Pin or unpin", "Ctrl+P"),
                ("Show or hide a password or key", "Ctrl+R"),
                ("Edit in the library", "Ctrl+E"),
                ("Delete", "Ctrl+Delete"),
                ("Clear the search, then close", "Esc"),
            ] {
                t::row(ui, what, "", |ui| t::keycaps(ui, k));
            }
        });
    }

    fn lock_page(&mut self, ui: &mut Ui, s: &Arc<Shared>) {
        if s.locked() {
            t::card(ui, |ui| {
                t::dim(ui, "Unlock Clipboard to change these settings");
            });
            return;
        }
        let now = s.method();
        let mut pick = self.want.unwrap_or(now);
        t::row(
            ui,
            "Protect saved clips",
            "Clips, pictures and the programs they came from, on disk",
            |ui| {
                t::segmented(
                    ui,
                    &mut pick,
                    &[
                        (Method::Off, "Off"),
                        (Method::Windows, "Windows account"),
                        (Method::Password, "Password"),
                    ],
                );
            },
        );
        if pick != self.want.unwrap_or(now) {
            self.pw1.clear();
            self.pw2.clear();
            if pick == Method::Password {
                // Nothing changes until a password is typed.
                self.want = Some(pick);
            } else {
                self.want = None;
                apply(s, pick, None);
            }
        }
        let about = match pick {
            Method::Off => "Clips are saved as plain text, readable by anyone who gets the file",
            Method::Windows => {
                "Encrypted with your Windows sign-in, with no password to type. Protects the file \
                 if it is copied or the disk is taken; anyone signed in as you can still read it"
            }
            Method::Password => {
                "Encrypted with your own password. Clipboard locks again when you choose below"
            }
        };
        t::card(ui, |ui| {
            t::dim(ui, about);
        });
        if pick == Method::Password {
            self.new_password(ui, s, now);
        }
        if now == Method::Password && self.want.is_none() {
            lock_again(ui, s);
        }
    }

    /// The two password boxes, for turning the password on or changing it.
    fn new_password(&mut self, ui: &mut Ui, s: &Arc<Shared>, now: Method) {
        let p = &Pal::now();
        let change = now == Method::Password;
        t::heading(
            ui,
            if change {
                "Change the password"
            } else {
                "Password"
            },
        );
        t::card(ui, |ui| {
            let w = (ui.available_width() / 2.0 - 6.0).min(260.0);
            ui.horizontal(|ui| {
                t::password_field(ui, &mut self.pw1, "New password", w, Id::unique("pw1"));
                t::password_field(ui, &mut self.pw2, "Type it again", w, Id::unique("pw2"));
            });
            let problem = password_problem(&self.pw1, &self.pw2);
            ui.add_space(6.0);
            t::dim(ui, problem.unwrap_or("Ready"));
            ui.label(
                RichText::new(
                    "If you forget it, the clips can't be recovered by anyone. You can still \
                     start over with an empty history.",
                )
                .color(p.warn),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = if change {
                    "Change password"
                } else {
                    "Encrypt with this password"
                };
                let go = ui
                    .add_enabled_ui(problem.is_none(), |ui| {
                        t::button(ui, Some(ic::LOCK), label, ButtonLook::Primary)
                    })
                    .inner
                    .clicked();
                if !change && t::button(ui, None, "Cancel", ButtonLook::Secondary).clicked() {
                    self.want = None;
                    self.pw1.clear();
                    self.pw2.clear();
                }
                if go && apply(s, Method::Password, Some(&self.pw1)) {
                    self.want = None;
                    self.pw1.clear();
                    self.pw2.clear();
                }
            });
        });
    }

    fn privacy(&mut self, ui: &mut Ui, s: &Arc<Shared>) {
        t::group(ui, "Recording", |ui| {
            switch(
                ui,
                s,
                "Incognito",
                "Nothing you copy is saved until you turn this off",
                |c| &mut c.privacy.incognito,
            );
            switch(
                ui,
                s,
                "Respect private copies",
                "Skips what password managers and browsers mark as private",
                |c| &mut c.privacy.honour_private,
            );
            switch(
                ui,
                s,
                "Hide passwords and keys",
                "Dots in place of passwords, card numbers and API keys, until you choose to see them",
                |c| &mut c.privacy.hide_secrets,
            );
            switch(
                ui,
                s,
                "Clear the history when Clipboard quits",
                "Pinned clips, folders and quick paste clips stay",
                |c| &mut c.privacy.clear_on_exit,
            );
        });
        t::heading(ui, "Never record from these programs");
        t::card(ui, |ui| {
            let apps = s.cfg().privacy.excluded_apps.clone();
            let mut gone = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (i, a) in apps.iter().enumerate() {
                    if t::chip(ui, &format!("{a}   ×"), None, false)
                        .on_hover_text("Click to remove")
                        .clicked()
                    {
                        gone = Some(i);
                    }
                }
            });
            if let Some(i) = gone {
                s.change_cfg(|c| {
                    c.privacy.excluded_apps.remove(i);
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let id = Id::unique("new-app");
                t::field(ui, &mut self.new_app, "program.exe", None, 240.0, id);
                let name = self.new_app.trim().to_lowercase();
                let ok = !name.is_empty() && !apps.contains(&name);
                let enter = ui.memory(|m| m.had_focus_last_frame(id))
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let b = ui
                    .add_enabled_ui(ok, |ui| {
                        t::button(ui, Some(ic::ADD), "Add", ButtonLook::Secondary)
                    })
                    .inner;
                if ok && (b.clicked() || enter) {
                    let name = if name.ends_with(".exe") {
                        name
                    } else {
                        format!("{name}.exe")
                    };
                    s.change_cfg(|c| c.privacy.excluded_apps.push(name));
                    self.new_app.clear();
                }
            });
        });
        t::dim(
            ui,
            "Your clips stay on this computer. Clipboard only goes online to look for updates, or when you press Translate.",
        );
    }

    fn updates(&mut self, ui: &mut Ui, s: &Arc<Shared>) {
        let p = &Pal::now();
        let state = s.update.lock().clone();
        let cfg = s.cfg();
        t::card(ui, |ui| {
            ui.horizontal(|ui| {
                let (ch, col) = medal(&state);
                let (r, _) = ui.allocate_exact_size(vec2(MEDAL, MEDAL), Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), MEDAL / 2.0, t::alpha(col, 40));
                t::icon_at(ui, r.center(), ch, 15.0, col);
                ui.allocate_ui_with_layout(
                    vec2((ui.available_width() - 190.0).max(160.0), MEDAL),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let (a, b) = update_words(&state, cfg.updates.last_check);
                        ui.label(RichText::new(a).font(t::bold(p, 0.0)).color(p.text));
                        ui.label(RichText::new(b).font(t::body(p, -2.0)).color(p.faint));
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &state {
                    UpdateState::Available(r) if !r.can_install => {
                        if t::button(ui, Some(ic::OPEN), "Open", ButtonLook::Primary).clicked() {
                            win::open(&r.page);
                        }
                    }
                    UpdateState::Available(_) => {
                        if t::button(ui, Some(ic::DOWNLOAD), "Download", ButtonLook::Primary)
                            .clicked()
                        {
                            update::download(s);
                        }
                    }
                    UpdateState::Ready(..) => {
                        if t::button(ui, Some(ic::SYNC), "Install now", ButtonLook::Primary)
                            .clicked()
                        {
                            update::install(s);
                        }
                    }
                    UpdateState::Checking | UpdateState::Downloading(..) => {}
                    UpdateState::Failed(_) => {
                        if t::button(ui, Some(ic::SYNC), "Try again", ButtonLook::Primary).clicked()
                        {
                            update::check(s, true);
                        }
                    }
                    UpdateState::Idle | UpdateState::UpToDate => {
                        if t::button(ui, Some(ic::SYNC), "Check now", ButtonLook::Primary).clicked()
                        {
                            update::check(s, true);
                        }
                    }
                });
            });
            if let UpdateState::Downloading(_, k) = &state {
                ui.add_space(6.0);
                t::progress(ui, *k);
            }
            if let UpdateState::Available(r) | UpdateState::Ready(r, _) = &state {
                if !r.notes.trim().is_empty() {
                    ui.add_space(8.0);
                    let notes: String = r.notes.chars().take(1500).collect();
                    ui.label(RichText::new(notes).font(t::body(p, -1.0)).color(p.dim));
                }
                if ui.link("See it on GitHub").clicked() {
                    win::open(&r.page);
                }
            }
        });
        t::group(ui, "Checking", |ui| {
            switch(
                ui,
                s,
                "Check automatically",
                "Once a day; nothing is downloaded until you choose",
                |c| &mut c.updates.check,
            );
            switch(
                ui,
                s,
                "Include test versions",
                "Newer, but less tried",
                |c| &mut c.updates.prereleases,
            );
            t::row(
                ui,
                "GitHub address",
                if update::installs_from(&cfg.updates.repository, update::HOME_REPOSITORY) {
                    "Where releases are published, as owner/name"
                } else {
                    "New versions from here are shown, not installed"
                },
                |ui| {
                    let mut text = self
                        .repo
                        .clone()
                        .unwrap_or_else(|| cfg.updates.repository.clone());
                    let good = update::clean_repository(&text).is_some();
                    if !text.trim().is_empty() {
                        let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                        t::icon_at(
                            ui,
                            r.center(),
                            if good { ic::CHECK } else { ic::WARN },
                            14.0,
                            if good { p.ok } else { p.warn },
                        );
                    }
                    let resp =
                        t::field(ui, &mut text, "owner/name", None, 200.0, Id::unique("repo"));
                    if resp.changed() {
                        let clean = update::clean_repository(&text);
                        if clean.is_some() || text.trim().is_empty() {
                            s.change_cfg(|c| c.updates.repository = clean.unwrap_or_default());
                            let mut u = s.update.lock();
                            if matches!(
                                *u,
                                UpdateState::Available(_)
                                    | UpdateState::Failed(_)
                                    | UpdateState::UpToDate
                            ) {
                                *u = UpdateState::Idle;
                            }
                        }
                        self.repo = Some(text);
                    } else if resp.lost_focus() {
                        self.repo = None;
                    }
                },
            );
        });
        t::dim(
            ui,
            "Every download is checked against its published checksum before it is installed. \
             Nothing installs unless you choose.",
        );
    }
}

/// The size of the round status mark on the update card, the same in every app: with the
/// card's padding it makes the card 56 high.
const MEDAL: f32 = 32.0;

/// The icon and colour of the update card's status mark.
fn medal(state: &UpdateState) -> (char, Color32) {
    let p = &Pal::now();
    match state {
        UpdateState::UpToDate => (ic::CHECK, p.ok),
        UpdateState::Available(_) | UpdateState::Downloading(..) | UpdateState::Ready(..) => {
            (ic::DOWNLOAD, p.accent)
        }
        UpdateState::Failed(_) => (ic::WARN, p.warn),
        UpdateState::Idle | UpdateState::Checking => (ic::SYNC, p.dim),
    }
}

/// The two lines of the update card: what is going on, and a little more about it.
fn update_words(state: &UpdateState, checked_at: i64) -> (String, String) {
    let app = format!("Clipboard {}", update::VERSION);
    match state {
        UpdateState::Idle => (
            "Not checked yet".into(),
            if checked_at == 0 {
                format!("You have {app}")
            } else {
                last_check(checked_at)
            },
        ),
        UpdateState::Checking => ("Checking…".into(), String::new()),
        UpdateState::UpToDate => ("You have the newest version".into(), app),
        UpdateState::Available(r) => (
            format!("{} is available", r.version),
            format!("You have {app}"),
        ),
        UpdateState::Downloading(r, k) => (
            format!("Downloading {}", r.version),
            format!("{:.0} %", k * 100.0),
        ),
        UpdateState::Ready(r, _) => (
            format!("{} is ready", r.version),
            "Clipboard closes and opens again; your clips stay".into(),
        ),
        UpdateState::Failed(e) => ("That didn't work".into(), e.clone()),
    }
}

fn last_check(at: i64) -> String {
    if at == 0 {
        "Not checked yet".into()
    } else {
        format!("Last checked {}", t::ago(at))
    }
}

fn switch(
    ui: &mut Ui,
    s: &Arc<Shared>,
    name: &str,
    about: &str,
    get: impl Fn(&mut Config) -> &mut bool,
) -> bool {
    let mut c = (*s.cfg()).clone();
    let mut v = *get(&mut c);
    let mut changed = false;
    t::row(ui, name, about, |ui| {
        changed = t::toggle(ui, &mut v, name).changed()
    });
    if changed {
        s.change_cfg(|c| *get(c) = v);
    }
    changed
}

struct Scale {
    range: std::ops::RangeInclusive<u32>,
    /// Finer steps at the low end.
    log: bool,
    suffix: &'static str,
}

fn scale(range: std::ops::RangeInclusive<u32>, suffix: &'static str) -> Scale {
    Scale {
        range,
        log: false,
        suffix,
    }
}

fn slider(
    ui: &mut Ui,
    s: &Arc<Shared>,
    (name, about): (&str, &str),
    x: Scale,
    get: impl Fn(&mut Config) -> &mut u32,
) {
    let mut c = (*s.cfg()).clone();
    let mut v = *get(&mut c);
    let mut changed = false;
    t::row(ui, name, about, |ui| {
        changed = t::slider(ui, &mut v, x.range, x.log, x.suffix, true, name);
    });
    if changed {
        s.change_cfg(|c| *get(c) = v);
    }
}

fn general(ui: &mut Ui, s: &Arc<Shared>) {
    t::group(ui, "Startup", |ui| {
        if switch(
            ui,
            s,
            "Start with Windows",
            "Clipboard waits in the tray, ready for your shortcut",
            |c| &mut c.general.start_with_windows,
        ) && !s.demo
        {
            win::autostart(s.cfg().general.start_with_windows);
        }
        switch(
            ui,
            s,
            "Start in the tray",
            "Opens without showing the window",
            |c| &mut c.general.start_hidden,
        );
        switch(
            ui,
            s,
            "Keep running in the tray when closed",
            "Off: the close button quits Clipboard",
            |c| &mut c.general.close_to_tray,
        );
    });
    t::group(ui, "Translate", |ui| {
        t::row(
            ui,
            "Translate into",
            "Language for the Translate button",
            |ui| language_choice(ui, s),
        );
    });
}

/// The "Translate into" list, with a box on top to find a language by typing.
fn language_choice(ui: &mut Ui, s: &Arc<Shared>) {
    let now = s.cfg().general.translate_to.clone();
    let find_id = Id::unique("lang-find");
    let combo = egui::ComboBox::from_id_salt("lang")
        .selected_text(languages::name_of(&now))
        .width(240.0)
        .height(320.0)
        // Clicking into the find box must not close the list.
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let mut query: String = ui.data(|d| d.get_temp(find_id)).unwrap_or_default();
            let field = t::field(
                ui,
                &mut query,
                "Find a language",
                Some(ic::SEARCH),
                ui.available_width(),
                find_id,
            );
            if !field.has_focus() && query.is_empty() {
                field.request_focus();
            }
            let found = languages::find(&query);
            // Enter takes the first language found.
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let mut pick = enter.then(|| found.first().map(|l| l.code)).flatten();
            if found.is_empty() {
                t::dim(ui, "No language found");
            }
            for l in found {
                let text = if l.native == l.name {
                    l.name.to_string()
                } else {
                    format!("{}  \u{b7}  {}", l.name, l.native)
                };
                if ui.selectable_label(now == l.code, text).clicked() {
                    pick = Some(l.code);
                }
            }
            if let Some(code) = pick {
                s.change_cfg(|c| c.general.translate_to = code.into());
                ui.close();
            }
            ui.data_mut(|d| d.insert_temp(find_id, query));
        });
    // The list opens with an empty find box each time.
    if combo.inner.is_none() {
        ui.data_mut(|d| d.remove::<String>(find_id));
    }
}

/// Turns encryption on, off or to another method, and says how it went.
fn apply(s: &Arc<Shared>, m: Method, password: Option<&str>) -> bool {
    match s.protect(m, password) {
        Ok(()) => {
            s.toast(match m {
                Method::Off => "Clips are saved as plain text again",
                Method::Windows => "Clips are now encrypted with your Windows account",
                Method::Password => "Clips are now encrypted with your password",
            });
            true
        }
        Err(e) => {
            s.toast(format!("Couldn't change the encryption: {e}"));
            false
        }
    }
}

/// `None` when the two boxes hold a usable password.
fn password_problem(a: &str, b: &str) -> Option<&'static str> {
    if a.chars().count() < 8 {
        Some("At least 8 characters. A short sentence works well")
    } else if b.is_empty() {
        Some("Now type it again")
    } else if a != b {
        Some("The two passwords differ")
    } else {
        None
    }
}

/// When a password-protected history locks again.
fn lock_again(ui: &mut Ui, s: &Arc<Shared>) {
    t::heading(ui, "Lock again");
    t::row(
        ui,
        "After this long without use",
        "Counted from the last time you used Clipboard or the library",
        |ui| {
            let mut v = s.cfg().lock.after_minutes;
            if t::segmented(
                ui,
                &mut v,
                &[
                    (5, "5 min"),
                    (15, "15 min"),
                    (60, "1 h"),
                    (240, "4 h"),
                    (0, "Never"),
                ],
            ) {
                s.change_cfg(|c| c.lock.after_minutes = v);
            }
        },
    );
    switch(
        ui,
        s,
        "When Windows locks",
        "Win+L, the screen saver or closing the lid",
        |c| &mut c.lock.on_windows_lock,
    );
    switch(
        ui,
        s,
        "When Clipboard restarts",
        "Off: remembered until you sign out of Windows or restart the PC",
        |c| &mut c.lock.on_restart,
    );
    t::row(
        ui,
        "Lock now",
        "Clips copied while locked are saved after you unlock",
        |ui| {
            if t::button(ui, Some(ic::LOCK), "Lock now", ButtonLook::Secondary).clicked() {
                s.lock_now();
            }
        },
    );
}

fn popup(ui: &mut Ui, s: &Arc<Shared>) {
    let cfg = s.cfg();
    t::group(ui, "Window", |ui| {
        t::row(ui, "Open it", "Where Clipboard appears", |ui| {
            let mut v = cfg.popup.place;
            if t::segmented(
                ui,
                &mut v,
                &[
                    (Place::Cursor, "At the pointer"),
                    (Place::Center, "In the middle"),
                    (Place::Last, "Last place"),
                ],
            ) {
                s.change_cfg(|c| c.popup.place = v);
            }
        });
        slider(ui, s, ("Width", ""), scale(360..=1200, " px"), |c| {
            &mut c.popup.width
        });
        slider(ui, s, ("Height", ""), scale(320..=900, " px"), |c| {
            &mut c.popup.height
        });
    });
    t::group(ui, "List", |ui| {
        switch(
            ui,
            s,
            "Show a preview",
            "The whole clip beside the list",
            |c| &mut c.popup.show_preview,
        );
        switch(
            ui,
            s,
            "Compact list",
            "More clips at a glance in Clipboard",
            |c| &mut c.popup.compact,
        );
        switch(
            ui,
            s,
            "Pinned clips first",
            "Keeps them at the top of every list",
            |c| &mut c.popup.pinned_first,
        );
    });
    t::group(ui, "Pasting", |ui| {
        switch(
            ui,
            s,
            "Paste straight away",
            "Off: choosing a clip only copies it",
            |c| &mut c.popup.paste_on_select,
        );
        switch(
            ui,
            s,
            "Plain text by default",
            "Shift then pastes with formatting",
            |c| &mut c.popup.plain_by_default,
        );
    });
    t::group(ui, "Main window", |ui| {
        switch(
            ui,
            s,
            "Compact list",
            "One line for each clip (Ctrl+M)",
            |c| &mut c.library.compact,
        );
        switch(
            ui,
            s,
            "Icons only in the side menu",
            "More room for your clips (Ctrl+B)",
            |c| &mut c.library.side_icons_only,
        );
    });
    ui.add_space(8.0);
    if t::button(ui, Some(ic::PASTE), "Try Clipboard", ButtonLook::Primary).clicked() && !s.demo {
        win::show_popup(s);
    }
}

fn categories(ui: &mut Ui, s: &Arc<Shared>) {
    let cfg = s.cfg();
    let folders = s.folders();
    let all = cat::arrange(&cfg.categories, &folders);
    let last = all.len().saturating_sub(1);
    ui.spacing_mut().item_spacing.y = 4.0;
    for (i, c) in all.iter().enumerate() {
        let row = ui
            .push_id(&c.key, |ui| category_row(ui, c, i > 0, i < last))
            .inner;
        if let Some(show) = row.show {
            s.change_cfg(|x| cat::set_hidden(&mut x.categories, &c.key, !show));
        }
        if let Some(down) = row.step {
            s.change_cfg(|x| cat::step(&mut x.categories, &folders, &all, &c.key, down));
        }
        if let Some((key, after)) = t::reorder(ui, &row.grip, &c.key, row.rect) {
            let before = if after { all.get(i + 1) } else { Some(c) };
            s.change_cfg(|x| {
                cat::move_before(
                    &mut x.categories,
                    &folders,
                    &key,
                    before.map(|b| b.key.as_str()),
                )
            });
        }
    }
    ui.add_space(4.0);
    t::dim(
        ui,
        "Drag them into any order. A hidden one only leaves the lists; its clips stay under All clips.",
    );
    if t::button(
        ui,
        Some(ic::SYNC),
        "Usual order, show all",
        ButtonLook::Secondary,
    )
    .clicked()
    {
        s.change_cfg(|x| x.categories = Default::default());
    }
}

struct CategoryRow {
    rect: Rect,
    grip: egui::Response,
    /// Down rather than up.
    step: Option<bool>,
    show: Option<bool>,
}

fn category_row(ui: &mut Ui, c: &cat::Category, up: bool, down: bool) -> CategoryRow {
    let p = &Pal::now();
    const HEIGHT: f32 = 44.0;
    const CONTROLS: f32 = 150.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    ui.painter().rect(
        rect,
        10.0,
        p.card,
        Stroke::new(1.0, p.line),
        egui::StrokeKind::Inside,
    );
    let words = Rect::from_min_max(rect.min, rect.max - vec2(CONTROLS, 0.0));
    // Arrow buttons do the same by keyboard, so the handle itself isn't a Tab stop.
    let grip = ui
        .interact(words, ui.scope_id().with("grip"), Sense::DRAG)
        .on_hover_cursor(egui::CursorIcon::Grab);
    let mid = rect.center().y;
    let tint = c.color.as_ref().map_or(p.dim, |x| t::hex(x));
    t::icon_at(ui, pos2(rect.left() + 20.0, mid), ic::GRIP, 14.0, p.faint);
    t::icon_at(
        ui,
        pos2(rect.left() + 48.0, mid),
        t::category_icon(c.filter),
        15.0,
        if c.hidden { p.faint } else { tint },
    );
    t::one_line(
        ui,
        pos2(rect.left() + 68.0, mid),
        &c.name,
        t::body(p, 0.0),
        if c.hidden { p.faint } else { p.text },
        words.width() - 76.0,
    );
    let (mut step, mut show) = (None, None);
    let right = Rect::from_min_max(pos2(words.right(), rect.top()), rect.max - vec2(12.0, 0.0));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(right)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let mut on = !c.hidden;
            ui.add_enabled_ui(c.key != cat::ALL, |ui| {
                if t::toggle(ui, &mut on, &format!("Show {}", c.name)).changed() {
                    show = Some(on);
                }
            });
            ui.add_space(6.0);
            for (can, ch, tip, dir) in [
                (down, ic::DOWN, "Move down", true),
                (up, ic::UP, "Move up", false),
            ] {
                ui.add_enabled_ui(can, |ui| {
                    if t::icon_button(ui, ch, tip).clicked() {
                        step = Some(dir);
                    }
                });
            }
        },
    );
    CategoryRow {
        rect,
        grip,
        step,
        show,
    }
}

fn appearance(ui: &mut Ui, s: &Arc<Shared>) {
    t::group(ui, "Colours", |ui| colours(ui, s));
    t::group(ui, "Glass", |ui| glass(ui, s));
}

fn colours(ui: &mut Ui, s: &Arc<Shared>) {
    let cfg = s.cfg();
    t::row(ui, "Theme", "", |ui| {
        let mut v = cfg.appearance.theme;
        if t::segmented(
            ui,
            &mut v,
            &[
                (ThemeMode::System, "Same as Windows"),
                (ThemeMode::Light, "Light"),
                (ThemeMode::Dark, "Dark"),
            ],
        ) {
            s.change_cfg(|c| c.appearance.theme = v);
        }
    });
    t::row(ui, "Accent colour", "Of what is chosen", |ui| {
        let now = t::hex(&cfg.appearance.accent);
        let mut rgb = [now.r(), now.g(), now.b()];
        if ui
            .color_edit_button_srgb(&mut rgb)
            .on_hover_text("Any other colour")
            .changed()
        {
            s.change_cfg(|c| {
                c.appearance.accent = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
            });
        }
        ui.spacing_mut().item_spacing.x = 4.0;
        for (c, name) in t::COLORS.iter().rev() {
            let chosen = cfg.appearance.accent.eq_ignore_ascii_case(c);
            if t::swatch(ui, c, name, chosen).clicked() {
                s.change_cfg(|x| x.appearance.accent = c.to_string());
            }
        }
    });
    t::row(ui, "Code", "JSON, XML and program code in clips", |ui| {
        let mut v = cfg.appearance.code_colours;
        if t::segmented(
            ui,
            &mut v,
            &[
                (CodeColours::Soft, "Soft"),
                (CodeColours::Bright, "Bright"),
                (CodeColours::Warm, "Warm"),
                (CodeColours::Off, "Off"),
            ],
        ) {
            s.change_cfg(|c| c.appearance.code_colours = v);
        }
    });
    t::row(
        ui,
        "Size",
        "Of everything in the window, in percent",
        |ui| {
            let mut v = cfg.appearance.size;
            if t::stepper(ui, &mut v, SIZE_PERCENT, SIZE_STEP, "%", "size") {
                s.change_cfg(|c| c.appearance.size = v);
            }
        },
    );
}

fn glass(ui: &mut Ui, s: &Arc<Shared>) {
    let cfg = s.cfg();
    let about = if s.demo || win::can_glass() {
        "Acrylic blurs what is behind, Mica takes the wallpaper's colours"
    } else {
        "Glass needs Windows 11 (22H2 or newer)"
    };
    t::row(ui, "Glass", about, |ui| {
        let mut v = cfg.appearance.glass;
        if t::segmented(
            ui,
            &mut v,
            &[
                (Glass::Acrylic, "Acrylic"),
                (Glass::Mica, "Mica"),
                (Glass::Tabbed, "Deep Mica"),
                (Glass::Off, "Off"),
            ],
        ) {
            s.change_cfg(|c| c.appearance.glass = v);
        }
    });
    let off = cfg.appearance.glass == Glass::Off;
    let about = if off {
        "Choose a kind of glass first"
    } else {
        "0 is the clearest glass, 100 nearly solid"
    };
    t::row(ui, "See-through", about, |ui| {
        let mut v = cfg.appearance.tint;
        if t::slider(ui, &mut v, 0..=100, false, "", !off, "See-through") {
            s.change_cfg(|c| c.appearance.tint = v);
        }
    });
}

fn history(ui: &mut Ui, s: &Arc<Shared>) {
    t::group(ui, "Keep", |ui| {
        slider(
            ui,
            s,
            (
                "Keep at most",
                "Pinned clips, folders and quick paste clips don't count",
            ),
            Scale {
                log: true,
                ..scale(20..=20000, " clips")
            },
            |c| &mut c.history.max_items,
        );
        t::row(
            ui,
            "Delete clips after",
            "Counted from when they were last used",
            |ui| {
                let mut v = s.cfg().history.keep_days;
                if t::segmented(
                    ui,
                    &mut v,
                    &[
                        (0, "Never"),
                        (7, "7 days"),
                        (30, "30 days"),
                        (90, "90 days"),
                        (365, "1 year"),
                    ],
                ) {
                    s.change_cfg(|c| c.history.keep_days = v);
                }
            },
        );
    });
    t::group(ui, "Record", |ui| {
        switch(
            ui,
            s,
            "Text and links",
            "With formatting, where there is any",
            |c| &mut c.history.text,
        );
        switch(ui, s, "Pictures", "Screenshots and copied images", |c| {
            &mut c.history.images
        });
        switch(
            ui,
            s,
            "Text in pictures",
            "Reads the words in new pictures on this PC, so a search finds them",
            |c| &mut c.history.read_images,
        );
        switch(
            ui,
            s,
            "Files",
            "The list of copied files, not their contents",
            |c| &mut c.history.files,
        );
        slider(
            ui,
            s,
            ("Largest picture", "Bigger ones are skipped"),
            scale(1..=100, " MB"),
            |c| &mut c.history.max_image_mb,
        );
    });
}

fn data(ui: &mut Ui, s: &Arc<Shared>) {
    let p = &Pal::now();
    if let Some(e) = s.cfg_error.lock().clone() {
        t::card(ui, |ui| {
            ui.label(
                RichText::new(
                    "The settings file has a mistake, so the last good settings are in use",
                )
                .font(t::bold(p, 0.0))
                .color(p.warn),
            );
            t::dim(ui, e);
        });
    }
    t::row(
        ui,
        "Settings file",
        &crate::engine::config::config_path().display().to_string(),
        |ui| {
            if t::button(ui, Some(ic::DOC), "Open", ButtonLook::Secondary).clicked() && !s.demo {
                let path = crate::engine::config::config_path();
                if !path.exists() {
                    s.save_settings();
                }
                win::open(&path.display().to_string());
            }
        },
    );
    t::dim(ui, "Changes you save in the file are used right away.");
    t::row(
        ui,
        "Back up clips",
        "Text, links, files and folders in one file",
        |ui| {
            if t::button(ui, Some(ic::DOWNLOAD), "Back up", ButtonLook::Secondary).clicked()
                && !s.demo
            {
                let s = s.clone();
                std::thread::spawn(move || {
                    let Some(path) =
                        win::pick_file(true, "Clipboard backup", "Clipboard backup", "json")
                    else {
                        return;
                    };
                    let r = s
                        .store
                        .lock()
                        .export()
                        .map_err(|e| e.to_string())
                        .and_then(|j| std::fs::write(&path, j).map_err(|e| e.to_string()));
                    match r {
                        Ok(()) => s.toast("Backup saved"),
                        Err(e) => s.toast(format!("The backup failed: {e}")),
                    }
                });
            }
        },
    );
    t::row(
        ui,
        "Restore clips",
        "Adds the clips of a backup to yours",
        |ui| {
            if t::button(ui, Some(ic::OPEN), "Restore", ButtonLook::Secondary).clicked() && !s.demo
            {
                let s = s.clone();
                std::thread::spawn(move || {
                    let Some(path) = win::pick_file(false, "", "Clipboard backup", "json") else {
                        return;
                    };
                    let r = std::fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|j| s.store.lock().import(&j));
                    s.reload();
                    match r {
                        Ok(n) => s.toast(format!("{n} clips restored")),
                        Err(e) => s.toast(e),
                    }
                });
            }
        },
    );
    t::row(
        ui,
        "All settings",
        "Back to how they were at the start; clips stay",
        |ui| {
            if t::button(ui, None, "Reset", ButtonLook::Danger).clicked() {
                s.change_cfg(|c| {
                    // Usage data in state.json isn't a setting, so it stays too.
                    let old = std::mem::take(c);
                    *c = Config::default();
                    c.updates = old.updates;
                    c.general.start_with_windows = old.general.start_with_windows;
                    c.emoji.recent = old.emoji.recent;
                    (c.popup.last_x, c.popup.last_y) = (old.popup.last_x, old.popup.last_y);
                });
                s.toast("Settings reset");
            }
        },
    );
}

/// The big mark and name at the top of About.
const ABOUT_MARK: f32 = 48.0;

fn about_page(ui: &mut Ui, s: &Arc<Shared>) {
    let p = &Pal::now();
    t::card(ui, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ABOUT_MARK, ABOUT_MARK), Sense::hover());
            crate::ui::library::logo(ui, r);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new("Clipboard")
                        .font(t::bold(p, 8.0))
                        .color(p.text),
                );
                t::dim(
                    ui,
                    format!(
                        "Version {}  \u{b7}  a modern clipboard manager for Windows",
                        update::VERSION
                    ),
                );
            });
        });
    });
    let repo = update::clean_repository(&s.cfg().updates.repository);
    t::group(ui, "", |ui| {
        if let Some(repo) = &repo {
            t::row(
                ui,
                "Source and releases",
                &format!("github.com/{repo}"),
                |ui| {
                    if t::button(ui, Some(ic::OPEN), "Open", ButtonLook::Secondary).clicked() {
                        win::open(&format!("https://github.com/{repo}"));
                    }
                },
            );
        }
        let n = s.clips().len();
        t::row(
            ui,
            "Clips",
            &format!("{n} clips in {} folders", s.folders().len()),
            |_| {},
        );
    });
    t::group(ui, "", |ui| {
        t::row(ui, "Licence", "MIT", |ui| {
            if t::button(ui, Some(ic::OPEN), "Open", ButtonLook::Secondary).clicked() {
                open_beside_exe(LICENCE);
            }
        });
        t::row(
            ui,
            "Third-party licences",
            "The open-source parts Clipboard is built with",
            |ui| {
                if t::button(ui, Some(ic::OPEN), "Open", ButtonLook::Secondary).clicked() {
                    open_beside_exe(THIRD_PARTY);
                }
            },
        );
    });
    t::group(ui, "", |ui| {
        t::row(ui, "Report a problem", "On GitHub", |ui| {
            if t::button(ui, Some(ic::OPEN), "Open", ButtonLook::Secondary).clicked() {
                let repo = repo.as_deref().unwrap_or(update::HOME_REPOSITORY);
                win::open(&format!("https://github.com/{repo}/issues/new/choose"));
            }
        });
        t::row(
            ui,
            "Details for a report",
            "Nothing names your files, drives or folders",
            |ui| {
                if t::button(ui, None, "Copy", ButtonLook::Secondary).clicked() {
                    ui.ctx().copy_text(report_details(win::build_number()));
                    s.toast("Copied");
                }
            },
        );
        let dir = crate::crash::folder();
        let crashes = crate::crash::count(&dir);
        t::row(ui, "Crash reports", &crate::crash::rule(), |ui| {
            ui.add_enabled_ui(crashes > 0, |ui| {
                if t::button(ui, Some(ic::OPEN), "Open folder", ButtonLook::Secondary).clicked() {
                    win::open(&dir.display().to_string());
                }
            });
        });
    });
}

/// A file shipped beside the exe, and its name in the repository.
struct Shipped {
    /// The setup names it LICENSE.txt; the portable zip keeps the repository's name.
    beside_exe: &'static [&'static str],
    in_repo: &'static str,
}

const LICENCE: Shipped = Shipped {
    beside_exe: &["LICENSE.txt", "LICENSE"],
    in_repo: "LICENSE",
};
const THIRD_PARTY: Shipped = Shipped {
    beside_exe: &["THIRD-PARTY-LICENSES.txt"],
    in_repo: "THIRD-PARTY-LICENSES.txt",
};

/// Installed and portable copies keep their licence files beside the exe;
/// a build without them opens the copy on GitHub.
fn open_beside_exe(f: Shipped) {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.to_path_buf()));
    let here = dir.and_then(|d| {
        f.beside_exe
            .iter()
            .map(|name| d.join(name))
            .find(|path| path.is_file())
    });
    match here {
        Some(path) => win::open(&path.display().to_string()),
        None => win::open(&format!(
            "https://github.com/{}/blob/main/{}",
            update::HOME_REPOSITORY,
            f.in_repo
        )),
    }
}

fn report_details(build: u32) -> String {
    format!(
        "Clipboard {}
Windows build {build}
{}
",
        update::VERSION,
        std::env::consts::ARCH
    )
}

/// The rows of the Shortcuts page: one for each open shortcut, one to add another while
/// there is room, then one for each other action.
fn shortcut_rows(open: usize) -> Vec<(Slot, &'static str, &'static str)> {
    let mut rows: Vec<_> = (0..open.max(1))
        .map(|n| {
            let slot = Slot {
                action: Action::Open,
                n,
            };
            (
                slot,
                "Open Clipboard",
                "Shows your clips beside the pointer",
            )
        })
        .collect();
    if open > 0 && open < MAX_OPEN_KEYS {
        let slot = Slot {
            action: Action::Open,
            n: open,
        };
        rows.push((
            slot,
            "Another way to open it",
            "Add more keys that open Clipboard",
        ));
    }
    rows.extend([
        (
            Slot::of(Action::PastePlain),
            "Paste as plain text",
            "Pastes what you copied last without its formatting",
        ),
        (
            Slot::of(Action::Library),
            "Open the library",
            "Shows the library window",
        ),
        (
            Slot::of(Action::Screenshot),
            "Screen snip",
            "Drag over the screen with a pixel magnifier; the picture becomes a clip",
        ),
        (
            Slot::of(Action::Emoji),
            "Emoji",
            "Opens Clipboard on its emoji list, in place of Windows' emoji panel",
        ),
    ]);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_a_row_to_add_open_keys_until_the_limit() {
        let open = |rows: Vec<(Slot, &str, &str)>| {
            rows.iter().filter(|r| r.0.action == Action::Open).count()
        };
        assert_eq!(open(shortcut_rows(0)), 1);
        assert_eq!(open(shortcut_rows(1)), 2);
        assert_eq!(open(shortcut_rows(MAX_OPEN_KEYS)), MAX_OPEN_KEYS);
        assert_eq!(shortcut_rows(1).len(), 6);
    }

    #[test]
    fn a_narrow_window_uses_all_its_width() {
        assert_eq!(column(600.0), (0.0, 600.0));
    }

    #[test]
    fn a_wide_window_centres_the_settings() {
        assert_eq!(column(1820.0), (550.0, COLUMN_MAX));
    }

    fn release(version: &str) -> update::Release {
        update::Release {
            version: version.into(),
            notes: String::new(),
            page: String::new(),
            url: String::new(),
            size: 0,
            sha256: None,
            can_install: true,
        }
    }

    #[test]
    fn the_update_card_says_what_the_shared_design_says() {
        let words = |s: UpdateState| update_words(&s, 0).0;
        assert_eq!(words(UpdateState::Idle), "Not checked yet");
        assert_eq!(words(UpdateState::Checking), "Checking…");
        assert_eq!(words(UpdateState::UpToDate), "You have the newest version");
        assert_eq!(
            words(UpdateState::Available(release("0.7.0"))),
            "0.7.0 is available"
        );
        assert_eq!(
            words(UpdateState::Downloading(release("0.7.0"), 0.5)),
            "Downloading 0.7.0"
        );
        assert_eq!(
            words(UpdateState::Ready(release("0.7.0"), Default::default())),
            "0.7.0 is ready"
        );
        let (title, sub) = update_words(&UpdateState::Failed("No network".into()), 0);
        assert_eq!(
            (title.as_str(), sub.as_str()),
            ("That didn't work", "No network")
        );
        let (_, sub) = update_words(&UpdateState::Available(release("0.7.0")), 0);
        assert_eq!(sub, format!("You have Clipboard {}", update::VERSION));
    }

    #[test]
    fn the_update_medal_is_green_when_current_and_amber_when_failed() {
        crate::ui::Look::set(&Config::default(), true, true);
        let p = Pal::now();
        assert_eq!(medal(&UpdateState::UpToDate).1, p.ok);
        assert_eq!(medal(&UpdateState::Failed(String::new())).1, p.warn);
        assert_eq!(medal(&UpdateState::Available(release("1"))).1, p.accent);
    }

    #[test]
    fn appearance_holds_only_look_settings() {
        let ctx = egui::Context::default();
        t::fonts(&ctx);
        let s = Shared::new(
            Config::default(),
            crate::engine::store::Store::memory().unwrap(),
            true,
        );
        crate::ui::Look::set(&Config::default(), true, true);
        let mut st = Settings::default();
        let mut pages_of = |query: &str| {
            let mut hits = vec![];
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                hits = st.find(ui, &s, query);
            });
            out.textures_delta.clear();
            hits.into_iter().map(|h| h.0).collect::<Vec<_>>()
        };
        assert_eq!(pages_of("Icons only"), [Page::Popup]);
        assert!(!pages_of("Compact list").contains(&Page::Appearance));
    }

    #[test]
    fn pages_come_in_the_shared_order() {
        let names: Vec<&str> = PAGES.iter().map(|p| p.2).collect();
        let at = |name| names.iter().position(|n| *n == name).unwrap_or(usize::MAX);
        let shared = [
            "General",
            "Appearance",
            "Shortcuts",
            "Backup and files",
            "Updates",
            "About",
        ];
        assert!(shared.windows(2).all(|w| at(w[0]) < at(w[1])), "{names:?}");
        assert_eq!(
            (at("General"), at("Appearance"), at("About")),
            (0, 1, names.len() - 1)
        );
        // The shared tail sits together, directly after the app's own pages.
        assert_eq!(at("Shortcuts") + 1, at("Backup and files"), "{names:?}");
        assert_eq!(at("Backup and files") + 1, at("Updates"), "{names:?}");
        assert_eq!(at("Updates") + 1, at("About"), "{names:?}");
        assert!(at("Lock and encryption") < at("Shortcuts"), "{names:?}");
    }
}
