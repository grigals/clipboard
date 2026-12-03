//! The little glass menu of the tray icon.

use crate::engine::shared::{Goto, Shared};
use crate::ui::{self as t, Pal, ic};
use crate::win;
use egui::{Rect, Ui, UiBuilder, vec2};
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;

pub const WIDTH: f32 = 250.0;
pub const HEIGHT: f32 = 296.0;

pub struct Menu {
    opened: u64,
    had_focus: bool,
}
impl Default for Menu {
    fn default() -> Self {
        Menu {
            opened: 0,
            had_focus: false,
        }
    }
}

impl Menu {
    pub fn ui(&mut self, ui: &mut Ui, s: &Arc<Shared>, p: &Pal, rect: Rect) {
        let ctx = ui.ctx().clone();
        let opened = s.menu_gen.load(SeqCst);
        if opened != self.opened {
            self.opened = opened;
            self.had_focus = false;
        }
        if !s.demo && s.menu_open.load(SeqCst) {
            ctx.request_repaint_after_secs(0.15);
            match win::in_front(s.menu_hwnd.load(SeqCst)) {
                Some(true) => self.had_focus = true,
                Some(false) if self.had_focus => {
                    win::hide_menu(s);
                    return;
                }
                _ => {}
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                win::hide_menu(s);
                return;
            }
        }
        let incognito = s.cfg().privacy.incognito;
        ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(10.0)), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            let mut go: Option<Box<dyn FnOnce()>> = None;
            let k = s.cfg().shortcuts.popup.clone();
            if t::nav(
                ui,
                p,
                ic::PASTE,
                &format!("Paste popup   {k}"),
                None,
                false,
                None,
            )
            .clicked()
            {
                let s = s.clone();
                go = Some(Box::new(move || win::show_popup(&s)));
            }
            if t::nav(ui, p, ic::HISTORY, "Library", None, false, None).clicked() {
                let s = s.clone();
                go = Some(Box::new(move || win::show_main(&s, Goto::Library)));
            }
            if t::nav(ui, p, ic::SNIP, "Screen snip", None, false, None).clicked() {
                go = Some(Box::new(win::snip));
            }
            ui.add_space(4.0);
            let row = t::nav(
                ui,
                p,
                ic::INCOGNITO,
                t::incognito_label(incognito),
                None,
                false,
                incognito.then_some(p.warn),
            );
            if t::incognito_tip(row, p, incognito).clicked() {
                let s = s.clone();
                go = Some(Box::new(move || {
                    s.change_cfg(|c| c.privacy.incognito = !incognito)
                }));
            }
            if t::nav(ui, p, ic::SETTINGS, "Settings", None, false, None).clicked() {
                let s = s.clone();
                go = Some(Box::new(move || win::show_main(&s, Goto::Settings)));
            }
            if t::nav(ui, p, ic::SYNC, "Check for updates", None, false, None).clicked() {
                let s = s.clone();
                go = Some(Box::new(move || {
                    win::show_main(&s, Goto::Updates);
                    crate::engine::update::check(&s, true);
                }));
            }
            ui.add_space(4.0);
            if t::nav(ui, p, ic::POWER, "Quit PasteHistory", None, false, None).clicked() {
                let s = s.clone();
                go = Some(Box::new(move || win::quit(&s)));
            }
            if let Some(f) = go {
                if !s.demo {
                    win::hide_menu(s);
                    f();
                }
            }
        });
    }
}
