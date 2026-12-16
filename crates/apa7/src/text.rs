//! Small text helpers shared by the checks: name normalisation, years, tokens.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Regex fragment for a citation year: `2020`, `2020a`, `n.d.`, `n.d.-a`, `in press`.
pub const YEAR: &str = r"(?:(?:1[6-9]|20)\d{2}[a-z]?|n\.\s?d\.(?:-[a-z])?|in press(?:-[a-z])?)";

/// Character index of byte offset `b` in `s`.
pub fn char_idx(s: &str, b: usize) -> usize {
    s[..b].chars().count()
}

pub fn word_count(s: &str) -> usize {
    s.split_whitespace().count()
}

/// A letter in lower case as it is alphabetized in English: "Ł" with l and "Ø" with o. Taking accents off does not change these, as
/// their stroke is part of the letter.
pub fn plain_lower(c: char) -> String {
    let lower: String = c.to_lowercase().collect();
    let plain = match lower.as_str() {
        "ł" => "l",
        "ø" => "o",
        "đ" | "ð" => "d",
        "ħ" => "h",
        "ı" => "i",
        "ŧ" => "t",
        "ŋ" => "n",
        "ß" => "ss",
        "æ" => "ae",
        "œ" => "oe",
        "þ" => "th",
        _ => return lower,
    };
    plain.to_string()
}

/// Normalises a name for matching: strips diacritics and apostrophes, lowercases,
/// turns `&` into "and", keeps hyphens, and collapses everything else to single spaces.
pub fn normalize_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pending_space = false;
    let push_word = |out: &mut String, pending: &mut bool, w: &str| {
        if *pending && !out.is_empty() {
            out.push(' ');
        }
        *pending = false;
        out.push_str(w);
    };
    for c in s.nfkd() {
        if is_combining_mark(c) {
            continue;
        }
        match c {
            '\'' | '\u{2019}' | '\u{2018}' | '`' | '\u{b4}' => {}
            '-' | '\u{2010}' | '\u{2011}' | '\u{2013}' => {
                out.push('-');
                pending_space = false;
            }
            '&' => {
                pending_space = true;
                push_word(&mut out, &mut pending_space, "and");
                pending_space = true;
            }
            c if c.is_alphanumeric() => {
                let lower = plain_lower(c);
                push_word(&mut out, &mut pending_space, &lower);
            }
            _ => pending_space = true,
        }
    }
    out
}

/// A parsed citation year.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct YearTok {
    /// `2020`, `n.d.` or `in press`.
    pub base: String,
    /// Same-author same-year letter, such as `a` in `2020a`.
    pub letter: Option<char>,
}

impl YearTok {
    pub fn parse(s: &str) -> Option<YearTok> {
        let t = s.trim().to_lowercase();
        if t.starts_with(|c: char| c.is_ascii_digit()) {
            let base: String = t.chars().take(4).collect();
            if base.len() != 4 || !base.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let letter = t.chars().nth(4).filter(|c| c.is_ascii_lowercase());
            return Some(YearTok { base, letter });
        }
        let compact: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        let (base, rest) = match compact.strip_prefix("n.d.") {
            Some(r) => ("n.d.", r),
            None => ("in press", compact.strip_prefix("inpress")?),
        };
        let letter = rest
            .strip_prefix('-')
            .and_then(|r| r.chars().next())
            .filter(|c| c.is_ascii_lowercase());
        Some(YearTok {
            base: base.to_string(),
            letter,
        })
    }

    pub fn display(&self) -> String {
        match self.letter {
            None => self.base.clone(),
            Some(l) if self.base.starts_with(|c: char| c.is_ascii_digit()) => {
                format!("{}{}", self.base, l)
            }
            Some(l) => format!("{}-{}", self.base, l),
        }
    }
}

/// A whitespace-separated token with byte offsets into the paragraph text.
#[derive(Debug, Clone, Copy)]
pub struct Tok<'a> {
    pub s: &'a str,
    pub start: usize,
    pub end: usize,
}

/// Splits `s` on whitespace; offsets are shifted by `offset`.
pub fn tokens(s: &str, offset: usize) -> Vec<Tok<'_>> {
    let mut v = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in s.char_indices() {
        if c.is_whitespace() {
            if let Some(st) = start.take() {
                v.push(Tok {
                    s: &s[st..i],
                    start: offset + st,
                    end: offset + i,
                });
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(st) = start {
        v.push(Tok {
            s: &s[st..],
            start: offset + st,
            end: offset + s.len(),
        });
    }
    v
}

pub fn trim_comma(t: &str) -> &str {
    t.trim_end_matches([',', ';'])
}

pub fn strip_possessive(t: &str) -> &str {
    for suf in ["'s", "\u{2019}s"] {
        if let Some(r) = t.strip_suffix(suf) {
            return r;
        }
    }
    if t.ends_with("s'") || t.ends_with("s\u{2019}") {
        let cut = t.char_indices().last().map_or(t.len(), |(i, _)| i);
        return &t[..cut];
    }
    t
}

/// A capitalised word that can be part of a name: letters, hyphens, apostrophes, periods.
pub fn is_name_word(t: &str) -> bool {
    let Some(f) = t.chars().next() else {
        return false;
    };
    f.is_uppercase()
        && t.chars().any(char::is_alphabetic)
        && t.chars()
            .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '\u{2019}' | '.'))
}

pub fn is_particle(t: &str) -> bool {
    matches!(
        t,
        "van"
            | "von"
            | "de"
            | "der"
            | "den"
            | "da"
            | "di"
            | "du"
            | "la"
            | "le"
            | "del"
            | "della"
            | "des"
            | "ten"
            | "ter"
            | "y"
    )
}

/// Small words that may sit inside a group author's name.
pub fn is_group_word(t: &str) -> bool {
    matches!(t, "of" | "for" | "on" | "the" | "and" | "&")
}

pub fn is_etal(t: &str) -> bool {
    matches!(
        t,
        "et" | "et." | "al" | "al." | "etal" | "etal." | "et.al." | "et.al"
    )
}

/// Analysis of a run of author tokens (from a citation).
#[derive(Debug, Clone)]
pub struct AuthorRun {
    /// Normalised first author (everything before the first separator).
    pub first_key: String,
    /// Normalised whole author text (for group authors).
    pub full_key: String,
    /// Number of authors named.
    pub count: usize,
    pub et_al: bool,
    /// Byte span of a `&` token, if any.
    pub amp: Option<(usize, usize)>,
    /// Byte span of an "and" token, if any.
    pub and_word: Option<(usize, usize)>,
    /// Byte span of the whole run.
    pub start: usize,
    pub end: usize,
}

pub fn analyze_authors(toks: &[Tok]) -> AuthorRun {
    let mut groups: Vec<Vec<&str>> = vec![Vec::new()];
    let mut et_al = false;
    let mut amp = None;
    let mut and_word = None;
    let mut full: Vec<&str> = Vec::new();
    fn new_group(groups: &mut Vec<Vec<&str>>) {
        if groups.last().is_some_and(|g| !g.is_empty()) {
            groups.push(Vec::new());
        }
    }
    for t in toks {
        let c = strip_possessive(trim_comma(t.s));
        if c == "&" {
            amp = Some((t.start, t.end));
            full.push(c);
            new_group(&mut groups);
        } else if c == "and" {
            and_word = Some((t.start, t.end));
            full.push(c);
            new_group(&mut groups);
        } else if is_etal(c) {
            et_al = true;
            new_group(&mut groups);
        } else {
            full.push(c);
            if let Some(g) = groups.last_mut() {
                g.push(c);
            }
            if t.s.ends_with(',') {
                new_group(&mut groups);
            }
        }
    }
    groups.retain(|g| !g.is_empty());
    AuthorRun {
        first_key: groups
            .first()
            .map(|g| normalize_name(&g.join(" ")))
            .unwrap_or_default(),
        full_key: normalize_name(&full.join(" ")),
        count: groups.len(),
        et_al,
        amp,
        and_word,
        start: toks.first().map_or(0, |t| t.start),
        end: toks.last().map_or(0, |t| t.end),
    }
}

/// Initials of a group author name, skipping small words: "American Psychological
/// Association" gives "apa".
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter(|w| !is_group_word(&w.to_lowercase()) && w.to_lowercase() != "in")
        .filter_map(|w| w.chars().find(|c| c.is_alphabetic()))
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_diacritics_and_hyphens() {
        assert_eq!(normalize_name("Núñez-Ortega"), "nunez-ortega");
        assert_eq!(normalize_name("Nunez\u{2013}Ortega"), "nunez-ortega");
        assert_eq!(normalize_name("O\u{2019}Brien"), "obrien");
        assert_eq!(normalize_name("Smith & Jones"), "smith and jones");
        assert_eq!(normalize_name("  Müller  "), "muller");
        for (name, plain) in [("Łukasik", "lukasik"), ("Østergård", "ostergard"), ("Đorđević", "dordevic"), ("Weiß", "weiss"), ("Ærø", "aero")] {
            assert_eq!(normalize_name(name), plain);
        }
    }

    #[test]
    fn parses_years() {
        assert_eq!(YearTok::parse("2020a").unwrap().display(), "2020a");
        assert_eq!(YearTok::parse("n.d.").unwrap().base, "n.d.");
        assert_eq!(YearTok::parse("n.d.-b").unwrap().letter, Some('b'));
        assert_eq!(YearTok::parse("in press").unwrap().base, "in press");
        assert!(YearTok::parse("data").is_none());
    }

    #[test]
    fn author_runs() {
        let s = "Smith, Jones, & Lee";
        let run = analyze_authors(&tokens(s, 0));
        assert_eq!(run.count, 3);
        assert_eq!(run.first_key, "smith");
        assert!(run.amp.is_some());
        let s = "Smith et al.";
        let run = analyze_authors(&tokens(s, 0));
        assert!(run.et_al);
        assert_eq!(run.count, 1);
    }

    #[test]
    fn group_initials() {
        assert_eq!(initials("American Psychological Association"), "apa");
        assert_eq!(initials("National Institute of Mental Health"), "nimh");
    }
}
