//! Colours, fonts, glass and the small controls every window uses.
//!
//! Source of truth: paste-history ui.rs kit. Change there first.
//! The kit is `card`, `row`, `rows_of`, `heading`, `toggle`, `segmented`, `field`,
//! `button` and `progress`; the sliders are in settings.rs, as they write settings.

pub mod code;
pub mod emoji;
pub mod library;
pub mod notes;
pub mod popup;
pub mod settings;
#[cfg(feature = "installer")]
pub mod setup;
pub mod traymenu;

use crate::engine::config::{BASE_TEXT, Config, Glass, QUICK_SLOTS, Shortcuts, Slot, ThemeMode};
use crate::engine::listing::Filter;
use crate::engine::shared::Shared;
use crate::engine::store::{Clip, Kind, parse_color};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Layout, Margin, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    Ui, UiBuilder, Vec2, pos2, vec2,
};
use std::sync::{Arc, PoisonError, RwLock};

pub mod ic {
    pub const SEARCH: char = '\u{E721}';
    pub const SETTINGS: char = '\u{E713}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const DELETE: char = '\u{E74D}';
    pub const COPY: char = '\u{E8C8}';
    pub const PASTE: char = '\u{E77F}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const LINK: char = '\u{E71B}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const FILES: char = '\u{E8A5}';
    pub const TEXT: char = '\u{E8D2}';
    pub const COLOR: char = '\u{E790}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const SHIELD: char = '\u{EA18}';
    pub const SYNC: char = '\u{E895}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const INFO: char = '\u{E946}';
    pub const HISTORY: char = '\u{E81C}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const MIN: char = '\u{E921}';
    pub const MAX: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const ADD: char = '\u{E710}';
    pub const REMOVE: char = '\u{E738}';
    pub const CHECK: char = '\u{E73E}';
    pub const BRUSH: char = '\u{E771}';
    /// A hat and glasses. The icon font has none, so `icon_at` draws it.
    pub const INCOGNITO: char = '\u{F8FF}';
    pub const SNIP: char = '\u{E7A8}';
    pub const TRANSLATE: char = '\u{E8C1}';
    pub const OPEN: char = '\u{E8A7}';
    pub const MORE: char = '\u{E712}';
    pub const DATA: char = '\u{E8F1}';
    pub const POWER: char = '\u{E7E8}';
    pub const BACK: char = '\u{E72B}';
    pub const WINDOW: char = '\u{E737}';
    pub const WARN: char = '\u{E7BA}';
    pub const LOCK: char = '\u{E72E}';
    pub const ALL: char = '\u{E71D}';
    pub const RENAME: char = '\u{E8AC}';
    pub const WAND: char = '\u{E8E9}';
    pub const UP: char = '\u{E70E}';
    pub const DOWN: char = '\u{E70D}';
    pub const GRIP: char = '\u{E76F}';
    pub const SORT: char = '\u{E8CB}';
    pub const MENU: char = '\u{E700}';
    pub const LIST: char = '\u{E8FD}';
    pub const DOC: char = '\u{E8E5}';
    pub const EMOJI: char = '\u{E76E}';
    pub const SHOW: char = '\u{E7B3}';
    pub const HIDE: char = '\u{ED1A}';
}

pub const COLORS: [(&str, &str); 8] = [
    ("#5B8CFF", "Blue"),
    ("#3CCB9B", "Green"),
    ("#F2A65A", "Orange"),
    ("#E8618C", "Pink"),
    ("#9B7BFF", "Purple"),
    ("#39B8E6", "Light blue"),
    ("#E2C044", "Yellow"),
    ("#8A94A8", "Grey"),
];

/// Narrow enough for a tooltip to fit inside the tray menu's own window.
const TIP_WIDTH: f32 = 216.0;

pub fn kind_icon(k: Kind) -> char {
    match k {
        Kind::Text => ic::TEXT,
        Kind::Link => ic::LINK,
        Kind::Color => ic::COLOR,
        Kind::Image => ic::PICTURE,
        Kind::Files => ic::FILES,
    }
}

pub fn category_icon(f: Filter) -> char {
    match f {
        Filter::All => ic::ALL,
        Filter::Pinned => ic::PIN,
        Filter::Kind(k) => kind_icon(k),
        Filter::Folder(_) => ic::FOLDER,
        Filter::Emoji => ic::EMOJI,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pal {
    pub dark: bool,
    pub glass: bool,
    pub tint: Color32,
    pub solid: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub line: Color32,
    pub edge: Color32,
    pub accent: Color32,
    pub danger: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub size: f32,
}

pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn hex(s: &str) -> Color32 {
    parse_color(s)
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or(Color32::from_rgb(91, 140, 255))
}

/// What every colour depends on. Set once per frame or settings change with [`Look::set`];
/// the palette ([`Pal::now`]) is derived from it, so nothing carries the accent around.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub dark: bool,
    pub accent: Color32,
    /// How solid the window is, in percent; `None` without glass behind it.
    pub tint: Option<u8>,
}

/// The Look in force, with the base text size and the palette made from them.
#[derive(Clone, Copy)]
struct Current {
    look: Look,
    size: f32,
    pal: Pal,
}

static CURRENT: RwLock<Option<Current>> = RwLock::new(None);

/// The blue every app starts with.
const DEFAULT_ACCENT: Color32 = Color32::from_rgb(91, 140, 255);
/// Where the tint sits when there is no glass to set it by.
const TINT_WITHOUT_GLASS: u8 = 50;

impl Look {
    /// The Look the settings ask for. `real_glass` is whether Windows can blur behind the window.
    pub fn of(cfg: &Config, system_dark: bool, real_glass: bool) -> Look {
        let a = &cfg.appearance;
        Look {
            dark: match a.theme {
                ThemeMode::System => system_dark,
                ThemeMode::Dark => true,
                ThemeMode::Light => false,
            },
            accent: hex(&a.accent),
            tint: (a.glass != Glass::Off && real_glass).then_some(a.tint.min(100) as u8),
        }
    }

    /// Makes the settings' Look, and their base text size, the one every widget draws with.
    /// Returns whether anything changed.
    pub fn set(cfg: &Config, system_dark: bool, real_glass: bool) -> bool {
        let look = Look::of(cfg, system_dark, real_glass);
        let size = BASE_TEXT;
        let mut now = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
        if now
            .as_ref()
            .is_some_and(|c| c.look == look && c.size == size)
        {
            return false;
        }
        *now = Some(Current {
            look,
            size,
            pal: Pal::build(&look, size),
        });
        true
    }
}

/// Where the window-wide zoom of a demo (`--scale`) is kept, so the Size setting multiplies it.
pub fn demo_zoom_id() -> egui::Id {
    egui::Id::unique("demo-zoom")
}

/// Makes everything in every window `percent` of its size: text and spacing alike.
pub fn apply_size(ctx: &egui::Context, percent: u32) {
    let base = ctx
        .data(|d| d.get_temp::<f32>(demo_zoom_id()))
        .unwrap_or(1.0);
    let zoom = base * percent as f32 / 100.0;
    if (ctx.zoom_factor() - zoom).abs() > 0.0005 {
        ctx.set_zoom_factor(zoom);
    }
}

impl Pal {
    /// The palette for the Look in force, which is cheap: it was made when the Look was set.
    pub fn now() -> Pal {
        Pal::current().1
    }

    fn current() -> (Look, Pal) {
        let now = CURRENT.read().unwrap_or_else(PoisonError::into_inner);
        match *now {
            Some(c) => (c.look, c.pal),
            None => {
                let look = Look {
                    dark: true,
                    accent: DEFAULT_ACCENT,
                    tint: None,
                };
                (look, Pal::build(&look, BASE_TEXT))
            }
        }
    }

    /// The colours for a Look and a base text size.
    pub fn build(look: &Look, size: f32) -> Pal {
        let dark = look.dark;
        let glass = look.tint.is_some();
        let base = if dark {
            Color32::from_rgb(17, 19, 27)
        } else {
            Color32::from_rgb(244, 246, 251)
        };
        // Without glass the tint lies half-way over the calm spots `backdrop` paints, as in NetScan.
        let t = f32::from(look.tint.unwrap_or(TINT_WITHOUT_GLASS)) / 100.0;
        let ta = if dark {
            (70.0 + 180.0 * t) as u8
        } else {
            (110.0 + 145.0 * t) as u8
        };
        let (ink, n) = if dark {
            (Color32::WHITE, 1u8)
        } else {
            (Color32::from_rgb(20, 28, 48), 1)
        };
        let accent = look.accent;
        Pal {
            dark,
            glass,
            tint: alpha(base, ta),
            solid: if dark {
                Color32::from_rgb(30, 33, 44)
            } else {
                Color32::from_rgb(252, 253, 255)
            },
            text: if dark {
                Color32::from_rgb(240, 243, 250)
            } else {
                Color32::from_rgb(24, 29, 42)
            },
            dim: if dark {
                Color32::from_rgb(176, 183, 200)
            } else {
                Color32::from_rgb(82, 91, 112)
            },
            faint: if dark {
                Color32::from_rgb(146, 154, 174)
            } else {
                Color32::from_rgb(96, 105, 126)
            },
            card: if dark {
                alpha(ink, 13 * n)
            } else {
                Color32::from_white_alpha(150)
            },
            card_hover: if dark {
                alpha(ink, 24)
            } else {
                Color32::from_white_alpha(225)
            },
            line: alpha(ink, if dark { 20 } else { 24 }),
            edge: if dark {
                alpha(Color32::WHITE, 40)
            } else {
                alpha(Color32::WHITE, 200)
            },
            accent: if dark {
                accent
            } else {
                mix(accent, Color32::BLACK, 0.12)
            },
            danger: if dark {
                Color32::from_rgb(255, 112, 118)
            } else {
                Color32::from_rgb(200, 46, 58)
            },
            ok: if dark {
                Color32::from_rgb(84, 214, 160)
            } else {
                Color32::from_rgb(20, 138, 92)
            },
            warn: if dark {
                Color32::from_rgb(247, 190, 96)
            } else {
                Color32::from_rgb(168, 104, 8)
            },
            size,
        }
    }

    pub fn accent_soft(&self) -> Color32 {
        alpha(self.accent, if self.dark { 46 } else { 40 })
    }

    /// Black or white, whichever reads better on the accent.
    pub fn on_accent(&self) -> Color32 {
        on(self.accent)
    }
}

pub fn on(c: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if l > 160.0 {
        Color32::from_rgb(12, 16, 28)
    } else {
        Color32::WHITE
    }
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

/// Text at the base size plus a step; the steps allowed are -2, -1, 0, +2, +4 and +8.
pub fn body(p: &Pal, d: f32) -> FontId {
    FontId::proportional(p.size + d)
}
pub fn bold(p: &Pal, d: f32) -> FontId {
    FontId::new(p.size + d, semibold())
}

pub fn fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let dir = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("Fonts");
    let mut load = |name: &str, files: &[&str]| -> bool {
        for file in files {
            if let Ok(b) = std::fs::read(dir.join(file)) {
                f.font_data
                    .insert(name.into(), Arc::new(FontData::from_owned(b)));
                return true;
            }
        }
        false
    };
    let ui = load("ui", &["segoeui.ttf"]);
    let semi = load("semi", &["seguisb.ttf", "segoeuib.ttf"]);
    let icon = load("icon", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let mono = load("mono", &["CascadiaMono.ttf", "consola.ttf"]);
    let sym = load("sym", &["seguisym.ttf"]);
    // Colour emoji in clip text. They come before Segoe UI Symbol, whose emoji are black and
    // white; the built-in flag font comes first, as Windows' emoji font has no country flags.
    let emoji = load("emoji", &["seguiemj.ttf"]);
    let mut more = vec![];
    for (name, file) in [
        ("cjk", "msyh.ttc"),
        ("kr", "malgun.ttf"),
        ("thai", "LeelawUI.ttf"),
        ("india", "Nirmala.ttc"),
    ] {
        if load(name, &[file]) {
            more.push(name.to_string());
        }
    }
    f.font_data.insert(
        "flags".into(),
        Arc::new(FontData::from_static(crate::emoji_art::FLAG_FONT)),
    );
    let base = f
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut prop = vec![];
    if ui {
        prop.push("ui".to_string());
    }
    prop.push("flags".to_string());
    if emoji {
        prop.push("emoji".to_string());
    }
    if sym {
        prop.push("sym".to_string());
    }
    prop.extend(base);
    prop.extend(more);
    let mut semi_list = if semi {
        vec!["semi".to_string()]
    } else {
        vec![]
    };
    semi_list.extend(prop.clone());
    let mut icon_list = if icon {
        vec!["icon".to_string()]
    } else {
        vec![]
    };
    icon_list.extend(prop.clone());
    let mut mono_list = if mono {
        vec!["mono".to_string()]
    } else {
        vec![]
    };
    mono_list.extend(
        f.families
            .get(&FontFamily::Monospace)
            .cloned()
            .unwrap_or_default(),
    );
    mono_list.extend(prop.clone());
    f.families.insert(FontFamily::Proportional, prop);
    f.families.insert(FontFamily::Monospace, mono_list);
    f.families.insert(semibold(), semi_list);
    f.families.insert(icons(), icon_list);
    ctx.set_fonts(f);
}

pub fn style(ctx: &egui::Context) {
    let p = &Pal::now();
    let p = *p;
    ctx.all_styles_mut(move |s| {
        use egui::TextStyle::*;
        for (k, v) in [
            (Body, FontId::proportional(p.size)),
            (Button, FontId::proportional(p.size)),
            (Small, FontId::proportional(p.size - 2.0)),
            (Heading, FontId::new(p.size + 8.0, semibold())),
            (Monospace, FontId::monospace(p.size - 0.5)),
        ] {
            s.text_styles.insert(k, v);
        }
        let v = &mut s.visuals;
        *v = if p.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.override_text_color = None;
        v.hyperlink_color = p.accent;
        v.selection.bg_fill = alpha(p.accent, 110);
        v.selection.stroke = Stroke::new(1.0, p.text);
        v.window_fill = p.solid;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(10);
        v.panel_fill = Color32::TRANSPARENT;
        v.extreme_bg_color = if p.dark {
            Color32::from_black_alpha(60)
        } else {
            Color32::from_white_alpha(170)
        };
        v.faint_bg_color = p.card;
        v.window_shadow = egui::Shadow {
            offset: [0, 10],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(if p.dark { 110 } else { 45 }),
        };
        v.popup_shadow = egui::Shadow {
            offset: [0, 6],
            blur: 22,
            spread: 0,
            color: Color32::from_black_alpha(if p.dark { 110 } else { 45 }),
        };
        let r = CornerRadius::same(8);
        let w = &mut v.widgets;
        for x in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            x.corner_radius = r;
            x.expansion = 0.0;
            x.fg_stroke = Stroke::new(1.0, p.text);
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
        w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        let set = |x: &mut egui::style::WidgetVisuals, fill: Color32, line: Color32| {
            x.bg_fill = fill;
            x.weak_bg_fill = fill;
            x.bg_stroke = Stroke::new(1.0, line);
        };
        set(
            &mut w.inactive,
            if p.dark {
                alpha(Color32::WHITE, 22)
            } else {
                Color32::from_white_alpha(190)
            },
            p.line,
        );
        set(&mut w.hovered, p.card_hover, alpha(p.accent, 120));
        set(&mut w.active, p.accent_soft(), p.accent);
        set(&mut w.open, p.card_hover, alpha(p.accent, 120));
        v.slider_trailing_fill = true;
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size = vec2(36.0, 30.0);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.window_margin = Margin::same(18);
        s.spacing.combo_width = 150.0;
        s.spacing.slider_width = 160.0;
        s.spacing.scroll.floating = true;
        s.spacing.scroll.bar_width = 7.0;
        s.interaction.selectable_labels = false;
    });
}

// ---------------------------------------------------------------- glass

fn blob(center: Pos2, radius: f32, c: Color32) -> Shape {
    let mut m = Mesh::default();
    m.colored_vertex(center, c);
    let n = 48u32;
    for ring in 1..=6u32 {
        let t = ring as f32 / 6.0;
        let fade = (1.0 - t) * (1.0 - t) * (1.0 + 2.0 * t);
        let col = alpha(c, (c.a() as f32 * fade) as u8);
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            m.colored_vertex(center + vec2(a.cos(), a.sin()) * radius * t, col);
        }
    }
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    for ring in 0..5u32 {
        for i in 0..n {
            let (a, b) = (1 + ring * n + i, 1 + ring * n + (i + 1) % n);
            m.add_triangle(a, b, a + n);
            m.add_triangle(b, b + n, a + n);
        }
    }
    Shape::mesh(m)
}

/// Paints the window itself: a tint over the blurred desktop, a soft glow and a bright edge.
/// In a preview picture there is no desktop, so a blurred wallpaper stands in for it.
pub fn backdrop(ui: &Ui, rect: Rect, round: u8, preview: bool) {
    let p = &Pal::now();
    let painter = ui.painter();
    let c = CornerRadius::same(round);
    if preview || !p.glass {
        let (a, b, d) = if p.dark {
            (
                Color32::from_rgb(20, 26, 58),
                Color32::from_rgb(96, 60, 190),
                Color32::from_rgb(20, 132, 170),
            )
        } else {
            (
                Color32::from_rgb(176, 202, 246),
                Color32::from_rgb(206, 178, 250),
                Color32::from_rgb(160, 228, 236),
            )
        };
        painter.rect_filled(rect, c, a);
        let w = rect.width();
        painter.add(blob(
            rect.min + vec2(w * 0.12, rect.height() * 0.2),
            w * 0.5,
            alpha(b, 235),
        ));
        painter.add(blob(
            rect.min + vec2(w * 0.85, rect.height() * 0.85),
            w * 0.55,
            alpha(d, 225),
        ));
        painter.add(blob(
            rect.min + vec2(w * 0.68, 0.0),
            w * 0.3,
            alpha(
                Color32::from_rgb(224, 92, 150),
                if p.dark { 120 } else { 70 },
            ),
        ));
    }
    painter.rect_filled(rect, c, p.tint);
    let glow = painter.with_clip_rect(rect);
    glow.add(blob(
        rect.left_top() + vec2(60.0, 0.0),
        rect.width() * 0.45,
        alpha(p.accent, if p.dark { 24 } else { 18 }),
    ));
    painter.rect_stroke(
        rect.shrink(0.5),
        c,
        Stroke::new(1.0, p.edge),
        StrokeKind::Inside,
    );
}

// ---------------------------------------------------------------- small controls

pub fn icon_at(ui: &Ui, at: Pos2, ch: char, size: f32, c: Color32) {
    if ch == ic::INCOGNITO {
        return incognito(ui, at, size, c);
    }
    ui.painter()
        .text(at, Align2::CENTER_CENTER, ch, FontId::new(size, icons()), c);
}

/// The incognito mark on a 16-unit grid: hat, brim and two lenses joined by a bridge.
fn incognito(ui: &Ui, at: Pos2, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| at + vec2(x - 8.0, y - 8.0) * k;
    let line = Stroke::new(1.3 * k, c);
    let hat = vec![
        pt(3.6, 6.6),
        pt(4.9, 1.7),
        pt(6.3, 1.3),
        pt(9.7, 1.3),
        pt(11.1, 1.7),
        pt(12.4, 6.6),
    ];
    let paint = ui.painter();
    paint.add(Shape::convex_polygon(hat, c, Stroke::NONE));
    paint.line_segment([pt(0.6, 7.6), pt(15.4, 7.6)], Stroke::new(1.5 * k, c));
    for x in [4.2, 11.8] {
        paint.circle_stroke(pt(x, 12.1), 2.5 * k, line);
    }
    paint.add(Shape::line(
        vec![pt(6.7, 11.8), pt(8.0, 11.2), pt(9.3, 11.8)],
        line,
    ));
}

/// The incognito switch's name; it says when it is on, so colour isn't the only sign.
pub fn incognito_label(on: bool) -> &'static str {
    if on { "Incognito: on" } else { "Incognito" }
}

/// Explains the incognito switch under the pointer.
pub fn incognito_tip(r: Response, on: bool) -> Response {
    let p = &Pal::now();
    let about = if on {
        "Nothing you copy is being saved. Click to start saving again."
    } else {
        "Turn this on before you copy something private. Nothing you copy is saved until you turn it off; copying and pasting work as usual."
    };
    r.on_hover_ui(|ui| {
        ui.set_max_width(TIP_WIDTH);
        ui.label(
            egui::RichText::new(incognito_label(on))
                .font(bold(p, -1.0))
                .color(p.text),
        );
        ui.label(egui::RichText::new(about).font(body(p, -1.0)).color(p.dim));
    })
}

fn mark(r: &Response, label: &str) {
    let l = label.to_string();
    r.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, l.clone()));
}

pub fn icon_button(ui: &mut Ui, ch: char, tip: &str) -> Response {
    let p = &Pal::now();
    icon_button_c(ui, ch, tip, p.dim)
}

pub fn icon_button_c(ui: &mut Ui, ch: char, tip: &str, color: Color32) -> Response {
    let resp = icon_button_bare(ui, ch, tip, color);
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// How wide and tall an icon button is.
const ICON_BUTTON: f32 = 32.0;

/// An icon button without a tooltip of its own; `name` is what screen readers say.
pub fn icon_button_bare(ui: &mut Ui, ch: char, name: &str, color: Color32) -> Response {
    icon_button_sized(ui, ICON_BUTTON, ch, name, color)
}

fn icon_button_sized(ui: &mut Ui, side: f32, ch: char, name: &str, color: Color32) -> Response {
    let p = &Pal::now();
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    if hot {
        ui.painter().rect_filled(r, 8.0, p.card_hover);
    }
    icon_at(
        ui,
        r.center(),
        ch,
        15.0,
        if hot && color == p.dim { p.text } else { color },
    );
    mark(&resp, name);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// A colour to choose.
pub fn swatch(ui: &mut Ui, colour: &str, name: &str, chosen: bool) -> Response {
    let p = &Pal::now();
    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    ui.painter().circle_filled(r.center(), 10.0, hex(colour));
    if chosen || resp.has_focus() {
        let ink = if chosen { p.text } else { p.accent };
        ui.painter()
            .circle_stroke(r.center(), 13.5, Stroke::new(2.0, ink));
    }
    mark(&resp, name);
    resp.on_hover_text(name)
        .on_hover_cursor(CursorIcon::PointingHand)
}

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonLook {
    Primary,
    Secondary,
    Danger,
}

pub fn button(ui: &mut Ui, ch: Option<char>, label: &str, look: ButtonLook) -> Response {
    let p = &Pal::now();
    let enabled = ui.is_enabled();
    let font = bold(p, -1.0);
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::PLACEHOLDER);
    let iw = if ch.is_some() { 23.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + iw + 28.0, 34.0), Sense::click());
    let hot = enabled && (resp.hovered() || resp.has_focus());
    let (fill, fg, line) = match look {
        ButtonLook::Primary => (
            if hot {
                mix(p.accent, Color32::WHITE, 0.14)
            } else {
                p.accent
            },
            p.on_accent(),
            alpha(Color32::WHITE, 46),
        ),
        ButtonLook::Secondary => (if hot { p.card_hover } else { p.card }, p.text, p.line),
        ButtonLook::Danger => (
            alpha(p.danger, if hot { 60 } else { 28 }),
            p.danger,
            alpha(p.danger, 80),
        ),
    };
    let fade = if enabled { 1.0 } else { 0.45 };
    let painter = ui.painter();
    painter.rect(
        r,
        9.0,
        fill.gamma_multiply(fade),
        Stroke::new(1.0, line),
        StrokeKind::Inside,
    );
    let mut x = r.left() + 14.0;
    if let Some(ch) = ch {
        icon_at(
            ui,
            pos2(x + 7.0, r.center().y),
            ch,
            14.0,
            fg.gamma_multiply(fade),
        );
        x += iw;
    }
    ui.painter().galley(
        pos2(x, r.center().y - g.size().y / 2.0),
        g,
        fg.gamma_multiply(fade),
    );
    mark(&resp, label);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let p = &Pal::now();
    let (r, mut resp) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let (state, l) = (*on, label.to_string());
    resp.widget_info(move || {
        egui::WidgetInfo::selected(egui::Role::Switch, true, state, l.clone())
    });
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let off = if p.dark {
        alpha(Color32::WHITE, 34)
    } else {
        alpha(Color32::from_rgb(30, 40, 70), 46)
    };
    let painter = ui.painter();
    painter.rect_filled(r, 12.0, off);
    painter.rect_filled(r, 12.0, p.accent.gamma_multiply(t));
    if resp.has_focus() {
        painter.rect_stroke(
            r.expand(2.0),
            14.0,
            Stroke::new(1.5, p.accent),
            StrokeKind::Outside,
        );
    }
    let x = egui::lerp(r.left() + 12.0..=r.right() - 12.0, t);
    painter.circle_filled(
        pos2(x, r.center().y),
        8.0,
        if *on {
            p.on_accent()
        } else if p.dark {
            p.text
        } else {
            Color32::WHITE
        },
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// A row of choices where one is picked.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    let p = &Pal::now();
    let font = body(p, -1.0);
    let gs: Vec<_> = items
        .iter()
        .map(|i| {
            ui.painter()
                .layout_no_wrap(i.1.to_string(), font.clone(), Color32::PLACEHOLDER)
        })
        .collect();
    let total: f32 = gs.iter().map(|g| g.size().x + 26.0).sum::<f32>() + 6.0;
    let (r, _) = ui.allocate_exact_size(vec2(total, 34.0), Sense::hover());
    let bg = if p.dark {
        Color32::from_black_alpha(64)
    } else {
        alpha(Color32::from_rgb(30, 40, 70), 20)
    };
    ui.painter().rect_filled(r, 9.0, bg);
    let mut x = r.left() + 3.0;
    let mut changed = false;
    for (g, (v, name)) in gs.into_iter().zip(items) {
        let w = g.size().x + 26.0;
        let cell = Rect::from_min_size(pos2(x, r.top() + 3.0), vec2(w, 28.0));
        let resp = ui.interact(
            cell,
            ui.scope_id()
                .with(("seg", *name, r.left() as i32, r.top() as i32)),
            Sense::click(),
        );
        mark(&resp, name);
        let sel = *value == *v;
        if resp.clicked() && !sel {
            *value = *v;
            changed = true;
        }
        if sel {
            ui.painter().rect_filled(cell, 7.0, p.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(cell, 7.0, p.card_hover);
        }
        let fg = if sel { p.on_accent() } else { p.dim };
        ui.painter().galley(
            pos2(
                cell.center().x - g.size().x / 2.0,
                cell.center().y - g.size().y / 2.0,
            ),
            g,
            fg,
        );
        resp.on_hover_cursor(CursorIcon::PointingHand);
        x += w;
    }
    changed
}

/// A keyboard key.
pub fn keycap(ui: &mut Ui, text: &str) {
    let p = &Pal::now();
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), bold(p, -2.0), p.dim);
    let (r, _) = ui.allocate_exact_size(vec2((g.size().x + 12.0).max(22.0), 22.0), Sense::hover());
    ui.painter()
        .rect(r, 6.0, p.card, Stroke::new(1.0, p.line), StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, p.dim);
}

/// Keys as caps: `Ctrl+Shift+V` is [Ctrl] + [Shift] + [V]; alternatives, written
/// `F5 / F8`, are separate combinations joined by a weak slash.
pub fn keycaps(ui: &mut Ui, keys: &str) {
    let p = &Pal::now();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // Each key, with the sign that joins it to the one before.
        let mut parts = vec![];
        for (n, combo) in keys.split(" / ").enumerate() {
            for (i, k) in combo.split('+').enumerate() {
                let joint = match (n, i) {
                    (0, 0) => None,
                    (_, 0) => Some("/"),
                    _ => Some("+"),
                };
                parts.push((joint, k.trim()));
            }
        }
        // At the end of a settings row things are placed from the right, so the last key goes first.
        let from_right = ui.layout().prefer_right_to_left();
        if from_right {
            parts.reverse();
        }
        for (joint, k) in parts {
            if from_right {
                keycap(ui, k);
            }
            if let Some(j) = joint {
                key_joint(ui, p, j);
            }
            if !from_right {
                keycap(ui, k);
            }
        }
    });
}

/// The weak `+` or `/` between caps.
fn key_joint(ui: &mut Ui, p: &Pal, text: &str) {
    ui.label(egui::RichText::new(text).font(body(p, -2.0)).color(p.faint));
}

/// A pill that filters the list.
pub fn chip(ui: &mut Ui, label: &str, dot: Option<Color32>, on_: bool) -> Response {
    let p = &Pal::now();
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), body(p, -2.0), Color32::PLACEHOLDER);
    let dw = if dot.is_some() { 14.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + dw + 22.0, 28.0), Sense::click());
    let fill = if on_ {
        p.accent
    } else if resp.hovered() {
        p.card_hover
    } else {
        p.card
    };
    ui.painter().rect(
        r,
        14.0,
        fill,
        Stroke::new(1.0, if on_ { Color32::TRANSPARENT } else { p.line }),
        StrokeKind::Inside,
    );
    let mut x = r.left() + 11.0;
    if let Some(c) = dot {
        ui.painter()
            .circle_filled(pos2(x + 4.0, r.center().y), 4.0, c);
        x += dw;
    }
    ui.painter().galley(
        pos2(x, r.center().y - g.size().y / 2.0),
        g,
        if on_ { p.on_accent() } else { p.dim },
    );
    mark(&resp, label);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// The window's title bar, the same in every window: 40 high, a 20 px mark whose left edge
/// is 12 from the window's edge, and the name (13, semibold) 8 after the mark.
pub const TITLE_BAR: f32 = 40.0;
pub const MARK: f32 = 20.0;
pub const MARK_LEFT: f32 = 12.0;
pub const TITLE_X: f32 = MARK_LEFT + MARK + 8.0;
pub const TITLE_SIZE: f32 = 13.0;
/// A title button is this wide and as high as the bar.
const CAPTION_WIDTH: f32 = 46.0;
/// The window's corner, which the close button's hover fill follows.
const CAPTION_CORNER: u8 = 8;

/// How wide the side menu is, with names and with icons only.
pub const SIDE_WIDTH: f32 = 224.0;
pub const NARROW_SIDE_WIDTH: f32 = 64.0;
/// An entry narrower than this has no room for its name.
const NAV_NAMED_WIDTH: f32 = 80.0;
/// The middle of an entry's icon, from its left edge.
const NAV_ICON_X: f32 = 22.0;

/// How high the menu's head row is, and how large its name is (13, semibold).
const SIDE_HEAD_HEIGHT: f32 = 36.0;
const SIDE_HEAD_SIZE: f32 = 13.0;

/// The button that folds the side menu, and the menu's name beside it.
pub fn side_head(ui: &mut Ui, s: &Shared, name: &str) {
    let p = &Pal::now();
    let narrow = s.cfg().library.side_icons_only;
    let size = vec2(ui.available_width(), SIDE_HEAD_HEIGHT);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        // In line with the icons below it.
        ui.add_space(NAV_ICON_X - ICON_BUTTON / 2.0);
        let tip = if narrow {
            "Expand the menu (Ctrl+B)"
        } else {
            "Collapse the menu (Ctrl+B)"
        };
        if icon_button(ui, ic::MENU, tip).clicked() {
            s.change_cfg(|c| c.library.side_icons_only = !narrow);
        }
        if !narrow {
            ui.label(
                egui::RichText::new(name)
                    .font(FontId::new(SIDE_HEAD_SIZE, semibold()))
                    .color(p.text),
            );
        }
    });
}

/// Names an entry that shows only its icon.
pub fn nav_tip(r: Response, label: &str, count: Option<usize>) -> Response {
    if r.rect.width() >= NAV_NAMED_WIDTH {
        return r;
    }
    r.on_hover_text(match count {
        Some(n) => format!("{label} ({n})"),
        None => label.to_string(),
    })
}

/// An entry in a side list.
pub fn nav(
    ui: &mut Ui,
    ch: char,
    label: &str,
    count: Option<usize>,
    selected: bool,
    tint: Option<Color32>,
) -> Response {
    let p = &Pal::now();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    if selected {
        ui.painter().rect_filled(r, 9.0, p.accent_soft());
        let bar = Rect::from_center_size(pos2(r.left() + 1.5, r.center().y), vec2(3.0, 16.0));
        ui.painter().rect_filled(bar, 2.0, p.accent);
    } else if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 9.0, p.card_hover);
    }
    let ink = if selected { p.text } else { p.dim };
    icon_at(
        ui,
        pos2(r.left() + NAV_ICON_X, r.center().y),
        ch,
        15.0,
        tint.unwrap_or(if selected { p.accent } else { p.dim }),
    );
    mark(&resp, label);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if r.width() < NAV_NAMED_WIDTH {
        return resp;
    }
    let room = r.width() - 40.0 - if count.is_some() { 44.0 } else { 10.0 };
    let font = if selected { bold(p, 0.0) } else { body(p, 0.0) };
    one_line(
        ui,
        pos2(r.left() + 40.0, r.center().y),
        label,
        font,
        ink,
        room,
    );
    if let Some(n) = count {
        ui.painter().text(
            pos2(r.right() - 12.0, r.center().y),
            Align2::RIGHT_CENTER,
            n,
            body(p, -2.0),
            p.faint,
        );
    }
    resp
}

/// Lets an entry be dragged to another place in its list. Dropping something on this one gives
/// what was dropped, and whether it belongs after this entry rather than before it.
pub fn reorder(ui: &Ui, handle: &Response, key: &str, row: Rect) -> Option<(String, bool)> {
    let p = &Pal::now();
    if handle.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), key.to_string());
    }
    if handle.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        ui.painter()
            .rect_stroke(row, 9.0, Stroke::new(1.5, p.accent), StrokeKind::Inside);
    }
    let at = ui
        .ctx()
        .pointer_interact_pos()
        .filter(|at| row.expand2(vec2(0.0, 3.0)).contains(*at) && ui.clip_rect().contains(*at))?;
    let moving = egui::DragAndDrop::payload::<String>(ui.ctx())?;
    let after = at.y > row.center().y;
    if *moving != key {
        let y = if after {
            row.bottom() + 2.0
        } else {
            row.top() - 2.0
        };
        ui.painter()
            .hline(row.x_range(), y, Stroke::new(2.0, p.accent));
    }
    if !ui.input(|i| i.pointer.any_released()) {
        return None;
    }
    egui::DragAndDrop::clear_payload(ui.ctx());
    (*moving != key).then(|| (moving.to_string(), after))
}

/// One line of text, cut with … when it is too long; `at` is the left middle.
pub fn one_line(ui: &Ui, at: Pos2, text: &str, font: FontId, c: Color32, width: f32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    let g = ui.painter().layout_job(job);
    let s = g.size();
    ui.painter().galley(pos2(at.x, at.y - s.y / 2.0), g, c);
    s.x
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = &Pal::now();
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A settings row: words on the left, the control on the right.
pub fn row(ui: &mut Ui, title: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    if collecting(ui) {
        let found = Found {
            title: title.into(),
            about: about.into(),
            group: group_title(ui),
        };
        ui.data_mut(|d| {
            d.get_temp_mut_or_default::<Vec<Found>>(found_id())
                .push(found)
        });
        return;
    }
    let rect = if ui.stack().info.tags.contains(GROUP) {
        if ui.min_rect().height() > 0.0 {
            line_between(ui);
        }
        ui.scope(|ui| row_words(ui, title, about, add))
            .response
            .rect
    } else {
        ui.scope(|ui| card(ui, |ui| row_words(ui, title, about, add)))
            .response
            .rect
    };
    show_if_sought(ui, title, rect);
}

/// A settings row as the search sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub title: String,
    pub about: String,
    /// The name of the card it is in, if that card has one.
    pub group: String,
}

/// Marks an invisible pass that only lists the rows.
const COLLECT: &str = "settings-collect";

fn found_id() -> egui::Id {
    egui::Id::unique("settings-found")
}

fn sought_id() -> egui::Id {
    egui::Id::unique("settings-sought")
}

fn collecting(ui: &Ui) -> bool {
    ui.stack().iter().any(|f| f.info.tags.contains(COLLECT))
}

fn group_title(ui: &Ui) -> String {
    ui.stack()
        .iter()
        .find_map(|f| f.info.tags.get_downcast::<String>(GROUP).cloned())
        .unwrap_or_default()
}

/// Runs `add` without drawing it or letting it be used, and gives the rows it would show.
pub fn rows_of(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> Vec<Found> {
    ui.data_mut(|d| d.remove::<Vec<Found>>(found_id()));
    let tag = egui::UiStackInfo::default().with_tag(COLLECT);
    let mut hidden = ui.new_child(UiBuilder::new().invisible().ui_stack_info(tag));
    add(&mut hidden);
    ui.data_mut(|d| d.remove_temp::<Vec<Found>>(found_id()))
        .unwrap_or_default()
}

/// Points out the row with this title the next time it is shown.
pub fn seek(ctx: &egui::Context, title: Option<&str>) {
    ctx.data_mut(|d| {
        d.remove::<(String, bool)>(sought_id());
        if let Some(t) = title {
            d.insert_temp(sought_id(), (t.to_string(), false));
        }
    });
}

fn show_if_sought(ui: &Ui, title: &str, rect: Rect) {
    let p = &Pal::now();
    let Some((sought, shown)) = ui.data(|d| d.get_temp::<(String, bool)>(sought_id())) else {
        return;
    };
    if sought != title {
        return;
    }
    ui.painter().rect_stroke(
        rect.expand(2.0),
        12.0,
        Stroke::new(2.0, p.accent),
        StrokeKind::Inside,
    );
    if !shown {
        ui.scroll_to_rect(rect, Some(Align::Center));
        ui.data_mut(|d| d.insert_temp(sought_id(), (sought, true)));
    }
}

/// `true` when every word of `query` is somewhere in `texts`.
pub fn matches(query: &str, texts: &[&str]) -> bool {
    let all = texts.join(" ").to_lowercase();
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    !words.is_empty() && words.iter().all(|w| all.contains(w.as_str()))
}

/// Something a search found: its icon, its name and where it is.
pub fn result(ui: &mut Ui, ch: char, title: &str, place: &str) -> Response {
    let p = &Pal::now();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    ui.painter().rect(
        r,
        12.0,
        if hot { p.card_hover } else { p.card },
        Stroke::new(1.0, if resp.has_focus() { p.accent } else { p.line }),
        StrokeKind::Inside,
    );
    icon_at(ui, pos2(r.left() + 26.0, r.center().y), ch, 16.0, p.accent);
    let room = r.width() - 64.0;
    let x = r.left() + 50.0;
    one_line(
        ui,
        pos2(x, r.center().y - 9.0),
        title,
        body(p, 0.0),
        p.text,
        room,
    );
    one_line(
        ui,
        pos2(x, r.center().y + 10.0),
        place,
        body(p, -2.0),
        p.faint,
        room,
    );
    mark(&resp, title);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Marks a card whose rows share it.
const GROUP: &str = "settings-group";

/// Settings rows that belong together: one card, with a line between the rows.
pub fn group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    if !title.is_empty() {
        heading(ui, title);
    }
    let tag = || egui::UiStackInfo::default().with_tag_value(GROUP, title.to_string());
    if collecting(ui) {
        ui.scope_builder(UiBuilder::new().ui_stack_info(tag()), add);
        return;
    }
    card(ui, |ui| {
        let tag = tag();
        ui.scope_builder(UiBuilder::new().ui_stack_info(tag), add);
    });
}

/// The hairline between two rows of one card, with the card's own padding on both sides.
fn line_between(ui: &mut Ui) {
    let p = &Pal::now();
    let gap = ui.spacing().item_spacing.y;
    ui.add_space(ROW_PAD - gap);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(r.x_range(), r.center().y, Stroke::new(1.0, p.line));
    ui.add_space(ROW_PAD - gap);
}

/// Room above and below a row's words, as in a card of its own.
const ROW_PAD: f32 = 12.0;
/// What a row's words need at least: two lines (title and hint), or one.
const ROW_TWO_LINES: f32 = 32.0;
const ROW_ONE_LINE: f32 = 20.0;

/// A flat [-] [value] [+] stepper. `unit` follows the number in the box. Returns whether
/// the value changed.
pub fn stepper(
    ui: &mut Ui,
    v: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    step: u32,
    unit: &str,
    name: &str,
) -> bool {
    let p = &Pal::now();
    let mut to = *v;
    // Right to left, as in every settings row.
    for (ch, what, up) in [(ic::ADD, "Larger", true), (ic::REMOVE, "Smaller", false)] {
        let next = if up {
            (*v + step).min(*range.end())
        } else {
            v.saturating_sub(step).max(*range.start())
        };
        ui.add_enabled_ui(next != *v, |ui| {
            if icon_button_sized(ui, STEPPER_BUTTON, ch, &format!("{what} {name}"), p.dim)
                .on_hover_text(format!("{what} {name}"))
                .clicked()
            {
                to = next;
            }
        });
        if up {
            value_box(ui, p, &format!("{v} {unit}"));
        }
    }
    let changed = to != *v;
    *v = to;
    changed
}

/// A slider as every settings row has it: the value in a box on its left, then a 160 px
/// track filled with the accent up to a round 16 px thumb. `on` false dims it and takes no
/// input. Returns whether the value changed.
pub fn slider(
    ui: &mut Ui,
    v: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    log: bool,
    suffix: &str,
    on: bool,
    name: &str,
) -> bool {
    let p = &Pal::now();
    let (lo, hi) = (*range.start(), *range.end());
    let along = |x: u32| {
        if log {
            let (a, b, x) = (
                f64::from(lo.max(1)).ln(),
                f64::from(hi).ln(),
                f64::from(x.max(1)).ln(),
            );
            ((x - a) / (b - a)) as f32
        } else {
            (x - lo) as f32 / (hi - lo).max(1) as f32
        }
    };
    let value_at = |k: f32| {
        let k = f64::from(k.clamp(0.0, 1.0));
        let x = if log {
            let (a, b) = (f64::from(lo.max(1)).ln(), f64::from(hi).ln());
            (a + (b - a) * k).exp()
        } else {
            f64::from(lo) + f64::from(hi - lo) * k
        };
        (x.round() as u32).clamp(lo, hi)
    };
    // Right to left: the track first, so the value lands on its left.
    let sense = if on {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (r, resp) = ui.allocate_exact_size(vec2(SLIDER_WIDTH, VALUE_BOX.y), sense);
    let (x0, x1) = (
        r.left() + SLIDER_THUMB / 2.0,
        r.right() - SLIDER_THUMB / 2.0,
    );
    let mut to = *v;
    if on {
        if (resp.dragged() || resp.clicked())
            && let Some(at) = resp.interact_pointer_pos()
        {
            to = value_at((at.x - x0) / (x1 - x0));
        }
        if resp.has_focus() {
            let key = |k| ui.input(|i| i.key_pressed(k));
            let more = key(egui::Key::ArrowRight) || key(egui::Key::ArrowUp);
            let less = key(egui::Key::ArrowLeft) || key(egui::Key::ArrowDown);
            let step = if log {
                0.02
            } else {
                1.0 / (hi - lo).max(1) as f32
            };
            if more != less {
                let k = along(*v) + if more { step } else { -step };
                to = value_at(k);
                if to == *v {
                    to = if more {
                        (*v + 1).min(hi)
                    } else {
                        v.saturating_sub(1).max(lo)
                    };
                }
            }
        }
    }
    let changed = to != *v;
    *v = to;
    let fade = |c: Color32| if on { c } else { c.gamma_multiply(0.4) };
    let x = egui::lerp(x0..=x1, along(*v));
    let y = r.center().y;
    let painter = ui.painter().clone();
    painter.rect_filled(
        Rect::from_min_max(pos2(x0, y - 2.0), pos2(x1, y + 2.0)),
        2.0,
        fade(p.line.gamma_multiply(2.0)),
    );
    painter.rect_filled(
        Rect::from_min_max(pos2(x0, y - 2.0), pos2(x, y + 2.0)),
        2.0,
        fade(p.accent),
    );
    if on && resp.has_focus() {
        painter.circle_stroke(
            pos2(x, y),
            SLIDER_THUMB / 2.0 + 3.0,
            Stroke::new(1.5, p.accent),
        );
    }
    let thumb = if p.dark { p.text } else { Color32::WHITE };
    painter.circle_filled(pos2(x, y), SLIDER_THUMB / 2.0, fade(thumb));
    painter.circle_stroke(
        pos2(x, y),
        SLIDER_THUMB / 2.0,
        Stroke::new(2.0, fade(p.accent)),
    );
    mark(&resp, name);
    let shown = format!("{v}{suffix}");
    let g = painter.layout_no_wrap(shown.clone(), body(p, 0.0), p.text);
    let box_size = vec2(
        g.size().x.max(SLIDER_VALUE_WIDTH - 20.0) + 20.0,
        VALUE_BOX.y,
    );
    let (b, _) = ui.allocate_exact_size(box_size, Sense::hover());
    ui.painter().rect(
        b,
        6.0,
        fade(p.card),
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    let g = ui
        .painter()
        .layout_no_wrap(shown, body(p, 0.0), fade(p.text));
    ui.painter().galley(b.center() - g.size() / 2.0, g, p.text);
    changed
}

const SLIDER_WIDTH: f32 = 160.0;
const SLIDER_THUMB: f32 = 16.0;
const SLIDER_VALUE_WIDTH: f32 = 64.0;

/// The stepper's buttons are this wide and tall; its value box is `VALUE_BOX` by the same height.
const STEPPER_BUTTON: f32 = 30.0;
const VALUE_BOX: Vec2 = Vec2::new(56.0, 30.0);

/// The box that shows a stepper's or slider's value.
fn value_box(ui: &mut Ui, p: &Pal, text: &str) {
    let (r, _) = ui.allocate_exact_size(VALUE_BOX, Sense::hover());
    ui.painter()
        .rect(r, 6.0, p.card, Stroke::new(1.0, p.line), StrokeKind::Inside);
    icon_text_centered(ui, r, text, p);
}

fn icon_text_centered(ui: &Ui, r: Rect, text: &str, p: &Pal) {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), body(p, 0.0), p.text);
    ui.painter().galley(r.center() - g.size() / 2.0, g, p.text);
}

fn row_words(ui: &mut Ui, title: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    let p = &Pal::now();
    ui.horizontal(|ui| {
        let full = ui.available_width();
        let high = if about.is_empty() {
            ROW_ONE_LINE
        } else {
            ROW_TWO_LINES
        };
        let layout = if about.is_empty() {
            Layout::left_to_right(Align::Center)
        } else {
            Layout::top_down(Align::Min)
        };
        ui.allocate_ui_with_layout(vec2((full * 0.5).max(180.0), high), layout, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.set_min_height(high);
            ui.label(egui::RichText::new(title).font(body(p, 0.0)).color(p.text));
            if !about.is_empty() {
                ui.label(
                    egui::RichText::new(about)
                        .font(body(p, -2.0))
                        .color(p.faint),
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

pub fn progress(ui: &mut Ui, k: f32) {
    let p = &Pal::now();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(r, 3.0, p.card_hover);
    let fill = Rect::from_min_size(r.min, vec2(r.width() * k.clamp(0.0, 1.0), r.height()));
    ui.painter().rect_filled(fill, 3.0, p.accent);
}

/// A section label: small, semibold and weak, 20 above and 8 below.
pub fn heading(ui: &mut Ui, text: &str) {
    let p = &Pal::now();
    let gap = ui.spacing().item_spacing.y;
    ui.add_space(SECTION_ABOVE - gap);
    ui.label(egui::RichText::new(text).font(bold(p, -2.0)).color(p.dim));
    ui.add_space(SECTION_BELOW - gap);
}

const SECTION_ABOVE: f32 = 20.0;
const SECTION_BELOW: f32 = 8.0;

pub fn dim(ui: &mut Ui, text: impl Into<String>) -> Response {
    let p = &Pal::now();
    ui.label(egui::RichText::new(text).font(body(p, -2.0)).color(p.faint))
}

/// A search or name field in the same glass look.
pub fn field(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    icon: Option<char>,
    width: f32,
    id: egui::Id,
) -> Response {
    any_field(ui, text, hint, icon, width, id, false)
}

/// The same field with its letters hidden, for passwords.
pub fn password_field(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    width: f32,
    id: egui::Id,
) -> Response {
    any_field(ui, text, hint, Some(ic::LOCK), width, id, true)
}

fn any_field(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    icon: Option<char>,
    width: f32,
    id: egui::Id,
    password: bool,
) -> Response {
    let p = &Pal::now();
    let h = 36.0;
    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let focus = ui.memory(|m| m.has_focus(id));
    let bg = if p.dark {
        Color32::from_black_alpha(70)
    } else {
        Color32::from_white_alpha(200)
    };
    let line = if focus { alpha(p.accent, 190) } else { p.line };
    ui.painter().rect(
        r,
        10.0,
        bg,
        Stroke::new(if focus { 1.5 } else { 1.0 }, line),
        StrokeKind::Inside,
    );
    let mut inner = r.shrink2(vec2(12.0, 0.0));
    if let Some(c) = icon {
        icon_at(
            ui,
            pos2(r.left() + 19.0, r.center().y),
            c,
            14.0,
            if focus { p.accent } else { p.faint },
        );
        inner.min.x = r.left() + 36.0;
    }
    // The text box is only as tall as its line, so it sits in the middle.
    let line_h = ui
        .painter()
        .layout_no_wrap("Ag".into(), body(p, 0.0), p.text)
        .size()
        .y;
    inner = Rect::from_center_size(inner.center(), vec2(inner.width(), line_h));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .password(password)
            .frame(Frame::NONE)
            .background_color(Color32::TRANSPARENT)
            .margin(Margin::ZERO)
            .font(body(p, 0.0))
            .text_color(p.text)
            .hint_text(egui::RichText::new(hint).color(p.faint))
            .min_size(vec2(0.0, line_h))
            .desired_width(inner.width()),
    )
}

/// What the popup and the library show while an encrypted history is locked.
pub fn lock_screen(ui: &mut Ui, s: &Shared, r: Rect, password: &mut String) {
    let p = &Pal::now();
    let id = egui::Id::unique("unlock-password");
    let said = egui::Id::unique("unlock-problem");
    let w = 300f32.min(r.width() - 32.0);
    let c = r.center();
    icon_at(ui, c - vec2(0.0, 100.0), ic::LOCK, 40.0, p.accent);
    ui.painter().text(
        c - vec2(0.0, 56.0),
        Align2::CENTER_CENTER,
        "Clipboard is locked",
        bold(p, 2.0),
        p.text,
    );
    ui.painter().text(
        c - vec2(0.0, 30.0),
        Align2::CENTER_CENTER,
        "Type your password to see your clips. Copying still works.",
        body(p, -1.0),
        p.dim,
    );
    let place = |dy: f32, h: f32| {
        UiBuilder::new()
            .max_rect(Rect::from_center_size(c + vec2(0.0, dy), vec2(w, h)))
            .layout(Layout::top_down(Align::Center))
    };
    let field = password_field(
        &mut ui.new_child(place(14.0, 36.0)),
        password,
        "Password",
        w,
        id,
    );
    if !field.has_focus() {
        field.request_focus();
    }
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let press = button(
        &mut ui.new_child(place(62.0, 34.0)),
        None,
        "Unlock",
        ButtonLook::Primary,
    )
    .clicked();
    if (enter || press) && !password.is_empty() {
        let tried = s.unlock(password);
        password.clear();
        ui.data_mut(|d| match tried {
            Ok(()) => d.remove::<String>(said),
            Err(e) => {
                d.insert_temp(said, e);
            }
        });
    }
    if let Some(problem) = ui.data(|d| d.get_temp::<String>(said)) {
        ui.painter().text(
            c + vec2(0.0, 98.0),
            Align2::CENTER_CENTER,
            problem,
            body(p, -1.0),
            p.danger,
        );
    }
}

/// "3 min ago" for a time in seconds.
pub fn ago(t: i64) -> String {
    let d = (crate::engine::store::now() - t).max(0);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86399 => format!("{} h ago", d / 3600),
        86400..=172799 => "yesterday".into(),
        172800..=2591999 => format!("{} days ago", d / 86400),
        _ => format!("{} months ago", (d / 2592000).max(1)),
    }
}

pub fn size_text(n: i64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1048575 => format!("{:.0} KB", n as f64 / 1024.0),
        _ => format!("{:.1} MB", n as f64 / 1048576.0),
    }
}

pub fn about_clip(c: &Clip) -> String {
    let mut parts = vec![];
    if !c.app.is_empty() {
        parts.push(c.app.clone());
    }
    parts.push(ago(c.used / 1000));
    match c.kind {
        Kind::Image => parts.push(size_text(c.size)),
        Kind::Files => {}
        _ => {
            let n = c.text.chars().count();
            if n > 60 {
                parts.push(format!("{n} characters"));
            }
        }
    }
    parts.join("  ·  ")
}

/// "Quick paste" in a clip's menu: the slots with their keys. Gives the slot chosen for
/// the clip, or `Some(None)` to take it out of its slot.
pub fn quick_menu(ui: &mut Ui, c: &Clip, keys: &Shortcuts) -> Option<Option<usize>> {
    let mut to = None;
    ui.menu_button("Quick paste", |ui| {
        ui.set_min_width(170.0);
        for n in 0..QUICK_SLOTS {
            let k = keys.get(Slot::quick(n));
            let name = match k {
                "" => format!("{}  ·  no keys", n + 1),
                k => format!("{}  ·  {k}", n + 1),
            };
            if ui.selectable_label(c.slot == Some(n), name).clicked() {
                to = Some(Some(n));
                ui.close();
            }
        }
        if c.slot.is_some() && ui.button("Remove its shortcut").clicked() {
            to = Some(None);
        }
    });
    to
}

/// The coloured square in front of a clip: its picture, colour or kind.
pub fn tile(ui: &Ui, c: &Clip, r: Rect, tex: Option<&egui::TextureHandle>) {
    let p = &Pal::now();
    let painter = ui.painter();
    match (c.kind, tex) {
        (Kind::Image, Some(t)) => {
            let s = t.resolution_vec2();
            // Fill the square and cut what sticks out.
            let k = (r.width() / s.x).max(r.height() / s.y);
            let part = vec2(r.width() / (s.x * k), r.height() / (s.y * k));
            let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
            let mut sh = egui::epaint::RectShape::filled(r, CornerRadius::same(8), Color32::WHITE);
            sh = sh.with_texture(t.id(), uv);
            painter.add(sh);
        }
        (Kind::Color, _) => {
            let col = parse_color(c.text.trim())
                .map(|[r, g, b]| Color32::from_rgb(r, g, b))
                .unwrap_or(p.accent);
            painter.rect(
                r,
                8.0,
                col,
                Stroke::new(1.0, alpha(Color32::WHITE, 70)),
                StrokeKind::Inside,
            );
        }
        _ => {
            let col = match c.kind {
                Kind::Link => Color32::from_rgb(84, 190, 240),
                Kind::Files => Color32::from_rgb(240, 180, 90),
                Kind::Image => Color32::from_rgb(190, 130, 240),
                _ => p.accent,
            };
            let ink = if p.dark {
                mix(col, Color32::WHITE, 0.25)
            } else {
                mix(col, Color32::BLACK, 0.3)
            };
            painter.rect_filled(r, 8.0, alpha(col, 44));
            icon_at(
                ui,
                r.center(),
                kind_icon(c.kind),
                (r.height() * 0.42).clamp(12.0, 18.0),
                ink,
            );
        }
    }
}

// ---------------------------------------------------------------- pictures

#[derive(Default)]
pub struct Pictures {
    small: std::collections::HashMap<i64, egui::TextureHandle>,
    large: Option<(i64, egui::TextureHandle)>,
}

fn texture(ctx: &egui::Context, name: String, png: &[u8], max: u32) -> Option<egui::TextureHandle> {
    let mut img = image::load_from_memory(png).ok()?;
    if img.width() > max || img.height() > max {
        img = img.thumbnail(max, max);
    }
    let img = img.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(name, ci, egui::TextureOptions::LINEAR))
}

impl Pictures {
    pub fn small(
        &mut self,
        ctx: &egui::Context,
        s: &crate::engine::shared::Shared,
        id: i64,
    ) -> Option<&egui::TextureHandle> {
        if !self.small.contains_key(&id) {
            if self.small.len() > 300 {
                self.small.clear();
            }
            let png = s.store.lock().thumb(id)?;
            let t = texture(ctx, format!("thumb{id}"), &png, 320)?;
            self.small.insert(id, t);
        }
        self.small.get(&id)
    }

    pub fn large(
        &mut self,
        ctx: &egui::Context,
        s: &crate::engine::shared::Shared,
        id: i64,
    ) -> Option<&egui::TextureHandle> {
        if self.large.as_ref().map(|l| l.0) != Some(id) {
            let png = s.store.lock().png(id)?;
            let t = texture(ctx, format!("picture{id}"), &png, 1600)?;
            self.large = Some((id, t));
        }
        self.large.as_ref().map(|l| &l.1)
    }
}

/// Fits a picture into a space, centred, never enlarged past its own size.
pub fn fit_picture(ui: &Ui, space: Rect, t: &egui::TextureHandle) {
    let s = t.resolution_vec2();
    let k = (space.width() / s.x).min(space.height() / s.y).min(1.0);
    let r = Rect::from_center_size(space.center(), s * k);
    let sh = egui::epaint::RectShape::filled(r, CornerRadius::same(10), Color32::WHITE)
        .with_texture(t.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)));
    ui.painter().add(sh);
}

// ---------------------------------------------------------------- window frame

/// The whole title bar across the top of `rect`: mark, name and the window's own buttons.
/// `true` means close was pressed.
pub fn title_bar(ui: &mut Ui, rect: Rect, title: &str, resizable: bool) -> bool {
    let p = &Pal::now();
    let bar = Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_BAR));
    let close = caption_buttons(ui, bar, resizable);
    let mark = Rect::from_min_size(
        pos2(rect.left() + MARK_LEFT, bar.center().y - MARK / 2.0),
        Vec2::splat(MARK),
    );
    crate::ui::library::logo(ui, mark);
    ui.painter().text(
        pos2(rect.left() + TITLE_X, bar.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::new(TITLE_SIZE, semibold()),
        p.text,
    );
    close
}

/// The window's own title buttons, right-aligned in `bar`. `true` means close was pressed.
fn caption_buttons(ui: &mut Ui, bar: Rect, resizable: bool) -> bool {
    let p = &Pal::now();
    let ctx = ui.ctx().clone();
    let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let drag = ui.interact(bar, ui.scope_id().with("titlebar"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if resizable && drag.double_clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
    }
    let mut close = false;
    let mut x = bar.right();
    let mut b = |ui: &mut Ui, ch: char, name: &str| -> bool {
        x -= CAPTION_WIDTH;
        let r = Rect::from_min_size(pos2(x, bar.top()), Vec2::new(CAPTION_WIDTH, bar.height()));
        let resp = ui.interact(r, ui.scope_id().with(name), Sense::click());
        mark(&resp, name);
        let red = ch == ic::CLOSE;
        if resp.hovered() {
            let fill = if red {
                Color32::from_rgb(214, 50, 62)
            } else {
                p.card_hover
            };
            let corner = if red {
                CornerRadius {
                    ne: CAPTION_CORNER,
                    ..CornerRadius::ZERO
                }
            } else {
                CornerRadius::ZERO
            };
            ui.painter().rect_filled(r, corner, fill);
        }
        icon_at(
            ui,
            r.center(),
            ch,
            10.0,
            if red && resp.hovered() {
                Color32::WHITE
            } else {
                p.dim
            },
        );
        resp.clicked()
    };
    if b(ui, ic::CLOSE, "Close") {
        close = true;
    }
    if resizable && b(ui, if maxed { ic::RESTORE } else { ic::MAX }, "Maximise") {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
    }
    if b(ui, ic::MIN, "Minimise") {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }
    close
}

/// Lets the edges of a frameless window be dragged to resize it.
pub fn resize_edges(ui: &Ui, rect: Rect) {
    use egui::viewport::ResizeDirection as D;
    let ctx = ui.ctx();
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let Some(m) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let e = 5.0;
    let (l, r, t, b) = (
        m.x < rect.left() + e,
        m.x > rect.right() - e,
        m.y < rect.top() + e,
        m.y > rect.bottom() - e,
    );
    let (d, c) = match (l, r, t, b) {
        (true, _, true, _) => (D::NorthWest, CursorIcon::ResizeNwSe),
        (_, true, _, true) => (D::SouthEast, CursorIcon::ResizeNwSe),
        (_, true, true, _) => (D::NorthEast, CursorIcon::ResizeNeSw),
        (true, _, _, true) => (D::SouthWest, CursorIcon::ResizeNeSw),
        (true, ..) => (D::West, CursorIcon::ResizeHorizontal),
        (_, true, ..) => (D::East, CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (D::North, CursorIcon::ResizeVertical),
        (_, _, _, true) => (D::South, CursorIcon::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(c);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::store::Store;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    /// Every `body(p, d)` and `bold(p, d)` in the app, with the step `d` they ask for.
    #[test]
    fn text_sizes_use_only_the_shared_steps() {
        const STEPS: [f32; 6] = [-2.0, -1.0, 0.0, 2.0, 4.0, 8.0];
        let files = [
            include_str!("ui.rs"),
            include_str!("ui/emoji.rs"),
            include_str!("ui/library.rs"),
            include_str!("ui/popup.rs"),
            include_str!("ui/settings.rs"),
            include_str!("ui/setup.rs"),
        ];
        let mut seen = 0;
        for src in files {
            for call in ["body(p, ", "bold(p, "] {
                for part in src.split(call).skip(1) {
                    let Some((num, _)) = part.split_once(')') else {
                        continue;
                    };
                    let Ok(d) = num.parse::<f32>() else { continue };
                    seen += 1;
                    assert!(STEPS.contains(&d), "{call}{num}) is not a shared step");
                }
            }
        }
        assert!(seen > 20, "found only {seen} calls");
    }

    #[test]
    fn the_default_size_is_one_hundred_percent() {
        assert_eq!(Config::default().appearance.size, 100);
    }
    fn frame(ctx: &egui::Context, s: &Arc<Shared>, lib: &mut library::Library, events: Vec<Event>) {
        Look::set(&s.cfg(), true, true);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1120.0, 720.0));
        let input = RawInput {
            screen_rect: Some(rect),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            lib.ui(ui, s, rect);
        });
        // Nothing is drawn.
        out.textures_delta.clear();
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// Places as in the usual window: the first entry is at 103, each is 38 tall.
    fn entry(n: usize) -> Pos2 {
        pos2(100.0, 103.0 + 38.0 * n as f32)
    }

    fn library() -> (egui::Context, Arc<Shared>, library::Library) {
        let ctx = egui::Context::default();
        fonts(&ctx);
        let st = Store::memory().unwrap();
        st.fill_sample();
        let s = Shared::new(Config::default(), st, true);
        let mut lib = library::Library::default();
        for _ in 0..3 {
            frame(&ctx, &s, &mut lib, vec![]);
        }
        (ctx, s, lib)
    }

    fn keys(s: &Shared) -> Vec<String> {
        crate::engine::categories::shown_with_clips(&s.cfg().categories, &s.folders())
            .into_iter()
            .map(|c| c.key)
            .collect()
    }

    #[test]
    fn a_folder_can_be_dragged_above_a_built_in_category() {
        let (ctx, s, mut lib) = library();
        let (from, to) = (entry(7), entry(1) - vec2(0.0, 8.0));
        assert_eq!(keys(&s)[7], "folder:1");
        frame(&ctx, &s, &mut lib, vec![Event::PointerMoved(from)]);
        frame(&ctx, &s, &mut lib, vec![press(from, true)]);
        for k in 1..=5 {
            frame(
                &ctx,
                &s,
                &mut lib,
                vec![Event::PointerMoved(from + (to - from) * (k as f32 / 5.0))],
            );
        }
        frame(&ctx, &s, &mut lib, vec![press(to, false)]);
        assert_eq!(keys(&s)[..3], ["all", "folder:1", "pinned"]);
    }

    #[test]
    fn a_click_on_a_category_opens_it_and_moves_nothing() {
        let (ctx, s, mut lib) = library();
        let at = entry(6);
        frame(&ctx, &s, &mut lib, vec![Event::PointerMoved(at)]);
        frame(&ctx, &s, &mut lib, vec![press(at, true)]);
        frame(&ctx, &s, &mut lib, vec![press(at, false)]);
        assert_eq!(lib.filter(), Filter::Kind(Kind::Color));
        assert!(s.cfg().categories.order.is_empty());
    }

    fn click(ctx: &egui::Context, s: &Arc<Shared>, lib: &mut library::Library, at: Pos2) {
        frame(ctx, s, lib, vec![Event::PointerMoved(at)]);
        frame(ctx, s, lib, vec![press(at, true)]);
        frame(ctx, s, lib, vec![press(at, false)]);
        frame(ctx, s, lib, vec![]);
    }

    fn ctrl(key: egui::Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        }
    }

    #[test]
    fn the_side_menu_collapses_to_icons_that_still_work() {
        let (ctx, s, mut lib) = library();
        let menu = pos2(34.0, 64.0);
        click(&ctx, &s, &mut lib, menu);
        assert!(s.cfg().library.side_icons_only);
        // The icons stay where they were.
        click(&ctx, &s, &mut lib, pos2(34.0, entry(6).y));
        assert_eq!(lib.filter(), Filter::Kind(Kind::Color));
        click(&ctx, &s, &mut lib, menu);
        assert!(!s.cfg().library.side_icons_only);
    }

    #[test]
    fn the_keyboard_switches_both_compact_views() {
        let (ctx, s, mut lib) = library();
        let keys = vec![ctrl(egui::Key::B), ctrl(egui::Key::M)];
        frame(&ctx, &s, &mut lib, keys.clone());
        assert!(s.cfg().library.side_icons_only && s.cfg().library.compact);
        frame(&ctx, &s, &mut lib, keys);
        assert!(!s.cfg().library.side_icons_only && !s.cfg().library.compact);
    }

    #[test]
    fn ctrl_comma_opens_settings() {
        let (ctx, s, mut lib) = library();
        frame(&ctx, &s, &mut lib, vec![ctrl(egui::Key::Comma)]);
        assert!(lib.settings.is_some());
    }

    /// The words drawn by `add`, from left to right.
    fn words(add: impl Fn(&mut Ui)) -> Vec<String> {
        let ctx = egui::Context::default();
        fonts(&ctx);
        Look::set(&Config::default(), true, true);
        let mut out = ctx.run_ui(RawInput::default(), |ui| add(ui));
        out.textures_delta.clear();
        let mut found: Vec<(f32, String)> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.pos.x, t.galley.text().to_string())),
                _ => None,
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.into_iter().map(|f| f.1).collect()
    }

    #[test]
    fn keys_read_from_left_to_right_at_either_end_of_a_row() {
        let want = ["Ctrl", "+", "Shift", "+", "V", "/", "F2"];
        let keys = "Ctrl+Shift+V / F2";
        assert_eq!(words(|ui| keycaps(ui, keys)), want);
        let at_the_right = |ui: &mut Ui| {
            row(ui, "", "", |ui| keycaps(ui, keys));
        };
        let mut got = words(at_the_right);
        got.retain(|w| !w.is_empty());
        assert_eq!(got, want);
    }

    fn height(add: impl Fn(&mut Ui)) -> f32 {
        let ctx = egui::Context::default();
        fonts(&ctx);
        Look::set(&Config::default(), true, true);
        let mut h = 0.0;
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            h = ui.scope(|ui| add(ui)).response.rect.height();
        });
        out.textures_delta.clear();
        h
    }

    #[test]
    fn the_look_follows_the_settings_and_the_palette_follows_the_look() {
        let mut cfg = Config::default();
        cfg.appearance.theme = ThemeMode::Dark;
        cfg.appearance.accent = "#E8618C".into();
        let look = Look::of(&cfg, false, true);
        assert_eq!(look.accent, Color32::from_rgb(0xE8, 0x61, 0x8C));
        assert!(look.dark && look.tint.is_some());
        assert_eq!(Look::of(&cfg, false, false).tint, None);
        let pal = Pal::build(&look, BASE_TEXT);
        assert_eq!(
            (pal.accent, pal.size, pal.glass),
            (look.accent, BASE_TEXT, true)
        );
    }

    /// WCAG contrast of `fg` over `bg`.
    fn contrast(fg: Color32, bg: Color32) -> f32 {
        let lin = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let l = |c: Color32| 0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b());
        let (a, b) = (l(fg), l(bg));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The colour `top` makes when laid over the opaque `under`. Colours are premultiplied.
    fn over(top: Color32, under: Color32) -> Color32 {
        let k = 1.0 - f32::from(top.a()) / 255.0;
        let f = |t: u8, u: u8| (f32::from(t) + f32::from(u) * k).round().min(255.0) as u8;
        Color32::from_rgb(
            f(top.r(), under.r()),
            f(top.g(), under.g()),
            f(top.b(), under.b()),
        )
    }

    #[test]
    fn row_hints_and_code_read_at_four_and_a_half_to_one_on_a_card_in_both_themes() {
        use crate::engine::config::CodeColours;
        use crate::engine::syntax::Part;
        for dark in [true, false] {
            let look = Look {
                dark,
                accent: DEFAULT_ACCENT,
                tint: None,
            };
            let p = Pal::build(&look, BASE_TEXT);
            // The card lies over the window; the window is opaque in the worst case.
            let window = if dark {
                p.solid
            } else {
                Color32::from_rgb(244, 246, 251)
            };
            let card = over(p.card, window);
            let c = contrast(p.faint, card);
            assert!(c >= 4.5, "dark={dark}: hint contrast {c:.2}");
            for colours in [CodeColours::Soft, CodeColours::Bright, CodeColours::Warm] {
                for part in [Part::Name, Part::Word, Part::Text, Part::Number] {
                    let c = contrast(p.code(colours, part), card);
                    assert!(c >= 4.5, "dark={dark}: {colours:?} {part:?} {c:.2}");
                }
            }
        }
    }

    #[test]
    fn without_glass_the_window_tint_is_half_way_over_the_spots() {
        let mut cfg = Config::default();
        cfg.appearance.tint = 100;
        let size = BASE_TEXT;
        let glass = Pal::build(&Look::of(&cfg, true, true), size);
        let plain = Pal::build(&Look::of(&cfg, true, false), size);
        assert!(glass.glass && !plain.glass);
        // Solid glass is opaque-ish; the fallback ignores the slider and stays see-through.
        assert!(glass.tint.a() > plain.tint.a());
        assert!((100..255).contains(&plain.tint.a()), "{}", plain.tint.a());
    }

    #[test]
    fn every_word_of_a_search_must_be_found() {
        assert!(matches("glass see", &["See-through", "", "Glass"]));
        assert!(matches(
            "  DARK ",
            &["Theme", "Same as Windows, Light or Dark"]
        ));
        assert!(!matches("glass blue", &["See-through", "Glass"]));
        assert!(!matches("   ", &["Anything"]));
    }

    #[test]
    fn the_settings_search_finds_rows_without_changing_them() {
        use crate::ui::settings::{Page, Settings};
        let ctx = egui::Context::default();
        fonts(&ctx);
        let s = Shared::new(Config::default(), Store::memory().unwrap(), true);
        Look::set(&s.cfg(), true, true);
        let mut st = Settings::default();
        let mut hits = vec![];
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            hits = st.find(ui, &s, "see-through");
        });
        out.textures_delta.clear();
        assert_eq!(hits.len(), 1);
        let (page, f) = &hits[0];
        assert_eq!(
            (*page, f.title.as_str(), f.group.as_str()),
            (Page::Appearance, "See-through", "Glass")
        );
        assert_eq!(*s.cfg(), Config::default());
    }

    #[test]
    fn rows_in_a_group_share_one_card() {
        let rows = |ui: &mut Ui| {
            for name in ["One", "Two", "Three"] {
                row(ui, name, "", |_| {});
            }
        };
        let apart = height(rows);
        let together = height(|ui| group(ui, "", |ui| rows(ui)));
        assert!(together < apart, "{together} is not below {apart}");
    }

    #[test]
    fn hiding_the_open_category_goes_back_to_all_clips() {
        let (ctx, s, mut lib) = library();
        lib.open(Filter::Kind(Kind::Files));
        s.change_cfg(|c| crate::engine::categories::set_hidden(&mut c.categories, "files", true));
        frame(&ctx, &s, &mut lib, vec![]);
        assert_eq!(lib.filter(), Filter::All);
        assert!(!keys(&s).contains(&"files".to_string()));
    }
}
