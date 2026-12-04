//! Which clips a list shows: filter and search, worked out again only when something changed.

use crate::engine::shared::Shared;
use crate::engine::store::{Clip, Kind};
use memchr::memmem::Finder;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Pinned,
    Kind(Kind),
    Folder(i64),
    /// The popup's emoji list, which holds no clips.
    Emoji,
}

impl Filter {
    pub fn keeps(self, c: &Clip) -> bool {
        match self {
            Filter::All => true,
            Filter::Pinned => c.pinned,
            Filter::Kind(k) => c.kind == k,
            Filter::Folder(f) => c.folder == Some(f),
            Filter::Emoji => false,
        }
    }
}

/// The words of a clip, for `matches`.
pub fn searchable(c: &Clip) -> String {
    format!("{}\n{}\n{}\n{}", c.title, c.text, c.app, c.kind.name()).to_lowercase()
}

/// Every word must appear somewhere in the clip.
fn matches(text: &str, words: &[Finder<'_>]) -> bool {
    words.iter().all(|w| w.find(text.as_bytes()).is_some())
}

fn words(q: &str) -> Vec<String> {
    q.to_lowercase()
        .split_whitespace()
        .map(String::from)
        .collect()
}

pub struct Listing {
    key: (u64, String, Filter, bool),
    all: Arc<Vec<Clip>>,
    idx: Arc<Vec<usize>>,
}

impl Default for Listing {
    fn default() -> Self {
        Listing {
            key: (0, String::new(), Filter::All, false),
            all: Default::default(),
            idx: Default::default(),
        }
    }
}

impl Listing {
    pub fn update(&mut self, s: &Shared, q: &str, f: Filter, pinned_first: bool) {
        let rev = s.rev.load(SeqCst);
        if self.key.0 == rev && self.key.1 == q && self.key.2 == f && self.key.3 == pinned_first {
            return;
        }
        self.all = s.clips();
        let ws = words(q);
        let mut idx: Vec<usize> = (0..self.all.len())
            .filter(|&i| f.keeps(&self.all[i]))
            .collect();
        if !ws.is_empty() {
            let texts = s.searchable(&self.all);
            let finders: Vec<Finder<'_>> = ws.iter().map(|w| Finder::new(w.as_bytes())).collect();
            idx.retain(|&i| matches(&texts[i], &finders));
        }
        if pinned_first {
            idx.sort_by_key(|&i| !self.all[i].pinned);
        }
        self.idx = Arc::new(idx);
        self.key = (rev, q.to_string(), f, pinned_first);
    }
    pub fn len(&self) -> usize {
        self.idx.len()
    }
    pub fn get(&self, i: usize) -> Option<&Clip> {
        self.idx.get(i).and_then(|&k| self.all.get(k))
    }
    pub fn position(&self, id: i64) -> Option<usize> {
        self.idx.iter().position(|&k| self.all[k].id == id)
    }
    pub fn all(&self) -> &[Clip] {
        &self.all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{config::Config, store::Store};

    #[test]
    fn lists_follow_the_filter_and_the_search() {
        let st = Store::memory().unwrap();
        st.fill_sample();
        let s = Shared::new(Config::default(), st, true);
        let mut l = Listing::default();
        l.update(&s, "", Filter::All, false);
        assert_eq!(l.len(), 12);
        l.update(&s, "", Filter::All, true);
        assert!(l.get(0).unwrap().pinned && l.get(1).unwrap().pinned && !l.get(2).unwrap().pinned);
        l.update(&s, "REPORT thursday", Filter::All, true);
        assert_eq!(l.len(), 1);
        l.update(&s, "", Filter::Kind(Kind::Color), true);
        assert_eq!(l.len(), 2);
        let f = s.folders()[0].id;
        l.update(&s, "", Filter::Folder(f), true);
        assert_eq!(l.len(), 1);
    }
}
