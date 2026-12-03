//! `--bench file`: measures loading and searching with invented clips.

use crate::engine::config::Config;
use crate::engine::listing::{Filter, Listing};
use crate::engine::shared::Shared;
use crate::engine::store::{Content, Store};
use std::fmt::Write;
use std::path::Path;
use std::time::Instant;

const CLIPS: usize = 20_000;
const RUNS: usize = 20;
const SEARCHES: [&str; 5] = [
    "r",
    "report",
    "report thursday",
    "nothing like this",
    "9999",
];

pub fn run(out: &Path) -> Result<(), String> {
    let store = Store::memory().map_err(|e| e.to_string())?;
    store
        .transaction(|s| {
            for i in 0..CLIPS {
                let text = format!(
                    "Clip {i}: the quarterly report is ready, please comment before Thursday. {}",
                    "More words. ".repeat(i % 40)
                );
                s.add(
                    &Content {
                        text,
                        ..Default::default()
                    },
                    "Bench",
                )?;
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    let mut text = format!(
        "PasteHistory {}, {CLIPS} clips, best and worst of {RUNS}\n",
        env!("CARGO_PKG_VERSION")
    );
    let s = Shared::new(Config::default(), store, true);
    line(&mut text, "load", || s.reload());
    let mut list = Listing::default();
    for q in SEARCHES {
        line(&mut text, &format!("search \"{q}\""), || {
            // Another search in between, so nothing is answered from memory.
            list.update(&s, "", Filter::Pinned, true);
            list.update(&s, q, Filter::All, true);
        });
    }
    std::fs::write(out, text).map_err(|e| e.to_string())
}

fn line(text: &mut String, name: &str, mut f: impl FnMut()) {
    let mut ms: Vec<f64> = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    let _ = writeln!(text, "{name}: {:.2} ms to {:.2} ms", ms[0], ms[RUNS - 1]);
}
