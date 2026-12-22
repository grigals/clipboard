//! Showing JSON, XML and code in colours.

use crate::engine::config::CodeColours;
use crate::engine::syntax::{self, Part, Span};
use crate::ui::Pal;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId};

/// The parts of one text, worked out once and kept while it is shown.
#[derive(Default)]
pub struct Coloured {
    whole: String,
    shown: String,
    spans: Option<Vec<Span>>,
}

impl Coloured {
    /// `shown` in colours, ready to be laid out at `width`; `None` for ordinary words.
    /// `whole` is the clip's full text, which tells what `shown`, a part of it, is.
    pub fn job(
        &mut self,
        p: &Pal,
        colours: CodeColours,
        whole: &str,
        shown: &str,
        width: f32,
    ) -> Option<LayoutJob> {
        if colours == CodeColours::Off {
            return None;
        }
        if self.shown != shown || self.whole != whole {
            self.shown = shown.into();
            self.whole = whole.into();
            self.spans = syntax::detect(whole).map(|lang| syntax::parts(shown, lang));
        }
        let mut job = LayoutJob::default();
        for (r, part) in self.spans.as_ref()? {
            let ink = p.code(colours, *part);
            job.append(&shown[r.clone()], 0.0, format(p, ink));
        }
        job.wrap.max_width = width;
        Some(job)
    }
}

fn format(p: &Pal, ink: Color32) -> TextFormat {
    TextFormat::simple(FontId::monospace(p.size - 1.0), ink)
}

impl Pal {
    /// The ink for one part of code, readable on a card in both themes.
    pub fn code(&self, colours: CodeColours, part: Part) -> Color32 {
        let [name, word, text, number] = match (colours, self.dark) {
            (CodeColours::Off, _) => return self.text,
            (CodeColours::Soft, true) => [0x8FB8F0, 0xC3A6F0, 0xA3CFA0, 0xE8B889],
            (CodeColours::Soft, false) => [0x2F5F9E, 0x6B45A8, 0x2F6B35, 0x8A4B12],
            (CodeColours::Bright, true) => [0x4FC1FF, 0xFF7AC6, 0x5BE08A, 0xFFB454],
            (CodeColours::Bright, false) => [0x0050B8, 0xB0007A, 0x006B2E, 0xA33A00],
            (CodeColours::Warm, true) => [0xF0C987, 0xF29E74, 0xC9D08A, 0xE89AA8],
            (CodeColours::Warm, false) => [0x7A5200, 0xA03A12, 0x55620A, 0x9C2747],
        };
        let ink = |c: u32| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
        match part {
            Part::Name => ink(name),
            Part::Word => ink(word),
            Part::Text => ink(text),
            Part::Number => ink(number),
            Part::Comment => self.faint,
            Part::Sign => self.dim,
            Part::Plain => self.text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::config::Config;
    use crate::ui::Look;

    #[test]
    fn a_cut_off_text_is_coloured_as_what_the_whole_is() {
        Look::set(&Config::default(), true, true);
        let p = &Pal::now();
        let whole = r#"{"a": 1, "b": 2}"#;
        let mut c = Coloured::default();
        let job = c.job(p, CodeColours::Soft, whole, &whole[..7], 100.0);
        let job = job.expect("JSON");
        assert_eq!(job.text, whole[..7]);
        assert!(job.sections.len() > 2);
        assert!(c.job(p, CodeColours::Off, whole, whole, 100.0).is_none());
        let words = "Just some words";
        assert!(c.job(p, CodeColours::Soft, words, words, 100.0).is_none());
    }
}
