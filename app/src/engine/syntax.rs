//! Recognising JSON, XML and code in a clip, and splitting it into parts to colour. It knows
//! no colours itself, and never changes or drops a character.

use serde::de::IgnoredAny;
use std::ops::Range;

/// Longer texts stay plain, so typing in them stays quick.
const MAX_BYTES: usize = 200_000;
/// How many signs of code a text needs before it is taken for code.
const CODE_SIGNS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Json,
    Xml,
    Code,
}

/// What a part of the text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Plain,
    /// A key in JSON, or an attribute in XML.
    Name,
    /// A keyword, or a tag in XML.
    Word,
    Text,
    Number,
    Comment,
    Sign,
}

pub type Span = (Range<usize>, Part);

/// Which kind of structured text this is; `None` for ordinary words.
pub fn detect(text: &str) -> Option<Lang> {
    let t = text.trim();
    if t.is_empty() || t.len() > MAX_BYTES {
        return None;
    }
    if t.starts_with(['{', '[']) && serde_json::from_str::<IgnoredAny>(t).is_ok() {
        return Some(Lang::Json);
    }
    let tag_first = t
        .chars()
        .nth(1)
        .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '?' | '!'));
    if t.starts_with('<') && tag_first && t.ends_with('>') && (t.contains("</") || t.contains("/>"))
    {
        return Some(Lang::Xml);
    }
    is_code(t).then_some(Lang::Code)
}

/// Line starts that ordinary sentences don't have.
const CODE_STARTS: [&str; 34] = [
    "fn ",
    "pub ",
    "let ",
    "const ",
    "var ",
    "use ",
    "impl ",
    "struct ",
    "enum ",
    "#include",
    "#[",
    "def ",
    "class ",
    "import ",
    "from ",
    "function ",
    "export ",
    "async ",
    "public ",
    "private ",
    "static ",
    "namespace ",
    "using ",
    "package ",
    "SELECT ",
    "INSERT INTO ",
    "UPDATE ",
    "DELETE FROM ",
    "CREATE TABLE ",
    "FROM ",
    "WHERE ",
    "ORDER BY ",
    "//",
    "#!/",
];

fn is_code(t: &str) -> bool {
    let sign = |line: &str| {
        let l = line.trim();
        let starts = CODE_STARTS.iter().any(|s| l.starts_with(s));
        let ends = l.ends_with(['{', '}', ';']) || l.ends_with("):") || l.ends_with("=>");
        usize::from(starts) + usize::from(ends)
    };
    t.lines().map(sign).take(400).sum::<usize>() >= CODE_SIGNS
}

/// The parts in order; together they are the whole text.
pub fn parts(text: &str, lang: Lang) -> Vec<Span> {
    let mut s = Scan {
        text,
        at: 0,
        out: vec![],
    };
    match lang {
        Lang::Json => s.json(),
        Lang::Xml => s.xml(),
        Lang::Code => s.code(),
    }
    s.out
}

const KEYWORDS: [&str; 88] = [
    "abstract",
    "and",
    "as",
    "async",
    "await",
    "bool",
    "break",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "crate",
    "def",
    "default",
    "del",
    "do",
    "double",
    "elif",
    "else",
    "enum",
    "except",
    "export",
    "extends",
    "extern",
    "false",
    "final",
    "finally",
    "float",
    "fn",
    "for",
    "from",
    "func",
    "function",
    "if",
    "impl",
    "implements",
    "import",
    "in",
    "int",
    "interface",
    "is",
    "lambda",
    "let",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "namespace",
    "new",
    "nil",
    "not",
    "null",
    "or",
    "package",
    "pass",
    "private",
    "protected",
    "pub",
    "public",
    "raise",
    "ref",
    "return",
    "self",
    "Self",
    "static",
    "string",
    "struct",
    "super",
    "switch",
    "this",
    "throw",
    "trait",
    "true",
    "try",
    "type",
    "typeof",
    "use",
    "using",
    "var",
    "void",
    "where",
    "while",
    "with",
    "yield",
    "None",
];
/// SQL is written in either case, but only capitals are sure not to be ordinary names.
const SQL: [&str; 36] = [
    "ALTER", "AND", "AS", "ASC", "BY", "CASE", "CREATE", "DELETE", "DESC", "DISTINCT", "DROP",
    "ELSE", "END", "FROM", "GROUP", "HAVING", "IN", "INNER", "INSERT", "INTO", "IS", "JOIN",
    "LEFT", "LIKE", "LIMIT", "NOT", "NULL", "ON", "OR", "ORDER", "SELECT", "SET", "TABLE", "THEN",
    "UPDATE", "WHERE",
];

struct Scan<'a> {
    text: &'a str,
    at: usize,
    out: Vec<Span>,
}

impl<'a> Scan<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    /// Takes the next `n` bytes as one part, joined to the last one when it is the same.
    fn take(&mut self, n: usize, part: Part) {
        if n == 0 {
            return;
        }
        let end = self.at + n;
        match self.out.last_mut() {
            Some((r, p)) if *p == part => r.end = end,
            _ => self.out.push((self.at..end, part)),
        }
        self.at = end;
    }

    fn while_is(&self, f: impl Fn(char) -> bool) -> usize {
        let r = self.rest();
        r.find(|c| !f(c)).unwrap_or(r.len())
    }

    /// The length up to and with `end`, or to the end of the text.
    fn until(&self, end: &str) -> usize {
        let r = self.rest();
        r.find(end).map_or(r.len(), |i| i + end.len())
    }

    /// The length of a quoted text, with its quotes. One that isn't closed stops at the
    /// end of its line, so a stray quote doesn't colour everything after it.
    fn quoted(&self, quote: char) -> usize {
        let r = self.rest();
        let mut skip = false;
        for (i, c) in r.char_indices().skip(1) {
            match c {
                _ if skip => skip = false,
                '\\' => skip = true,
                '\n' => return i,
                c if c == quote => return i + c.len_utf8(),
                _ => {}
            }
        }
        r.len()
    }

    fn json(&mut self) {
        while let Some(c) = self.rest().chars().next() {
            match c {
                '"' => {
                    let n = self.quoted('"');
                    let key = self.rest()[n..].trim_start().starts_with(':');
                    self.take(n, if key { Part::Name } else { Part::Text });
                }
                '-' | '0'..='9' => {
                    let n = self.while_is(|c| c.is_ascii_digit() || "+-.eE".contains(c));
                    self.take(n, Part::Number);
                }
                'a'..='z' => self.take(self.while_is(|c| c.is_ascii_alphabetic()), Part::Word),
                '{' | '}' | '[' | ']' | ':' | ',' => self.take(1, Part::Sign),
                _ => self.take(c.len_utf8(), Part::Plain),
            }
        }
    }

    fn xml(&mut self) {
        while !self.rest().is_empty() {
            if self.rest().starts_with("<!--") {
                self.take(self.until("-->"), Part::Comment);
            } else if self.rest().starts_with("<![CDATA[") {
                self.take(self.until("]]>"), Part::Text);
            } else if self.rest().starts_with('<') {
                self.tag();
            } else {
                self.take(self.while_is(|c| c != '<'), Part::Plain);
            }
        }
    }

    fn tag(&mut self) {
        self.take(self.while_is(|c| "<?!/".contains(c)), Part::Sign);
        self.take(
            self.while_is(|c| !c.is_whitespace() && !"<>/?".contains(c)),
            Part::Word,
        );
        while let Some(c) = self.rest().chars().next() {
            match c {
                '>' => return self.take(1, Part::Sign),
                // The tag before was never closed.
                '<' => return,
                '"' | '\'' => {
                    let r = self.rest();
                    let n = r[1..].find(c).map_or(r.len(), |i| i + 2);
                    self.take(n, Part::Text);
                }
                '=' | '/' | '?' => self.take(1, Part::Sign),
                c if c.is_whitespace() => self.take(c.len_utf8(), Part::Plain),
                _ => {
                    let name = self.while_is(|c| !c.is_whitespace() && !"<>=/?\"'".contains(c));
                    self.take(name, Part::Name);
                }
            }
        }
    }

    fn code(&mut self) {
        while let Some(c) = self.rest().chars().next() {
            let r = self.rest();
            let line_start = self.text[..self.at]
                .chars()
                .rev()
                .find(|c| *c == '\n' || !c.is_whitespace())
                .is_none_or(|c| c == '\n');
            let after_space = self.text[..self.at]
                .chars()
                .next_back()
                .is_none_or(char::is_whitespace);
            if r.starts_with("//") && !self.text[..self.at].ends_with(':')
                || r.starts_with("-- ") && after_space
                || r.starts_with("# ") && after_space
                || r.starts_with("#!") && line_start
            {
                self.take(self.while_is(|c| c != '\n'), Part::Comment);
            } else if r.starts_with("/*") {
                self.take(self.until("*/"), Part::Comment);
            } else if matches!(c, '"' | '`') {
                self.take(self.quoted(c), Part::Text);
            } else if c == '\'' {
                self.apostrophe();
            } else if c.is_ascii_digit() {
                let n = self.while_is(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'));
                self.take(n, Part::Number);
            } else if c.is_alphabetic() || c == '_' {
                let n = self.while_is(|c| c.is_alphanumeric() || c == '_');
                let word = &r[..n];
                let known = KEYWORDS.contains(&word) || SQL.contains(&word);
                self.take(n, if known { Part::Word } else { Part::Plain });
            } else if c.is_ascii_punctuation() {
                self.take(1, Part::Sign);
            } else {
                self.take(c.len_utf8(), Part::Plain);
            }
        }
    }

    /// A quoted text, unless it is a lifetime (`'a`) or the like with no closing quote.
    fn apostrophe(&mut self) {
        let lifetime = self.text[..self.at].ends_with(['&', '<']);
        let n = self.quoted('\'');
        if !lifetime && n > 1 && self.rest()[..n].ends_with('\'') {
            self.take(n, Part::Text);
        } else {
            self.take(1, Part::Sign);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(text: &str, part: Part) -> Vec<&str> {
        let lang = detect(text).expect("structured");
        parts(text, lang)
            .into_iter()
            .filter(|(_, p)| *p == part)
            .map(|(r, _)| &text[r])
            .collect()
    }

    #[test]
    fn json_xml_and_code_are_told_from_words() {
        assert_eq!(detect(r#" {"a": [1, true]} "#), Some(Lang::Json));
        assert_eq!(detect("<a href='x'>y</a>"), Some(Lang::Xml));
        assert_eq!(detect("<?xml version=\"1.0\"?><a/>"), Some(Lang::Xml));
        assert_eq!(detect("fn main() {\n}"), Some(Lang::Code));
        assert_eq!(detect("SELECT a\nFROM b"), Some(Lang::Code));
        for t in [
            "",
            "<",
            "Hi,\n\nthank you for your message.",
            "[see the notes]",
            "From Monday on, we use the new room; please tell the others.",
            "x < y and y > z",
            "Import the file, then let me know.",
        ] {
            assert_eq!(detect(t), None, "{t}");
        }
    }

    #[test]
    fn json_keys_differ_from_values() {
        let t = r#"{"name": "a \"b\"", "n": -1.5e3, "ok": true}"#;
        assert_eq!(pick(t, Part::Name), [r#""name""#, r#""n""#, r#""ok""#]);
        assert_eq!(pick(t, Part::Text), [r#""a \"b\"""#]);
        assert_eq!(pick(t, Part::Number), ["-1.5e3"]);
        assert_eq!(pick(t, Part::Word), ["true"]);
    }

    #[test]
    fn xml_tags_attributes_and_comments_are_found() {
        let t = "<!-- hi --><a b=\"c > d\">text</a>";
        assert_eq!(pick(t, Part::Word), ["a", "a"]);
        assert_eq!(pick(t, Part::Name), ["b"]);
        assert_eq!(pick(t, Part::Text), ["\"c > d\""]);
        assert_eq!(pick(t, Part::Comment), ["<!-- hi -->"]);
        assert_eq!(pick(t, Part::Plain).last(), Some(&"text"));
    }

    #[test]
    fn code_has_keywords_texts_numbers_and_comments() {
        let t = "// note\nfn f<'a>(x: &'a str) {\n    let n = 0x1F; // \"no\"\n    g(\"let\");\n}";
        assert_eq!(pick(t, Part::Comment), ["// note", "// \"no\""]);
        assert_eq!(pick(t, Part::Word), ["fn", "let"]);
        assert_eq!(pick(t, Part::Text), ["\"let\""]);
        assert_eq!(pick(t, Part::Number), ["0x1F"]);
        let url = "let a = b;\nlet u = http://x.y;";
        assert!(pick(url, Part::Comment).is_empty());
    }

    #[test]
    fn every_character_stays_even_in_broken_text() {
        for t in [
            "{\"a\": \"ā",
            "<a b='ž",
            "<a <b>",
            "fn ā() { \"ž\n 'x\\",
            "/* open €",
            "'",
            "<!--",
            "\"\\",
        ] {
            for lang in [Lang::Json, Lang::Xml, Lang::Code] {
                let mut at = 0;
                for (r, _) in parts(t, lang) {
                    assert_eq!(r.start, at, "{t}");
                    at = r.end;
                }
                assert_eq!(at, t.len(), "{t}");
            }
        }
    }
}
