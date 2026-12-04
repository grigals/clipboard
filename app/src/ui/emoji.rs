//! The popup's emoji list: a grid of Windows' colour emoji to search and paste.

use crate::emoji_art::{Art, Key};
use crate::engine::emoji::{self as em, Emoji, Group};
use crate::ui::{self as t, Pal, ic};
use egui::{
    Align, Align2, Color32, FontId, Id, Key as K, Modifiers, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, UiBuilder, pos2, vec2,
};
use std::collections::{HashMap, HashSet};

/// One square of the grid, and the emoji inside it, in points.
const CELL: f32 = 40.0;
const GLYPH: f32 = 28.0;
/// A section's name above its emoji.
const HEAD_H: f32 = 26.0;
/// The row of groups above the grid.
const TABS_H: f32 = 34.0;
const TAB: f32 = 30.0;
const TAB_GLYPH: f32 = 20.0;
const PREVIEW_GLYPH: f32 = 88.0;
/// Rows that Page Up and Page Down move.
const PAGE_ROWS: i64 = 4;
/// For Ctrl+1–9.
const QUICK: [K; 9] = [
    K::Num1,
    K::Num2,
    K::Num3,
    K::Num4,
    K::Num5,
    K::Num6,
    K::Num7,
    K::Num8,
    K::Num9,
];
/// The swatches of the skin-tone choice: none, then lightest to darkest.
const TONES: [(&str, [u8; 3]); 6] = [
    ("No skin tone", [255, 200, 61]),
    ("Light skin tone", [247, 222, 206]),
    ("Medium-light skin tone", [243, 210, 162]),
    ("Medium skin tone", [213, 171, 136]),
    ("Medium-dark skin tone", [175, 126, 87]),
    ("Dark skin tone", [124, 83, 62]),
];

/// What the person chose in the emoji list.
pub enum Pick {
    Use { text: String, paste: bool },
    Tone(u8),
}

struct Item {
    /// What is pasted: the emoji with the chosen skin tone.
    text: String,
    e: &'static Emoji,
}

struct Section {
    title: &'static str,
    /// Recent and search results have none.
    group: Option<Group>,
    start: usize,
    len: usize,
}

/// What the grid shows for one search, skin tone and set of recent emoji.
#[derive(Default)]
struct Shown {
    key: Option<(String, u8, Vec<String>)>,
    items: Vec<Item>,
    sections: Vec<Section>,
}

impl Shown {
    fn update(&mut self, q: &str, tone: u8, recent: &[String]) {
        let key = (q.to_string(), tone, recent.to_vec());
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.items.clear();
        self.sections.clear();
        let item = |e: &'static Emoji| Item {
            text: em::toned(e, tone),
            e,
        };
        if q.trim().is_empty() {
            let used: Vec<Item> = recent
                .iter()
                .filter_map(|x| em::find_text(x).map(|e| Item { text: x.clone(), e }))
                .collect();
            self.add("Recently used", None, used);
            for g in Group::ALL {
                let all = em::all().iter().filter(|e| e.group == g).map(item);
                self.add(g.name(), Some(g), all.collect());
            }
        } else {
            self.add(
                "Best matches",
                None,
                em::search(q).into_iter().map(item).collect(),
            );
        }
        self.key = Some(key);
    }

    fn add(&mut self, title: &'static str, group: Option<Group>, items: Vec<Item>) {
        if items.is_empty() {
            return;
        }
        self.sections.push(Section {
            title,
            group,
            start: self.items.len(),
            len: items.len(),
        });
        self.items.extend(items);
    }
}

#[derive(Clone, Copy)]
struct Row {
    y: f32,
    start: usize,
    count: usize,
}

/// Where every row and section name goes for a width.
#[derive(Default)]
struct Layout {
    rows: Vec<Row>,
    /// The top of each section's name.
    heads: Vec<f32>,
    height: f32,
}

impl Layout {
    fn new(sections: &[Section], width: f32) -> Layout {
        let cols = ((width / CELL).floor() as usize).max(1);
        let mut l = Layout::default();
        let mut y = 0.0;
        for s in sections {
            l.heads.push(y);
            y += HEAD_H;
            for start in (s.start..s.start + s.len).step_by(cols) {
                let count = cols.min(s.start + s.len - start);
                l.rows.push(Row { y, start, count });
                y += CELL;
            }
        }
        l.height = y;
        l
    }

    fn row_of(&self, i: usize) -> usize {
        self.rows
            .partition_point(|r| r.start <= i)
            .saturating_sub(1)
    }

    /// The emoji `rows` rows up or down, in the same column where the row is long enough.
    fn vertical(&self, sel: usize, rows: i64) -> usize {
        let Some(last) = self.rows.len().checked_sub(1) else {
            return 0;
        };
        let r = self.row_of(sel);
        let col = sel - self.rows[r].start;
        let to = &self.rows[(r as i64 + rows).clamp(0, last as i64) as usize];
        to.start + col.min(to.count - 1)
    }

    fn cell(&self, origin: egui::Pos2, i: usize) -> Rect {
        let r = &self.rows[self.row_of(i)];
        let x = (i - r.start) as f32 * CELL;
        Rect::from_min_size(origin + vec2(x, r.y), vec2(CELL, CELL))
    }
}

#[derive(Default)]
pub struct Picker {
    sel: usize,
    scroll: bool,
    /// A section to scroll to, from the row of groups.
    jump: Option<usize>,
    /// The section at the top of the grid, for the row of groups.
    top: usize,
    shown: Shown,
    layout: Layout,
    art: Option<Art>,
    pics: HashMap<Key, Option<TextureHandle>>,
    asked: HashSet<Key>,
}

impl Picker {
    /// Back to the first emoji, after a new search or a new opening.
    pub fn reset(&mut self) {
        self.sel = 0;
        self.scroll = true;
        self.jump = None;
    }

    pub fn len(&self) -> usize {
        self.shown.items.len()
    }

    /// Keys first, so the search box doesn't take the arrows.
    pub fn keys(
        &mut self,
        ctx: &egui::Context,
        q: &str,
        tone: u8,
        recent: &[String],
    ) -> Option<Pick> {
        self.shown.update(q, tone, recent);
        let n = self.len();
        let mut pick = None;
        let mut to: Option<i64> = None;
        let sel = self.sel as i64;
        ctx.input_mut(|i| {
            let mut key = |k| i.consume_key(Modifiers::NONE, k);
            if key(K::ArrowLeft) {
                to = Some(sel - 1);
            }
            if key(K::ArrowRight) {
                to = Some(sel + 1);
            }
            for (k, rows) in [
                (K::ArrowUp, -1),
                (K::ArrowDown, 1),
                (K::PageUp, -PAGE_ROWS),
                (K::PageDown, PAGE_ROWS),
            ] {
                if key(k) {
                    to = Some(self.layout.vertical(self.sel, rows) as i64);
                }
            }
            let chosen = |paste| {
                self.shown.items.get(self.sel).map(|x| Pick::Use {
                    text: x.text.clone(),
                    paste,
                })
            };
            if i.consume_key(Modifiers::CTRL, K::Enter) {
                pick = chosen(false);
            } else if i.consume_key(Modifiers::SHIFT, K::Enter)
                || i.consume_key(Modifiers::NONE, K::Enter)
            {
                pick = chosen(true);
            }
            for (n, k) in QUICK.into_iter().enumerate() {
                if i.consume_key(Modifiers::CTRL, k)
                    && let Some(x) = self.shown.items.get(n)
                {
                    pick = Some(Pick::Use {
                        text: x.text.clone(),
                        paste: true,
                    });
                }
            }
            if i.consume_key(Modifiers::CTRL, K::T) {
                pick = Some(Pick::Tone((tone + 1) % TONES.len() as u8));
            }
        });
        if let Some(to) = to
            && n > 0
        {
            self.sel = to.clamp(0, n as i64 - 1) as usize;
            self.scroll = true;
        }
        self.sel = self.sel.min(n.saturating_sub(1));
        pick
    }

    /// The grid in `area`, with the preview beside it when there is room.
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        p: &Pal,
        area: Rect,
        preview: bool,
        tone: u8,
    ) -> Option<Pick> {
        let ctx = ui.ctx().clone();
        self.collect(&ctx);
        if self.shown.items.is_empty() {
            empty(ui, p, area);
            return None;
        }
        let split = if preview {
            (area.width() * 0.62).round()
        } else {
            area.width()
        };
        let mut left = Rect::from_min_size(area.min, vec2(split, area.height()));
        let mut pick = None;
        let searching = self.shown.sections.iter().all(|s| s.group.is_none());
        if !searching {
            let tabs = Rect::from_min_size(left.min, vec2(left.width(), TABS_H));
            self.tabs(ui, p, tabs);
            left.min.y = tabs.bottom() + 4.0;
        }
        pick = pick.or(self.grid(ui, p, left, preview));
        if preview && let Some(x) = self.shown.items.get(self.sel) {
            let r = Rect::from_min_max(pos2(left.right() + 8.0, area.top()), area.max);
            let (text, e) = (x.text.clone(), x.e);
            pick = pick.or(self.preview(ui, p, r, &text, e, tone));
        }
        pick
    }

    /// Takes the pictures the drawing thread finished.
    fn collect(&mut self, ctx: &egui::Context) {
        let art = self.art.get_or_insert_with(|| Art::new(ctx.clone()));
        for (key, img) in art.take() {
            let tex = img
                .map(|i| ctx.load_texture(format!("emoji {}", key.0), i, TextureOptions::LINEAR));
            self.pics.insert(key, tex);
        }
    }

    /// The emoji in colour, or in the font's own black and white until its picture is ready.
    fn draw(&mut self, ui: &Ui, p: &Pal, text: &str, at: Rect) {
        let px = (at.width() * ui.ctx().pixels_per_point()).round() as u32;
        let key = (text.to_string(), px);
        match self.pics.get(&key) {
            Some(Some(tex)) => {
                ui.painter().image(
                    tex.id(),
                    at,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            found => {
                if found.is_none()
                    && self.asked.insert(key)
                    && let Some(art) = &self.art
                {
                    art.ask(text, px);
                }
                ui.painter().text(
                    at.center(),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(at.height() * 0.8),
                    p.text,
                );
            }
        }
    }

    fn tabs(&mut self, ui: &mut Ui, p: &Pal, r: Rect) {
        ui.painter()
            .hline(r.x_range(), r.bottom(), Stroke::new(1.0, p.line));
        let tabs: Vec<(usize, Rect, &'static str, Option<Group>)> = self
            .shown
            .sections
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let at = pos2(r.left() + i as f32 * (TAB + 2.0), r.top());
                (i, Rect::from_min_size(at, vec2(TAB, TAB)), s.title, s.group)
            })
            .take_while(|x| x.1.right() <= r.right())
            .collect();
        for (i, tab, title, group) in tabs {
            let resp = ui.interact(tab, Id::unique(("emoji-tab", i)), Sense::click());
            let on = i == self.top;
            if on || resp.hovered() {
                ui.painter()
                    .rect_filled(tab, 8.0, if on { p.card } else { p.card_hover });
            }
            if on {
                let line =
                    Rect::from_center_size(pos2(tab.center().x, r.bottom() - 1.0), vec2(14.0, 3.0));
                ui.painter().rect_filled(line, 1.5, p.accent);
            }
            match group {
                Some(g) => {
                    let glyph = Rect::from_center_size(tab.center(), vec2(TAB_GLYPH, TAB_GLYPH));
                    self.draw(ui, p, g.sign(), glyph);
                }
                None => t::icon_at(
                    ui,
                    tab.center(),
                    ic::HISTORY,
                    14.0,
                    if on { p.text } else { p.dim },
                ),
            }
            resp.widget_info(move || {
                egui::WidgetInfo::selected(egui::Role::Button, true, on, title)
            });
            if resp.on_hover_text(title).clicked() {
                self.jump = Some(i);
            }
        }
    }

    fn grid(&mut self, ui: &mut Ui, p: &Pal, r: Rect, preview: bool) -> Option<Pick> {
        let ctx = ui.ctx().clone();
        self.layout = Layout::new(&self.shown.sections, r.width() - 8.0);
        let mut pick = None;
        let mut hovered = None;
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("emoji-grid")
                .auto_shrink([false, false])
                .show_viewport(ui, |ui, view| {
                    let (whole, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), self.layout.height),
                        Sense::hover(),
                    );
                    let origin = whole.min;
                    if self.scroll && !self.layout.rows.is_empty() {
                        let cell = self.layout.cell(origin, self.sel);
                        // The first emoji shows its section's name too.
                        let cell = if self.sel == 0 {
                            cell.with_min_y(origin.y)
                        } else {
                            cell
                        };
                        ui.scroll_to_rect(cell, None);
                        self.scroll = false;
                    }
                    if let Some(s) = self.jump.take()
                        && let Some(&y) = self.layout.heads.get(s)
                    {
                        let head = Rect::from_min_size(origin + vec2(0.0, y), vec2(1.0, HEAD_H));
                        ui.scroll_to_rect(head, Some(Align::TOP));
                        if let Some(sec) = self.shown.sections.get(s) {
                            self.sel = sec.start;
                        }
                    }
                    self.top = self
                        .layout
                        .heads
                        .partition_point(|&y| y <= view.top() + 1.0)
                        .saturating_sub(1);
                    for (s, &y) in self.layout.heads.iter().enumerate() {
                        if y + HEAD_H < view.top() || y > view.bottom() {
                            continue;
                        }
                        let title = self.shown.sections[s].title;
                        ui.painter().text(
                            origin + vec2(4.0, y + HEAD_H / 2.0 + 2.0),
                            Align2::LEFT_CENTER,
                            title,
                            t::bold(p, -2.0),
                            p.dim,
                        );
                    }
                    let rows: Vec<Row> = self
                        .layout
                        .rows
                        .iter()
                        .filter(|r| r.y + CELL >= view.top() && r.y <= view.bottom())
                        .copied()
                        .collect();
                    for row in rows {
                        for i in row.start..row.start + row.count {
                            if let Some(x) = self.cell(ui, p, origin, i, preview, &mut hovered) {
                                pick = Some(x);
                            }
                        }
                    }
                });
        });
        if let Some(i) = hovered
            && i != self.sel
        {
            self.sel = i;
            ctx.request_repaint();
        }
        pick
    }

    fn cell(
        &mut self,
        ui: &mut Ui,
        p: &Pal,
        origin: egui::Pos2,
        i: usize,
        preview: bool,
        hovered: &mut Option<usize>,
    ) -> Option<Pick> {
        let r = self.layout.cell(origin, i).shrink(2.0);
        let resp = ui.interact(r, Id::unique(("emoji", i)), Sense::click());
        let sel = i == self.sel;
        if resp.hovered() && ui.input(|x| x.pointer.delta() != egui::Vec2::ZERO) {
            *hovered = Some(i);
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
        let (text, name) = {
            let x = &self.shown.items[i];
            (x.text.clone(), x.e.name)
        };
        self.draw(
            ui,
            p,
            &text,
            Rect::from_center_size(r.center(), vec2(GLYPH, GLYPH)),
        );
        resp.widget_info(move || {
            egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, sel, name)
        });
        let resp = if preview {
            resp
        } else {
            resp.on_hover_text(name)
        };
        let mut pick = None;
        if resp.clicked() {
            pick = Some(Pick::Use {
                text: text.clone(),
                paste: true,
            });
        }
        resp.context_menu(|ui| {
            ui.set_min_width(160.0);
            if ui.button("Paste").clicked() {
                pick = Some(Pick::Use {
                    text: text.clone(),
                    paste: true,
                });
            }
            if ui.button("Copy only").clicked() {
                pick = Some(Pick::Use {
                    text: text.clone(),
                    paste: false,
                });
            }
        });
        pick
    }

    fn preview(
        &mut self,
        ui: &mut Ui,
        p: &Pal,
        r: Rect,
        text: &str,
        e: &Emoji,
        tone: u8,
    ) -> Option<Pick> {
        ui.painter().rect(
            r,
            12.0,
            p.card,
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
        let inner = r.shrink(14.0);
        let big = Rect::from_center_size(
            pos2(inner.center().x, inner.top() + 16.0 + PREVIEW_GLYPH / 2.0),
            vec2(PREVIEW_GLYPH, PREVIEW_GLYPH),
        );
        self.draw(ui, p, text, big);
        let mut y = big.bottom() + 22.0;
        let w = inner.width();
        let mut name = e.name.to_string();
        if let Some(c) = name.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        t::one_line(ui, pos2(inner.left(), y), &name, t::bold(p, 1.0), p.text, w);
        y += 22.0;
        let words = e.keyword_list().collect::<Vec<_>>().join(", ");
        if !words.is_empty() {
            let g = ui.painter().layout(words, t::body(p, -1.0), p.dim, w);
            let h = g.size().y.min(60.0);
            ui.painter()
                .with_clip_rect(Rect::from_min_size(pos2(inner.left(), y), vec2(w, h)))
                .galley(pos2(inner.left(), y), g, p.dim);
            y += h + 8.0;
        }
        let about = format!("{} · {}", e.code_points(), e.group.name());
        t::one_line(
            ui,
            pos2(inner.left(), y + 6.0),
            &about,
            t::body(p, -2.5),
            p.faint,
            w,
        );
        if e.tones {
            return tone_choice(ui, p, pos2(inner.left(), inner.bottom() - 12.0), tone);
        }
        None
    }
}

/// Six swatches, the chosen one ringed; Ctrl+T steps through them too.
fn tone_choice(ui: &mut Ui, p: &Pal, at: egui::Pos2, tone: u8) -> Option<Pick> {
    let mut pick = None;
    t::one_line(ui, at, "Skin tone", t::body(p, -2.5), p.faint, 70.0);
    for (n, (name, [r, g, b])) in TONES.iter().enumerate() {
        let c = pos2(at.x + 76.0 + n as f32 * 22.0, at.y);
        let hit = Rect::from_center_size(c, vec2(20.0, 20.0));
        let resp = ui.interact(hit, Id::unique(("emoji-tone", n)), Sense::click());
        let on = n as u8 == tone;
        ui.painter()
            .circle_filled(c, 7.0, Color32::from_rgb(*r, *g, *b));
        if on || resp.hovered() {
            ui.painter().circle_stroke(
                c,
                9.5,
                Stroke::new(1.5, if on { p.accent } else { p.line }),
            );
        }
        let name = *name;
        resp.widget_info(move || {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name)
        });
        if resp.on_hover_text(format!("{name} (Ctrl+T)")).clicked() {
            pick = Some(Pick::Tone(n as u8));
        }
    }
    pick
}

fn empty(ui: &Ui, p: &Pal, r: Rect) {
    t::icon_at(ui, r.center() - vec2(0.0, 42.0), ic::EMOJI, 34.0, p.faint);
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        "No emoji found",
        t::bold(p, 1.0),
        p.text,
    );
    ui.painter().text(
        r.center() + vec2(0.0, 24.0),
        Align2::CENTER_CENTER,
        "Try another word, like heart or party",
        t::body(p, -1.0),
        p.faint,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(q: &str, recent: &[&str]) -> Shown {
        let mut s = Shown::default();
        let recent: Vec<String> = recent.iter().map(|x| x.to_string()).collect();
        s.update(q, 0, &recent);
        s
    }

    #[test]
    fn recent_emoji_come_before_the_groups() {
        let s = shown("", &["🔥", "not an emoji", "👋🏽"]);
        assert_eq!(s.sections[0].title, "Recently used");
        assert_eq!(s.sections[0].len, 2);
        assert_eq!(s.items[1].text, "👋🏽");
        assert_eq!(s.sections.len(), 1 + Group::ALL.len());
        assert!(shown("", &[]).sections[0].group.is_some());
    }

    #[test]
    fn a_search_shows_one_section() {
        let s = shown("heart", &["🔥"]);
        assert_eq!(s.sections.len(), 1);
        assert!(s.items.iter().all(|x| x.text != "🔥"));
    }

    #[test]
    fn a_skin_tone_shows_in_the_grid() {
        let mut s = Shown::default();
        s.update("waving hand", 4, &[]);
        assert_eq!(s.items[0].text, "👋🏾");
    }

    #[test]
    fn up_and_down_keep_the_column_across_sections() {
        let s = shown("", &["🔥", "👋"]);
        let l = Layout::new(&s.sections, CELL * 8.0);
        // From the second recent emoji down to the second smiley, then back.
        assert_eq!(l.vertical(1, 1), 3);
        assert_eq!(l.vertical(3, -1), 1);
        // From the last column of the smileys up into the short row of recent ones.
        assert_eq!(l.vertical(2 + 7, -1), 1);
        assert_eq!(l.vertical(0, -1), 0);
        let last = s.items.len() - 1;
        assert_eq!(l.vertical(last, 1), last);
    }
}
