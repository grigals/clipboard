//! The categories beside the clips: which ones are shown, and in what order.

use super::config::Categories;
use super::listing::Filter;
use super::store::{Folder, Kind};

/// "All clips" always stays, so there is a way to reach every clip.
pub const ALL: &str = "all";

/// Only the popup has the emoji list; the library leaves it out.
pub const EMOJI: &str = "emoji";

const BUILT_IN: [(&str, &str, Filter); 8] = [
    (ALL, "All clips", Filter::All),
    ("pinned", "Pinned", Filter::Pinned),
    ("text", "Text", Filter::Kind(Kind::Text)),
    ("links", "Links", Filter::Kind(Kind::Link)),
    ("images", "Images", Filter::Kind(Kind::Image)),
    ("files", "Files", Filter::Kind(Kind::Files)),
    ("colours", "Colours", Filter::Kind(Kind::Color)),
    (EMOJI, "Emoji", Filter::Emoji),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Category {
    pub key: String,
    pub name: String,
    pub filter: Filter,
    /// Folders have one.
    pub color: Option<String>,
    pub hidden: bool,
}

pub fn folder_key(id: i64) -> String {
    format!("folder:{id}")
}

/// Every category in the chosen order; ones the settings don't mention come last.
pub fn arrange(c: &Categories, folders: &[Folder]) -> Vec<Category> {
    let built_in = BUILT_IN.iter().map(|&(key, name, filter)| Category {
        key: key.into(),
        name: name.into(),
        filter,
        color: None,
        hidden: false,
    });
    let own = folders.iter().map(|f| Category {
        key: folder_key(f.id),
        name: f.name.clone(),
        filter: Filter::Folder(f.id),
        color: Some(f.color.clone()),
        hidden: false,
    });
    let mut all: Vec<Category> = built_in.chain(own).collect();
    for x in &mut all {
        x.hidden = x.key != ALL && c.hidden.contains(&x.key);
    }
    // A stable sort keeps the usual order among the ones not mentioned.
    all.sort_by_key(|x| {
        c.order
            .iter()
            .position(|k| *k == x.key)
            .unwrap_or(usize::MAX)
    });
    all
}

/// The shown categories that hold clips, for the library.
pub fn shown_with_clips(c: &Categories, folders: &[Folder]) -> Vec<Category> {
    shown(c, folders)
        .into_iter()
        .filter(|x| x.filter != Filter::Emoji)
        .collect()
}

pub fn shown(c: &Categories, folders: &[Folder]) -> Vec<Category> {
    arrange(c, folders)
        .into_iter()
        .filter(|x| !x.hidden)
        .collect()
}

/// Moves one category in front of another, or to the end.
pub fn move_before(c: &mut Categories, folders: &[Folder], key: &str, before: Option<&str>) {
    if before == Some(key) {
        return;
    }
    let mut keys: Vec<String> = arrange(c, folders).into_iter().map(|x| x.key).collect();
    let Some(from) = keys.iter().position(|k| k == key) else {
        return;
    };
    let moved = keys.remove(from);
    let to = before
        .and_then(|b| keys.iter().position(|k| k == b))
        .unwrap_or(keys.len());
    keys.insert(to, moved);
    c.order = keys;
}

/// Moves one place up or down within `list`, the categories the person sees.
pub fn step(c: &mut Categories, folders: &[Folder], list: &[Category], key: &str, down: bool) {
    let Some(at) = list.iter().position(|x| x.key == key) else {
        return;
    };
    if down {
        if at + 1 < list.len() {
            move_before(c, folders, key, list.get(at + 2).map(|x| x.key.as_str()));
        }
    } else if at > 0 {
        move_before(c, folders, key, Some(&list[at - 1].key));
    }
}

pub fn set_hidden(c: &mut Categories, key: &str, hide: bool) {
    c.hidden.retain(|k| k != key);
    if hide && key != ALL {
        c.hidden.push(key.into());
    }
}

/// Forgets a deleted folder, whose number may be given to a new one.
pub fn forget(c: &mut Categories, key: &str) {
    c.hidden.retain(|k| k != key);
    c.order.retain(|k| k != key);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders() -> Vec<Folder> {
        [(1, "Work"), (2, "Home")]
            .iter()
            .map(|&(id, name)| Folder {
                id,
                name: name.into(),
                color: "#fff".into(),
            })
            .collect()
    }

    fn keys(list: &[Category]) -> Vec<&str> {
        list.iter().map(|x| x.key.as_str()).collect()
    }

    #[test]
    fn the_usual_order_comes_without_settings() {
        let all = arrange(&Categories::default(), &folders());
        assert_eq!(
            keys(&all),
            [
                "all", "pinned", "text", "links", "images", "files", "colours", "emoji",
                "folder:1", "folder:2"
            ]
        );
    }

    #[test]
    fn folders_and_built_in_ones_mix() {
        let (mut c, f) = (Categories::default(), folders());
        move_before(&mut c, &f, "folder:2", Some("pinned"));
        assert_eq!(keys(&arrange(&c, &f))[..3], ["all", "folder:2", "pinned"]);
        move_before(&mut c, &f, "all", None);
        assert_eq!(keys(&arrange(&c, &f)).last(), Some(&"all"));
        move_before(&mut c, &f, "all", Some("all"));
        assert_eq!(keys(&arrange(&c, &f)).last(), Some(&"all"));
    }

    #[test]
    fn hidden_ones_disappear_but_all_clips_stays() {
        let (mut c, f) = (Categories::default(), folders());
        for k in ["colours", "files", EMOJI, "folder:1", ALL] {
            set_hidden(&mut c, k, true);
        }
        assert_eq!(
            keys(&shown(&c, &f)),
            ["all", "pinned", "text", "links", "images", "folder:2"]
        );
        set_hidden(&mut c, "files", false);
        assert!(keys(&shown(&c, &f)).contains(&"files"));
        c.hidden.push(ALL.into());
        assert!(keys(&shown(&c, &f)).contains(&ALL));
    }

    #[test]
    fn steps_skip_hidden_ones() {
        let (mut c, f) = (Categories::default(), folders());
        set_hidden(&mut c, "text", true);
        let list = shown(&c, &f);
        step(&mut c, &f, &list, "links", false);
        assert_eq!(keys(&shown(&c, &f))[..3], ["all", "links", "pinned"]);
        let list = shown(&c, &f);
        step(&mut c, &f, &list, "all", true);
        assert_eq!(keys(&shown(&c, &f))[..3], ["links", "all", "pinned"]);
        let list = shown(&c, &f);
        step(&mut c, &f, &list, "folder:2", true);
        assert_eq!(keys(&shown(&c, &f)).last(), Some(&"folder:2"));
    }

    #[test]
    fn the_library_leaves_out_the_emoji_list() {
        let (c, f) = (Categories::default(), folders());
        assert!(keys(&shown(&c, &f)).contains(&EMOJI));
        assert!(!keys(&shown_with_clips(&c, &f)).contains(&EMOJI));
    }

    #[test]
    fn a_deleted_folder_is_forgotten() {
        let (mut c, f) = (Categories::default(), folders());
        move_before(&mut c, &f, "folder:2", Some(ALL));
        set_hidden(&mut c, "folder:2", true);
        forget(&mut c, "folder:2");
        assert!(c.hidden.is_empty() && !c.order.iter().any(|k| k == "folder:2"));
    }

    #[test]
    fn unknown_and_repeated_names_do_no_harm() {
        let c = Categories {
            order: ["nonsense", "files", "files", "folder:99"]
                .map(String::from)
                .to_vec(),
            hidden: vec!["nonsense".into()],
        };
        let all = arrange(&c, &folders());
        assert_eq!(all.len(), 10);
        assert_eq!(all[0].key, "files");
    }
}
