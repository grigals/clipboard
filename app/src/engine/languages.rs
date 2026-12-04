//! The languages the Translate button can translate into, and finding one by words.
//!
//! Codes are Google Translate's own (`tl=`), so `zh-CN` and `iw` rather than `zh` and `he`.

pub struct Language {
    pub code: &'static str,
    /// The English name, which the list is sorted by.
    pub name: &'static str,
    /// The name in the language itself, so people find their own language either way.
    pub native: &'static str,
}

const fn lang(code: &'static str, name: &'static str, native: &'static str) -> Language {
    Language { code, name, native }
}

pub const ALL: &[Language] = &[
    lang("sq", "Albanian", "Shqip"),
    lang("ar", "Arabic", "العربية"),
    lang("hy", "Armenian", "Հայերեն"),
    lang("eu", "Basque", "Euskara"),
    lang("be", "Belarusian", "Беларуская"),
    lang("bs", "Bosnian", "Bosanski"),
    lang("bg", "Bulgarian", "Български"),
    lang("ca", "Catalan", "Català"),
    lang("zh-CN", "Chinese (Simplified)", "简体中文"),
    lang("zh-TW", "Chinese (Traditional)", "繁體中文"),
    lang("hr", "Croatian", "Hrvatski"),
    lang("cs", "Czech", "Čeština"),
    lang("da", "Danish", "Dansk"),
    lang("nl", "Dutch", "Nederlands"),
    lang("en", "English", "English"),
    lang("et", "Estonian", "Eesti"),
    lang("fi", "Finnish", "Suomi"),
    lang("fr", "French", "Français"),
    lang("gl", "Galician", "Galego"),
    lang("ka", "Georgian", "ქართული"),
    lang("de", "German", "Deutsch"),
    lang("el", "Greek", "Ελληνικά"),
    lang("iw", "Hebrew", "עברית"),
    lang("hi", "Hindi", "हिन्दी"),
    lang("hu", "Hungarian", "Magyar"),
    lang("is", "Icelandic", "Íslenska"),
    lang("id", "Indonesian", "Bahasa Indonesia"),
    lang("ga", "Irish", "Gaeilge"),
    lang("it", "Italian", "Italiano"),
    lang("ja", "Japanese", "日本語"),
    lang("ko", "Korean", "한국어"),
    lang("lv", "Latvian", "Latviešu"),
    lang("lt", "Lithuanian", "Lietuvių"),
    lang("lb", "Luxembourgish", "Lëtzebuergesch"),
    lang("mk", "Macedonian", "Македонски"),
    lang("mt", "Maltese", "Malti"),
    lang("no", "Norwegian", "Norsk"),
    lang("pl", "Polish", "Polski"),
    lang("pt", "Portuguese", "Português"),
    lang("ro", "Romanian", "Română"),
    lang("ru", "Russian", "Русский"),
    lang("sr", "Serbian", "Српски"),
    lang("sk", "Slovak", "Slovenčina"),
    lang("sl", "Slovenian", "Slovenščina"),
    lang("es", "Spanish", "Español"),
    lang("sv", "Swedish", "Svenska"),
    lang("th", "Thai", "ไทย"),
    lang("tr", "Turkish", "Türkçe"),
    lang("uk", "Ukrainian", "Українська"),
    lang("vi", "Vietnamese", "Tiếng Việt"),
    lang("cy", "Welsh", "Cymraeg"),
];

/// The English name for a code, or the code itself when it isn't in the list
/// (someone may have typed their own into settings.json).
pub fn name_of(code: &str) -> &str {
    ALL.iter()
        .find(|l| l.code.eq_ignore_ascii_case(code))
        .map_or(code, |l| l.name)
}

/// The languages whose name, own name or code fits every word of `query`; all of them
/// when it is empty. Names that start with the query come first, so "en" puts English on top.
pub fn find(query: &str) -> Vec<&'static Language> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<(bool, &Language)> = ALL
        .iter()
        .filter_map(|l| {
            let all = format!("{} {} {}", l.name, l.native, l.code).to_lowercase();
            words.iter().all(|w| all.contains(w.as_str())).then(|| {
                let first = words.first().is_some_and(|w| {
                    l.code.eq_ignore_ascii_case(w)
                        || l.name.to_lowercase().starts_with(w.as_str())
                        || l.native.to_lowercase().starts_with(w.as_str())
                });
                (first, l)
            })
        })
        .collect();
    // A stable sort keeps the alphabetical order within each half.
    hits.sort_by_key(|h| !h.0);
    hits.into_iter().map(|h| h.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(q: &str) -> Vec<&'static str> {
        find(q).iter().map(|l| l.code).collect()
    }

    #[test]
    fn the_list_is_sorted_and_has_no_repeats() {
        assert!(ALL.windows(2).all(|w| w[0].name < w[1].name));
        let mut c: Vec<_> = ALL.iter().map(|l| l.code).collect();
        c.sort_unstable();
        c.dedup();
        assert_eq!(c.len(), ALL.len());
    }

    #[test]
    fn nothing_typed_shows_every_language() {
        assert_eq!(find("  ").len(), ALL.len());
    }

    #[test]
    fn found_by_english_name_own_name_or_code() {
        assert_eq!(codes("latv"), ["lv"]);
        assert_eq!(codes("deutsch"), ["de"]);
        assert_eq!(codes("SUOMI"), ["fi"]);
        assert_eq!(codes("zh-tw"), ["zh-TW"]);
    }

    #[test]
    fn names_starting_with_the_query_come_first() {
        let found = codes("en");
        assert_eq!(found[0], "en");
        assert!(found.contains(&"sl"), "Slovenian has \"en\" inside");
    }

    #[test]
    fn an_unknown_code_is_shown_as_it_is() {
        assert_eq!(name_of("lv"), "Latvian");
        assert_eq!(name_of("xx"), "xx");
    }
}
