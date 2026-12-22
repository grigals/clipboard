//! Finding passwords, card numbers and API keys in a clip, so lists can hide them.

use std::borrow::Cow;
use std::ops::Range;

/// What stands in for a secret; its length says nothing about the real one.
const DOTS: &str = "••••••••";

/// How keys of well-known services start, and the fewest characters that follow.
const KEY_STARTS: [(&str, usize); 17] = [
    ("sk-", 20),
    ("sk_live_", 16),
    ("sk_test_", 16),
    ("rk_live_", 16),
    ("ghp_", 30),
    ("gho_", 30),
    ("ghs_", 30),
    ("ghu_", 30),
    ("github_pat_", 30),
    ("glpat-", 16),
    ("npm_", 30),
    ("xoxb-", 20),
    ("xoxp-", 20),
    ("AKIA", 16),
    ("ASIA", 16),
    ("AIza", 30),
    ("eyJ", 40),
];

/// Names that, before ":" or "=", say that a secret follows.
const LABELS: [&str; 12] = [
    "password",
    "passwort",
    "passwd",
    "passphrase",
    "pwd",
    "secret",
    "api_key",
    "api-key",
    "apikey",
    "api key",
    "access_key",
    "token",
];
/// Shorter values after a label are more likely a word than a secret.
const LABELLED_MIN: usize = 4;

/// Lengths of a single word that may be a password.
const PASSWORD_LEN: std::ops::RangeInclusive<usize> = 8..=64;
/// Signs that passwords have and names, versions and dates don't.
const PASSWORD_SIGNS: &str = "!@#$%^&*?+=~";

/// Characters `start` reads past its cut.
const READ_ON: usize = 500;

const CARD_LEN: std::ops::RangeInclusive<usize> = 13..=19;
/// How much of a card number stays readable, as on a receipt.
const CARD_TAIL: usize = 4;

/// Where the secrets are, in order and without overlaps.
pub fn find(text: &str) -> Vec<Range<usize>> {
    let mut found = vec![];
    private_keys(text, &mut found);
    known_keys(text, &mut found);
    labelled(text, &mut found);
    cards(text, &mut found);
    if let Some(r) = lone_password(text) {
        found.push(r);
    }
    merge(found)
}

/// The text with every secret hidden.
pub fn mask(text: &str) -> Cow<'_, str> {
    masked_to(text, text.len())
}

/// The first `chars` characters, with every secret hidden when `hide` is on. It reads a
/// little further, so a secret that the cut goes through is still known as one.
pub fn start(text: &str, chars: usize, hide: bool) -> Cow<'_, str> {
    let byte = |n| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    let end = byte(chars);
    if hide {
        masked_to(&text[..byte(chars + READ_ON)], end)
    } else {
        Cow::Borrowed(&text[..end])
    }
}

fn masked_to(text: &str, end: usize) -> Cow<'_, str> {
    let found = find(text);
    if found.first().is_none_or(|r| r.start >= end) {
        return Cow::Borrowed(&text[..end]);
    }
    let mut out = String::with_capacity(end);
    let mut at = 0;
    for r in found.into_iter().take_while(|r| r.start < end) {
        out.push_str(&text[at..r.start]);
        out.push_str(DOTS);
        at = r.end;
    }
    out.push_str(text.get(at..end).unwrap_or(""));
    Cow::Owned(out)
}

fn merge(mut found: Vec<Range<usize>>) -> Vec<Range<usize>> {
    found.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = vec![];
    for r in found {
        match out.last_mut() {
            Some(last) if r.start < last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// "-----BEGIN … PRIVATE KEY-----" up to its end line, or to the end of a cut-off text.
fn private_keys(text: &str, found: &mut Vec<Range<usize>>) {
    const END: &str = "PRIVATE KEY-----";
    let mut from = 0;
    while let Some(start) = text[from..].find("-----BEGIN ").map(|i| from + i) {
        let line = text[start..].lines().next().unwrap_or("");
        let head = start + line.len();
        from = head;
        if !line.trim_end().ends_with(END) {
            continue;
        }
        let end = text[head..]
            .find(END)
            .map_or(text.len(), |i| head + i + END.len());
        found.push(start..end);
        from = end;
    }
}

fn key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
}

fn known_keys(text: &str, found: &mut Vec<Range<usize>>) {
    for (start, more) in KEY_STARTS {
        for (i, _) in text.match_indices(start) {
            if text[..i].chars().next_back().is_some_and(key_char) {
                continue;
            }
            let rest = &text[i + start.len()..];
            let n = rest.find(|c| !key_char(c)).unwrap_or(rest.len());
            // Real keys mix letters and digits; "sk-learn-some-long-name" doesn't.
            if n >= more && rest[..n].bytes().any(|b| b.is_ascii_digit()) {
                found.push(i..i + start.len() + n);
            }
        }
    }
}

/// The value in `password: hunter2`, `"token": "…"` or `API_KEY=…`.
fn labelled(text: &str, found: &mut Vec<Range<usize>>) {
    // Only ASCII letters change, so positions stay the same.
    let low = text.to_ascii_lowercase();
    for label in LABELS {
        for (i, _) in low.match_indices(label) {
            let mut at = i + label.len();
            let skip = |at: usize, set: &[char]| {
                text[at..].len() - text[at..].trim_start_matches(set).len() + at
            };
            at = skip(at, &['"', '\'', ' ']);
            if !text[at..].starts_with([':', '=']) {
                continue;
            }
            at = skip(at + 1, &[' ', '\t']);
            let quote = text[at..]
                .chars()
                .next()
                .filter(|c| matches!(c, '"' | '\''));
            at += quote.map_or(0, char::len_utf8);
            let rest = &text[at..];
            let n = match quote {
                Some(q) => rest.find([q, '\n']),
                None => rest.find(|c: char| c.is_whitespace() || matches!(c, '&' | ',' | ';')),
            }
            .unwrap_or(rest.len());
            if n >= LABELLED_MIN && !placeholder(&rest[..n]) {
                found.push(at..at + n);
            }
        }
    }
}

/// Code that names a value rather than holding one.
fn placeholder(value: &str) -> bool {
    matches!(
        value,
        "null" | "None" | "true" | "false" | "undefined" | "string"
    ) || value.starts_with(['$', '<', '{', '&', '('])
        || value.contains('(')
}

/// Card numbers, written together or in groups. The last digits stay, as on a receipt.
fn cards(text: &str, found: &mut Vec<Range<usize>>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        let mut digits: Vec<(usize, u8)> = vec![];
        while i < b.len() {
            if b[i].is_ascii_digit() {
                digits.push((i, b[i] - b'0'));
            } else if !(matches!(b[i], b' ' | b'-') && b.get(i + 1).is_some_and(u8::is_ascii_digit))
            {
                break;
            }
            i += 1;
        }
        let word_before = text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'));
        let word_after = text[i..].chars().next().is_some_and(char::is_alphanumeric);
        if !word_before && !word_after && is_card(&digits) {
            found.push(start..digits[digits.len() - CARD_TAIL].0);
        }
    }
}

/// The length, first digit and check digit of a payment card.
fn is_card(digits: &[(usize, u8)]) -> bool {
    if !CARD_LEN.contains(&digits.len()) || !(2..=6).contains(&digits[0].1) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(n, &(_, d))| match (n % 2, u32::from(d) * 2) {
            (0, _) => u32::from(d),
            (_, twice) if twice > 9 => twice - 9,
            (_, twice) => twice,
        })
        .sum();
    sum.is_multiple_of(10)
}

/// A clip that is one word looking like a password: small and capital letters, a digit and
/// a sign. Addresses, paths and code are left alone.
fn lone_password(text: &str) -> Option<Range<usize>> {
    let t = text.trim();
    let has = |f: fn(char) -> bool| t.chars().any(f);
    let email = t.split_once('@').is_some_and(|(_, host)| {
        host.contains('.')
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-.".contains(c))
    });
    let looks_so = PASSWORD_LEN.contains(&t.chars().count())
        && !has(char::is_whitespace)
        && !has(|c| matches!(c, '/' | '\\' | '(' | ')' | '{' | '}' | '<' | '>' | ';'))
        && has(|c| c.is_ascii_lowercase())
        && has(|c| c.is_ascii_uppercase())
        && has(|c| c.is_ascii_digit())
        && has(|c| PASSWORD_SIGNS.contains(c))
        && !email;
    let start = text.len() - text.trim_start().len();
    looks_so.then(|| start..start + t.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Built from parts, so no scanner takes this file for a leak.
    fn github_key() -> String {
        format!("{}_{}", "ghp", "a1B2c3".repeat(6))
    }

    #[test]
    fn a_labelled_password_is_hidden_and_its_label_stays() {
        assert_eq!(mask("password: hunter2"), format!("password: {DOTS}"));
        assert_eq!(
            mask("DB_PASSWORD=abc123\nx=1"),
            format!("DB_PASSWORD={DOTS}\nx=1")
        );
        assert_eq!(
            mask(r#"{"token": "ab cd", "n": 1}"#),
            format!(r#"{{"token": "{DOTS}", "n": 1}}"#)
        );
        assert_eq!(
            mask("https://a.b/?token=abcdef&x=1"),
            format!("https://a.b/?token={DOTS}&x=1")
        );
    }

    #[test]
    fn words_about_passwords_are_left_alone() {
        for t in [
            "Change your password today",
            "token: null",
            "password = get_password()",
            "secret=${SECRET}",
            "tokens = 5",
        ] {
            assert_eq!(mask(t), t);
        }
    }

    #[test]
    fn keys_of_known_services_are_hidden() {
        let k = github_key();
        assert_eq!(mask(&format!("use {k} here")), format!("use {DOTS} here"));
        assert_eq!(
            mask("sk-learn-is-a-long-package-name"),
            "sk-learn-is-a-long-package-name"
        );
    }

    #[test]
    fn a_card_number_keeps_only_its_last_digits() {
        assert_eq!(mask("4242 4242 4242 4242"), format!("{DOTS}4242"));
        assert_eq!(mask("Card 4242424242424242."), format!("Card {DOTS}4242."));
        // One digit off, so the check digit is wrong.
        assert_eq!(mask("4242 4242 4242 4243"), "4242 4242 4242 4243");
        assert_eq!(
            mask("+37120000000 and 1734862000000"),
            "+37120000000 and 1734862000000"
        );
    }

    #[test]
    fn a_lone_password_is_hidden_but_names_paths_and_addresses_are_not() {
        assert_eq!(mask(" Tr0ub4dor&3 "), format!(" {DOTS} "));
        for t in [
            "Report_2026.PDF",
            "John.Smith1@example.com",
            "C:\\Users\\Me1#",
            "https://Example.com/a1?B=2",
            "#3CCB9B",
            "println!(\"A1\")",
        ] {
            assert_eq!(mask(t), t);
        }
    }

    #[test]
    fn a_private_key_is_hidden_whole_even_when_cut_off() {
        let (a, b) = ("-----BEGIN RSA PRIVATE", "-----END RSA PRIVATE");
        let whole = format!("x\n{a} KEY-----\nabc\n{b} KEY-----\ny");
        assert_eq!(mask(&whole), format!("x\n{DOTS}\ny"));
        assert_eq!(mask(&format!("{a} KEY-----\nabc")), DOTS);
        let public = "-----BEGIN PUBLIC KEY-----\nabc";
        assert_eq!(mask(public), public);
    }

    #[test]
    fn a_secret_that_the_cut_goes_through_stays_hidden() {
        let t = format!("use {} here", github_key());
        assert_eq!(start(&t, 10, true), format!("use {DOTS}"));
        assert_eq!(start(&t, 10, false), t[..10]);
        assert_eq!(start("āāā", 2, true), "āā");
        assert_eq!(start("ā", 9, true), "ā");
    }

    #[test]
    fn letters_of_any_alphabet_dont_break_it() {
        assert_eq!(
            mask("parole ā: ž password: žžž€x"),
            format!("parole ā: ž password: {DOTS}")
        );
        assert_eq!(mask("ā4242424242424242"), "ā4242424242424242");
        assert_eq!(mask(""), "");
    }
}
