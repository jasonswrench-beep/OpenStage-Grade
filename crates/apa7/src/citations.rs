//! In-text citations: finding them, checking their form, and matching them to the
//! reference list.

use crate::references::RefEntry;
use crate::rules::{make, make_fix};
use crate::structure::Structure;
use crate::text::{
    analyze_authors, is_etal, is_group_word, is_name_word, is_particle, normalize_name,
    strip_possessive, tokens, trim_comma, word_count, AuthorRun, Tok, YearTok, YEAR,
};
use crate::{Document, Finding};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// Not the end of "interpersonal communication".
static PERSONAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bpersonal communication\b").unwrap());
static PAREN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()]*)\)").unwrap());
static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:see also|see|e\.g\.,?|i\.e\.,?|cf\.|as cited in|for example,|for a review,? see|also)\s+)+").unwrap()
});
static PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^(?P<auth>[^\d()][^()]*?)(?P<sep>,\s*|\s+)(?P<years>{YEAR}(?:,\s*{YEAR})*)(?P<rest>.*)$"
    ))
    .unwrap()
});
static YEAR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(YEAR).unwrap());
static NARR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"\((?P<years>{YEAR}(?:,\s*{YEAR})*)(?P<rest>,[^()]*)?\)"
    ))
    .unwrap()
});
static ABBR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]+)\]").unwrap());
static LOCATOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:pp?|paras?|chap|ch|sec|vol)\.\s*\d|\u{b6}|\b(?:page|pages|chapter|section|slide|table|figure|line|lines)\s+\d|\b\d{1,2}:\d{2}").unwrap()
});
static BARE_LOCATOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*(?:pp?|paras?)\.\s*\d").unwrap());
static ETAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bet(\.)?(\s*)al\b(\.)?").unwrap());
static QUOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("\"([^\"]+)\"|\u{201c}([^\u{201d}]+)\u{201d}").unwrap());
static SENTENCE_BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[.!?][\"\u{201d}]?\\s+\\p{Lu}").unwrap());

/// First words that cannot start an author name in parentheses.
const NON_AUTHOR: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "spring",
    "summer",
    "fall",
    "autumn",
    "winter",
    "table",
    "figure",
    "appendix",
    "chapter",
    "section",
    "note",
    "step",
    "phase",
    "wave",
    "study",
    "experiment",
    "grade",
    "year",
    "fiscal",
    "fy",
    "since",
    "until",
    "before",
    "after",
    "circa",
    "approximately",
    "about",
    "around",
    "from",
    "through",
    "during",
    "in",
    "on",
    "at",
    "by",
    "age",
    "ages",
    "class",
    "cohort",
    "term",
    "semester",
    "quarter",
    "version",
    "edition",
];

/// Capitalised words that often start a sentence before a narrative citation.
const STARTERS: &[&str] = &[
    "in",
    "as",
    "the",
    "this",
    "that",
    "these",
    "those",
    "however",
    "according",
    "when",
    "while",
    "for",
    "although",
    "though",
    "both",
    "later",
    "similarly",
    "like",
    "unlike",
    "following",
    "recently",
    "here",
    "also",
    "a",
    "an",
    "and",
    "but",
    "yet",
    "so",
    "then",
    "thus",
    "further",
    "furthermore",
    "moreover",
    "finally",
    "first",
    "second",
    "third",
    "indeed",
    "notably",
    "specifically",
    "likewise",
    "conversely",
    "meanwhile",
    "earlier",
    "today",
    "since",
    "because",
    "after",
    "before",
    "during",
    "with",
    "without",
    "by",
    "from",
    "at",
    "on",
    "of",
    "if",
    "our",
    "their",
    "his",
    "her",
    "its",
    "my",
    "we",
    "they",
    "it",
    "there",
    "where",
    "what",
    "which",
    "who",
    "why",
    "how",
    "study",
    "studies",
    "research",
    "data",
    "results",
    "work",
    "report",
    "researchers",
    "authors",
    "author",
    "even",
    "only",
    "still",
    "instead",
    "overall",
    "one",
    "two",
    "another",
    "other",
    "some",
    "many",
    "most",
    "each",
    "every",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Parenthetical,
    Narrative,
}

/// One author-year unit of an in-text citation.
#[derive(Debug, Clone)]
pub struct Cite {
    pub para: usize,
    pub kind: Kind,
    /// Byte span of the whole unit, for messages and highlighting.
    pub start: usize,
    pub end: usize,
    /// Possible author runs, longest first. Parenthetical citations have one.
    pub runs: Vec<AuthorRun>,
    /// Index into `runs` to use when nothing matches the reference list.
    pub fallback: usize,
    pub year: YearTok,
    pub has_locator: bool,
}

/// A parenthesised stretch of text: `( ... )`.
#[derive(Debug, Clone)]
pub struct Group {
    pub start: usize,
    pub end: usize,
    pub is_citation: bool,
    pub has_locator: bool,
}

#[derive(Debug, Default)]
struct ParaScan {
    cites: Vec<Cite>,
    groups: Vec<Group>,
}

fn looks_like_authors(s: &str) -> bool {
    let s = s.trim();
    // A work with no author is cited by its title: ("Study Shows," 2008) or, set in italics, (Overview of Amendment 64, 2012).
    if s.len() <= 150 && s.starts_with(['"', '\u{201c}']) {
        let inner = s.trim_matches(|c: char| matches!(c, '"' | '\u{201c}' | '\u{201d}' | ',') || c.is_whitespace());
        return inner.starts_with(char::is_uppercase) && inner.split_whitespace().count() <= 12;
    }
    if s.chars().any(|c| c.is_ascii_digit()) {
        let toks: Vec<&str> = s.split_whitespace().map(trim_comma).collect();
        return s.len() <= 150
            && toks.len() >= 3
            && is_name_word(toks[0])
            && !NON_AUTHOR.contains(&toks[0].to_lowercase().as_str())
            && toks.iter().all(|t| is_name_word(t) || is_particle(t) || is_group_word(t) || t.chars().all(|c| c.is_ascii_digit()));
    }
    if s.is_empty() || s.len() > 150 {
        return false;
    }
    let toks: Vec<&str> = s.split_whitespace().collect();
    if toks.len() > 15 {
        return false;
    }
    let first = trim_comma(toks[0]);
    if !(is_name_word(first) || is_particle(first))
        || NON_AUTHOR.contains(&first.to_lowercase().as_str())
    {
        return false;
    }
    toks.iter().any(|t| is_name_word(trim_comma(t)))
        && toks.iter().all(|t| {
            let c = strip_possessive(trim_comma(t));
            is_name_word(c) || is_particle(c) || is_group_word(c) || is_etal(c) || c.is_empty()
        })
}

fn scan_paragraph(
    para: usize,
    text: &str,
    abbrs: &mut HashMap<String, String>,
    out: &mut Vec<Finding>,
) -> ParaScan {
    let mut scan = ParaScan::default();

    // Parenthetical citations.
    for m in PAREN.captures_iter(text) {
        let whole = m.get(0).unwrap();
        let inner = m.get(1).unwrap();
        let mut group = Group {
            start: whole.start(),
            end: whole.end(),
            is_citation: false,
            has_locator: LOCATOR.is_match(inner.as_str()),
        };
        if PERSONAL.is_match(inner.as_str()) {
            group.is_citation = true;
            scan.groups.push(group);
            continue;
        }
        let mut offset = inner.start();
        for part in inner.as_str().split(';') {
            let mut part_start = offset;
            offset += part.len() + 1;
            // Secondary source: only the work after "as cited in" needs a reference entry.
            let part = match part.find("as cited in") {
                Some(k) if k > 0 => {
                    part_start += k;
                    &part[k..]
                }
                _ => part,
            };
            let lead = part.len() - part.trim_start().len();
            let trimmed = part.trim();
            let pre = PREFIX.find(trimmed).map_or(0, |p| p.end());
            let body = &trimmed[pre..];
            let body_start = part_start + lead + pre;
            let Some(c) = PART.captures(body) else {
                continue;
            };
            let rest = c.name("rest").map_or("", |r| r.as_str());
            if !(rest.trim().is_empty() || rest.trim_start().starts_with(',')) {
                continue;
            }
            let auth = c.name("auth").unwrap();
            // Group author abbreviations: "American Psychological Association [APA]".
            let mut auth_text = auth.as_str().to_string();
            if let Some(a) = ABBR.captures(auth.as_str()) {
                let full = ABBR.replace_all(auth.as_str(), "");
                abbrs.insert(normalize_name(&a[1]), normalize_name(&full));
                auth_text = ABBR
                    .replace_all(auth.as_str(), |cap: &regex::Captures| {
                        " ".repeat(cap[0].len())
                    })
                    .into_owned();
            }
            if !looks_like_authors(&auth_text) {
                continue;
            }
            group.is_citation = true;
            let toks = tokens(&auth_text, body_start + auth.start());
            let mut run = analyze_authors(&toks);
            // A quoted title is not a list of names: its "and" stays, and its comma goes inside the closing quotation mark.
            let titled = auth.as_str().trim_start().starts_with(['"', '\u{201c}']);
            if titled {
                run.and_word = None;
                run.amp = None;
            }
            let unit_end = body_start + body.trim_end().len();
            let has_locator = LOCATOR.is_match(rest);
            let comma_in_quote = titled && auth.as_str().trim_end().trim_end_matches(['"', '\u{201d}']).ends_with(',');
            if !c["sep"].contains(',') && !comma_in_quote {
                out.push(make(
                    "cite.missing-comma",
                    Some(para),
                    text,
                    Some((body_start, unit_end)),
                    format!(
                        "Add a comma between the author and the year: ({}, {}{}).",
                        c["auth"].trim_end(),
                        &c["years"],
                        rest.trim_end()
                    ),
                ));
            }
            for y in YEAR_RE.find_iter(&c["years"]) {
                if let Some(year) = YearTok::parse(y.as_str()) {
                    scan.cites.push(Cite {
                        para,
                        kind: Kind::Parenthetical,
                        start: body_start,
                        end: unit_end,
                        runs: vec![run.clone()],
                        fallback: 0,
                        year,
                        has_locator,
                    });
                }
            }
        }
        scan.groups.push(group);
    }

    // Narrative citations: Name (2020), Name and Name (2020), Name et al. (2020).
    for m in NARR.captures_iter(text) {
        let whole = m.get(0).unwrap();
        if m.name("rest")
            .is_some_and(|r| r.as_str().contains("as cited in"))
        {
            // "Hargrove (1998, as cited in Lindell, 2019)": handled as a parenthetical.
            continue;
        }
        let before = &text[..whole.start()];
        let toks = tokens(before, 0);
        let mut run: Vec<Tok> = Vec::new();
        let mut abbr: Option<String> = None;
        for (k, tok) in toks.iter().rev().take(16).enumerate() {
            let c = trim_comma(tok.s);
            let c2 = strip_possessive(c);
            if k == 0 && c2.starts_with('[') && c2.ends_with(']') && abbr.is_none() {
                abbr = Some(c2.trim_matches(['[', ']']).to_string());
                continue;
            }
            // "(Krull and Robicheau (2020))": the first name stands right after the outer parenthesis.
            if let Some(name) = c.strip_prefix('(').filter(|n| is_name_word(n) && !run.is_empty()) {
                run.push(Tok { s: name, start: tok.start + 1, end: tok.start + 1 + name.len() });
                break;
            }
            let ends_sentence = tok.s.ends_with(['.', '!', '?', ':', ';'])
                && !is_etal(c2)
                && c2.chars().count() > 2;
            if run.is_empty() {
                if !(is_name_word(c2) || is_etal(c2)) || ends_sentence {
                    break;
                }
            } else if ends_sentence
                || !(is_name_word(c)
                    || c == "&"
                    || c == "and"
                    || is_etal(c)
                    || is_particle(c)
                    || is_group_word(c))
            {
                break;
            }
            run.push(*tok);
        }
        run.reverse();
        // Drop leading small words.
        while run.first().is_some_and(|t| {
            let c = trim_comma(t.s);
            is_group_word(c) || is_etal(c)
        }) {
            run.remove(0);
        }
        if run.is_empty() {
            let mut g = Group {
                start: whole.start(),
                end: whole.end(),
                is_citation: false,
                has_locator: false,
            };
            g.has_locator = m.name("rest").is_some_and(|r| LOCATOR.is_match(r.as_str()));
            scan.groups.push(g);
            continue;
        }
        let mut runs = Vec::new();
        let mut fallback = None;
        for i in 0..run.len() {
            let c = trim_comma(run[i].s);
            let inside_name = i > 0 && is_particle(trim_comma(run[i - 1].s));
            if !(is_name_word(c) || is_particle(c)) || inside_name {
                continue;
            }
            if fallback.is_none()
                && !STARTERS.contains(&strip_possessive(c).to_lowercase().as_str())
            {
                fallback = Some(runs.len());
            }
            runs.push(analyze_authors(&run[i..]));
        }
        let Some(fallback) = fallback else {
            scan.groups.push(Group {
                start: whole.start(),
                end: whole.end(),
                is_citation: false,
                has_locator: false,
            });
            continue;
        };
        if let Some(a) = &abbr {
            abbrs.insert(normalize_name(a), runs[fallback].full_key.clone());
        }
        let has_locator = m.name("rest").is_some_and(|r| LOCATOR.is_match(r.as_str()));
        scan.groups.push(Group {
            start: whole.start(),
            end: whole.end(),
            is_citation: true,
            has_locator,
        });
        for y in YEAR_RE.find_iter(&m["years"]) {
            if let Some(year) = YearTok::parse(y.as_str()) {
                let start = runs[fallback].start;
                scan.cites.push(Cite {
                    para,
                    kind: Kind::Narrative,
                    start,
                    end: whole.end(),
                    runs: runs.clone(),
                    fallback,
                    year,
                    has_locator,
                });
            }
        }
    }
    scan.groups.sort_by_key(|g| g.start);
    scan.cites.sort_by_key(|c| c.start);
    scan
}

/// "et al." spelled wrong, anywhere in running text.
fn check_etal(para: usize, text: &str, out: &mut Vec<Finding>) {
    for c in ETAL.captures_iter(text) {
        let whole = c.get(0).unwrap();
        let ok = c.get(1).is_none() && &c[2] == " " && c.get(3).is_some();
        if !ok {
            out.push(make_fix(
                "cite.et-al-format",
                Some(para),
                text,
                (whole.start(), whole.end()),
                format!("\"{}\" should be written \"et al.\" (no period after \"et\", a period after \"al\").", whole.as_str()),
                "et al.".to_string(),
            ));
        }
    }
}

/// Whether quoted words name a work ("Wearing Your Values," "Chocolate Fudge Brownie") rather than quote one: two or more
/// words, each longer word capitalized.
fn title_like(inner: &str) -> bool {
    let ws: Vec<&str> = inner.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).filter(|w| !w.is_empty()).collect();
    ws.len() >= 2 && ws.iter().filter(|w| w.chars().count() >= 4).all(|w| w.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit()))
}

/// Quotations: page numbers and the 40-word block quote limit.
fn check_quotes(para: usize, text: &str, scan: &ParaScan, out: &mut Vec<Finding>) {
    for m in QUOTE.find_iter(text) {
        let (qs, qe) = (m.start(), m.end());
        let words = word_count(m.as_str());
        if words >= 40 {
            out.push(make(
                "cite.long-quote",
                Some(para),
                text,
                Some((qs, qe)),
                format!("This quotation is {words} words long. Quotations of 40 words or more go in an indented block without quotation marks."),
            ));
        }
        // Sentence end after the quotation, ignoring periods inside parentheses.
        let mut depth = 0i32;
        // A quotation that ends its own sentence ("...everything.") closes the sentence,
        // unless a citation follows right away.
        let inner = m.as_str().trim_end_matches(['"', '\u{201d}']);
        let closes = inner.ends_with(['.', '!', '?']) && !text[qe..].trim_start().starts_with('(');
        let mut se = if closes { qe } else { text.len() };
        for (i, ch) in text[qe..].char_indices().take_while(|_| !closes) {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                '.' | '!' | '?' if depth <= 0 => {
                    se = qe + i;
                    break;
                }
                _ => {}
            }
        }
        // Only a quotation of a source needs a page: not a title in a citation ("Study Shows," 2008, para. 8), not a title
        // named in the sentence (a song, an article), and not a word or two in quotation marks unless a citation follows at once.
        let cited_at_once = text[qe..].trim_start().starts_with('(');
        let in_group = scan.groups.iter().any(|g| g.start < qs && qe <= g.end);
        let quoted = inner.trim_start_matches(['"', '\u{201c}']);
        if in_group || title_like(quoted) || (!cited_at_once && words <= 3) {
            continue;
        }
        let mut verdict: Option<bool> = None; // Some(true) = has locator
        for g in scan.groups.iter().filter(|g| g.start >= qe && g.start < se) {
            if g.has_locator || BARE_LOCATOR.is_match(&text[g.start + 1..g.end]) {
                verdict = Some(true);
                break;
            }
            if g.is_citation {
                verdict = Some(false);
                break;
            }
        }
        if verdict.is_none() {
            // A narrative citation earlier in the same sentence.
            if let Some(c) = scan.cites.iter().rev().find(|c| {
                c.kind == Kind::Narrative
                    && c.end <= qs
                    && !SENTENCE_BREAK.is_match(&text[c.end..qs])
            }) {
                verdict = Some(c.has_locator);
            }
        }
        if verdict == Some(false) {
            out.push(make(
                "cite.quote-locator",
                Some(para),
                text,
                Some((qs, qe)),
                "This direct quotation is cited without a page number (p. 4) or paragraph number (para. 2).".to_string(),
            ));
        }
    }
}

fn run_keys<'a>(run: &'a AuthorRun, abbrs: &'a HashMap<String, String>) -> Vec<&'a str> {
    let mut k = vec![run.first_key.as_str(), run.full_key.as_str()];
    for key in [&run.full_key, &run.first_key] {
        if let Some(full) = abbrs.get(key) {
            k.push(full);
        }
    }
    k
}

fn key_match(run: &AuthorRun, e: &RefEntry, abbrs: &HashMap<String, String>) -> bool {
    let rk = run_keys(run, abbrs);
    e.keys().iter().any(|ek| !ek.is_empty() && rk.contains(ek))
        // A work with no author is cited by the first words of its title: ("Study Shows," 2008) for
        // "Study shows link between spanking and physical abuse. (2008)".
        || (e.is_group && run.full_key.split(' ').count() >= 2 && e.first_key.starts_with(&format!("{} ", run.full_key)))
}

pub fn check(doc: &Document, st: &Structure, entries: &[RefEntry], out: &mut Vec<Finding>) {
    let mut abbrs = HashMap::new();
    let mut cites: Vec<Cite> = Vec::new();
    for (i, p) in doc.paragraphs.iter().enumerate() {
        if !st.is_text(i) || p.text.trim().is_empty() {
            continue;
        }
        let scan = scan_paragraph(i, &p.text, &mut abbrs, out);
        check_etal(i, &p.text, out);
        // Block quotations (indented paragraphs) have no quotation marks to check.
        if st.is_body_paragraph(doc, i) && p.left_indent_twips.is_none_or(|l| l < 360) {
            check_quotes(i, &p.text, &scan, out);
        }
        cites.extend(scan.cites);
    }

    if cites.is_empty() {
        return;
    }
    if st.refs_label.is_none() {
        out.push(make(
            "refs.missing-list",
            None,
            "",
            None,
            format!(
                "The paper has {} in-text citations but no reference list labeled \"References\".",
                cites.len()
            ),
        ));
    }

    let mut cited: HashSet<usize> = HashSet::new();
    for c in &cites {
        let text = &doc.paragraphs[c.para].text;
        // Pick the author run that matches a reference, if any.
        let mut chosen = c.fallback;
        let mut matches: Vec<usize> = Vec::new();
        for (ri, run) in c.runs.iter().enumerate() {
            let m: Vec<usize> = (0..entries.len())
                .filter(|&k| key_match(run, &entries[k], &abbrs))
                .collect();
            if !m.is_empty() {
                chosen = ri;
                matches = m;
                break;
            }
        }
        let run = &c.runs[chosen];
        let unit_start = if c.kind == Kind::Narrative {
            run.start
        } else {
            c.start
        };
        let span = Some((unit_start, c.end));
        let display = &text[unit_start..c.end];

        if st.refs_label.is_some() {
            if matches.is_empty() {
                out.push(make(
                    "cite.missing-reference",
                    Some(c.para),
                    text,
                    span,
                    format!("The citation \"{display}\" has no matching entry in the reference list. Check the spelling of the author and the year, or add the missing reference."),
                ));
            } else {
                let exact: Vec<usize> = matches
                    .iter()
                    .copied()
                    .filter(|&k| entries[k].year.as_ref().is_none_or(|y| *y == c.year))
                    .collect();
                if exact.is_empty() {
                    let years: Vec<String> = matches
                        .iter()
                        .filter_map(|&k| entries[k].year.as_ref().map(YearTok::display))
                        .collect();
                    out.push(make(
                        "cite.reference-mismatch",
                        Some(c.para),
                        text,
                        span,
                        format!(
                            "The citation \"{display}\" gives the year {}, but the reference list has {} with {}. Make the citation and the reference agree.",
                            c.year.display(),
                            entries[matches[0]].first_display,
                            years.join(", ")
                        ),
                    ));
                }
                cited.extend(if exact.is_empty() { matches } else { exact });
            }
        }

        // Form of the author names.
        if c.kind == Kind::Narrative {
            if let Some(a) = run.amp {
                let msg = "In a narrative citation (names in the sentence), spell out \"and\" instead of using \"&\".".to_string();
                out.push(if text.get(a.0..a.1) == Some("&") {
                    make_fix("cite.narrative-ampersand", Some(c.para), text, a, msg, "and".to_string())
                } else {
                    make("cite.narrative-ampersand", Some(c.para), text, Some(a), msg)
                });
            }
        } else if let Some(a) = run.and_word {
            let is_group = entries
                .iter()
                .any(|e| e.is_group && e.first_key == run.full_key);
            if !is_group {
                let msg = "Inside parentheses, join author names with \"&\" instead of \"and\".".to_string();
                out.push(if text.get(a.0..a.1) == Some("and") {
                    make_fix("cite.parenthetical-and", Some(c.para), text, a, msg, "&".to_string())
                } else {
                    make("cite.parenthetical-and", Some(c.para), text, Some(a), msg)
                });
            }
        }
        if run.count >= 3 && !run.et_al {
            out.push(make(
                "cite.et-al-needed",
                Some(c.para),
                text,
                Some((run.start, run.end)),
                format!("This citation lists {} authors. For three or more authors, APA 7 gives only the first author plus \"et al.\", starting with the first citation.", run.count),
            ));
        }
    }

    // Deduplicate findings for citations that list several years (same span, same rule).
    let mut seen = HashSet::new();
    out.retain(|f| seen.insert((f.rule, f.paragraph, f.start, f.end, f.message.clone())));

    if st.refs_label.is_some() {
        for (k, e) in entries.iter().enumerate() {
            if !cited.contains(&k) {
                let (para, sp) = e.locate(0, e.text[..e.authors_end].trim_end().len());
                out.push(make(
                    "refs.uncited",
                    Some(para),
                    &doc.paragraphs[para].text,
                    Some(sp),
                    format!("The reference for {} is never cited in the paper. Cite it in the text or remove it from the list.", e.label()),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cites(text: &str) -> Vec<Cite> {
        let mut abbrs = HashMap::new();
        scan_paragraph(0, text, &mut abbrs, &mut Vec::new()).cites
    }

    #[test]
    fn parenthetical_forms() {
        let c = cites("Text (Smith, 2020; Lee & Park, 2019a, p. 4; see Brown et al., n.d.).");
        assert_eq!(c.len(), 3);
        assert_eq!(c[0].runs[0].first_key, "smith");
        assert_eq!(c[1].year.display(), "2019a");
        assert!(c[1].has_locator);
        assert_eq!(c[2].runs[0].first_key, "brown");
        assert!(c[2].runs[0].et_al);
    }

    #[test]
    fn narrative_forms() {
        let c = cites(
            "In a later study, Núñez-Ortega and Pike (2020) found it. Smith's (2019) view differs.",
        );
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].runs[c[0].fallback].first_key, "nunez-ortega");
        assert_eq!(c[1].runs[c[1].fallback].first_key, "smith");
    }

    #[test]
    fn ignores_non_citations() {
        for t in [
            "Table 2 (2020 data) shows the trend.",
            "Scores rose (M = 3.2, SD = 0.9) in 2020.",
            "The sample (n = 48) was small (see Appendix B).",
            "Data came from the 2019 survey (Summer 2021) wave.",
            "During Wave 2 (2019) the rate fell.",
            "The rate fell in 2019 (the first wave).",
            "A rise (2019-2020) was seen.",
        ] {
            assert!(cites(t).is_empty(), "false positive in: {t}");
        }
    }

    #[test]
    fn group_author_abbreviation() {
        let mut abbrs = HashMap::new();
        let s = scan_paragraph(
            0,
            "A (American Sleep Research Council [ASRC], 2022). B (ASRC, 2022).",
            &mut abbrs,
            &mut Vec::new(),
        );
        assert_eq!(s.cites.len(), 2);
        assert_eq!(
            s.cites[0].runs[0].full_key,
            "american sleep research council"
        );
        assert_eq!(
            abbrs.get("asrc").map(String::as_str),
            Some("american sleep research council")
        );
    }
}
