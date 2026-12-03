//! The setup window: install, update and remove.

use crate::engine::config::{Config, Glass, ThemeMode};
use crate::install::{self, Options};
use crate::ui::{self as t, Look, Pal, ic};
use egui::{Align, Layout, Rect, RichText, Sense, Ui, UiBuilder, vec2};
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::Arc;

pub const SIZE: [f32; 2] = [520.0, 500.0];

enum Stage {
    Ask,
    Working,
    Done(Option<PathBuf>),
    Failed(String),
}

pub struct Setup {
    remove: bool,
    update: bool,
    opts: Options,
    delete_clips: bool,
    stage: Arc<Mutex<Stage>>,
    demo: bool,
    styled: Option<Pal>,
}

impl Setup {
    pub fn new(remove: bool, demo: bool) -> Setup {
        let update = !remove && !demo && install::installed();
        let opts = if update {
            install::kept_options()
        } else {
            Options {
                desktop: true,
                autostart: true,
                launch: true,
            }
        };
        Setup {
            remove,
            update,
            opts,
            delete_clips: false,
            stage: Arc::new(Mutex::new(Stage::Ask)),
            demo,
            styled: None,
        }
    }

    /// `true` when the window should close.
    pub fn ui(&mut self, ui: &mut Ui, rect: Rect) -> bool {
        let ctx = ui.ctx().clone();
        let mut cfg = Config::default();
        cfg.appearance.theme = ThemeMode::System;
        cfg.appearance.glass = Glass::Acrylic;
        let dark = ctx.system_theme().unwrap_or(egui::Theme::Dark) == egui::Theme::Dark;
        let pal = Pal::new(&cfg, dark, self.demo || crate::win::can_glass());
        if self.styled != Some(pal) {
            t::style(&ctx, &pal);
            let hw = crate::win::own_window("PasteHistory Setup");
            if !self.demo {
                crate::win::glass(hw, Glass::Acrylic, pal.dark);
            }
            self.styled = Some(pal);
        }
        let p = &pal;
        t::backdrop(ui, p, rect, if self.demo { 0 } else { 8 }, self.demo);
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 44.0));
        let mut close = t::caption_buttons(ui, p, bar.shrink2(vec2(4.0, 4.0)), false);
        let inner = rect.shrink2(vec2(40.0, 0.0));
        let inner = Rect::from_min_max(inner.min + vec2(0.0, 52.0), inner.max - vec2(0.0, 30.0));
        let mut start = false;
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(60.0, 60.0), Sense::hover());
                crate::ui::library::logo(ui, p, r.shrink(4.0));
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let head = match (self.remove, self.update) {
                        (true, _) => "Remove PasteHistory",
                        (_, true) => "Update PasteHistory",
                        _ => "Install PasteHistory",
                    };
                    ui.label(RichText::new(head).font(t::bold(p, 9.0)).color(p.text));
                    t::dim(ui, p, format!("Version {}", crate::engine::update::VERSION));
                });
            });
            ui.add_space(16.0);
            let stage = self.stage.clone();
            let stage = stage.lock();
            match &*stage {
                Stage::Ask if self.remove => {
                    t::row(
                        ui,
                        p,
                        "Delete my clips and settings too",
                        "Off: they are kept for next time",
                        |ui| {
                            t::toggle(
                                ui,
                                p,
                                &mut self.delete_clips,
                                "Delete my clips and settings too",
                            );
                        },
                    );
                }
                Stage::Ask => {
                    if !self.update {
                        t::row(
                            ui,
                            p,
                            "Start with Windows",
                            "Ready as soon as you sign in",
                            |ui| {
                                t::toggle(ui, p, &mut self.opts.autostart, "Start with Windows");
                            },
                        );
                        t::row(ui, p, "Shortcut on the desktop", "", |ui| {
                            t::toggle(ui, p, &mut self.opts.desktop, "Shortcut on the desktop");
                        });
                    }
                    t::row(ui, p, "Open PasteHistory when done", "", |ui| {
                        t::toggle(ui, p, &mut self.opts.launch, "Open PasteHistory when done");
                    });
                    ui.add_space(4.0);
                    t::dim(ui, p, "Installs for you only; no administrator needed.");
                    if self.update {
                        t::dim(ui, p, "Your clips and settings stay.");
                    }
                }
                Stage::Working => {
                    ui.add_space(50.0);
                    ui.vertical_centered(|ui| {
                        ui.add(egui::Spinner::new().size(34.0).color(p.accent));
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(if self.remove {
                                "Removing…"
                            } else {
                                "Installing…"
                            })
                            .color(p.dim),
                        );
                    });
                }
                Stage::Done(_) => message(
                    ui,
                    p,
                    ic::CHECK,
                    p.ok,
                    if self.remove {
                        "PasteHistory was removed"
                    } else {
                        "PasteHistory is ready"
                    },
                    if self.remove {
                        ""
                    } else {
                        "Press Ctrl + Shift + V in any program"
                    },
                ),
                Stage::Failed(e) => message(ui, p, ic::WARN, p.warn, "That didn't work", e),
            }
        });
        let foot = Rect::from_min_max(
            egui::pos2(rect.left() + 40.0, rect.bottom() - 66.0),
            rect.max - vec2(40.0, 26.0),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(foot)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                let stage = self.stage.lock();
                match &*stage {
                    Stage::Ask => {
                        let (name, look, ch) = match (self.remove, self.update) {
                            (true, _) => ("Remove", Look::Danger, ic::DELETE),
                            (_, true) => ("Update", Look::Primary, ic::SYNC),
                            _ => ("Install", Look::Primary, ic::DOWNLOAD),
                        };
                        start = t::button(ui, p, Some(ch), name, look).clicked();
                        close |= t::button(ui, p, None, "Cancel", Look::Quiet).clicked();
                    }
                    Stage::Working => {}
                    Stage::Done(exe) => {
                        if t::button(ui, p, None, "Finish", Look::Primary).clicked() {
                            match exe {
                                Some(e) if self.opts.launch => install::launch(e),
                                None if self.remove => install::remove_self(),
                                _ => {}
                            }
                            close = true;
                        }
                    }
                    Stage::Failed(_) => {
                        start =
                            t::button(ui, p, Some(ic::SYNC), "Try again", Look::Primary).clicked();
                        close |= t::button(ui, p, None, "Close", Look::Quiet).clicked();
                    }
                }
            },
        );
        if start && !self.demo {
            *self.stage.lock() = Stage::Working;
            let (stage, opts, remove, del) = (
                self.stage.clone(),
                self.opts.clone(),
                self.remove,
                self.delete_clips,
            );
            std::thread::spawn(move || {
                let r = if remove {
                    install::uninstall(del).map(|_| None)
                } else {
                    install::install(&opts).map(Some)
                };
                *stage.lock() = match r {
                    Ok(x) => Stage::Done(x),
                    Err(e) => Stage::Failed(e),
                };
                ctx.request_repaint();
            });
        }
        close
    }
}

fn message(ui: &mut Ui, p: &Pal, ch: char, c: egui::Color32, a: &str, b: &str) {
    ui.add_space(36.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
        ui.painter()
            .circle_filled(r.center(), 35.0, t::alpha(c, 40));
        t::icon_at(ui, r.center(), ch, 30.0, c);
        ui.add_space(10.0);
        ui.label(RichText::new(a).font(t::bold(p, 4.0)).color(p.text));
        if !b.is_empty() {
            ui.label(RichText::new(b).color(p.dim));
        }
    });
}
