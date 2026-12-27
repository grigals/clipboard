//! Clipboard, a clipboard manager for Windows: the options, the windows and the main loop.

#![windows_subsystem = "windows"]

mod bench;
mod crash;
mod emoji_art;
#[macro_use]
mod engine;
#[cfg(feature = "installer")]
mod install;
mod ocr;
mod snip;
mod ui;
mod win;

use egui::{Rect, ViewportBuilder, ViewportId, vec2};
use engine::config::{self, Config, Glass, ThemeMode};
use engine::settings_file::SettingsFile;
use engine::shared::{Goto, Shared};
use engine::{store, update};
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Instant;
#[cfg(feature = "installer")]
use ui::setup;
use ui::{Look, Pal, library, popup, settings, traymenu};

fn popup_id() -> ViewportId {
    ViewportId::from_hash_of("pastehistory-popup")
}

fn menu_id() -> ViewportId {
    ViewportId::from_hash_of("pastehistory-menu")
}

#[derive(Default)]
struct Args {
    shot: Option<PathBuf>,
    view: String,
    page: String,
    light: bool,
    compact: bool,
    narrow: bool,
    incognito: bool,
    /// Pixels per point of the picture; 0 keeps the screen's own.
    scale: f32,
    /// What is typed into the popup's search in the picture.
    typed: String,
    /// A question to show in the picture: folder, delete-folder, clear or delete.
    dialog: String,
    /// Where to write the measurements.
    bench: Option<PathBuf>,
    /// Where the pointer rests in the picture, to show a tooltip.
    hover: Option<egui::Pos2>,
    hidden: bool,
    /// Invented clips in memory without taking a picture: for the CPU and memory probe.
    demo: bool,
    install: bool,
    uninstall: bool,
    silent: bool,
    /// Only the screen snip, for checking it.
    snip: bool,
}

fn args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--screenshot" => a.shot = it.next().map(PathBuf::from),
            // With --screenshot: which window to draw (library, popup, settings, setup, menu).
            "--view" => a.view = it.next().unwrap_or_default(),
            "--page" => a.page = it.next().unwrap_or_default(),
            "--dialog" => a.dialog = it.next().unwrap_or_default(),
            "--bench" => a.bench = it.next().map(PathBuf::from),
            "--compact" => a.compact = true,
            "--narrow" => a.narrow = true,
            "--light" => a.light = true,
            "--incognito" => a.incognito = true,
            "--scale" => {
                a.scale = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0.0f32)
                    .clamp(0.0, 3.0)
            }
            "--type" => a.typed = it.next().unwrap_or_default(),
            "--hover" => {
                a.hover = it.next().and_then(|v| {
                    v.split_once(',')
                        .and_then(|(x, y)| Some(egui::pos2(x.parse().ok()?, y.parse().ok()?)))
                })
            }
            "--hidden" => a.hidden = true,
            "--demo" => a.demo = true,
            "--install" => a.install = true,
            "--uninstall" => a.uninstall = true,
            "--silent" => a.silent = true,
            "--snip" => a.snip = true,
            _ => {}
        }
    }
    // The same program named "…Setup….exe" is the installer.
    #[cfg(feature = "installer")]
    let name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    #[cfg(feature = "installer")]
    if name.contains("setup") && a.shot.is_none() {
        a.install = !a.uninstall;
    }
    a
}

fn main() {
    win::safe_loading();
    let a = args();
    if a.snip {
        return snip::alone();
    }
    if let Some(out) = &a.bench {
        std::process::exit(if bench::run(out).is_ok() { 0 } else { 2 });
    }
    // A picture or the demo never touches the installed copy or a running one.
    if a.shot.is_none() && !a.demo {
        crash::watch();
        #[cfg(feature = "installer")]
        if a.silent && (a.install || a.uninstall) {
            return quiet_setup(a.install);
        }
        if !(a.install || a.uninstall) && !win::only_one() {
            return;
        }
    }
    if let Err(e) = run(a) {
        let _ = std::fs::create_dir_all(config::data_dir());
        let _ = std::fs::write(config::data_dir().join("error.txt"), e.to_string());
    }
}

#[cfg(feature = "installer")]
fn quiet_setup(install: bool) {
    if install {
        if let Ok(exe) = install::install(&install::kept_options()) {
            install::launch(&exe);
        }
    } else if install::uninstall(false).is_ok() {
        install::remove_self();
    }
}

fn icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .map(|i| i.to_rgba8())
        .unwrap_or_default();
    egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    }
}

fn run(a: Args) -> eframe::Result {
    let demo = a.shot.is_some() || a.demo;
    let setup = cfg!(feature = "installer") && (a.install || a.uninstall || a.view == "setup");
    let size = match a.view.as_str() {
        #[cfg(feature = "installer")]
        _ if setup => setup::SIZE,
        "popup" => [760.0, 520.0],
        "menu" => [traymenu::WIDTH, traymenu::HEIGHT],
        _ => [1120.0, 720.0],
    };
    let scale = if demo && a.scale > 0.0 { a.scale } else { 1.0 };
    let size = [size[0] * scale, size[1] * scale];
    let mut vb = ViewportBuilder::default()
        .with_title(if setup {
            "Clipboard Setup"
        } else {
            "Clipboard"
        })
        .with_inner_size(size)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(!setup)
        .with_icon(icon());
    if !setup && !demo {
        vb = vb.with_min_inner_size([820.0, 520.0]);
    }
    // Starting in the tray must not take the focus from what the person is doing.
    if !demo
        && !setup
        && (a.hidden
            || SettingsFile::new(config::config_path())
                .load()
                .is_ok_and(|c| c.general.start_hidden))
    {
        vb = vb.with_active(false);
    }
    if demo {
        vb = vb
            .with_active(false)
            .with_window_level(egui::WindowLevel::AlwaysOnBottom);
    }
    let options = eframe::NativeOptions {
        viewport: vb,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Clipboard",
        options,
        Box::new(move |cc| {
            ui::fonts(&cc.egui_ctx);
            cc.egui_ctx.set_zoom_factor(scale);
            // The Size setting is the only way to zoom, so egui's own Ctrl+/- must not fight it.
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            cc.egui_ctx
                .data_mut(|d| d.insert_temp(ui::demo_zoom_id(), scale));
            #[cfg(feature = "installer")]
            if setup {
                return Ok(Box::new(SetupApp {
                    setup: setup::Setup::new(a.uninstall, demo),
                    shot: a.shot.map(Shot::new),
                }));
            }
            Ok(Box::new(App::new(cc, a)?))
        }),
    )
}

// ---------------------------------------------------------------- picture for checks

struct Shot {
    path: PathBuf,
    frame: u32,
    asked: bool,
    begun: Instant,
}

impl Shot {
    fn new(path: PathBuf) -> Shot {
        Shot {
            path,
            frame: 0,
            asked: false,
            begun: Instant::now(),
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        ctx.request_repaint();
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        if self.frame >= 120 && !self.asked {
            self.asked = true;
            let path = self.path.clone();
            ctx.request_screenshot(move |img| {
                // The window is see-through; a picture needs every pixel solid.
                let rgb: Vec<u8> = img
                    .pixels()
                    .iter()
                    .flat_map(|c| [c.r(), c.g(), c.b()])
                    .collect();
                if let Some(d) = path.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let ok = image::save_buffer(
                    &path,
                    &rgb,
                    img.width() as u32,
                    img.height() as u32,
                    image::ExtendedColorType::Rgb8,
                )
                .is_ok();
                std::process::exit(if ok { 0 } else { 2 });
            });
        }
        if self.begun.elapsed().as_secs() > 60 {
            std::process::exit(3);
        }
    }
}

#[cfg(feature = "installer")]
struct SetupApp {
    setup: setup::Setup,
    shot: Option<Shot>,
}

#[cfg(feature = "installer")]
impl eframe::App for SetupApp {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let rect = ui.ctx().content_rect();
        if self.setup.ui(ui, rect) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if let Some(s) = &mut self.shot {
            s.tick(ui.ctx());
        }
    }
}

// ---------------------------------------------------------------- the program

struct App {
    s: Arc<Shared>,
    lib: library::Library,
    popup: Arc<Mutex<popup::Popup>>,
    menu: Arc<Mutex<traymenu::Menu>>,
    pal: Option<Pal>,
    styled: (u64, isize, isize, isize),
    frames: u32,
    start_hidden: bool,
    shot: Option<Shot>,
    view: String,
    hover: Option<egui::Pos2>,
}

fn system_dark(ctx: &egui::Context) -> bool {
    ctx.system_theme().unwrap_or(egui::Theme::Dark) == egui::Theme::Dark
}

/// Makes the settings' look the one every widget draws with, and returns its palette.
fn palette(ctx: &egui::Context, s: &Shared) -> Pal {
    let cfg = s.cfg();
    Look::set(&cfg, system_dark(ctx), s.demo || win::can_glass());
    ui::apply_size(ctx, cfg.appearance.size);
    Pal::now()
}

/// Ctrl+wheel (or a pinch) steps the Size setting, as the Size row's buttons do.
fn wheel_size(ctx: &egui::Context, s: &Shared) {
    let zoom = ctx.input(|i| i.zoom_delta());
    if (zoom - 1.0).abs() < 0.001 {
        return;
    }
    let now = s.cfg().appearance.size;
    let next = if zoom > 1.0 {
        now + config::SIZE_STEP
    } else {
        now.saturating_sub(config::SIZE_STEP)
    };
    let next = config::snap_size(next);
    if next != now {
        s.change_cfg(|c| c.appearance.size = next);
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, a: Args) -> engine::sql::Result<App> {
        let demo = a.shot.is_some() || a.demo;
        let cfg = if demo {
            let mut c = Config::default();
            c.privacy.incognito = a.incognito;
            c.library.compact = a.compact;
            c.library.side_icons_only = a.narrow;
            c.appearance.theme = if a.light {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            };
            c
        } else {
            Config::default()
        };
        let mut store_problem = None;
        let store = if demo {
            let st = store::Store::memory()?;
            st.fill_sample();
            st
        } else {
            match store::Store::open(&config::data_dir().join("clips.db")) {
                Ok(st) => st,
                Err(e) => {
                    store_problem = Some(e.to_string());
                    store::Store::memory()?
                }
            }
        };
        let s = Shared::new(cfg, store, demo);
        if !demo {
            s.load_settings();
        }
        let start_hidden = !demo && (a.hidden || s.cfg().general.start_hidden);
        let ctx = cc.egui_ctx.clone();
        s.on_change(move || {
            ctx.request_repaint_of(ViewportId::ROOT);
            if !demo {
                ctx.request_repaint_of(popup_id());
                ctx.request_repaint_of(menu_id());
            }
        });
        let mut lib = library::Library::default();
        if demo {
            match a.view.as_str() {
                "settings" => {
                    let page = settings::Page::named(&a.page).unwrap_or(settings::Page::General);
                    lib.settings = Some(if a.typed.is_empty() {
                        settings::Settings::at(page)
                    } else {
                        settings::Settings::searching(&a.typed)
                    });
                }
                _ => {
                    if let Some(c) = s
                        .clips()
                        .iter()
                        .find(|c| c.kind.name().eq_ignore_ascii_case(&a.page))
                    {
                        lib.go(Goto::Clip(c.id));
                    }
                }
            }
            lib.show_dialog(&s, &a.dialog);
            if a.dialog == "update" {
                update::show_demo(&s);
            }
        } else {
            let main = win::own_window("Clipboard");
            s.main_hwnd.store(main, SeqCst);
            if start_hidden {
                win::cloak(main, true);
            }
            s.trim();
            win::start(s.clone());
            s.unlock_remembered();
            s.watch_config();
            update::watch(&s);
            if let Some(e) = store_problem {
                s.toast(format!(
                    "Your clips couldn't be opened, so this session isn't saved: {e}"
                ));
            }
        }
        Ok(App {
            s,
            lib,
            popup: Arc::new(Mutex::new(popup::Popup::searching(if demo {
                a.typed
            } else {
                String::new()
            }))),
            menu: Default::default(),
            pal: None,
            styled: (0, 0, 0, 0),
            frames: 0,
            start_hidden,
            shot: a.shot.map(Shot::new),
            view: a.view,
            hover: a.hover,
        })
    }

    /// Follows the settings: colours, text size and the glass of every window.
    fn restyle(&mut self, ctx: &egui::Context) {
        let s = &self.s;
        if !s.demo {
            for (slot, title) in [
                (&s.main_hwnd, "Clipboard"),
                (&s.popup_hwnd, win::POPUP_TITLE),
                (&s.menu_hwnd, win::MENU_TITLE),
            ] {
                if slot.load(SeqCst) == 0 {
                    slot.store(win::own_window(title), SeqCst);
                }
            }
        }
        let pal = palette(ctx, s);
        wheel_size(ctx, s);
        let key = (
            s.cfg_rev.load(SeqCst),
            s.main_hwnd.load(SeqCst),
            s.popup_hwnd.load(SeqCst),
            s.menu_hwnd.load(SeqCst),
        );
        if self.pal != Some(pal) || key != self.styled {
            if self.pal != Some(pal) {
                ui::style(ctx);
            }
            if !s.demo {
                let g = s.cfg().appearance.glass;
                win::glass(key.1, g, pal.dark);
                // Popups look best with acrylic; Mica alone would hide what is behind them.
                let small = if g == Glass::Off {
                    Glass::Off
                } else {
                    Glass::Acrylic
                };
                win::glass(key.2, small, pal.dark);
                win::glass(key.3, small, pal.dark);
            }
            self.pal = Some(pal);
            self.styled = key;
        }
    }

    /// The popup and the tray menu exist all the time, hidden, so they open at once.
    fn windows(&self, ctx: &egui::Context) {
        let small = |title: &str, size: [f32; 2]| {
            ViewportBuilder::default()
                .with_title(title)
                .with_inner_size(size)
                .with_decorations(false)
                .with_transparent(true)
                .with_resizable(false)
                .with_taskbar(false)
                .with_active(false)
                .with_visible(false)
                .with_window_level(egui::WindowLevel::AlwaysOnTop)
        };
        let (s, st) = (self.s.clone(), self.popup.clone());
        ctx.show_viewport_deferred(
            popup_id(),
            small(win::POPUP_TITLE, [760.0, 520.0]),
            move |ui, _| {
                let rect = ui.ctx().content_rect();
                if ui.input(|i| i.viewport().close_requested()) {
                    win::hide_popup(&s, true);
                }
                palette(ui.ctx(), &s);
                ui::backdrop(ui, rect, 8, false);
                st.lock().ui(ui, &s, rect);
            },
        );
        let (s, st) = (self.s.clone(), self.menu.clone());
        ctx.show_viewport_deferred(
            menu_id(),
            small(win::MENU_TITLE, [traymenu::WIDTH, traymenu::HEIGHT]),
            move |ui, _| {
                let rect = ui.ctx().content_rect();
                palette(ui.ctx(), &s);
                ui::backdrop(ui, rect, 8, false);
                st.lock().ui(ui, &s, rect);
            },
        );
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // Pictures must not depend on where the real pointer is.
        if self.s.demo {
            raw.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::PointerMoved(_)
                        | egui::Event::PointerGone
                        | egui::Event::PointerButton { .. }
                )
            });
            // Tooltips wait for the pointer to rest, so it stops moving early.
            if let Some(at) = self.hover.filter(|_| self.frames < 20) {
                raw.events.push(egui::Event::PointerMoved(at));
                ctx.request_repaint();
            }
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.restyle(&ctx);
        let rect: Rect = ctx.content_rect();
        self.frames += 1;
        if !self.s.demo {
            self.windows(&ctx);
            win::tidy(self.s.main_hwnd.load(SeqCst));
            if self.frames < 6 {
                ctx.request_repaint();
            }
            if self.frames == 4 && self.start_hidden {
                win::hide_main(&self.s);
                win::cloak(self.s.main_hwnd.load(SeqCst), false);
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.close();
            }
            if let Some(g) = self.s.goto.lock().take() {
                self.lib.go(g);
            }
        }
        let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ui::backdrop(
            ui,
            rect,
            if maxed || self.s.demo { 0 } else { 8 },
            self.s.demo,
        );
        match self.view.as_str() {
            "popup" => self.popup.lock().ui(ui, &self.s, rect),
            "menu" => self.menu.lock().ui(ui, &self.s, rect),
            _ => {
                let area = if maxed {
                    rect
                } else {
                    rect.shrink2(vec2(1.0, 1.0))
                };
                if self.lib.ui(ui, &self.s, area) {
                    self.close();
                }
                ui::resize_edges(ui, rect);
            }
        }
        if let Some(s) = &mut self.shot {
            s.tick(&ctx);
        }
    }
}

impl App {
    fn close(&self) {
        if self.s.demo {
            return;
        }
        if self.s.cfg().general.close_to_tray {
            win::hide_main(&self.s);
        } else {
            win::quit(&self.s);
        }
    }
}
