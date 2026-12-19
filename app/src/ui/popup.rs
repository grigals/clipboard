//! The paste popup.

use crate::engine::categories as cat;
use crate::engine::emoji as em;
use crate::engine::listing::{Filter, Listing};
use crate::engine::shared::{Goto, Shared};
use crate::engine::store::{Clip, Kind, parse_color};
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
        }
    }
}

enum Act {
    Use(i64, bool, bool),
    Pin(i64, bool),
    Delete(i64),
    Edit(i64),
    Move(i64, Option<i64>),
}

impl Popup {
    pub fn searching(q: String) -> Popup {
        Popup {
            q,
            ..Default::default()
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, s: &Arc<Shared>, p: &Pal, rect: Rect) {
        let ctx = ui.ctx().clone();
        let cfg = s.cfg();
        let id_q = Id::unique("popup-search");
        let opened = s.popup_gen.load(SeqCst);
        if opened != self.opened {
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
            ctx.memory_mut(|m| m.request_focus(id_q));
            s.used_now();
        }
        let pinned = s.popup_pinned.load(SeqCst);
        if !s.demo && s.popup_open.load(SeqCst) {
            ctx.request_repaint_after_secs(0.15);
            // Pinned, clips go to whichever program was used last.
            if pinned && let Some(w) = win::other_in_front() {
                s.target_hwnd.store(w, SeqCst);
            }
            match win::in_front(s.popup_hwnd.load(SeqCst)) {
                Some(true) => self.had_focus = true,
                Some(false) if self.had_focus && !pinned => {
                    win::hide_popup(s, false);
                    return;
                }
                _ => {}
            }
        }
        if s.locked() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) && !s.demo {
                win::hide_popup(s, false);
                return;
            }
            t::lock_screen(ui, s, p, rect, &mut self.password);
            return;
        }
        if ctx.input(|i| !i.events.is_empty()) {
            s.used_now();
        }
        let folders = s.folders();
        let filters: Vec<(Filter, String, Option<Color32>)> = cat::shown(&cfg.categories, &folders)
            .into_iter()
            .map(|c| {
                // Short, so that more of the others fit.
                let name = if c.key == cat::ALL {
                    "All".into()
                } else {
                    c.name
                };
                (c.filter, name, c.color.map(|x| t::hex(&x)))
            })
            .collect();
        if !filters.iter().any(|f| f.0 == self.filter) {
            self.filter = Filter::All;
        }

        // The emoji list, or a search that starts with ":" in any other list.
        let emoji_q: Option<String> = em::colon_query(&self.q)
            .or((self.filter == Filter::Emoji).then_some(self.q.as_str()))
            .map(String::from);
        let mut pick: Option<Pick> = None;

        // Keys first, so the search box doesn't take them.
        let mut act: Option<Act> = None;
        let mut step = 0i64;
        let (mut enter, mut quick) = (None, None);
        if let Some(q) = &emoji_q {
            pick = self.emoji.keys(&ctx, q, cfg.emoji.tone, &cfg.emoji.recent);
        } else {
            ctx.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    step = 1;
                }
                if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    step = -1;
                }
                if i.consume_key(Modifiers::NONE, Key::PageDown) {
                    step = 7;
                }
                if i.consume_key(Modifiers::NONE, Key::PageUp) {
                    step = -7;
                }
                // The most specific first: Shift+Enter would also match plain Enter.
                if i.consume_key(Modifiers::CTRL, Key::Enter) {
                    enter = Some((false, false));
                } else if i.consume_key(Modifiers::SHIFT, Key::Enter) {
                    enter = Some((true, true));
                } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                    enter = Some((false, true));
                }
                for (n, k) in [
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                    Key::Num7,
                    Key::Num8,
                    Key::Num9,
                ]
                .into_iter()
                .enumerate()
                {
                    if i.consume_key(Modifiers::CTRL, k) {
                        quick = Some(n);
                    }
                }
            });
        }
        let (back, next) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::SHIFT, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::Tab),
            )
        });
        if back || next {
            let n = filters.len();
            let at = filters.iter().position(|f| f.0 == self.filter).unwrap_or(0);
            self.filter = filters[if back { (at + n - 1) % n } else { (at + 1) % n }].0;
            self.sel = 0;
            self.scroll = true;
            self.emoji.reset();
        }
        // Before Ctrl+P below, which would also match it.
        let mut pin_now =
            ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::P));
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
        let n = self.list.len();
        if step != 0 && n > 0 {
            self.sel = moved(self.sel, step, n);
            self.scroll = true;
        }
        self.sel = self.sel.min(n.saturating_sub(1));
        if let Some((plain, paste)) = enter
            && let Some(c) = self.list.get(self.sel)
        {
            act = Some(Act::Use(c.id, plain, paste));
        }
        if let Some(c) = quick.and_then(|n| self.list.get(n)) {
            act = Some(Act::Use(c.id, false, true));
        }
        if emoji_q.is_none()
            && let Some(c) = self.list.get(self.sel)
        {
            let (pin, del, edit) = ctx.input_mut(|i| {
                (
                    i.consume_key(Modifiers::CTRL, Key::P),
                    i.consume_key(Modifiers::CTRL, Key::Delete),
                    i.consume_key(Modifiers::CTRL, Key::E),
                )
            });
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

        // ------------------------------------------------ drawing
        let pad = 14.0;
        let area = rect.shrink(pad);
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
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(top)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let r = t::field(
                    ui,
                    p,
                    &mut self.q,
                    if emoji_q.is_some() {
                        "Search emoji"
                    } else {
                        "Search your clips, or type : for emoji"
                    },
                    Some(ic::SEARCH),
                    top.width() - 3.0 * HEAD_BUTTON,
                    id_q,
                );
                if r.changed() {
                    self.sel = 0;
                    self.scroll = true;
                    self.emoji.reset();
                }
                if !r.has_focus() && !ctx.memory(|m| m.focused().is_some()) {
                    r.request_focus();
                }
                let incognito = cfg.privacy.incognito;
                let hat = t::icon_button_bare(
                    ui,
                    p,
                    ic::INCOGNITO,
                    t::incognito_label(incognito),
                    if incognito { p.warn } else { p.dim },
                );
                if t::incognito_tip(hat, p, incognito).clicked() {
                    s.change_cfg(|c| c.privacy.incognito = !incognito);
                }
                if t::icon_button(ui, p, ic::WINDOW, "Open the library").clicked() {
                    win::hide_popup(s, false);
                    win::show_main(s, Goto::Library);
                }
                let tip = pin_tip(pinned);
                let ink = if pinned { p.accent } else { p.dim };
                let pin = t::icon_button_bare(ui, p, ic::PIN, tip, ink).on_hover_text(tip);
                if pin.clicked() {
                    pin_now = true;
                }
            },
        );
        if pin_now {
            s.popup_pinned.store(!pinned, SeqCst);
        }
        let chips = Rect::from_min_size(
            pos2(area.left(), top.bottom() + 10.0),
            vec2(area.width(), 30.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(chips), |ui| {
            egui::ScrollArea::horizontal()
                .id_salt("chips")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        // A ":" search shows the emoji list whichever list is open.
                        let open = if emoji_q.is_some() {
                            Filter::Emoji
                        } else {
                            self.filter
                        };
                        for (f, name, dot) in &filters {
                            let r = t::chip(ui, p, name, *dot, *f == open);
                            if *f == open && (back || next) {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() {
                                self.filter = *f;
                                self.sel = 0;
                                self.scroll = true;
                            }
                        }
                    });
                });
        });
        let foot = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 40.0), rect.max);
        let mid = Rect::from_min_max(
            pos2(area.left(), chips.bottom() + 8.0),
            pos2(area.right(), foot.top() - 6.0),
        );
        let show_preview = cfg.popup.show_preview && mid.width() > 520.0;
        if emoji_q.is_some() {
            pick = pick.or(self.emoji.ui(ui, p, mid, show_preview, cfg.emoji.tone));
        } else {
            let split = if show_preview {
                (mid.width() * 0.56).round()
            } else {
                mid.width()
            };
            let left = Rect::from_min_size(mid.min, vec2(split, mid.height()));
            let empty = n == 0;
            if empty {
                let (a, b) = if !self.q.is_empty() {
                    ("Nothing found", "Try fewer words or another filter")
                } else if self.filter == Filter::All {
                    (
                        "Nothing copied yet",
                        "Copy something and it will appear here",
                    )
                } else {
                    ("Nothing here yet", "Press Tab to see the other lists")
                };
                t::icon_at(ui, mid.center() - vec2(0.0, 42.0), ic::PASTE, 34.0, p.faint);
                ui.painter().text(
                    mid.center(),
                    Align2::CENTER_CENTER,
                    a,
                    t::bold(p, 1.0),
                    p.text,
                );
                ui.painter().text(
                    mid.center() + vec2(0.0, 24.0),
                    Align2::CENTER_CENTER,
                    b,
                    t::body(p, -1.0),
                    p.faint,
                );
            }
            let row_h = if cfg.popup.compact { 36.0 } else { 54.0 };
            let mut hovered_sel = None;
            ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut sa = egui::ScrollArea::vertical()
                    .id_salt(("popup-list", self.opened))
                    .auto_shrink([false, false]);
                if self.scroll {
                    let full = row_h + 2.0;
                    let (y, h) = (self.sel as f32 * full, left.height());
                    let cur: f32 = ctx
                        .data(|d| d.get_temp(Id::unique("popup-off")))
                        .unwrap_or(0.0);
                    let off = if y < cur {
                        y
                    } else if y + full > cur + h {
                        y + full - h
                    } else {
                        cur
                    };
                    sa = sa.vertical_scroll_offset(if self.sel == 0 { 0.0 } else { off.max(0.0) });
                    self.scroll = false;
                }
                let out = sa.show_rows(ui, row_h, n, |ui, range| {
                    for i in range {
                        let Some(c) = self.list.get(i) else { continue };
                        let c = c.clone();
                        let w = ui.available_width() - 8.0;
                        let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
                        let sel = i == self.sel;
                        if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                            hovered_sel = Some(i);
                        }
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
                            self.pics.small(&ctx, s, c.id)
                        } else {
                            None
                        };
                        clip_row(
                            ui,
                            p,
                            &c,
                            r,
                            tex,
                            RowLook {
                                compact: cfg.popup.compact,
                                sel,
                            },
                            &folders,
                        );
                        if i < 9 {
                            ui.painter().text(
                                pos2(r.right() - 12.0, r.center().y),
                                Align2::RIGHT_CENTER,
                                i + 1,
                                t::bold(p, -2.0),
                                if sel { p.text } else { p.faint },
                            );
                        }
                        let head = c.headline();
                        resp.widget_info(move || {
                            egui::WidgetInfo::selected(
                                egui::Role::ListBoxOption,
                                true,
                                sel,
                                head.clone(),
                            )
                        });
                        if resp.clicked() {
                            let plain = ctx.input(|i| i.modifiers.shift);
                            act = Some(Act::Use(c.id, plain, true));
                        }
                        resp.context_menu(|ui| {
                            ui.set_min_width(190.0);
                            if ui.button("Paste").clicked() {
                                act = Some(Act::Use(c.id, false, true));
                            }
                            if c.kind != Kind::Image && ui.button("Paste as plain text").clicked() {
                                act = Some(Act::Use(c.id, true, true));
                            }
                            if ui.button("Copy only").clicked() {
                                act = Some(Act::Use(c.id, false, false));
                            }
                            ui.separator();
                            if ui.button(if c.pinned { "Unpin" } else { "Pin" }).clicked() {
                                act = Some(Act::Pin(c.id, !c.pinned));
                            }
                            ui.menu_button("Move to folder", |ui| {
                                for f in folders.iter() {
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
                            if ui.button("Edit").clicked() {
                                act = Some(Act::Edit(c.id));
                            }
                            if ui.button("Delete").clicked() {
                                act = Some(Act::Delete(c.id));
                            }
                        });
                    }
                });
                ctx.data_mut(|d| {
                    d.insert_temp(Id::unique("popup-off"), out.state.clamped_offset().y)
                });
            });
            if let Some(i) = hovered_sel
                && self.sel != i
            {
                self.sel = i;
                ctx.request_repaint();
            }
            if show_preview && !empty {
                let r = Rect::from_min_max(pos2(left.right() + 8.0, mid.top()), mid.max);
                if let Some(c) = self.list.get(self.sel).cloned() {
                    self.preview(ui, s, p, &c, r);
                }
            }
        }
        let wide = foot.width() > 620.0;
        let count = if !wide {
            cfg.shortcuts.popup.first().cloned().unwrap_or_default()
        } else if emoji_q.is_some() {
            format!("{} emoji", self.emoji.len())
        } else {
            format!("{n} clips")
        };
        let keys: &[(&str, &str)] = if emoji_q.is_some() {
            &EMOJI_KEYS
        } else {
            &CLIP_KEYS
        };
        footer(ui, p, foot, keys, count, s.current_toast().map(|x| x.0));

        match act {
            Some(Act::Use(id, plain, paste)) => {
                let plain = plain != cfg.popup.plain_by_default;
                let paste = paste && cfg.popup.paste_on_select;
                if !paste && !pinned {
                    win::hide_popup(s, true);
                }
                win::use_clips(s, &[id], plain, paste);
            }
            Some(Act::Pin(id, on)) => {
                s.with_store(|st| st.set_pinned(id, on));
            }
            Some(Act::Delete(id)) => {
                s.with_store(|st| st.delete(id));
            }
            Some(Act::Move(id, f)) => {
                s.with_store(|st| st.set_folder(id, f));
            }
            Some(Act::Edit(id)) => {
                win::hide_popup(s, false);
                win::show_main(s, Goto::Clip(id));
            }
            None => {}
        }
        match pick {
            Some(Pick::Use { text, paste }) => {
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
            Some(Pick::Tone(tone)) => s.change_cfg(|c| c.emoji.tone = tone),
            None => {}
        }
        if s.current_toast().is_some() {
            ctx.request_repaint_after_secs(0.5);
        }
    }

    fn preview(&mut self, ui: &mut Ui, s: &Arc<Shared>, p: &Pal, c: &Clip, r: Rect) {
        ui.painter().rect(
            r,
            12.0,
            p.card,
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
        let inner = r.shrink(14.0);
        let body = Rect::from_min_max(inner.min, pos2(inner.right(), inner.bottom() - 46.0));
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
                            let text: String = c.text.chars().take(6000).collect();
                            if !c.title.is_empty() {
                                ui.label(
                                    egui::RichText::new(&c.title)
                                        .font(t::bold(p, 1.0))
                                        .color(p.text),
                                );
                            }
                            ui.label(
                                egui::RichText::new(text)
                                    .font(t::body(p, -0.5))
                                    .color(p.dim),
                            );
                        });
                });
            }
        }
        let y = inner.bottom() - 34.0;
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
            inner.width(),
        );
        t::one_line(
            ui,
            pos2(inner.left(), y + 28.0),
            &t::about_clip(c),
            t::body(p, -2.5),
            p.faint,
            inner.width(),
        );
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
}

pub fn clip_row(
    ui: &Ui,
    p: &Pal,
    c: &Clip,
    r: Rect,
    tex: Option<&egui::TextureHandle>,
    look: RowLook,
    folders: &[crate::engine::store::Folder],
) {
    let RowLook { compact, sel } = look;
    let k = if compact { 26.0 } else { 38.0 };
    let sq = Rect::from_center_size(pos2(r.left() + 8.0 + k / 2.0, r.center().y), vec2(k, k));
    t::tile(ui, p, c, sq, tex);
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
        t::body(p, -0.5)
    } else {
        t::bold(p, -0.5)
    };
    let ink = if sel {
        p.text
    } else {
        t::mix(p.text, p.dim, 0.25)
    };
    if compact {
        t::one_line(ui, pos2(x, r.center().y), &c.headline(), font, ink, room);
        return;
    }
    t::one_line(
        ui,
        pos2(x, r.center().y - 9.0),
        &c.headline(),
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
        t::body(p, -2.5),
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

fn footer(
    ui: &mut Ui,
    p: &Pal,
    r: Rect,
    keys: &[(&str, &str)],
    count: String,
    toast: Option<String>,
) {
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
            let wide = r.width() > 620.0;
            for &(k, what) in keys.iter().take(if wide { 5 } else { 2 }) {
                t::keycaps(ui, p, k);
                ui.label(
                    egui::RichText::new(what)
                        .font(t::body(p, -2.5))
                        .color(p.faint),
                );
                ui.add_space(6.0);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let s = toast.unwrap_or(count);
                ui.label(egui::RichText::new(s).font(t::body(p, -2.5)).color(p.faint));
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::moved;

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
