//! Every emoji, with its name and keywords, and finding them by words. It draws nothing.
//!
//! The list comes from Unicode (`scripts/emoji.py` writes `emoji.txt`).

use std::sync::OnceLock;

const DATA: &str = include_str!("emoji.txt");
/// The five skin-tone modifiers, lightest first.
const TONES: [char; 5] = [
    '\u{1F3FB}',
    '\u{1F3FC}',
    '\u{1F3FD}',
    '\u{1F3FE}',
    '\u{1F3FF}',
];
/// Asks for the colour picture of the character before it.
const COLOUR_FORM: char = '\u{FE0F}';
/// How many recently used emoji are remembered.
pub const RECENT_MAX: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Smileys,
    People,
    Animals,
    Food,
    Travel,
    Activities,
    Objects,
    Symbols,
    Flags,
}

impl Group {
    pub const ALL: [Group; 9] = [
        Group::Smileys,
        Group::People,
        Group::Animals,
        Group::Food,
        Group::Travel,
        Group::Activities,
        Group::Objects,
        Group::Symbols,
        Group::Flags,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Group::Smileys => "Smileys and emotion",
            Group::People => "People and body",
            Group::Animals => "Animals and nature",
            Group::Food => "Food and drink",
            Group::Travel => "Travel and places",
            Group::Activities => "Activities",
            Group::Objects => "Objects",
            Group::Symbols => "Symbols",
            Group::Flags => "Flags",
        }
    }

    /// The emoji that stands for the group on its tab.
    pub fn sign(self) -> &'static str {
        match self {
            Group::Smileys => "😀",
            Group::People => "👋",
            Group::Animals => "🐻",
            Group::Food => "🍔",
            Group::Travel => "🚗",
            Group::Activities => "⚽",
            Group::Objects => "💡",
            Group::Symbols => "❤️",
            Group::Flags => "🏁",
        }
    }

    fn parse(s: &str) -> Option<Group> {
        Group::ALL
            .into_iter()
            .find(|g| format!("{g:?}").eq_ignore_ascii_case(s))
    }
}

#[derive(Debug)]
pub struct Emoji {
    pub text: &'static str,
    pub name: &'static str,
    /// Separated by `|`.
    pub keywords: &'static str,
    pub group: Group,
    /// Takes a skin tone.
    pub tones: bool,
    /// The name's words, then the keywords' words, in lower case.
    words: Vec<String>,
    name_words: usize,
}

impl Emoji {
    pub fn keyword_list(&self) -> impl Iterator<Item = &'static str> {
        self.keywords.split('|').filter(|k| !k.is_empty())
    }

    /// "U+1F525", or several for a sequence.
    pub fn code_points(&self) -> String {
        self.text
            .chars()
            .filter(|&c| c != COLOUR_FORM && c != '\u{200D}')
            .map(|c| format!("U+{:04X}", c as u32))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn split_words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

fn parse_line(line: &'static str) -> Option<Emoji> {
    let mut f = line.split('\t');
    let group = Group::parse(f.next()?)?;
    let (text, name, keywords) = (f.next()?, f.next()?, f.next().unwrap_or(""));
    let tones = f.next() == Some("1");
    let mut words: Vec<String> = split_words(name).collect();
    let name_words = words.len();
    words.extend(split_words(keywords));
    Some(Emoji {
        text,
        name,
        keywords,
        group,
        tones,
        words,
        name_words,
    })
}

/// Every emoji, in Unicode's order (the usual faces first).
pub fn all() -> &'static [Emoji] {
    static ALL: OnceLock<Vec<Emoji>> = OnceLock::new();
    ALL.get_or_init(|| DATA.lines().filter_map(parse_line).collect())
}

/// The emoji itself, with or without a skin tone.
pub fn find_text(text: &str) -> Option<&'static Emoji> {
    let bare = without_tone(text);
    all().iter().find(|e| e.text == bare)
}

/// Lower is better; `None` when a word of the search isn't there.
fn score(e: &Emoji, words: &[String], whole: &str) -> Option<u32> {
    let mut total = 0;
    for w in words {
        let best = e
            .words
            .iter()
            .enumerate()
            .filter_map(|(i, have)| {
                let in_name = i < e.name_words;
                match (have == w, have.starts_with(w.as_str()), in_name) {
                    (true, _, true) => Some(0),
                    (false, true, true) => Some(2),
                    (true, _, false) => Some(3),
                    (false, true, false) => Some(5),
                    _ => None,
                }
            })
            .min()?;
        total += best;
    }
    let name = e.name.to_lowercase();
    if name == whole {
        Some(0)
    } else if name.starts_with(whole) {
        Some(total + 1)
    } else {
        Some(total + 3)
    }
}

/// The emoji whose name or keywords start with every word of `q`, best first.
pub fn search(q: &str) -> Vec<&'static Emoji> {
    let words: Vec<String> = split_words(q).collect();
    if words.is_empty() {
        return vec![];
    }
    let whole = words.join(" ");
    let mut found: Vec<(u32, usize, &'static Emoji)> = all()
        .iter()
        .enumerate()
        .filter_map(|(i, e)| score(e, &words, &whole).map(|s| (s, i, e)))
        .collect();
    // Ties keep Unicode's order, which puts the common ones first.
    found.sort_by_key(|&(s, i, _)| (s, i));
    found.into_iter().map(|(_, _, e)| e).collect()
}

/// `tone` 0 is none, 1–5 lightest to darkest. The tone follows the first character,
/// which then needs no colour-form mark (Unicode's rule, checked by `scripts/emoji.py`).
pub fn toned(e: &Emoji, tone: u8) -> String {
    let Some(&modifier) = TONES.get((tone as usize).wrapping_sub(1)) else {
        return e.text.to_string();
    };
    if !e.tones {
        return e.text.to_string();
    }
    let mut chars = e.text.chars();
    let mut out = String::new();
    out.extend(chars.next());
    out.push(modifier);
    let rest = chars.as_str();
    out.push_str(rest.strip_prefix(COLOUR_FORM).unwrap_or(rest));
    out
}

/// Takes the skin tone back out, to find the emoji it came from.
pub fn without_tone(text: &str) -> String {
    let Some(at) = text.find(|c| TONES.contains(&c)) else {
        return text.to_string();
    };
    let mut out: String = text.chars().filter(|c| !TONES.contains(c)).collect();
    // The plain form wants its colour-form mark back when one follows the first character.
    if all().iter().all(|e| e.text != out) {
        let first = text[..at].len();
        out.insert(first, COLOUR_FORM);
    }
    out
}

/// The emoji typed after a `:`, as in `:fire`; `None` for an ordinary search.
pub fn colon_query(q: &str) -> Option<&str> {
    let rest = q.strip_prefix(':')?;
    // ":)" and the like stay ordinary searches.
    rest.chars()
        .next()
        .is_none_or(|c| c.is_alphanumeric())
        .then_some(rest)
}

/// Puts a used emoji first, once, and keeps the list short.
pub fn remember(recent: &mut Vec<String>, text: &str) {
    recent.retain(|x| x != text);
    recent.insert(0, text.to_string());
    recent.truncate(RECENT_MAX);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(q: &str) -> &'static str {
        search(q).first().map_or("", |e| e.text)
    }

    #[test]
    fn every_line_of_the_list_is_read() {
        assert_eq!(all().len(), DATA.lines().count());
        assert!(all().len() > 1800);
        for g in Group::ALL {
            assert!(all().iter().any(|e| e.group == g), "{g:?}");
            assert!(find_text(g.sign()).is_some(), "{g:?}");
        }
    }

    #[test]
    fn a_name_finds_its_emoji_first() {
        assert_eq!(first("fire"), "🔥");
        assert_eq!(first("thumbs up"), "👍");
        assert_eq!(first("Red Heart"), "❤️");
        assert_eq!(first("latvia"), "🇱🇻");
    }

    #[test]
    fn a_keyword_finds_the_emoji() {
        assert!(search("flame").iter().any(|e| e.text == "🔥"));
        assert!(search("coder").iter().any(|e| e.name == "technologist"));
    }

    #[test]
    fn the_start_of_a_word_is_enough_but_every_word_counts() {
        assert_eq!(first("piz"), "🍕");
        assert!(search("smil cat").iter().all(|e| e.name.contains("cat")));
        assert!(search("zzzqqq").is_empty());
        assert!(search("  ").is_empty());
    }

    #[test]
    fn a_skin_tone_goes_after_the_first_character() {
        let wave = find_text("👋").unwrap();
        assert_eq!(toned(wave, 0), "👋");
        assert_eq!(toned(wave, 3), "👋🏽");
        let coder = search("man technologist")[0];
        assert_eq!(toned(coder, 5), "👨🏿\u{200D}💻");
        let fire = find_text("🔥").unwrap();
        assert_eq!(toned(fire, 2), "🔥");
        let hand = find_text("🖐️").unwrap();
        assert_eq!(toned(hand, 1), "🖐🏻");
    }

    #[test]
    fn a_toned_emoji_is_found_again() {
        assert_eq!(find_text("👋🏾").map(|e| e.name), Some("waving hand"));
        assert_eq!(
            find_text("🖐🏻").map(|e| e.name),
            Some("hand with fingers splayed")
        );
        assert_eq!(
            find_text("👨🏿\u{200D}💻").map(|e| e.name),
            Some("man technologist")
        );
    }

    #[test]
    fn a_colon_starts_an_emoji_search() {
        assert_eq!(colon_query(":fire"), Some("fire"));
        assert_eq!(colon_query(":"), Some(""));
        assert_eq!(colon_query(":)"), None);
        assert_eq!(colon_query("fire"), None);
    }

    #[test]
    fn recent_emoji_move_to_the_front_once() {
        let mut r = vec!["😀".to_string(), "🔥".to_string()];
        remember(&mut r, "🔥");
        assert_eq!(r, ["🔥", "😀"]);
        for i in 0..RECENT_MAX + 5 {
            remember(&mut r, &i.to_string());
        }
        assert_eq!(r.len(), RECENT_MAX);
    }

    #[test]
    fn code_points_are_shown_without_joiners() {
        assert_eq!(find_text("🔥").unwrap().code_points(), "U+1F525");
        assert_eq!(find_text("❤️").unwrap().code_points(), "U+2764");
    }
}
