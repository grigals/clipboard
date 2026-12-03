//! Things you can do to the text of a clip.

type Op = (&'static str, &'static str, fn(&str) -> String);

pub const OPS: &[Op] = &[
    ("UPPER CASE", "Change case", |s| s.to_uppercase()),
    ("lower case", "Change case", |s| s.to_lowercase()),
    ("Title Case", "Change case", title),
    ("Sentence case", "Change case", sentence),
    ("Trim spaces", "Tidy up", |s| {
        s.lines()
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string()
    }),
    ("Remove empty lines", "Tidy up", |s| {
        s.lines()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }),
    ("Join into one line", "Tidy up", |s| {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }),
    ("Sort lines", "Lines", |s| {
        let mut v: Vec<&str> = s.lines().collect();
        v.sort_by_key(|l| l.to_lowercase());
        v.join("\n")
    }),
    ("Remove duplicate lines", "Lines", |s| {
        let mut seen = std::collections::HashSet::new();
        s.lines()
            .filter(|l| seen.insert(l.to_string()))
            .collect::<Vec<_>>()
            .join("\n")
    }),
    ("Number lines", "Lines", |s| {
        s.lines()
            .enumerate()
            .map(|(i, l)| format!("{}. {l}", i + 1))
            .collect::<Vec<_>>()
            .join("\n")
    }),
    ("Format JSON", "Convert", |s| {
        serde_json::from_str::<serde_json::Value>(s)
            .ok()
            .and_then(|v| serde_json::to_string_pretty(&v).ok())
            .unwrap_or_else(|| s.to_string())
    }),
    ("Encode for a web address", "Convert", percent),
];

fn title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        start = c.is_whitespace() || c == '-';
    }
    out
}

fn sentence(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            start = false;
        } else {
            out.extend(c.to_lowercase());
        }
        if matches!(c, '.' | '!' | '?' | '\n') {
            start = true;
        }
    }
    out
}

pub fn percent(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn op(n: &str, s: &str) -> String {
        (OPS.iter().find(|o| o.0 == n).unwrap().2)(s)
    }
    #[test]
    fn text_actions_do_what_they_say() {
        assert_eq!(op("Title Case", "hello wORLD"), "Hello World");
        assert_eq!(op("Sentence case", "HI THERE. how"), "Hi there. How");
        assert_eq!(op("Remove duplicate lines", "a\nb\na"), "a\nb");
        assert_eq!(op("Number lines", "a\nb"), "1. a\n2. b");
        assert_eq!(op("Encode for a web address", "a b&ā"), "a%20b%26%C4%81");
        assert_eq!(op("Format JSON", "not json"), "not json");
    }
}
