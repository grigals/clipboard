//! Drawing release notes: headings, bullets, bold words and code.

use crate::engine::release_notes::{self, Ink, Kind, Line};
use crate::ui::{self as t, Pal};
use egui::text::{LayoutJob, TextFormat};
use egui::{FontId, RichText, Ui};

const LINE_GAP: f32 = 4.0;
/// Between a bullet and its words, which stay lined up when they wrap.
const BULLET_GAP: f32 = 8.0;

pub fn show(ui: &mut Ui, notes: &str) {
    let p = &Pal::now();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = LINE_GAP;
        for (i, line) in release_notes::lines(notes).iter().enumerate() {
            match line.kind {
                Kind::Heading => {
                    if i > 0 {
                        ui.add_space(LINE_GAP);
                    }
                    ui.label(job(p, line));
                }
                Kind::Text => {
                    ui.label(job(p, line));
                }
                Kind::Bullet => {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = BULLET_GAP;
                        ui.label(RichText::new("•").font(t::body(p, -1.0)).color(p.faint));
                        ui.add(egui::Label::new(job(p, line)).wrap());
                    });
                }
            }
        }
    });
}

fn job(p: &Pal, line: &Line) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (ink, words) in &line.parts {
        let format = match ink {
            _ if line.kind == Kind::Heading => TextFormat::simple(t::bold(p, -1.0), p.text),
            Ink::Plain => TextFormat::simple(t::body(p, -1.0), p.dim),
            Ink::Bold => TextFormat::simple(t::bold(p, -1.0), p.text),
            Ink::Code => TextFormat::simple(FontId::monospace(p.size - 1.0), p.text),
        };
        job.append(words, 0.0, format);
    }
    job
}
