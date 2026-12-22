//! The paste popup.

use crate::engine::categories as cat;
use crate::engine::config::{Config, Shortcuts};
use crate::engine::emoji as em;
use crate::engine::listing::{Filter, Listing};
use crate::engine::secrets;
use crate::engine::shared::{Goto, Shared};
use crate::engine::store::{Clip, Folder, Kind, parse_color};
use crate::ui::code::Coloured;
use crate::ui::emoji::{Pick, Picker};
use crate::ui::{self as t, Pal, Pictures, ic};
use crate::win;
use egui::{
    Align2, Color32, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;

pub struct Popup {
    q: String,
    filter: Filter,
    sel: usize,
    opened: u64,
    list: Listing,
    pics: Pictures,
    had_focus: bool,
    scroll: bool,
    emoji: Picker,
    password: String,
    /// The clip whose passwords and keys are shown.
    revealed: Option<i64>,
    code: Coloured,
}

impl Default for Popup {
    fn default() -> Self {
        Popup {
            q: String::new(),
            filter: Filter::All,
            sel: 0,
            opened: 0,
            list: Listing::default(),
            pics: Pictures::default(),
            had_focus: false,
            scroll: false,
            emoji: Picker::default(),
            password: String::new(),
            revealed: None,
            code: Coloured::default(),
        }
    }
}

/// What a key, a click or a menu asked for; done once everything is drawn.
enum Act {
    Use {
        id: i64,
        plain: bool,
        paste: bool,
    },
    /// Copy the words in a picture.
    CopyWords(i64),
    /// Put in a quick slot, or take out of one.
    Quick(i64, Option<usize>),
    Pin(i64, bool),
    Delete(i64),
    Edit(i64),
    Move(i64, Option<i64>),
}

/// One of the lists above the clips: everything, a kind of clip, a folder or the emoji.
struct Tab {
    filter: Filter,
    name: String,
    dot: Option<Color32>,
}

/// The keys for the list of clips, taken before the search box can have them.
#[derive(Default)]
struct ListKeys {
    step: i64,
    /// Enter was pressed: paste as plain text, and paste rather than only copy.
    enter: Option<(bool, bool)>,
    /// Ctrl and a number: that row, counted from 0.
    quick: Option<usize>,
}

/// The most of a clip that the preview shows.
const PREVIEW_CHARS: usize = 6000;

/// Rows that Page Up and Page Down move.
const PAGE_ROWS: i64 = 7;

/// The rows Ctrl+1 to Ctrl+9 paste.
const QUICK_KEYS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

impl ListKeys {
    fn read(ctx: &egui::Context) -> ListKeys {
        let mut keys = ListKeys::default();
        ctx.input_mut(|i| {
            for (k, step) in [
                (Key::ArrowDown, 1),
                (Key::ArrowUp, -1),
                (Key::PageDown, PAGE_ROWS),
                (Key::PageUp, -PAGE_ROWS),
            ] {
                if i.consume_key(Modifiers::NONE, k) {
                    keys.step = step;
                }
            }
            // The most specific first: Shift+Enter would also match plain Enter.
            if i.consume_key(Modifiers::CTRL, Key::Enter) {
                keys.enter = Some((false, false));
            } else if i.consume_key(Modifiers::SHIFT, Key::Enter) {
                keys.enter = Some((true, true));
            } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                keys.enter = Some((false, true));
            }
            for (n, k) in QUICK_KEYS.into_iter().enumerate() {
                if i.consume_key(Modifiers::CTRL, k) {
                    keys.quick = Some(n);
                }
            }
        });
        keys
    }
}

impl Popup {
    pub fn searching(q: String) -> Popup {
        Popup {
            q,
            ..Default::default()
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, s: &Arc<Shared>, rect: Rect) {
        let ctx = ui.ctx().clone();
        let cfg = s.cfg();
        self.start_if_opened(&ctx, s);
        let pinned = s.popup_pinned.load(SeqCst);
        if self.closed_by_leaving(&ctx, s, pinned) {
            return;
        }
        if s.locked() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) && !s.demo {
                win::hide_popup(s, false);
                return;
            }
            t::lock_screen(ui, s, rect, &mut self.password);
            return;
        }
        if ctx.input(|i| !i.events.is_empty()) {
            s.used_now();
        }
        let folders = s.folders();
        let tabs = tabs(&cfg, &folders);
        if !tabs.iter().any(|t| t.filter == self.filter) {
            self.filter = Filter::All;
        }

        // The emoji list, or a search that starts with ":" in any other list.
        let emoji_q: Option<String> = em::colon_query(&self.q)
            .or((self.filter == Filter::Emoji).then_some(self.q.as_str()))
            .map(String::from);
        let emoji = emoji_q.is_some();

        // Keys first, so the search box doesn't take them.
        let mut pick: Option<Pick> = None;
        let mut keys = ListKeys::default();
        if let Some(q) = &emoji_q {
            pick = self.emoji.keys(&ctx, q, cfg.emoji.tone, &cfg.emoji.recent);
        } else {
            keys = ListKeys::read(&ctx);
        }
        let tabbed = self.tab_keys(&ctx, &tabs);
        // Before Ctrl+P for the clip, which would also match it.
        let pin_key = ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::P));
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.q.is_empty() {
                win::hide_popup(s, true);
            } else {
                self.q.clear();
                self.sel = 0;
                self.emoji.reset();
            }
        }
        self.list
            .update(s, &self.q, self.filter, cfg.popup.pinned_first);
        let mut act = self.act_on_keys(&ctx, &keys, emoji);

        let area = rect.shrink(14.0);
        let top = Rect::from_min_size(area.min, vec2(area.width(), 36.0));
        // The free strip round the search box moves the window.
        let drag = ui.interact(
            Rect::from_min_max(rect.min, pos2(rect.right(), area.top() + 2.0)),
            Id::unique("popup-drag"),
            Sense::drag(),
        );
        if drag.drag_started() && !s.demo {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let pin_clicked = self.header(ui, s, top, emoji, pinned);
        if pin_key || pin_clicked {
            s.popup_pinned.store(!pinned, SeqCst);
        }
        let chips = Rect::from_min_size(
            pos2(area.left(), top.bottom() + 10.0),
            vec2(area.width(), 30.0),
        );
        self.chips(ui, chips, &tabs, emoji, tabbed);
        let foot = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 40.0), rect.max);
        let mid = Rect::from_min_max(
            pos2(area.left(), chips.bottom() + 8.0),
            pos2(area.right(), foot.top() - 6.0),
        );
        let show_preview = cfg.popup.show_preview && mid.width() > 520.0;
        if emoji {
            pick = pick.or(self.emoji.ui(ui, mid, show_preview, cfg.emoji.tone));
        } else {
            act = self.clips(ui, s, mid, show_preview, &folders).or(act);
        }
        let count = if foot.width() <= FOOT_WIDE {
            cfg.shortcuts.popup.first().cloned().unwrap_or_default()
        } else if emoji {
            format!("{} emoji", self.emoji.len())
        } else {
            format!("{} clips", self.list.len())
        };
        let hints: &[(&str, &str)] = if emoji { &EMOJI_KEYS } else { &CLIP_KEYS };
        footer(ui, foot, hints, count, s.current_toast().map(|x| x.0));

        if let Some(act) = act {
            perform(s, act, pinned);
        }
        if let Some(pick) = pick {
            use_pick(s, pick, pinned);
        }
        if s.current_toast().is_some() {
            ctx.request_repaint_after_secs(0.5);
        }
    }

    /// Starts afresh each time the popup is opened.
    fn start_if_opened(&mut self, ctx: &egui::Context, s: &Shared) {
        let opened = s.popup_gen.load(SeqCst);
        if opened == self.opened {
            return;
        }
        self.opened = opened;
        self.q.clear();
        self.filter = if s.popup_emoji.swap(false, SeqCst) {
            Filter::Emoji
        } else {
            Filter::All
        };
        self.sel = 0;
        self.had_focus = false;
        self.scroll = true;
        self.emoji.reset();
        self.password.clear();
        self.revealed = None;
        ctx.memory_mut(|m| m.request_focus(search_id()));
        s.used_now();
    }

    /// Closes the popup when another window takes over, unless it is pinned.
    fn closed_by_leaving(&mut self, ctx: &egui::Context, s: &Shared, pinned: bool) -> bool {
        if s.demo || !s.popup_open.load(SeqCst) {
            return false;
        }
        ctx.request_repaint_after_secs(0.15);
        // Pinned, clips go to whichever program was used last.
        if pinned && let Some(w) = win::other_in_front() {
            s.target_hwnd.store(w, SeqCst);
        }
        match win::in_front(s.popup_hwnd.load(SeqCst)) {
            Some(true) => self.had_focus = true,
            Some(false) if self.had_focus && !pinned => {
                win::hide_popup(s, false);
                return true;
            }
            _ => {}
        }
        false
    }

    /// Tab and Shift+Tab go round the lists. `true` when one was pressed.
    fn tab_keys(&mut self, ctx: &egui::Context, tabs: &[Tab]) -> bool {
        let (back, next) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::SHIFT, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::Tab),
            )
        });
        if !back && !next {
            return false;
        }
        let n = tabs.len();
        let at = tabs
            .iter()
            .position(|t| t.filter == self.filter)
            .unwrap_or(0);
        self.filter = tabs[if back { (at + n - 1) % n } else { (at + 1) % n }].filter;
        self.sel = 0;
        self.scroll = true;
        self.emoji.reset();
        true
    }

    /// Moves the selection, and says what the keys ask of the selected clip.
    fn act_on_keys(&mut self, ctx: &egui::Context, keys: &ListKeys, emoji: bool) -> Option<Act> {
        let n = self.list.len();
        if keys.step != 0 && n > 0 {
            self.sel = moved(self.sel, keys.step, n);
            self.scroll = true;
        }
        self.sel = self.sel.min(n.saturating_sub(1));
        let mut act = None;
        let selected = self.list.get(self.sel);
        if let Some((plain, paste)) = keys.enter
            && let Some(c) = selected
        {
            act = Some(Act::Use {
                id: c.id,
                plain,
                paste,
            });
        }
        if let Some(c) = keys.quick.and_then(|n| self.list.get(n)) {
            act = Some(Act::Use {
                id: c.id,
                plain: false,
                paste: true,
            });
        }
        if !emoji && let Some(c) = selected {
            let (reveal, pin, del, edit) = ctx.input_mut(|i| {
                (
                    i.consume_key(Modifiers::CTRL, Key::R),
                    i.consume_key(Modifiers::CTRL, Key::P),
                    i.consume_key(Modifiers::CTRL, Key::Delete),
                    i.consume_key(Modifiers::CTRL, Key::E),
                )
            });
            if reveal {
                self.revealed = (self.revealed != Some(c.id)).then_some(c.id);
            }
            if pin {
                act = Some(Act::Pin(c.id, !c.pinned));
            }
            if del {
                act = Some(Act::Delete(c.id));
            }
            if edit {
                act = Some(Act::Edit(c.id));
            }
        }
        act
    }

    /// The search box and its buttons. `true` when the pin was clicked.
    fn header(&mut self, ui: &mut Ui, s: &Arc<Shared>, r: Rect, emoji: bool, pinned: bool) -> bool {
        let p = &Pal::now();
        let look = UiBuilder::new()
            .max_rect(r)
            .layout(egui::Layout::left_to_right(egui::Align::Center));
        ui.scope_builder(look, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let hint = if emoji {
                "Search emoji"
            } else {
                "Search your clips, or type : for emoji"
            };
            let room = r.width() - 3.0 * HEAD_BUTTON;
            let search = t::field(ui, &mut self.q, hint, Some(ic::SEARCH), room, search_id());
            if search.changed() {
                self.sel = 0;
                self.scroll = true;
                self.emoji.reset();
            }
            if !search.has_focus() && !ui.memory(|m| m.focused().is_some()) {
                search.request_focus();
            }
            let incognito = s.cfg().privacy.incognito;
            let hat = t::icon_button_bare(
                ui,
                ic::INCOGNITO,
                t::incognito_label(incognito),
                if incognito { p.warn } else { p.dim },
            );
            if t::incognito_tip(hat, incognito).clicked() {
                s.change_cfg(|c| c.privacy.incognito = !incognito);
            }
            if t::icon_button(ui, ic::WINDOW, "Open the library").clicked() {
                win::hide_popup(s, false);
                win::show_main(s, Goto::Library);
            }
            let tip = pin_tip(pinned);
            let ink = if pinned { p.accent } else { p.dim };
            t::icon_button_bare(ui, ic::PIN, tip, ink)
                .on_hover_text(tip)
                .clicked()
        })
        .inner
    }

    /// The row of lists. A list opened with Tab is scrolled into view.
    fn chips(&mut self, ui: &mut Ui, r: Rect, tabs: &[Tab], emoji: bool, tabbed: bool) {
        // A ":" search shows the emoji list whichever list is open.
        let open = if emoji { Filter::Emoji } else { self.filter };
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            egui::ScrollArea::horizontal()
                .id_salt("chips")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for tab in tabs {
                            let r = t::chip(ui, &tab.name, tab.dot, tab.filter == open);
                            if tab.filter == open && tabbed {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() {
                                self.filter = tab.filter;
                                self.sel = 0;
                                self.scroll = true;
                            }
                        }
                    });
                });
        });
    }

    /// The list of clips and, when there is room, the preview beside it.
    fn clips(
        &mut self,
        ui: &mut Ui,
        s: &Arc<Shared>,
        r: Rect,
        show_preview: bool,
        folders: &[Folder],
    ) -> Option<Act> {
        let ctx = ui.ctx().clone();
        let split = if show_preview {
            (r.width() * 0.56).round()
        } else {
            r.width()
        };
        let left = Rect::from_min_size(r.min, vec2(split, r.height()));
        let n = self.list.len();
        if n == 0 {
            self.nothing(ui, r);
        }
        let compact = s.cfg().popup.compact;
        let row_h = row_height(compact);
        let mut act = None;
        let mut hovered = None;
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            ui.spacing_mut().item_spacing.y = ROW_GAP;
            let mut area = egui::ScrollArea::vertical()
                .id_salt(("popup-list", self.opened))
                .auto_shrink([false, false]);
            let offset_id = Id::unique("popup-off");
            if self.scroll {
                let now = ctx.data(|d| d.get_temp(offset_id)).unwrap_or(0.0);
                area = area.vertical_scroll_offset(offset_showing(
                    self.sel,
                    row_h + ROW_GAP,
                    now,
                    left.height(),
                ));
                self.scroll = false;
            }
            let out = area.show_rows(ui, row_h, n, |ui, range| {
                for i in range {
                    let Some((resp, asked)) = self.row(ui, s, i, compact, folders) else {
                        continue;
                    };
                    act = asked.or(act.take());
                    if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        hovered = Some(i);
                    }
                }
            });
            ctx.data_mut(|d| d.insert_temp(offset_id, out.state.clamped_offset().y));
        });
        if let Some(i) = hovered
            && self.sel != i
        {
            self.sel = i;
            ctx.request_repaint();
        }
        if show_preview && let Some(c) = self.list.get(self.sel).cloned() {
            let beside = Rect::from_min_max(pos2(left.right() + 8.0, r.top()), r.max);
            self.preview(ui, s, &c, beside);
        }
        act
    }

    /// One clip in the list, with its number, click and right-click menu.
    fn row(
        &mut self,
        ui: &mut Ui,
        s: &Arc<Shared>,
        i: usize,
        compact: bool,
        folders: &[Folder],
    ) -> Option<(egui::Response, Option<Act>)> {
        let p = &Pal::now();
        let c = self.list.get(i)?.clone();
        let sel = i == self.sel;
        let hide = s.cfg().privacy.hide_secrets;
        let size = vec2(ui.available_width() - 8.0, row_height(compact));
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        if sel {
            ui.painter().rect(
                r,
                10.0,
                p.accent_soft(),
                Stroke::new(1.0, t::alpha(p.accent, 130)),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 10.0, p.card_hover);
        }
        let tex = if c.kind == Kind::Image {
            self.pics.small(&ui.ctx().clone(), s, c.id)
        } else {
            None
        };
        clip_row(ui, &c, r, tex, RowLook { compact, sel, hide }, folders);
        if i < QUICK_KEYS.len() {
            ui.painter().text(
                pos2(r.right() - 12.0, r.center().y),
                Align2::RIGHT_CENTER,
                i + 1,
                t::bold(p, -2.0),
                if sel { p.text } else { p.faint },
            );
        }
        let head = c.headline(hide);
        resp.widget_info(move || {
            egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, sel, head.clone())
        });
        let mut act = resp.clicked().then(|| Act::Use {
            id: c.id,
            plain: ui.input(|i| i.modifiers.shift),
            paste: true,
        });
        resp.context_menu(|ui| {
            act = clip_menu(ui, &c, folders, &s.cfg().shortcuts).or(act.take());
        });
        Some((resp, act))
    }

    /// Says why the list is empty.
    fn nothing(&self, ui: &Ui, r: Rect) {
        let p = &Pal::now();
        let (title, about) = if !self.q.is_empty() {
            ("Nothing found", "Try fewer words or another filter")
        } else if self.filter == Filter::All {
            (
                "Nothing copied yet",
                "Copy something and it will appear here",
            )
        } else {
            ("Nothing here yet", "Press Tab to see the other lists")
        };
        t::icon_at(ui, r.center() - vec2(0.0, 42.0), ic::PASTE, 34.0, p.faint);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            title,
            t::bold(p, 0.0),
            p.text,
        );
        ui.painter().text(
            r.center() + vec2(0.0, 24.0),
            Align2::CENTER_CENTER,
            about,
            t::body(p, -1.0),
            p.faint,
        );
    }

    fn preview(&mut self, ui: &mut Ui, s: &Arc<Shared>, c: &Clip, r: Rect) {
        let p = &Pal::now();
        ui.painter().rect(
            r,
            12.0,
            p.card,
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
        let inner = r.shrink(14.0);
        let body = Rect::from_min_max(inner.min, pos2(inner.right(), inner.bottom() - 46.0));
        let hide = s.cfg().privacy.hide_secrets;
        let shown = secrets::start(&c.text, PREVIEW_CHARS, false);
        let masked = secrets::start(&c.text, PREVIEW_CHARS, hide);
        let has_secret = matches!(c.kind, Kind::Text | Kind::Link) && shown != masked;
        let revealed = self.revealed == Some(c.id);
        let text = if revealed { &shown } else { &masked };
        match c.kind {
            Kind::Image => {
                let ctx = ui.ctx().clone();
                if let Some(tex) = self.pics.large(&ctx, s, c.id) {
                    t::fit_picture(ui, body, tex);
                }
            }
            Kind::Color => {
                let col = parse_color(c.text.trim()).unwrap_or([0, 0, 0]);
                let fill = Color32::from_rgb(col[0], col[1], col[2]);
                let sw = Rect::from_min_size(
                    body.min,
                    vec2(body.width(), (body.height() * 0.6).min(180.0)),
                );
                ui.painter()
                    .rect(sw, 12.0, fill, Stroke::new(1.0, p.line), StrokeKind::Inside);
                ui.painter().text(
                    sw.center(),
                    Align2::CENTER_CENTER,
                    c.text.trim(),
                    t::bold(p, 4.0),
                    t::on(fill),
                );
                ui.painter().text(
                    sw.left_bottom() + vec2(0.0, 18.0),
                    Align2::LEFT_CENTER,
                    format!("rgb({}, {}, {})", col[0], col[1], col[2]),
                    t::body(p, -1.0),
                    p.dim,
                );
            }
            _ => {
                ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("popup-preview", c.id))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if !c.title.is_empty() {
                                ui.label(
                                    egui::RichText::new(&c.title)
                                        .font(t::bold(p, 0.0))
                                        .color(p.text),
                                );
                            }
                            let colours = s.cfg().appearance.code_colours;
                            let width = ui.available_width();
                            if let Some(job) = self.code.job(p, colours, &c.text, text, width) {
                                ui.label(job);
                                return;
                            }
                            ui.label(
                                egui::RichText::new(text.as_ref())
                                    .font(t::body(p, -1.0))
                                    .color(p.dim),
                            );
                        });
                });
            }
        }
        let y = inner.bottom() - 34.0;
        if has_secret {
            let r = Rect::from_min_size(pos2(inner.right() - 32.0, y), vec2(32.0, 32.0));
            let (icon, tip) = if revealed {
                (ic::HIDE, "Hide the password or key (Ctrl+R)")
            } else {
                (ic::SHOW, "Show the password or key (Ctrl+R)")
            };
            let clicked = ui
                .scope_builder(UiBuilder::new().max_rect(r), |ui| {
                    t::icon_button(ui, icon, tip).clicked()
                })
                .inner;
            if clicked {
                self.revealed = (!revealed).then_some(c.id);
            }
        }
        let words = inner.width() - if has_secret { 40.0 } else { 0.0 };
        ui.painter()
            .hline(inner.x_range(), y - 4.0, Stroke::new(1.0, p.line));
        t::one_line(
            ui,
            pos2(inner.left(), y + 11.0),
            &format!(
                "{}{}",
                c.kind.name(),
                if c.rich { " with formatting" } else { "" }
            ),
            t::bold(p, -2.0),
            p.dim,
            words,
        );
        t::one_line(
            ui,
            pos2(inner.left(), y + 28.0),
            &t::about_clip(c),
            t::body(p, -2.0),
            p.faint,
            words,
        );
    }
}

fn search_id() -> Id {
    Id::unique("popup-search")
}

/// The lists the chips and the Tab key go through.
fn tabs(cfg: &Config, folders: &[Folder]) -> Vec<Tab> {
    cat::shown(&cfg.categories, folders)
        .into_iter()
        .map(|c| Tab {
            filter: c.filter,
            // Short, so that more of the others fit.
            name: if c.key == cat::ALL {
                "All".into()
            } else {
                c.name
            },
            dot: c.color.map(|x| t::hex(&x)),
        })
        .collect()
}

/// The gap under each row of the list.
const ROW_GAP: f32 = 2.0;

fn row_height(compact: bool) -> f32 {
    if compact { 36.0 } else { 54.0 }
}

/// How far to scroll so that row `sel` can be seen, moving no more than needed.
fn offset_showing(sel: usize, row: f32, now: f32, view: f32) -> f32 {
    let y = sel as f32 * row;
    if y < now {
        y
    } else if y + row > now + view {
        (y + row - view).max(0.0)
    } else {
        now
    }
}

/// The right-click menu of a clip.
fn clip_menu(ui: &mut Ui, c: &Clip, folders: &[Folder], keys: &Shortcuts) -> Option<Act> {
    let mut act = None;
    let paste = |plain, paste| {
        Some(Act::Use {
            id: c.id,
            plain,
            paste,
        })
    };
    ui.set_min_width(190.0);
    if ui.button("Paste").clicked() {
        act = paste(false, true);
    }
    if c.kind != Kind::Image && ui.button("Paste as plain text").clicked() {
        act = paste(true, true);
    }
    if ui.button("Copy only").clicked() {
        act = paste(false, false);
    }
    if c.kind == Kind::Image && ui.button("Copy text in picture").clicked() {
        act = Some(Act::CopyWords(c.id));
    }
    ui.separator();
    if ui.button(if c.pinned { "Unpin" } else { "Pin" }).clicked() {
        act = Some(Act::Pin(c.id, !c.pinned));
    }
    ui.menu_button("Move to folder", |ui| {
        for f in folders {
            if ui.button(&f.name).clicked() {
                act = Some(Act::Move(c.id, Some(f.id)));
            }
        }
        if c.folder.is_some() && ui.button("Out of its folder").clicked() {
            act = Some(Act::Move(c.id, None));
        }
        if folders.is_empty() {
            ui.label("No folders yet");
        }
    });
    if let Some(slot) = t::quick_menu(ui, c, keys) {
        act = Some(Act::Quick(c.id, slot));
    }
    if ui.button("Edit").clicked() {
        act = Some(Act::Edit(c.id));
    }
    if ui.button("Delete").clicked() {
        act = Some(Act::Delete(c.id));
    }
    act
}

fn perform(s: &Arc<Shared>, act: Act, pinned: bool) {
    match act {
        Act::Use { id, plain, paste } => {
            let popup = &s.cfg().popup;
            let plain = plain != popup.plain_by_default;
            let paste = paste && popup.paste_on_select;
            if !paste && !pinned {
                win::hide_popup(s, true);
            }
            win::use_clips(s, &[id], plain, paste);
        }
        Act::CopyWords(id) => {
            if !pinned {
                win::hide_popup(s, true);
            }
            win::copy_picture_text(s, id);
        }
        Act::Pin(id, on) => {
            s.with_store(|st| st.set_pinned(id, on));
        }
        Act::Delete(id) => {
            s.with_store(|st| st.delete(id));
        }
        Act::Quick(id, slot) => {
            s.with_store(|st| st.set_slot(id, slot));
        }
        Act::Move(id, folder) => {
            s.with_store(|st| st.set_folder(id, folder));
        }
        Act::Edit(id) => {
            win::hide_popup(s, false);
            win::show_main(s, Goto::Clip(id));
        }
    }
}

fn use_pick(s: &Arc<Shared>, pick: Pick, pinned: bool) {
    let cfg = s.cfg();
    match pick {
        Pick::Use { text, paste } => {
            let paste = paste && cfg.popup.paste_on_select;
            // Incognito keeps no trace, not even of emoji.
            if !cfg.privacy.incognito {
                s.change_cfg(|c| em::remember(&mut c.emoji.recent, &text));
            }
            if !paste && !pinned {
                win::hide_popup(s, true);
            }
            win::use_text(s, text, paste);
        }
        Pick::Tone(tone) => s.change_cfg(|c| c.emoji.tone = tone),
    }
}

/// The row a key moves to. Up on the first row goes round to the last and Down
/// on the last back to the first, so either end of a long list is one key away;
/// page steps stop at the ends.
fn moved(sel: usize, step: i64, n: usize) -> usize {
    let last = n.saturating_sub(1);
    match step {
        -1 if sel == 0 => last,
        1 if sel >= last => 0,
        _ => (sel as i64 + step).clamp(0, last as i64) as usize,
    }
}

#[derive(Clone, Copy)]
pub struct RowLook {
    pub compact: bool,
    pub sel: bool,
    /// Passwords and keys show as dots.
    pub hide: bool,
}

pub fn clip_row(
    ui: &Ui,
    c: &Clip,
    r: Rect,
    tex: Option<&egui::TextureHandle>,
    look: RowLook,
    folders: &[Folder],
) {
    let p = &Pal::now();
    let RowLook { compact, sel, hide } = look;
    let k = if compact { 26.0 } else { 38.0 };
    let sq = Rect::from_center_size(pos2(r.left() + 8.0 + k / 2.0, r.center().y), vec2(k, k));
    t::tile(ui, c, sq, tex);
    let x = sq.right() + 11.0;
    let mut room = r.right() - x - 30.0;
    if c.pinned {
        t::icon_at(
            ui,
            pos2(r.right() - 34.0, r.center().y),
            ic::PIN,
            11.0,
            p.accent,
        );
        room -= 18.0;
    }
    let font = if c.title.is_empty() {
        t::body(p, -1.0)
    } else {
        t::bold(p, -1.0)
    };
    let ink = if sel {
        p.text
    } else {
        t::mix(p.text, p.dim, 0.25)
    };
    if compact {
        t::one_line(
            ui,
            pos2(x, r.center().y),
            &c.headline(hide),
            font,
            ink,
            room,
        );
        return;
    }
    t::one_line(
        ui,
        pos2(x, r.center().y - 9.0),
        &c.headline(hide),
        font,
        ink,
        room,
    );
    let mut mx = x;
    if let Some(f) = c.folder.and_then(|id| folders.iter().find(|f| f.id == id)) {
        ui.painter()
            .circle_filled(pos2(mx + 4.0, r.center().y + 11.0), 4.0, t::hex(&f.color));
        mx += 14.0;
    }
    t::one_line(
        ui,
        pos2(mx, r.center().y + 11.0),
        &t::about_clip(c),
        t::body(p, -2.0),
        p.faint,
        room - (mx - x),
    );
}

/// Room for each button beside the search box: the button and the gap before it.
const HEAD_BUTTON: f32 = 36.0;

/// What the pin button does, with its key.
fn pin_tip(pinned: bool) -> &'static str {
    if pinned {
        "Let Clipboard close when you leave it (Ctrl+Shift+P)"
    } else {
        "Keep Clipboard open while you use other windows (Ctrl+Shift+P)"
    }
}

/// The keys the footer names, for clips and for emoji.
const CLIP_KEYS: [(&str, &str); 5] = [
    ("Enter", "Paste"),
    ("Shift+Enter", "Plain"),
    ("Ctrl+1–9", "Quick"),
    ("Tab", "Next list"),
    ("Ctrl+P", "Pin"),
];
const EMOJI_KEYS: [(&str, &str); 5] = [
    ("Enter", "Paste"),
    ("Ctrl+Enter", "Copy"),
    ("Ctrl+T", "Skin tone"),
    ("Tab", "Next list"),
    ("Ctrl+1–9", "Quick"),
];

/// The footer names every key, and counts the clips, from this width on.
const FOOT_WIDE: f32 = 620.0;

fn footer(ui: &mut Ui, r: Rect, keys: &[(&str, &str)], count: String, toast: Option<String>) {
    let p = &Pal::now();
    ui.painter().hline(
        egui::Rangef::new(r.left() + 1.0, r.right() - 1.0),
        r.top(),
        Stroke::new(1.0, p.line),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(r.shrink2(vec2(14.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let wide = r.width() > FOOT_WIDE;
            for &(k, what) in keys.iter().take(if wide { 5 } else { 2 }) {
                t::keycaps(ui, k);
                ui.label(
                    egui::RichText::new(what)
                        .font(t::body(p, -2.0))
                        .color(p.faint),
                );
                ui.add_space(6.0);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let s = toast.unwrap_or(count);
                ui.label(egui::RichText::new(s).font(t::body(p, -2.0)).color(p.faint));
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::{moved, offset_showing};

    #[test]
    fn the_list_scrolls_only_as_far_as_the_selected_row_needs() {
        let at = |sel, now| offset_showing(sel, 50.0, now, 200.0);
        assert_eq!((at(0, 120.0), at(1, 120.0)), (0.0, 50.0));
        assert_eq!(at(4, 100.0), 100.0);
        assert_eq!(at(9, 100.0), 300.0);
    }

    #[test]
    fn up_on_the_first_row_goes_to_the_last() {
        assert_eq!(moved(0, -1, 40), 39);
    }

    #[test]
    fn up_and_down_move_one_row_inside_the_list() {
        assert_eq!((moved(5, -1, 40), moved(5, 1, 40)), (4, 6));
    }

    #[test]
    fn down_on_the_last_row_goes_to_the_first() {
        assert_eq!(moved(39, 1, 40), 0);
    }

    #[test]
    fn page_keys_stop_at_the_ends() {
        assert_eq!(
            (moved(0, -7, 40), moved(39, 7, 40), moved(36, 7, 40)),
            (0, 39, 39)
        );
    }

    #[test]
    fn a_single_row_stays_put() {
        assert_eq!((moved(0, -1, 1), moved(0, 1, 1)), (0, 0));
    }
}
