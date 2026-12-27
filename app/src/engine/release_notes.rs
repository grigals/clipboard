//! Release notes from GitHub as lines ready to draw, without the parts only GitHub needs.

/// Longer notes stop here; the card links to the whole text.
const MAX_LINES: usize = 20;
const MAX_LINE_CHARS: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Heading,
    Bullet,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    Plain,
    Bold,
    Code,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: Kind,
    pub parts: Vec<(Ink, String)>,
}

/// Reads the little Markdown that release notes use.
pub fn lines(notes: &str) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    for raw in notes.lines() {
        let Some((kind, text)) = read_line(raw.trim()) else {
            continue;
        };
        // A heading whose lines were all left out has nothing to say.
        if kind == Kind::Heading {
            drop_bare_heading(&mut out);
        }
        if out.len() == MAX_LINES {
            break;
        }
        let text: String = text.chars().take(MAX_LINE_CHARS).collect();
        out.push(Line {
            kind,
            parts: parts(&text),
        });
    }
    drop_bare_heading(&mut out);
    out
}

fn drop_bare_heading(out: &mut Vec<Line>) {
    if out.last().is_some_and(|l| l.kind == Kind::Heading) {
        out.pop();
    }
}

/// What kind of line this is and its words; `None` for one that isn't worth showing.
fn read_line(line: &str) -> Option<(Kind, String)> {
    // The card has its own link to the release, and comments are for GitHub.
    if line.is_empty() || line.starts_with("<!--") || line.starts_with("**Full Changelog**") {
        return None;
    }
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if let Some(h) = line[hashes..].strip_prefix(' ').filter(|_| hashes > 0) {
        let h = h.trim();
        let h = if h == "What's Changed" {
            "What's new"
        } else {
            h
        };
        return Some((Kind::Heading, unlink(h)));
    }
    let Some(b) = ["* ", "- ", "+ "].iter().find_map(|m| line.strip_prefix(m)) else {
        return Some((Kind::Text, unlink(line)));
    };
    let (words, listed) = without_credit(b.trim());
    // GitHub lists the pull request that only set the version number too.
    let version_only = listed
        && words
            .strip_prefix("Release v")
            .is_some_and(|v| semver::Version::parse(v).is_ok());
    (!version_only).then(|| (Kind::Bullet, unlink(words)))
}

/// Takes " by @name in https://…/pull/1" off a line, and tells whether it was there.
fn without_credit(s: &str) -> (&str, bool) {
    match s.rsplit_once(" by @") {
        Some((words, credit)) if credit.contains(" in https://") => (words, true),
        _ => (s, false),
    }
}

/// `[words](address)` as just the words.
fn unlink(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        let link = rest[open + 1..]
            .split_once("](")
            .and_then(|(words, after)| {
                let (_, after) = after.split_once(')')?;
                (!words.contains(['[', ']'])).then_some((words, after))
            });
        match link {
            Some((words, after)) => {
                out.push_str(&rest[..open]);
                out.push_str(words);
                rest = after;
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
            }
        }
    }
    out + rest
}

/// Splits a line at its `**bold**` and `` `code` `` parts; a mark without a partner stays.
fn parts(s: &str) -> Vec<(Ink, String)> {
    let mut out: Vec<(Ink, String)> = vec![];
    let mut plain = String::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let marked = [("**", Ink::Bold), ("`", Ink::Code)]
            .into_iter()
            .find_map(|(mark, ink)| {
                let (words, after) = rest.strip_prefix(mark)?.split_once(mark)?;
                (!words.is_empty()).then_some((ink, words, after))
            });
        if let Some((ink, words, after)) = marked {
            if !plain.is_empty() {
                out.push((Ink::Plain, std::mem::take(&mut plain)));
            }
            out.push((ink, words.into()));
            rest = after;
        } else {
            plain.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    if !plain.is_empty() {
        out.push((Ink::Plain, plain));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(kind: Kind, text: &str) -> Line {
        Line {
            kind,
            parts: vec![(Ink::Plain, text.into())],
        }
    }

    #[test]
    fn githubs_own_notes_keep_only_what_changed() {
        let notes = "## What's Changed\r\n\
            * Stop Win+V opening Start or Windows' own history by @me in https://github.com/me/app/pull/63\r\n\
            * Release v0.9.1 by @me in https://github.com/me/app/pull/64\r\n\r\n\r\n\
            **Full Changelog**: https://github.com/me/app/compare/v0.9.0...v0.9.1";
        assert_eq!(
            lines(notes),
            [
                plain(Kind::Heading, "What's new"),
                plain(
                    Kind::Bullet,
                    "Stop Win+V opening Start or Windows' own history"
                ),
            ]
        );
    }

    #[test]
    fn a_heading_with_nothing_under_it_is_left_out() {
        let notes = "## What's Changed\n* Release v1.0.0 by @me in https://github.com/me/app/pull/1\n## Fixes\n- One";
        assert_eq!(
            lines(notes),
            [plain(Kind::Heading, "Fixes"), plain(Kind::Bullet, "One")]
        );
        assert!(lines("## Alone").is_empty());
        assert!(lines("").is_empty());
    }

    #[test]
    fn bold_code_and_links_are_read() {
        let l = lines("- **Quick paste:** press `Ctrl+Alt+1`, see [the guide](https://x.y/z).");
        assert_eq!(
            l[0].parts,
            [
                (Ink::Bold, "Quick paste:".to_string()),
                (Ink::Plain, " press ".to_string()),
                (Ink::Code, "Ctrl+Alt+1".to_string()),
                (Ink::Plain, ", see the guide.".to_string()),
            ]
        );
    }

    #[test]
    fn marks_without_a_partner_stay_as_typed() {
        for s in ["2 ** 3", "a ` b", "****", "[x] done", "é [", "#1 is fixed"] {
            assert_eq!(lines(s), [plain(Kind::Text, s)]);
        }
    }

    #[test]
    fn a_change_made_by_someone_keeps_its_words() {
        assert_eq!(
            lines("* Sort by @ sign\n* Release v2 of the guide"),
            [
                plain(Kind::Bullet, "Sort by @ sign"),
                plain(Kind::Bullet, "Release v2 of the guide"),
            ]
        );
    }

    #[test]
    fn long_notes_are_cut() {
        assert_eq!(lines(&"- one\n".repeat(500)).len(), MAX_LINES);
        let long = lines(&"é".repeat(5000));
        assert_eq!(long[0].parts[0].1.chars().count(), MAX_LINE_CHARS);
    }
}
