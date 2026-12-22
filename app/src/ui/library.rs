//! The main window: side list, clips, details.

use crate::engine::categories as cat;
use crate::engine::listing::{Filter, Listing};
use crate::engine::secrets;
use crate::engine::shared::{Goto, Shared, TOAST_SECONDS};
use crate::engine::store::{Clip, Folder, Kind, parse_color};
use crate::engine::textops::{OPS, percent};
use crate::engine::update::UpdateState;
use crate::ui::code::Coloured;
use crate::ui::settings::{Page, Settings};
use crate::ui::{self as t, ButtonLook, COLORS, Pal, Pictures, ic};
use crate::win;
use egui::text::LayoutJob;
use egui::{
    Align, Align2, Color32, ColorImage, Id, Key, Layout, Modifiers, Rect, RichText, Sense, Stroke,
    StrokeKind, TextureFilter, TextureHandle, TextureOptions, Ui, UiBuilder, pos2, vec2,
};
use image::{RgbaImage, imageops};
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;

/// The words of the open clip with its secrets hidden, worked out once for each text.
#[derive(Default)]
struct Veil {
    text: String,
    masked: Option<String>,
}

impl Veil {
    /// `None` when there is nothing to hide.
    fn over(&mut self, text: &str) -> Option<&str> {
        if self.text != text {
            self.text = text.into();
            self.masked = match secrets::mask(text) {
                Cow::Owned(m) => Some(m),
                Cow::Borrowed(_) => None,
            };
        }
        self.masked.as_deref()
    }
}

#[derive(Clone)]
enum Ask {
    Folder(Folder),
    DeleteFolder(Folder),
    Clear,
    DeleteClips(Vec<i64>),
}

pub struct Library {
    pub settings: Option<Settings>,
    q: String,
    filter: Filter,
    sel: Option<i64>,
    multi: BTreeSet<i64>,
    list: Listing,
    pics: Pictures,
    edit: Option<(i64, String, String)>,
    ask: Option<Ask>,
    undo: Option<(i64, String)>,
    to: Option<i64>,
    password: String,
    /// The clip whose passwords and keys are shown.
    revealed: Option<i64>,
    veil: Veil,
    code: Coloured,
}

impl Default for Library {
    fn default() -> Self {
        Library {
            settings: None,
            q: String::new(),
            filter: Filter::All,
            sel: None,
            multi: BTreeSet::new(),
            list: Listing::default(),
            pics: Pictures::default(),
            edit: None,
            ask: None,
            undo: None,
            to: None,
            password: String::new(),
            revealed: None,
            veil: Veil::default(),
            code: Coloured::default(),
        }
    }
}

impl Library {
    pub fn go(&mut self, g: Goto) {
        match g {
            Goto::Library => {}
            Goto::Settings => self.settings = Some(Settings::default()),
            Goto::Updates => self.settings = Some(Settings::at(Page::Updates)),
            Goto::Clip(id) => {
                self.settings = None;
                self.filter = Filter::All;
                self.q.clear();
                self.multi.clear();
                self.sel = Some(id);
                self.to = Some(id);
            }
        }
    }

    /// Opens one of the questions, for a picture of it.
    pub fn show_dialog(&mut self, s: &Shared, name: &str) {
        let folder = || s.folders().first().cloned();
        self.ask = match name {
            "folder" => folder().map(Ask::Folder),
            "delete-folder" => folder().map(Ask::DeleteFolder),
            "clear" => Some(Ask::Clear),
            "delete" => s.clips().first().map(|c| Ask::DeleteClips(vec![c.id])),
            _ => None,
        };
    }

    /// `true` when the window's close button was pressed.
    pub fn ui(&mut self, ui: &mut Ui, s: &Arc<Shared>, rect: Rect) -> bool {
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), t::TITLE_BAR));
        let close = t::title_bar(ui, rect, "Clipboard", true);
        self.view_keys(ui, s);
        let side_w = if s.cfg().library.side_icons_only {
            t::NARROW_SIDE_WIDTH
        } else {
            t::SIDE_WIDTH
        };
        let side = Rect::from_min_max(
            pos2(rect.left(), bar.bottom()),
            pos2(rect.left() + side_w, rect.bottom()),
        );
        let main = Rect::from_min_max(pos2(side.right(), bar.bottom()), rect.max);
        if let Some(mut st) = self.settings.take() {
            let back = st.ui(ui, s, side, main);
            if !back {
                self.settings = Some(st);
            }
        } else if s.locked() {
            let all = Rect::from_min_max(side.min, main.max);
            t::lock_screen(ui, s, all, &mut self.password);
        } else {
            if ui.input(|i| !i.events.is_empty()) {
                s.used_now();
            }
            self.side(ui, s, side);
            self.content(ui, s, main);
        }
        self.dialogs(ui, s);
        toast(ui, s, rect);
        close
    }

    /// Switches the compact views and opens Settings; not while keys are being chosen for a shortcut.
    fn view_keys(&mut self, ui: &Ui, s: &Shared) {
        if self.settings.as_ref().is_some_and(Settings::is_recording) {
            return;
        }
        let library = self.settings.is_none();
        let (side, rows, open) = ui.ctx().input_mut(|i| {
            (
                i.consume_key(Modifiers::CTRL, Key::B),
                library && i.consume_key(Modifiers::CTRL, Key::M),
                library && i.consume_key(Modifiers::CTRL, Key::Comma),
            )
        });
        if open {
            self.settings = Some(Settings::default());
        }
        if side {
            s.change_cfg(|c| c.library.side_icons_only = !c.library.side_icons_only);
        }
        if rows {
            s.change_cfg(|c| c.library.compact = !c.library.compact);
        }
    }

    fn new_folder(&mut self, s: &Shared) {
        let n = s.folders().len();
        self.ask = Some(Ask::Folder(Folder {
            id: 0,
            name: String::new(),
            color: COLORS[n % COLORS.len()].0.into(),
        }));
    }

    fn side(&mut self, ui: &mut Ui, s: &Arc<Shared>, r: Rect) {
        let p = &Pal::now();
        let cfg = s.cfg();
        let foot_h = 92.0;
        let inner = Rect::from_min_max(
            pos2(r.left() + 12.0, r.top() + 4.0),
            pos2(r.right() - 8.0, r.bottom() - foot_h),
        );
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("side")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        t::side_head(ui, s, "Categories");
                        if cfg.library.side_icons_only {
                            return;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            if t::icon_button(ui, ic::ADD, "New folder").clicked() {
                                self.new_folder(s);
                            }
                            if t::icon_button(ui, ic::SORT, "Show, hide and arrange").clicked() {
                                self.settings = Some(Settings::at(Page::Categories));
                            }
                        });
                    });
                    self.categories(ui, s);
                });
        });
        let foot = Rect::from_min_max(
            pos2(r.left() + 12.0, r.bottom() - foot_h + 6.0),
            pos2(r.right() - 8.0, r.bottom() - 8.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(foot), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let incognito = cfg.privacy.incognito;
            let row = t::nav(
                ui,
                ic::INCOGNITO,
                t::incognito_label(incognito),
                None,
                false,
                incognito.then_some(p.warn),
            );
            if t::incognito_tip(row, incognito).clicked() {
                s.change_cfg(|c| c.privacy.incognito = !incognito);
            }
            let waiting = matches!(
                *s.update.lock(),
                UpdateState::Available(_) | UpdateState::Ready(..)
            );
            let resp = t::nav(ui, ic::SETTINGS, "Settings", None, false, None);
            let resp = t::nav_tip(resp, "Settings (Ctrl+,)", None);
            if waiting {
                ui.painter().circle_filled(
                    if cfg.library.side_icons_only {
                        resp.rect.right_top() + vec2(-9.0, 9.0)
                    } else {
                        pos2(resp.rect.right() - 14.0, resp.rect.center().y)
                    },
                    4.0,
                    p.accent,
                );
            }
            if resp.clicked() {
                self.settings = Some(Settings::at(if waiting {
                    Page::Updates
                } else {
                    Page::General
                }));
            }
        });
    }

    fn categories(&mut self, ui: &mut Ui, s: &Arc<Shared>) {
        let clips = s.clips();
        let folders = s.folders();
        let list = cat::shown_with_clips(&s.cfg().categories, &folders);
        // Hidden or deleted while it was open.
        if !list.iter().any(|c| c.filter == self.filter) {
            self.pick(Filter::All);
        }
        for (i, c) in list.iter().enumerate() {
            let count = clips.iter().filter(|x| c.filter.keeps(x)).count();
            let tint = c.color.as_ref().map(|x| t::hex(x));
            let row = t::nav(
                ui,
                t::category_icon(c.filter),
                &c.name,
                Some(count),
                self.filter == c.filter,
                tint,
            )
            .interact(Sense::click_and_drag());
            let row = t::nav_tip(row, &c.name, Some(count));
            if row.clicked() {
                self.pick(c.filter);
            }
            if let Some((key, after)) = t::reorder(ui, &row, &c.key, row.rect) {
                let before = if after { list.get(i + 1) } else { Some(c) };
                s.change_cfg(|x| {
                    cat::move_before(
                        &mut x.categories,
                        &folders,
                        &key,
                        before.map(|b| b.key.as_str()),
                    )
                });
            }
            row.context_menu(|ui| self.category_menu(ui, s, &list, c));
        }
        if folders.is_empty() && !s.cfg().library.side_icons_only {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                t::dim(ui, "Add folders for clips you use often");
            });
        }
    }

    fn category_menu(
        &mut self,
        ui: &mut Ui,
        s: &Arc<Shared>,
        list: &[cat::Category],
        c: &cat::Category,
    ) {
        let folders = s.folders();
        for (name, down, end) in [
            ("Move up", false, list.first()),
            ("Move down", true, list.last()),
        ] {
            let can = end.is_some_and(|e| e.key != c.key);
            if ui.add_enabled(can, egui::Button::new(name)).clicked() {
                s.change_cfg(|x| cat::step(&mut x.categories, &folders, list, &c.key, down));
            }
        }
        if c.key != cat::ALL && ui.button("Hide").clicked() {
            s.change_cfg(|x| cat::set_hidden(&mut x.categories, &c.key, true));
            s.toast(format!(
                "{} is hidden. Settings › Categories brings it back.",
                c.name
            ));
        }
        if let Some(f) = folders.iter().find(|f| c.filter == Filter::Folder(f.id)) {
            ui.separator();
            if ui.button("Rename or recolour").clicked() {
                self.ask = Some(Ask::Folder(f.clone()));
            }
            if ui.button("Delete folder").clicked() {
                self.ask = Some(Ask::DeleteFolder(f.clone()));
            }
        }
        ui.separator();
        if ui.button("New folder").clicked() {
            self.new_folder(s);
        }
        if ui.button("Arrange categories").clicked() {
            self.settings = Some(Settings::at(Page::Categories));
        }
    }

    fn pick(&mut self, f: Filter) {
        self.filter = f;
        self.multi.clear();
    }

    fn content(&mut self, ui: &mut Ui, s: &Arc<Shared>, r: Rect) {
        let p = &Pal::now();
        let r = Rect::from_min_max(r.min + vec2(4.0, 0.0), r.max - vec2(12.0, 12.0));
        ui.painter().rect(
            r,
            14.0,
            if p.dark {
                Color32::from_black_alpha(52)
            } else {
                Color32::from_white_alpha(120)
            },
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
        let list_w = (r.width() * 0.42).clamp(270.0, 420.0);
        let left = Rect::from_min_size(r.min, vec2(list_w, r.height()));
        let right = Rect::from_min_max(pos2(left.right(), r.top()), r.max);
        ui.painter()
            .vline(left.right(), r.y_range(), Stroke::new(1.0, p.line));

        let id_q = Id::unique("library-search");
        if ui
            .ctx()
            .input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F))
        {
            ui.memory_mut(|m| m.request_focus(id_q));
        }
        let inner = left.shrink(12.0);
        let top = self.notices(ui, s, inner);
        let head = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), 36.0));
        self.search_row(ui, s, head, id_q);
        self.list
            .update(s, &self.q, self.filter, s.cfg().popup.pinned_first);
        if self.sel.is_none_or(|id| self.list.position(id).is_none()) {
            self.sel = self.list.get(0).map(|c| c.id);
            self.multi.clear();
        }
        self.multi.retain(|&id| self.list.position(id).is_some());
        let typing = ui.memory(|m| m.focused().is_some());
        if !typing && self.ask.is_none() {
            self.keys(ui, s);
        }
        let body = Rect::from_min_max(pos2(inner.left(), head.bottom() + 10.0), inner.max);
        self.clips(ui, s, body);
        if self.multi.len() > 1 {
            self.many(ui, s, right.shrink(20.0));
        } else if let Some(c) = self
            .sel
            .and_then(|id| self.list.all().iter().find(|c| c.id == id))
            .cloned()
        {
            self.detail(ui, s, &c, right.shrink(20.0));
        } else {
            t::icon_at(
                ui,
                right.center() - vec2(0.0, 30.0),
                ic::PASTE,
                40.0,
                p.faint,
            );
            ui.painter().text(
                right.center() + vec2(0.0, 16.0),
                Align2::CENTER_CENTER,
                "Copy something to get started",
                t::body(p, 0.0),
                p.faint,
            );
        }
    }

    /// Problems to put right, above the search box. Returns where the list may start.
    fn notices(&mut self, ui: &Ui, s: &Shared, inner: Rect) -> f32 {
        let p = &Pal::now();
        let problems = s.hotkey_problems.lock().clone();
        let broken = s.cfg_error.lock().clone();
        let mut top = inner.top();
        for (text, page) in problems
            .first()
            .map(|k| {
                (
                    format!(
                        "{k} is in use by another program. Clipboard takes it over once it is free."
                    ),
                    Page::Shortcuts,
                )
            })
            .into_iter()
            .chain(broken.map(|e| (format!("The settings file has a mistake: {e}"), Page::Data)))
        {
            let g = ui
                .painter()
                .layout(text, t::body(p, -2.0), p.text, inner.width() - 46.0);
            let h = g.size().y + 18.0;
            let b = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), h));
            ui.painter().rect(
                b,
                10.0,
                t::alpha(p.warn, 30),
                Stroke::new(1.0, t::alpha(p.warn, 90)),
                StrokeKind::Inside,
            );
            t::icon_at(
                ui,
                pos2(b.left() + 18.0, b.center().y),
                ic::WARN,
                14.0,
                p.warn,
            );
            ui.painter()
                .galley(pos2(b.left() + 36.0, b.top() + 9.0), g, p.text);
            let resp = ui.interact(b, Id::unique(("notice", top as i32)), Sense::click());
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.settings = Some(Settings::at(page));
            }
            top = b.bottom() + 8.0;
        }
        top
    }

    /// The search box, the compact switch and the More menu.
    fn search_row(&mut self, ui: &mut Ui, s: &Arc<Shared>, head: Rect, id_q: Id) {
        let p = &Pal::now();
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(head)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                t::field(
                    ui,
                    &mut self.q,
                    "Search",
                    Some(ic::SEARCH),
                    head.width() - 72.0,
                    id_q,
                );
                let compact = s.cfg().library.compact;
                let (tip, ink) = if compact {
                    ("Compact list is on (Ctrl+M)", p.accent)
                } else {
                    ("Compact list (Ctrl+M)", p.dim)
                };
                if t::icon_button_c(ui, ic::LIST, tip, ink).clicked() {
                    s.change_cfg(|c| c.library.compact = !compact);
                }
                let more = t::icon_button(ui, ic::MORE, "More");
                egui::Popup::menu(&more).show(|ui| {
                    ui.set_min_width(200.0);
                    if ui.button("New clip").clicked() {
                        let id = s.with_store(|st| {
                            let id = st.add(
                                &crate::engine::store::Content {
                                    text: "New clip".into(),
                                    ..Default::default()
                                },
                                "Clipboard",
                            )?;
                            if let Filter::Folder(f) = self.filter {
                                st.set_folder(id, Some(f))?;
                            }
                            Ok(id)
                        });
                        self.sel = id;
                        self.to = id;
                    }
                    if ui.button("Screen snip").clicked() {
                        win::snip();
                    }
                    ui.separator();
                    if ui.button("Clear history").clicked() {
                        self.ask = Some(Ask::Clear);
                    }
                });
            },
        );
    }

    fn keys(&mut self, ui: &Ui, s: &Arc<Shared>) {
        let (up, down, del, enter, copy) = ui.ctx().input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Delete),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.events.iter().any(|e| matches!(e, egui::Event::Copy)),
            )
        });
        let Some(at) = self.sel.and_then(|id| self.list.position(id)) else {
            return;
        };
        if up || down {
            let n = self.list.len();
            let to = if up {
                at.saturating_sub(1)
            } else {
                (at + 1).min(n - 1)
            };
            self.sel = self.list.get(to).map(|c| c.id);
            self.to = self.sel;
            self.multi.clear();
        }
        if del {
            self.ask = Some(Ask::DeleteClips(self.chosen()));
        }
        if enter || copy {
            win::use_clips(s, &self.chosen(), false, false);
        }
    }

    fn chosen(&self) -> Vec<i64> {
        if self.multi.len() > 1 {
            // In the order they are shown.
            (0..self.list.len())
                .filter_map(|i| self.list.get(i))
                .map(|c| c.id)
                .filter(|id| self.multi.contains(id))
                .collect()
        } else {
            self.sel.into_iter().collect()
        }
    }

    fn clips(&mut self, ui: &mut Ui, s: &Arc<Shared>, r: Rect) {
        let p = &Pal::now();
        let n = self.list.len();
        if n == 0 {
            let text = if self.q.is_empty() {
                "Nothing here yet"
            } else {
                "Nothing found"
            };
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                text,
                t::body(p, 0.0),
                p.faint,
            );
            return;
        }
        let folders = s.folders();
        let ctx = ui.ctx().clone();
        let compact = s.cfg().library.compact;
        let hide = s.cfg().privacy.hide_secrets;
        let h = if compact { 36.0 } else { 58.0 };
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut sa = egui::ScrollArea::vertical()
                .id_salt("clips")
                .auto_shrink([false, false]);
            if let Some(i) = self.to.take().and_then(|id| self.list.position(id)) {
                let y = i as f32 * (h + 2.0);
                let cur: f32 = ctx
                    .data(|d| d.get_temp(Id::unique("clips-off")))
                    .unwrap_or(0.0);
                if y < cur || y + h > cur + r.height() {
                    sa = sa.vertical_scroll_offset((y - r.height() * 0.4).max(0.0));
                }
            }
            let out = sa.show_rows(ui, h, n, |ui, range| {
                for i in range {
                    let Some(c) = self.list.get(i).cloned() else {
                        continue;
                    };
                    let (cell, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width() - 4.0, h), Sense::click());
                    let sel = if self.multi.len() > 1 {
                        self.multi.contains(&c.id)
                    } else {
                        self.sel == Some(c.id)
                    };
                    if sel {
                        ui.painter().rect(
                            cell,
                            10.0,
                            p.accent_soft(),
                            Stroke::new(1.0, t::alpha(p.accent, 120)),
                            StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(cell, 10.0, p.card_hover);
                    }
                    let tex = if c.kind == Kind::Image {
                        self.pics.small(&ctx, s, c.id)
                    } else {
                        None
                    };
                    let wide = Rect::from_min_max(cell.min, pos2(cell.right() + 16.0, cell.max.y));
                    crate::ui::popup::clip_row(
                        ui,
                        &c,
                        wide,
                        tex,
                        crate::ui::popup::RowLook { compact, sel, hide },
                        &folders,
                    );
                    let head = c.headline(hide);
                    resp.widget_info(move || {
                        egui::WidgetInfo::selected(
                            egui::Role::ListBoxOption,
                            true,
                            sel,
                            head.clone(),
                        )
                    });
                    if resp.clicked() {
                        let m = ctx.input(|i| i.modifiers);
                        ui.memory_mut(|m| {
                            if let Some(f) = m.focused() {
                                m.surrender_focus(f);
                            }
                        });
                        if m.ctrl {
                            if self.multi.is_empty() {
                                self.multi.extend(self.sel);
                            }
                            if !self.multi.remove(&c.id) {
                                self.multi.insert(c.id);
                            }
                        } else if m.shift {
                            let a = self.sel.and_then(|id| self.list.position(id)).unwrap_or(i);
                            self.multi = (a.min(i)..=a.max(i))
                                .filter_map(|k| self.list.get(k))
                                .map(|c| c.id)
                                .collect();
                        } else {
                            self.multi.clear();
                            self.sel = Some(c.id);
                        }
                    }
                    if resp.double_clicked() {
                        win::use_clips(s, &[c.id], false, false);
                    }
                    resp.context_menu(|ui| self.clip_menu(ui, s, &c, &folders));
                }
            });
            ctx.data_mut(|d| d.insert_temp(Id::unique("clips-off"), out.state.clamped_offset().y));
        });
    }

    fn clip_menu(&mut self, ui: &mut Ui, s: &Arc<Shared>, c: &Clip, folders: &[Folder]) {
        ui.set_min_width(190.0);
        if ui.button("Copy").clicked() {
            win::use_clips(s, &[c.id], false, false);
        }
        if c.rich && ui.button("Copy as plain text").clicked() {
            win::use_clips(s, &[c.id], true, false);
        }
        if c.kind == Kind::Image && ui.button("Copy text in picture").clicked() {
            win::copy_picture_text(s, c.id);
        }
        if ui.button(if c.pinned { "Unpin" } else { "Pin" }).clicked() {
            s.with_store(|st| st.set_pinned(c.id, !c.pinned));
        }
        ui.menu_button("Move to folder", |ui| {
            folder_choices(ui, s, &[c.id], folders)
        });
        if let Some(slot) = t::quick_menu(ui, c, &s.cfg().shortcuts) {
            s.with_store(|st| st.set_slot(c.id, slot));
        }
        ui.separator();
        if ui.button("Delete").clicked() {
            self.ask = Some(Ask::DeleteClips(vec![c.id]));
        }
    }

    fn many(&mut self, ui: &mut Ui, s: &Arc<Shared>, r: Rect) {
        let p = &Pal::now();
        let ids = self.chosen();
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            ui.label(
                RichText::new(format!("{} clips selected", ids.len()))
                    .font(t::bold(p, 4.0))
                    .color(p.text),
            );
            t::dim(
                ui,
                "Work with all of them at once. Pictures are left out when text is joined.",
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if t::button(ui, Some(ic::COPY), "Copy joined", ButtonLook::Primary).clicked() {
                    win::use_clips(s, &ids, true, false);
                }
                if t::button(
                    ui,
                    Some(ic::ADD),
                    "Join into a new clip",
                    ButtonLook::Secondary,
                )
                .clicked()
                {
                    let text = ids
                        .iter()
                        .filter_map(|&id| self.list.all().iter().find(|c| c.id == id))
                        .filter(|c| c.kind != Kind::Image)
                        .map(|c| c.text.clone())
                        .collect::<Vec<_>>()
                        .join("\n");
                    let id = s.with_store(|st| {
                        st.add(
                            &crate::engine::store::Content {
                                text,
                                ..Default::default()
                            },
                            "Clipboard",
                        )
                    });
                    self.multi.clear();
                    self.filter = Filter::All;
                    self.q.clear();
                    self.sel = id;
                    self.to = id;
                }
                let m = t::button(
                    ui,
                    Some(ic::FOLDER),
                    "Move to folder",
                    ButtonLook::Secondary,
                );
                let folders = s.folders();
                egui::Popup::menu(&m).show(|ui| folder_choices(ui, s, &ids, &folders));
                if t::button(ui, Some(ic::DELETE), "Delete", ButtonLook::Danger).clicked() {
                    self.ask = Some(Ask::DeleteClips(ids.clone()));
                }
            });
        });
    }

    fn detail(&mut self, ui: &mut Ui, s: &Arc<Shared>, c: &Clip, r: Rect) {
        let p = &Pal::now();
        if self.edit.as_ref().map(|e| e.0) != Some(c.id) {
            self.edit = Some((c.id, c.title.clone(), c.text.clone()));
        }
        let folders = s.folders();
        if self.revealed.is_some_and(|id| id != c.id) {
            self.revealed = None;
        }
        let can_hide = s.cfg().privacy.hide_secrets && matches!(c.kind, Kind::Text | Kind::Link);
        let masked = can_hide
            .then(|| self.veil.over(&c.text))
            .flatten()
            .map(String::from);
        let revealed = self.revealed == Some(c.id);
        let colours = s.cfg().appearance.code_colours;
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            // What is being shown, and where it lives.
            ui.horizontal(|ui| {
                let id = Id::unique(("title", c.id));
                let w = ui.available_width() - 120.0;
                if let Some((_, title, _)) = &mut self.edit && t::field(ui, title, "Add a title", Some(ic::RENAME), w, id).changed() {
                        s.with_store(|st| st.set_title(c.id, title.trim()));
                }
                ui.spacing_mut().item_spacing.x = 4.0;
                let pin = t::icon_button_c(ui, if c.pinned { ic::UNPIN } else { ic::PIN }, if c.pinned { "Unpin" } else { "Pin" }, if c.pinned { p.accent } else { p.dim });
                if pin.clicked() {
                    s.with_store(|st| st.set_pinned(c.id, !c.pinned));
                }
                let mine = c.folder.and_then(|id| folders.iter().find(|f| f.id == id));
                let m = t::icon_button_c(ui, ic::FOLDER, "Move to folder", mine.map_or(p.dim, |f| t::hex(&f.color)));
                egui::Popup::menu(&m).show(|ui| folder_choices(ui, s, &[c.id], &folders));
                if t::icon_button(ui, ic::DELETE, "Delete").clicked() {
                    self.ask = Some(Ask::DeleteClips(vec![c.id]));
                }
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let mut line = format!("{}  ·  {}", c.kind.name(), t::about_clip(c));
                if c.uses > 0 {
                    line += &format!("  ·  used {}×", c.uses);
                }
                if let Some(f) = c.folder.and_then(|id| folders.iter().find(|f| f.id == id)) {
                    line += &format!("  ·  in {}", f.name);
                }
                t::dim(ui, line);
            });
            let foot = 48.0;
            let space = ui.available_rect_before_wrap();
            let body = Rect::from_min_max(space.min + vec2(0.0, 4.0), pos2(space.right(), r.bottom() - foot));
            ui.painter().rect(body, 12.0, if p.dark { Color32::from_black_alpha(58) } else { Color32::from_white_alpha(160) }, Stroke::new(1.0, p.line), StrokeKind::Inside);
            match c.kind {
                Kind::Image => {
                    let ctx = ui.ctx().clone();
                    if let Some(tex) = self.pics.large(&ctx, s, c.id) {
                        t::fit_picture(ui, body.shrink(14.0), tex);
                    }
                }
                Kind::Files => self.files(ui, c, body.shrink(10.0)),
                _ => {
                    let mut inner = body.shrink(14.0);
                    if let (Kind::Color, Some([a, b, d])) = (c.kind, parse_color(c.text.trim())) {
                        let fill = Color32::from_rgb(a, b, d);
                        let sw = Rect::from_min_size(inner.min, vec2(inner.width(), (inner.height() * 0.5).min(160.0)));
                        ui.painter().rect(sw, 12.0, fill, Stroke::new(1.0, p.line), StrokeKind::Inside);
                        ui.painter().text(sw.center(), Align2::CENTER_CENTER, format!("rgb({a}, {b}, {d})"), t::bold(p, 2.0), t::on(fill));
                        inner.min.y = sw.bottom() + 12.0;
                    }
                    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                        egui::ScrollArea::vertical().id_salt(("edit", c.id)).auto_shrink([false, false]).show(ui, |ui| {
                            if let Some(m) = masked.as_ref().filter(|_| !revealed) {
                                match self.code.job(p, colours, &c.text, m, inner.width()) {
                                    Some(job) => ui.label(job),
                                    None => ui.label(RichText::new(m).font(t::body(p, 0.0)).color(p.text)),
                                };
                                return;
                            }
                            let Some(e) = &mut self.edit else { return };
                            let code = &mut self.code;
                            let mut lay = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
                                let t = buf.as_str();
                                let job = code.job(p, colours, t, t, width).unwrap_or_else(|| {
                                    LayoutJob::simple(t.into(), t::body(p, 0.0), p.text, width)
                                });
                                ui.fonts_mut(|f| f.layout_job(job))
                            };
                            let resp = ui.add_sized(
                                vec2(inner.width(), inner.height()),
                                egui::TextEdit::multiline(&mut e.2)
                                    .id(Id::unique(("text", c.id)))
                                    .frame(egui::Frame::NONE)
                                    .background_color(Color32::TRANSPARENT)
                                    .margin(egui::Margin::ZERO)
                                    .font(t::body(p, 0.0))
                                    .text_color(p.text)
                                    .layouter(&mut lay)
                                    .desired_width(inner.width()),
                            );
                            if resp.changed() {
                                let text = e.2.clone();
                                // What is being typed doesn't turn into dots.
                                self.revealed = Some(c.id);
                                s.with_store(|st| st.set_text(c.id, &text));
                            }
                        });
                    });
                }
            }
            let bar = Rect::from_min_max(pos2(r.left(), r.bottom() - 38.0), r.max);
            ui.scope_builder(UiBuilder::new().max_rect(bar).layout(Layout::left_to_right(Align::Center)), |ui| {
                if t::button(ui, Some(ic::COPY), "Copy", ButtonLook::Primary).clicked() {
                    win::use_clips(s, &[c.id], false, false);
                }
                if masked.is_some() {
                    let (icon, name) = if revealed { (ic::HIDE, "Hide") } else { (ic::SHOW, "Show") };
                    if t::button(ui, Some(icon), name, ButtonLook::Secondary).clicked() {
                        self.revealed = (!revealed).then_some(c.id);
                    }
                }
                match c.kind {
                    Kind::Text | Kind::Link | Kind::Color => {
                        let m = t::button(ui, Some(ic::WAND), "Change text", ButtonLook::Secondary);
                        egui::Popup::menu(&m).show(|ui| self.text_menu(ui, s, c));
                        if c.kind == Kind::Link && t::button(ui, Some(ic::OPEN), "Open", ButtonLook::Secondary).clicked() {
                            win::open(c.text.trim());
                        }
                        if c.kind == Kind::Text {
                            let b = t::button(ui, Some(ic::TRANSLATE), "Translate", ButtonLook::Secondary);
                            if b.on_hover_text("Opens Google Translate in your browser with this text").clicked() {
                                let text: String = c.text.chars().take(1500).collect();
                                let to = percent(&s.cfg().general.translate_to);
                                win::open(&format!("https://translate.google.com/?sl=auto&tl={to}&text={}&op=translate", percent(&text)));
                            }
                        }
                    }
                    Kind::Image => {
                        if t::button(ui, Some(ic::DOWNLOAD), "Save picture", ButtonLook::Secondary).clicked() {
                            save_picture(s.clone(), c.id);
                        }
                        if t::button(ui, Some(ic::DOC), "Copy text", ButtonLook::Secondary).on_hover_text("Copies the words in this picture").clicked() {
                            win::copy_picture_text(s, c.id);
                        }
                    }
                    Kind::Files => {
                        if t::button(ui, Some(ic::FOLDER), "Show in folder", ButtonLook::Secondary).clicked() && let Some(f) = c.text.lines().next() {
                                win::reveal(f);
                        }
                    }
                }
                if let Some((id, old)) = self.undo.clone() && id == c.id && t::button(ui, None, "Undo", ButtonLook::Secondary).clicked() {
                        s.with_store(|st| st.set_text(id, &old));
                        self.edit = None;
                        self.undo = None;
                }
            });
        });
    }

    fn text_menu(&mut self, ui: &mut Ui, s: &Arc<Shared>, c: &Clip) {
        ui.set_min_width(210.0);
        let mut group = "";
        for (name, g, f) in OPS {
            if *g != group {
                if !group.is_empty() {
                    ui.separator();
                }
                group = g;
            }
            if ui.button(*name).clicked() {
                let out = f(&c.text);
                if out != c.text {
                    self.undo = Some((c.id, c.text.clone()));
                    s.with_store(|st| st.set_text(c.id, &out));
                    self.edit = None;
                } else {
                    s.toast("Nothing to change");
                }
            }
        }
    }

    fn files(&self, ui: &mut Ui, c: &Clip, r: Rect) {
        let p = &Pal::now();
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("files", c.id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for f in c.text.lines() {
                        let (row, resp) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(row, 9.0, p.card_hover);
                        }
                        t::icon_at(
                            ui,
                            pos2(row.left() + 22.0, row.center().y),
                            ic::FILES,
                            17.0,
                            p.warn,
                        );
                        let path = std::path::Path::new(f);
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| f.into());
                        t::one_line(
                            ui,
                            pos2(row.left() + 46.0, row.center().y - 8.0),
                            &name,
                            t::body(p, 0.0),
                            p.text,
                            row.width() - 56.0,
                        );
                        let dir = path
                            .parent()
                            .map(|d| d.display().to_string())
                            .unwrap_or_default();
                        t::one_line(
                            ui,
                            pos2(row.left() + 46.0, row.center().y + 11.0),
                            &dir,
                            t::body(p, -2.0),
                            p.faint,
                            row.width() - 56.0,
                        );
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            win::reveal(f);
                        }
                    }
                });
        });
    }

    fn dialogs(&mut self, ui: &mut Ui, s: &Arc<Shared>) {
        let p = &Pal::now();
        let Some(mut ask) = self.ask.take() else {
            return;
        };
        let mut done = false;
        let frame = egui::Frame::window(ui.style()).inner_margin(egui::Margin::same(22));
        let m = egui::Modal::new(Id::unique("ask"))
            .frame(frame)
            .show(ui.ctx(), |ui| {
                ui.set_width(340.0);
                let (title, about, yes, look) = match &ask {
                    Ask::Folder(f) if f.id == 0 => (
                        "New folder".to_string(),
                        String::new(),
                        "Create",
                        ButtonLook::Primary,
                    ),
                    Ask::Folder(_) => (
                        "Edit folder".into(),
                        String::new(),
                        "Save",
                        ButtonLook::Primary,
                    ),
                    Ask::DeleteFolder(f) => (
                        format!("Delete “{}”?", f.name),
                        "The clips inside go back to your history.".into(),
                        "Delete",
                        ButtonLook::Danger,
                    ),
                    Ask::Clear => (
                        "Clear the history?".into(),
                        "Pinned clips, clips in folders and quick paste clips stay. This can't be undone.".into(),
                        "Clear",
                        ButtonLook::Danger,
                    ),
                    Ask::DeleteClips(v) if v.len() == 1 => (
                        "Delete this clip?".into(),
                        "This can't be undone.".into(),
                        "Delete",
                        ButtonLook::Danger,
                    ),
                    Ask::DeleteClips(v) => (
                        format!("Delete {} clips?", v.len()),
                        "This can't be undone.".into(),
                        "Delete",
                        ButtonLook::Danger,
                    ),
                };
                ui.label(RichText::new(title).font(t::bold(p, 4.0)).color(p.text));
                if !about.is_empty() {
                    ui.label(RichText::new(about).color(p.dim));
                }
                let mut ok = true;
                if let Ask::Folder(f) = &mut ask {
                    ui.add_space(6.0);
                    let id = Id::unique("folder-name");
                    let w = ui.available_width();
                    let first = !ui
                        .ctx()
                        .data(|d| d.get_temp::<bool>(Id::unique("ask-open")).unwrap_or(false));
                    if first {
                        ui.memory_mut(|m| m.request_focus(id));
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(Id::unique("ask-open"), true));
                    }
                    t::field(ui, &mut f.name, "Name", Some(ic::FOLDER), w, id);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (c, name) in COLORS {
                            if t::swatch(ui, c, name, f.color == c).clicked() {
                                f.color = c.into();
                            }
                        }
                    });
                    ok = !f.name.trim().is_empty();
                }
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    let b = ui
                        .add_enabled_ui(ok, |ui| t::button(ui, None, yes, look))
                        .inner;
                    if ok && (b.clicked() || enter) {
                        self.answer(s, &ask);
                        done = true;
                    }
                    if t::button(ui, None, "Cancel", ButtonLook::Secondary).clicked() {
                        done = true;
                    }
                });
            });
        if done || m.should_close() {
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::unique("ask-open"), false));
        } else {
            self.ask = Some(ask);
        }
    }

    fn answer(&mut self, s: &Arc<Shared>, ask: &Ask) {
        match ask {
            Ask::Folder(f) if f.id == 0 => {
                if let Some(id) = s.with_store(|st| st.add_folder(f.name.trim(), &f.color)) {
                    self.filter = Filter::Folder(id);
                }
            }
            Ask::Folder(f) => {
                let f = Folder {
                    name: f.name.trim().into(),
                    ..f.clone()
                };
                s.with_store(|st| st.edit_folder(&f));
            }
            Ask::DeleteFolder(f) => {
                if s.with_store(|st| st.delete_folder(f.id)).is_some() {
                    s.change_cfg(|c| cat::forget(&mut c.categories, &cat::folder_key(f.id)));
                }
                if self.filter == Filter::Folder(f.id) {
                    self.filter = Filter::All;
                }
            }
            Ask::Clear => {
                if let Some(n) = s.with_store(|st| st.clear_history()) {
                    s.toast(format!("{n} clips deleted"));
                }
            }
            Ask::DeleteClips(v) => {
                // The neighbour takes over the selection.
                let next = self
                    .sel
                    .and_then(|id| self.list.position(id))
                    .and_then(|i| self.list.get(i + 1).or(self.list.get(i.wrapping_sub(1))))
                    .map(|c| c.id);
                s.with_store(|st| v.iter().try_for_each(|&id| st.delete(id)));
                self.sel = next.filter(|id| !v.contains(id));
                self.multi.clear();
            }
        }
    }
}

fn folder_choices(ui: &mut Ui, s: &Arc<Shared>, ids: &[i64], folders: &[Folder]) {
    ui.set_min_width(170.0);
    for f in folders {
        if ui.button(RichText::new(&f.name)).clicked() {
            s.with_store(|st| ids.iter().try_for_each(|&id| st.set_folder(id, Some(f.id))));
            s.toast(format!("Moved to {}", f.name));
        }
    }
    if folders.is_empty() {
        ui.label("No folders yet");
    } else {
        ui.separator();
    }
    if ui.button("No folder").clicked() {
        s.with_store(|st| ids.iter().try_for_each(|&id| st.set_folder(id, None)));
    }
}

fn save_picture(s: Arc<Shared>, id: i64) {
    if s.demo {
        return;
    }
    std::thread::spawn(move || {
        let png = s.store.lock().png(id);
        if let (Some(png), Some(path)) = (png, win::pick_file(true, "Picture", "Picture", "png")) {
            match std::fs::write(&path, png) {
                Ok(()) => s.toast("Picture saved"),
                Err(e) => s.toast(format!("Couldn't save it: {e}")),
            }
        }
    });
}

/// The app's mark, painted from assets/icon.png so it always matches the Windows icon.
pub fn logo(ui: &Ui, r: Rect) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let tex = mark_texture(ui.ctx());
    ui.painter().image(tex.id(), r, uv, Color32::WHITE);
}

/// Side of the texture the mark is kept at; mipmaps take it down to title-bar size.
const MARK_PX: u32 = 256;

fn mark_texture(ctx: &egui::Context) -> TextureHandle {
    let id = Id::unique("app-mark");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    let img = mark_image(MARK_PX);
    let size = [img.width() as usize, img.height() as usize];
    let pixels = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    let options = TextureOptions {
        mipmap_mode: Some(TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    let tex = ctx.load_texture("app-mark", pixels, options);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// The icon cropped to its artwork and centred in a square, so the mark fills
/// the space it is given the way the old drawn mark did.
fn mark_image(side: u32) -> RgbaImage {
    let Ok(icon) = image::load_from_memory(include_bytes!("../../assets/icon.png")) else {
        return RgbaImage::new(side, side);
    };
    let icon = icon.to_rgba8();
    let Some((x, y, w, h)) = opaque_bounds(&icon) else {
        return RgbaImage::new(side, side);
    };
    let art = imageops::crop_imm(&icon, x, y, w, h).to_image();
    let full = w.max(h);
    let mut square = RgbaImage::new(full, full);
    imageops::overlay(
        &mut square,
        &art,
        i64::from((full - w) / 2),
        i64::from((full - h) / 2),
    );
    imageops::resize(&square, side, side, imageops::FilterType::Lanczos3)
}

/// The smallest box holding every pixel that isn't fully transparent.
fn opaque_bounds(img: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let seen = img.enumerate_pixels().filter(|(_, _, p)| p[3] > 0);
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, _) in seen {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    if x0 > x1 {
        return None;
    }
    Some((x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

pub fn toast(ui: &Ui, s: &Arc<Shared>, rect: Rect) {
    let p = &Pal::now();
    let Some((text, age)) = s.current_toast() else {
        return;
    };
    const FADE_IN: f32 = 0.15;
    const FADE_OUT: f32 = 0.3;
    let left = TOAST_SECONDS - age;
    let fade = (age / FADE_IN).min(1.0) * (left / FADE_OUT).clamp(0.0, 1.0);
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        Id::unique("toast"),
    ));
    let g = painter.layout_no_wrap(text, t::body(p, -1.0), p.text);
    let size = g.size() + vec2(36.0, 20.0);
    let r = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 46.0), size);
    painter.rect(
        r,
        18.0,
        p.solid.gamma_multiply(fade),
        Stroke::new(1.0, p.edge.gamma_multiply(fade)),
        StrokeKind::Inside,
    );
    painter.galley_with_override_text_color(
        r.min + vec2(18.0, 10.0),
        g,
        p.text.gamma_multiply(fade),
    );
    // Only while it fades; in between nothing changes.
    let wait = if age < FADE_IN {
        0.0
    } else {
        (left - FADE_OUT).max(0.0)
    };
    ui.ctx().request_repaint_after_secs(wait);
}

#[cfg(test)]
impl Library {
    pub fn filter(&self) -> Filter {
        self.filter
    }

    pub fn open(&mut self, f: Filter) {
        self.filter = f;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_the_new_icon_artwork() {
        let mark = mark_image(MARK_PX);
        // Between the two lines the new icon shows light paper; the old mark was purple there.
        let paper = mark.get_pixel(MARK_PX / 2, MARK_PX * 58 / 100);
        assert!(
            paper[3] == 255 && paper[0] > 200 && paper[1] > 200,
            "{paper:?}"
        );
    }

    #[test]
    fn the_mark_fills_its_square_from_top_to_bottom() {
        let mark = mark_image(MARK_PX);
        let (_, y, _, h) = opaque_bounds(&mark).expect("the mark has pixels");
        assert!(y <= 1 && h >= MARK_PX - 2, "top {y}, height {h}");
    }

    #[test]
    fn transparent_pictures_have_no_bounds() {
        assert_eq!(opaque_bounds(&RgbaImage::new(4, 4)), None);
    }
}
