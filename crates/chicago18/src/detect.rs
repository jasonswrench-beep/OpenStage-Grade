// SPDX-License-Identifier: Apache-2.0
//! What a Chicago-family paper looks like and where it departs from the pattern, without judging it against a manual.
//!
//! The Chicago engine ([`crate::review`]) and the Turabian engine (the `turabian10` crate) both read papers this way: they find the
//! title page, the body, the notes, the bibliography or reference list, the author-date citations, quotations and numbers, and report
//! each departure as a [`Hit`]. Each engine then decides which hits are findings under its own manual, with its own rule, wording
//! and section number. Nothing here names a manual.

use apa7::{Alignment, Document, Paragraph};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// The citation system an assignment asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    /// Notes and bibliography.
    Notes,
    /// Author-date citations and a reference list.
    AuthorDate,
}

/// The thresholds that differ between the manuals.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub system: System,
    /// The smallest body size, in points, for a font that is not Arial (Arial may be 10 point in both manuals).
    pub font_min: f32,
    /// A run-in quotation at least this many words long should be a block quotation, if set.
    pub long_quote_words: Option<usize>,
    /// A run-in quotation at least this many characters long (about five lines) should be a block quotation, if set.
    pub long_quote_chars: Option<usize>,
    /// Whether the first paragraph after a heading may begin flush left.
    pub flush_after_heading: bool,
}

/// Each kind of departure the reader notices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    // format (Word files)
    Margins,
    Spacing,
    BlockSpacing,
    ListSpacing,
    Indent,
    SpaceIndent,
    TabIndent,
    HardReturn,
    TwoSpaces,
    Justified,
    FontSmall,
    NoPageNumber,
    TitlePageNumbered,
    TitleCenter,
    // notes
    NoteBeforePunct,
    NoteAfterDash,
    NoteOnTitle,
    NotesStacked,
    NotePage,
    Ibid,
    IbidForm,
    IbidAfterSeveral,
    OpCit,
    ShortTitleLong,
    RepeatFull,
    NoteKindsMixed,
    NoteNoEntry,
    // the citation system
    AuthorDateInNotes,
    NotesInAuthorDate,
    // the list
    ListMissing,
    ListLabel,
    ListNewPage,
    ListCenter,
    Hanging,
    Order,
    ThreeEm,
    EntryLikeNote,
    EntryDateOrder,
    EntryJournalNo,
    Doi,
    UrlNoProtocol,
    Shortener,
    RangeHyphen,
    PlaceOfPub,
    Uncited,
    // author-date citations
    CiteComma,
    CitePage,
    CitePageComma,
    CiteAfterPeriod,
    CiteAmp,
    CiteEtAl,
    CiteNoEntry,
    CiteYear,
    // quotations
    LongRunIn,
    BlockMarks,
    PunctOutside,
    QuoteCitePeriod,
    // numbers
    StartNumeral,
    SpellOut,
    Decade,
    Ordinal,
    FromDash,
}

/// One departure: where it is (character offsets in paragraph `paragraph`, or none for the whole paper), a correction when it is
/// certain, a count where several were folded into one, and the words the message needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub kind: Kind,
    pub paragraph: Option<usize>,
    pub span: Option<(usize, usize)>,
    pub fix: Option<String>,
    /// How many there are, where several are reported as one (the first is the one marked).
    pub n: usize,
    /// The words the message quotes: a citation, a label, an entry's author.
    pub what: String,
    /// More words for the message: the expected form, a second name, a measurement.
    pub more: String,
}

fn hit(kind: Kind, paragraph: Option<usize>, span: Option<(usize, usize)>) -> Hit {
    Hit { kind, paragraph, span, fix: None, n: 1, what: String::new(), more: String::new() }
}

impl Hit {
    fn fix(mut self, f: impl Into<String>) -> Self {
        self.fix = Some(f.into());
        self
    }
    fn n(mut self, n: usize) -> Self {
        self.n = n;
        self
    }
    fn what(mut self, w: impl Into<String>) -> Self {
        self.what = w.into();
        self
    }
    fn more(mut self, m: impl Into<String>) -> Self {
        self.more = m.into();
        self
    }
}

// ------------------------------------------------------------------ text helpers

pub fn words(s: &str) -> usize {
    s.split_whitespace().count()
}

/// Character offset of byte offset `b` in `s`.
pub fn ch(s: &str, b: usize) -> usize {
    s[..b].chars().count()
}

/// Byte offset of character offset `c` in `s`.
fn byte_at(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map_or(s.len(), |(b, _)| b)
}

/// The whole paragraph as a character span, without the spaces around it.
pub fn whole(s: &str) -> (usize, usize) {
    let lead = s.chars().take_while(|c| c.is_whitespace()).count();
    (lead, s.trim_end().chars().count().max(lead))
}

/// Lower case, accents and apostrophes dropped, punctuation turned into single spaces.
pub fn fold(s: &str) -> String {
    let mut out = String::new();
    for c in s.nfkd() {
        if is_combining_mark(c) || matches!(c, '\'' | '’' | '‘') {
            continue;
        }
        if c.is_alphanumeric() {
            out.push_str(&apa7::plain_lower(c));
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

/// A title folded for matching, without a leading "a", "an" or "the".
fn title_key(s: &str) -> String {
    let f = fold(s);
    for a in ["the ", "a ", "an "] {
        if let Some(r) = f.strip_prefix(a) {
            return r.to_string();
        }
    }
    f
}

fn blank(p: &Paragraph) -> bool {
    p.text.trim().is_empty()
}

fn ends_sentence(t: &str) -> bool {
    t.trim_end().ends_with(['.', '?', '!', '"', '”', ':', ';', ')'])
}

/// A heading: a heading style, or a short line set apart in bold or centred that does not end like a sentence.
pub fn is_heading(p: &Paragraph) -> bool {
    if p.heading_level.is_some() || p.style.as_deref().is_some_and(|s| s.trim().to_lowercase().starts_with("heading")) {
        return true;
    }
    let t = p.text.trim();
    !t.is_empty() && words(t) <= 12 && !t.ends_with(['.', '?', '!', ',', ';']) && (p.bold == Some(true) || p.alignment == Some(Alignment::Center))
}

fn is_block(p: &Paragraph) -> bool {
    p.left_indent_twips.is_some_and(|x| x >= 500) && p.hanging_indent_twips.unwrap_or(0) < 200
}

static CAPTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:Fig\.|Figure|Table|Map|Plate|Image|Source|Note)\b").unwrap());

fn is_caption(p: &Paragraph) -> bool {
    CAPTION.is_match(p.text.trim_start())
}

/// A note quoted in a message: whole up to 100 characters, else cut at a word near 90 with "…"; no closing period.
fn clip_note(text: &str) -> String {
    let t = text.trim().trim_end_matches('.');
    if t.chars().count() <= 100 {
        return t.to_string();
    }
    let head: String = t.chars().take(90).collect();
    let cut = head.rfind(' ').unwrap_or(head.len());
    format!("{}…", head[..cut].trim_end_matches([',', ';', ':', ' ']))
}

/// The first-line indent Word shows: a hanging indent pulls the first line out whatever the style set.
fn first_line(p: &Paragraph) -> Option<i32> {
    match p.hanging_indent_twips {
        Some(h) if h > 0 => Some(-h),
        _ => p.first_line_indent_twips,
    }
}

fn list_label(text: &str) -> bool {
    matches!(
        text.trim().trim_end_matches(':').trim().to_lowercase().as_str(),
        "bibliography" | "selected bibliography" | "references" | "reference list" | "works cited" | "literature cited" | "sources" | "sources cited" | "works consulted" | "reference" | "work cited" | "sources consulted"
    )
}

fn notes_label(text: &str) -> bool {
    matches!(text.trim().trim_end_matches(':').trim().to_lowercase().as_str(), "notes" | "endnotes" | "end notes")
}

// ------------------------------------------------------------------ the parts of the paper

/// Where the parts of the paper are.
#[derive(Debug, Default)]
pub struct Parts {
    /// The lines before the text: a title page, or the title and name block at the top of the first page.
    pub front: Vec<usize>,
    /// Whether those lines are a page of their own.
    pub title_page: bool,
    pub body_start: usize,
    /// One past the last paragraph of the text.
    pub text_end: usize,
    /// Endnotes typed as paragraphs under a "Notes" label.
    pub typed_notes: Vec<usize>,
    pub label: Option<usize>,
    /// The list's paragraphs, one per entry (an entry broken over two paragraphs is joined in [`Entry`]).
    pub entries: Vec<usize>,
    /// Whether the source says how paragraphs are aligned (a Word file).
    pub formatted: bool,
}

impl Parts {
    /// The paragraphs of the text: no headings, title lines, captions or table cells.
    pub fn body(&self, doc: &Document) -> Vec<usize> {
        (self.body_start..self.text_end)
            .filter(|&i| {
                let p = &doc.paragraphs[i];
                !blank(p) && !is_heading(p) && p.in_table != Some(true) && !is_caption(p)
            })
            .collect()
    }
}

pub fn parts(doc: &Document) -> Parts {
    let ps = &doc.paragraphs;
    let mut st = Parts { formatted: ps.iter().any(|p| p.alignment.is_some()), ..Default::default() };
    st.label = ps.iter().rposition(|p| list_label(&p.text));
    st.text_end = st.label.unwrap_or(ps.len());
    if let Some(n) = (0..st.text_end).rev().find(|&i| notes_label(&ps[i].text)) {
        st.typed_notes = (n + 1..st.text_end).filter(|&i| !blank(&ps[i])).collect();
        st.text_end = n;
    }
    if let Some(l) = st.label {
        let mut k = l + 1;
        while k < ps.len() && !(is_heading(&ps[k]) && ps[k].alignment == Some(Alignment::Center)) {
            if !blank(&ps[k]) {
                // A line that carries on the entry above it (no final period above, or a lower-case or indented start) joins it.
                let carries = st.entries.last().is_some_and(|&prev| {
                    !ps[prev].text.trim_end().ends_with(['.', '?', '!', '/']) || ps[k].text.starts_with(['\t', ' ']) || ps[k].text.trim_start().starts_with(|c: char| c.is_lowercase() || c == '(')
                });
                if !carries {
                    st.entries.push(k);
                }
            }
            k += 1;
        }
    }
    let lines: Vec<usize> = (0..st.text_end).filter(|&i| !blank(&ps[i])).collect();
    // A title page: a few short lines, then a page break.
    let short = |i: usize| words(&ps[i].text) <= 25;
    let first_break = lines.iter().copied().take(10).skip(1).find(|&i| ps[i].new_page == Some(true));
    if let Some(b) = first_break.filter(|&b| lines.iter().take_while(|&&i| i < b).all(|&i| short(i))) {
        st.front = lines.iter().copied().take_while(|&i| i < b).collect();
        st.title_page = true;
        st.body_start = b;
    } else {
        // The title and name lines at the top of the first page: short centred lines, or the short lines before the first long one.
        let centred: Vec<usize> = lines.iter().copied().take_while(|&i| ps[i].alignment == Some(Alignment::Center) && short(i)).take(8).collect();
        st.front = if !centred.is_empty() {
            centred
        } else {
            lines.iter().copied().take_while(|&i| words(&ps[i].text) <= 12 && !ends_sentence(&ps[i].text)).take(6).collect()
        };
        st.body_start = st.front.last().map_or(0, |i| i + 1);
    }
    st.body_start = st.body_start.min(st.text_end);
    st
}

// ------------------------------------------------------------------ list entries

/// One bibliography or reference-list entry.
#[derive(Debug, Clone)]
pub struct Entry {
    pub para: usize,
    /// The entry's text, joined with any paragraph that carries it on.
    pub text: String,
    /// Folded surname (or group) or, for a work with no author, its folded title.
    pub key: String,
    pub by_author: bool,
    /// The author or title as written, as a character span in the paragraph.
    pub lead: (usize, usize),
    pub lead_text: String,
    /// The year right after the author ("Dean, Jodi. 2009."), the author-date order.
    pub year_after_author: Option<String>,
    /// The last year in the entry, the notes-bibliography place for it.
    pub year: Option<String>,
    /// Folded titles: quoted ones, and the words after the author up to the next period.
    pub titles: Vec<String>,
    /// Whether it repeats the author above with a 3-em dash.
    pub dash: bool,
}

static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"["“]([^"”]{2,250})["”]"#).unwrap());
static AD_YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^[^"“]{1,200}?\.\s+(?:\((?:1[5-9]|20)\d{2}\)\s+)?((?:1[5-9]|20)\d{2}[a-z]?|n\.\s?d\.[a-z]?|forthcoming)\.(?:\s|$)"#).unwrap());
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:1[5-9]|20)\d{2}[a-z]?\b").unwrap());

pub fn entries(doc: &Document, st: &Parts) -> Vec<Entry> {
    let ps = &doc.paragraphs;
    let mut out: Vec<Entry> = Vec::new();
    for (k, &i) in st.entries.iter().enumerate() {
        let next = st.entries.get(k + 1).copied().unwrap_or(ps.len());
        let joined: String = (i..next).filter(|&j| !blank(&ps[j]) && !list_label(&ps[j].text)).map(|j| ps[j].text.trim()).collect::<Vec<_>>().join(" ");
        let text = &ps[i].text;
        let t = text.trim_start();
        let off = text.len() - t.len();
        let year_after_author = AD_YEAR.captures(&joined).map(|c| c[1].to_string());
        let year = YEAR.find_iter(joined.split("http").next().unwrap_or(&joined)).last().map(|m| m.as_str().to_string());
        let quoted: Vec<String> = QUOTED.captures_iter(&joined).take(2).map(|c| title_key(&c[1])).collect();
        if t.starts_with(['-', '—', '–', '_']) {
            if let Some(prev) = out.last().cloned() {
                let end = t.find(|c: char| !matches!(c, '-' | '—' | '–' | '_' | '.' | ' ')).unwrap_or(t.len());
                let mut titles = quoted.clone();
                titles.extend(t[end..].split(['.', ':']).next().map(title_key));
                out.push(Entry { para: i, text: joined.clone(), lead: (ch(text, off), ch(text, off + end)), titles, dash: true, year_after_author, year, ..prev });
            }
            continue;
        }
        if t.starts_with(['"', '“']) {
            let close = QUOTED.find(t).map_or(t.len(), |m| m.end());
            let key = title_key(&t[..close]);
            out.push(Entry {
                para: i,
                text: joined.clone(),
                titles: vec![key.clone()],
                key,
                by_author: false,
                lead: (ch(text, off), ch(text, off + close)),
                lead_text: t[..close].to_string(),
                year_after_author,
                year,
                dash: false,
            });
            continue;
        }
        let cut = t.find([',', '.']).unwrap_or(t.len());
        let lead = &t[..cut];
        let by_author = words(lead) <= 5;
        let key = if by_author { fold(lead) } else { title_key(lead) };
        let mut titles = quoted;
        // The title runs from the end of the author's names (the first period after them) to the next period.
        let after = t[cut..].trim_start_matches([',', '.', ' ']);
        let after = if by_author { after.split_once(". ").map_or("", |(_, b)| b) } else { after };
        let after = AD_YEAR.find(&joined).map_or(after, |_| after.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, 'a'..='z' | '.' | ' ' | '(' | ')')));
        if let Some(title) = after.split(['.', ':']).next().filter(|x| !x.trim_start().starts_with(['"', '“']) && words(x) >= 1) {
            titles.push(title_key(title));
        }
        if !by_author {
            titles.push(key.clone());
        }
        titles.retain(|x| !x.is_empty());
        out.push(Entry {
            para: i,
            text: joined.clone(),
            key,
            by_author,
            lead: (ch(text, off), ch(text, off + cut)),
            lead_text: lead.to_string(),
            year_after_author,
            year,
            titles,
            dash: false,
        });
    }
    out
}

// ------------------------------------------------------------------ notes

/// The form a note takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// A full citation: the author's whole name, the title and the facts of publication.
    Full,
    /// A short citation: surname, short title, page.
    Short,
    Ibid,
    /// A comment, a scripture reference, or anything else.
    Other,
}

/// One note as the reader understands it.
#[derive(Debug, Clone)]
pub struct NoteInfo {
    /// The note's text, without a period typed after its number.
    pub text: String,
    /// Where its number stands: the paragraph and character offset.
    pub paragraph: usize,
    pub at: usize,
    pub endnote: bool,
    pub form: Form,
    pub surname: Option<String>,
    /// The title as written and its folded key.
    pub title: Option<String>,
    pub key: Option<String>,
}

static PUB_FACTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^()]*\b(?:1[5-9]|20)\d{2}[a-z]?\)|\bno\.\s*\d|https?://|\bn\.\s?d\.").unwrap());

fn note_info(text: &str, italic: &[(usize, usize)], paragraph: usize, at: usize, endnote: bool) -> NoteInfo {
    let lead = text.len() - text.trim_start_matches(|c: char| c == '.' || c.is_whitespace()).len();
    let t = &text[lead..];
    let lead_chars = ch(text, lead);
    let mut info = NoteInfo { text: t.to_string(), paragraph, at, endnote, form: Form::Other, surname: None, title: None, key: None };
    if t.to_lowercase().starts_with("ibid") {
        info.form = Form::Ibid;
        return info;
    }
    // The title: the first italic stretch, or the first quoted one, whichever comes first.
    let it = italic.iter().map(|&(s, e)| (s.saturating_sub(lead_chars), e.saturating_sub(lead_chars))).find(|&(s, e)| e > s + 1);
    let it = it.map(|(s, e)| (byte_at(t, s), byte_at(t, e)));
    let qt = QUOTED.captures(t).map(|c| (c.get(1).unwrap().start(), c.get(1).unwrap().end()));
    let title = match (it, qt) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (a, b) => a.or(b),
    };
    let author_end = title.map_or_else(|| t.find(", ").unwrap_or(t.len()), |(s, _)| t[..s].rfind(',').unwrap_or(0));
    let author = t[..author_end].trim().trim_end_matches(',').trim();
    let name_like = !author.is_empty()
        && words(author) <= 8
        && !author.chars().any(|c| c.is_ascii_digit())
        && author.split_whitespace().all(|w| w.starts_with(|c: char| c.is_uppercase()) || matches!(w, "and" | "et" | "al." | "de" | "van" | "von" | "da" | "del" | "der" | "la" | "le"));
    if let Some((s, e)) = title {
        let tt = t[s..e].trim().trim_end_matches([',', '.']).trim_end_matches(['"', '”']).trim_end_matches(',');
        info.title = Some(tt.to_string());
        info.key = Some(title_key(tt));
    }
    if !name_like {
        // A work with no author begins with its title.
        if title.is_some_and(|(s, _)| t[..s].trim_matches(|c: char| c == '"' || c == '“' || c.is_whitespace()).is_empty()) {
            info.form = if PUB_FACTS.is_match(t) { Form::Full } else { Form::Short };
        }
        return info;
    }
    let first_author = author.split(" and ").next().unwrap_or(author).split(" et al").next().unwrap_or(author).trim();
    let n = words(first_author);
    if PUB_FACTS.is_match(t) || (n >= 2 && title.is_some()) {
        info.form = Form::Full;
        info.surname = first_author.split_whitespace().last().map(fold);
    } else if n == 1 && (title.is_some() || t[author_end..].trim_start_matches([',', ' ']).starts_with(|c: char| c.is_ascii_digit())) {
        info.form = Form::Short;
        info.surname = Some(fold(first_author));
    }
    info
}

/// The paper's notes in order: Word footnotes and endnotes, or endnotes typed under a "Notes" label.
pub fn notes(doc: &Document, st: &Parts) -> Vec<NoteInfo> {
    if let Some(ns) = doc.notes.as_ref().filter(|n| !n.is_empty()) {
        return ns.iter().map(|n| note_info(&n.text, &n.italic_spans, n.paragraph, n.at, n.endnote)).collect();
    }
    static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\d{1,3}[.)]?\s+").unwrap());
    st.typed_notes
        .iter()
        .map(|&i| {
            let p = &doc.paragraphs[i];
            let cut = NUM.find(&p.text).map_or(0, |m| m.end());
            let shift = ch(&p.text, cut);
            let italic: Vec<(usize, usize)> = p.italic_spans.iter().flatten().map(|&(s, e)| (s.saturating_sub(shift), e.saturating_sub(shift))).collect();
            note_info(&p.text[cut..], &italic, i, 0, true)
        })
        .collect()
}

// ------------------------------------------------------------------ author-date citations

/// One author-date citation: "(Dean 2009, 4)" or "Dean (2009)".
#[derive(Debug, Clone)]
pub struct Cite {
    pub para: usize,
    /// Byte span of the citation in the paragraph: the part inside the parentheses, or the name and the parentheses.
    pub span: (usize, usize),
    pub authors: String,
    /// The folded surname of the first author.
    pub first: String,
    pub year: String,
    pub narrative: bool,
    /// Byte span of a comma between the author and the year.
    pub comma: Option<(usize, usize)>,
    /// Byte span of "p." or "pp." and the space after it.
    pub p_mark: Option<(usize, usize)>,
    /// Byte span of the space between the year and a page that has no comma before it: (Trent 2022 69).
    pub no_page_comma: Option<(usize, usize)>,
    /// Byte span of "&".
    pub amp: Option<(usize, usize)>,
    /// Whether three or more authors are named.
    pub many: bool,
}

static PAREN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()]{1,200})\)").unwrap());
static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:see also|see|cf\.|e\.g\.,?|compare|as cited in|quoted in)\s+").unwrap());
static AD_PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?P<a>[^\d();]+?)(?P<c>\s*,)?\s+(?P<y>(?:1[5-9]|20)\d{2}[a-z]?|n\.\s?d\.[a-z]?|forthcoming)(?:(?P<r>\s*,\s*[^;]*)|(?P<nc>\s+)\d{1,5}(?:[–-]\d{1,5})?)?$").unwrap()
});
static YEAR_FIRST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?P<y>(?:1[5-9]|20)\d{2}[a-z]?|n\.\s?d\.)(?P<r>(?:\s*,\s*[^;]*)?)$").unwrap());
static P_MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bpp?\.\s*").unwrap());

const PARTICLES: [&str; 12] = ["de", "van", "von", "der", "da", "del", "la", "le", "du", "di", "dos", "bin"];

fn name_word(w: &str) -> bool {
    let w = w.trim_matches(|c: char| c == ',' || c == '\'' || c == '’');
    w.starts_with(|c: char| c.is_uppercase()) && w.chars().all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’' | '.'))
}

fn authors_like(a: &str) -> bool {
    let a = a.trim();
    if a.is_empty() || words(a) > 10 || a.starts_with(['"', '“']) && !a.contains(['"', '”']) {
        return false;
    }
    if a.starts_with(['"', '“']) {
        return true;
    }
    name_word(a.split_whitespace().next().unwrap_or(""))
        && a.split_whitespace().all(|w| {
            let w2 = w.trim_matches(',');
            name_word(w2) || matches!(w2, "and" | "&" | "et" | "al." | "al" | "of" | "the" | "for" | "on") || PARTICLES.contains(&w2)
        })
}

/// The folded surname of the first author named.
fn first_surname(a: &str) -> String {
    let a = a.trim();
    if a.starts_with(['"', '“']) {
        return QUOTED.captures(a).map_or_else(|| title_key(a), |c| title_key(&c[1]));
    }
    let mut end = a.len();
    for cut in [" and ", " & ", ",", " et al"] {
        if let Some(k) = a.find(cut) {
            end = end.min(k);
        }
    }
    fold(&a[..end])
}

fn many_authors(a: &str) -> bool {
    let a = a.trim();
    !a.contains("et al") && (a.matches(',').count() >= 2 || (a.contains(',') && (a.contains(" and ") || a.contains(" & "))))
}

pub fn citations(doc: &Document, st: &Parts) -> Vec<Cite> {
    let mut out = Vec::new();
    for i in st.body(doc) {
        let text = &doc.paragraphs[i].text;
        for m in PAREN.captures_iter(text) {
            let inner = m.get(1).unwrap();
            let open = m.get(0).unwrap().start();
            // Narrative: "Dean (2009)" or "Dean (2009, 4)".
            if let Some(y) = YEAR_FIRST.captures(inner.as_str().trim()) {
                let before = &text[..open];
                let toks: Vec<(usize, &str)> = before.split_whitespace().map(|w| (w.as_ptr() as usize - text.as_ptr() as usize, w)).collect();
                let mut run: Vec<(usize, &str)> = Vec::new();
                for &(b, w) in toks.iter().rev().take(8) {
                    let core = w.trim_end_matches(['\'', '’', 's']).trim_end_matches(['\'', '’']);
                    let joins = matches!(w, "and" | "&" | "et" | "al." | "al.’s") || PARTICLES.contains(&w);
                    if run.is_empty() && !name_word(core) {
                        break;
                    }
                    if !run.is_empty() && !(name_word(w) || joins) || w.ends_with([',', '.', ';', ':']) && !w.ends_with("al.") {
                        break;
                    }
                    run.push((b, w));
                }
                run.reverse();
                // "In Democracy and Other Neoliberal Fantasies, Jodi Dean (2009)": the name run starts after the comma.
                while run.first().is_some_and(|(_, w)| matches!(*w, "and" | "&")) {
                    run.remove(0);
                }
                if run.is_empty() {
                    continue;
                }
                let names: Vec<&str> = run.iter().map(|(_, w)| *w).collect();
                let joined = names.join(" ");
                // The surname of the first author: the word before "and", or the last word of a lone name ("Bruno Latour").
                let first_part = joined.split(" and ").next().unwrap_or(&joined).split(" & ").next().unwrap_or(&joined).split(" et al").next().unwrap_or(&joined);
                let surname = first_part.split_whitespace().last().unwrap_or("").trim_end_matches("’s").trim_end_matches("'s");
                if surname.len() < 2 || ["In", "The", "A", "See", "As", "For", "From", "According"].contains(&surname) {
                    continue;
                }
                let r = y.name("r").map_or("", |r| r.as_str());
                let p_mark = P_MARK.find(r).map(|pm| (inner.start() + inner.as_str().find(r).unwrap_or(0) + pm.start(), inner.start() + inner.as_str().find(r).unwrap_or(0) + pm.end()));
                out.push(Cite {
                    para: i,
                    span: (run[0].0, m.get(0).unwrap().end()),
                    authors: joined.clone(),
                    first: fold(surname),
                    year: y["y"].to_string(),
                    narrative: true,
                    comma: None,
                    p_mark,
                    no_page_comma: None,
                    amp: None,
                    many: false,
                });
                continue;
            }
            let mut at = inner.start();
            for raw in inner.as_str().split(';') {
                let s = at;
                at += raw.len() + 1;
                let lead = raw.len() - raw.trim_start().len();
                let mut p0 = s + lead;
                let mut body = raw.trim();
                if let Some(pm) = PREFIX.find(body) {
                    p0 += pm.end();
                    body = &body[pm.end()..];
                }
                let Some(c) = AD_PART.captures(body) else { continue };
                let a = c.name("a").unwrap();
                if !authors_like(a.as_str()) {
                    continue;
                }
                let r = c.name("r");
                out.push(Cite {
                    para: i,
                    span: (p0, p0 + body.len()),
                    authors: a.as_str().trim().to_string(),
                    first: first_surname(a.as_str()),
                    year: c["y"].to_string(),
                    narrative: false,
                    comma: c.name("c").map(|x| (p0 + x.start(), p0 + x.end())),
                    p_mark: r.and_then(|r| P_MARK.find(r.as_str()).map(|pm| (p0 + r.start() + pm.start(), p0 + r.start() + pm.end()))),
                    no_page_comma: c.name("nc").map(|x| (p0 + x.start(), p0 + x.end())),
                    amp: a.as_str().find(" & ").map(|k| (p0 + a.start() + k + 1, p0 + a.start() + k + 2)),
                    many: many_authors(a.as_str()),
                });
            }
        }
    }
    out
}

// ------------------------------------------------------------------ detection

/// Everything the reader notices in the paper, in reading order (findings about the whole paper first).
pub fn detect(doc: &Document, s: &Settings) -> Vec<Hit> {
    let st = parts(doc);
    let ents = entries(doc, &st);
    let notes = notes(doc, &st);
    let cites = citations(doc, &st);
    let mut out = Vec::new();
    format(doc, &st, s, &mut out);
    note_checks(doc, &st, s, &notes, &ents, &mut out);
    system_checks(doc, &st, s, &notes, &cites, &ents, &mut out);
    if s.system == System::AuthorDate {
        cite_checks(doc, &cites, &ents, &mut out);
    }
    list_checks(doc, &st, s, &notes, &ents, &mut out);
    quotations(doc, &st, s, &mut out);
    numbers(doc, &st, &mut out);
    // A habit repeated through the notes and the list (places of publication, hyphens in ranges) is one finding that says how
    // many there are, at the first list entry, rather than a comment on every entry.
    for kind in [Kind::PlaceOfPub, Kind::RangeHyphen, Kind::TwoSpaces] {
        let count = out.iter().filter(|h| h.kind == kind).count();
        if count > 1 {
            let keep = out.iter().position(|h| h.kind == kind && h.fix.is_some()).or_else(|| out.iter().position(|h| h.kind == kind)).unwrap();
            out[keep].n = count;
            let mut i = 0;
            out.retain(|h| {
                i += 1;
                h.kind != kind || i - 1 == keep
            });
        }
    }
    out.sort_by_key(|h| (h.paragraph.map_or(0, |p| p + 1), h.span.map_or(0, |s| s.0)));
    out
}

fn format(doc: &Document, st: &Parts, s: &Settings, out: &mut Vec<Hit>) {
    let ps = &doc.paragraphs;
    if let Some(m) = doc.margins.iter().flatten().find(|m| m.iter().any(|&v| v < 1440 - 30)) {
        let narrow: Vec<String> = ["top", "right", "bottom", "left"].iter().zip(m).filter(|(_, v)| **v < 1410).map(|(side, v)| format!("the {side} margin is {} inch", inches(*v))).collect();
        out.push(hit(Kind::Margins, None, None).what(narrow.join(", ")));
    }
    let body = st.body(doc);
    let prose: Vec<usize> = body.iter().copied().filter(|&i| !is_block(&ps[i])).collect();
    let not_double: Vec<usize> = prose.iter().copied().filter(|&i| ps[i].line_spacing.is_some_and(|x| x < 1.9)).collect();
    if let Some(&i) = not_double.first() {
        out.push(hit(Kind::Spacing, Some(i), Some(whole(&ps[i].text))).n(not_double.len()).what(spacing_name(ps[i].line_spacing.unwrap_or(1.0))));
    }
    if let Some(&i) = body.iter().find(|&&i| is_block(&ps[i]) && ps[i].line_spacing.is_some_and(|x| x > 1.2)) {
        out.push(hit(Kind::BlockSpacing, Some(i), Some(whole(&ps[i].text))));
    }
    let double_entries: Vec<usize> = st.entries.iter().copied().filter(|&i| ps[i].line_spacing.is_some_and(|x| x > 1.2)).collect();
    if let Some(&i) = double_entries.first() {
        out.push(hit(Kind::ListSpacing, Some(i), Some(whole(&ps[i].text))).n(double_entries.len()));
    }
    // A paragraph that follows a block quotation may carry on the sentence, flush left.
    let after_block = |i: usize| i > 0 && (is_block(&ps[i - 1]) || s.flush_after_heading && (i == st.body_start || is_heading(&ps[i - 1])));
    let long_prose: Vec<usize> = prose.iter().copied().filter(|&i| words(&ps[i].text) >= 12 && !after_block(i)).collect();
    let unindented: Vec<usize> = long_prose
        .iter()
        .copied()
        .filter(|&i| first_line(&ps[i]).is_some_and(|x| x < 300) && !ps[i].text.starts_with(['\t', ' ']))
        .collect();
    if let Some(&i) = unindented.first() {
        out.push(hit(Kind::Indent, Some(i), Some(whole(&ps[i].text))).n(unindented.len()));
    }
    if let Some(&i) = prose.iter().find(|&&i| ps[i].text.starts_with("  ")) {
        let n = ps[i].text.chars().take_while(|c| *c == ' ').count();
        out.push(hit(Kind::SpaceIndent, Some(i), Some((0, n))));
    }
    let tabbed: Vec<usize> = prose.iter().copied().filter(|&i| ps[i].text.starts_with('\t')).collect();
    if let Some(&i) = tabbed.first() {
        out.push(hit(Kind::TabIndent, Some(i), Some((0, 1))).n(tabbed.len()));
    }
    // A paragraph mark in the middle of a sentence: the line ends without closing punctuation and the next starts in lower case.
    let broken: Vec<usize> = body
        .windows(2)
        .filter(|w| w[1] == w[0] + 1 && !ends_sentence(&ps[w[0]].text) && ps[w[1]].text.trim_start().starts_with(|c: char| c.is_lowercase()))
        .map(|w| w[0])
        .collect();
    if let Some(&i) = broken.first() {
        let t = &ps[i].text;
        let end = t.trim_end().chars().count();
        out.push(hit(Kind::HardReturn, Some(i), Some((end.saturating_sub(12), end))).n(broken.len()));
    }
    static TWO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"([.?!:][”"’)]?)( {2,})(\S)"#).unwrap());
    for &i in &body {
        let t = &ps[i].text;
        for c in TWO.captures_iter(t) {
            let sp = c.get(2).unwrap();
            out.push(hit(Kind::TwoSpaces, Some(i), Some((ch(t, sp.start()), ch(t, sp.end())))).fix(" "));
        }
    }
    if let Some(&i) = prose.iter().find(|&&i| ps[i].alignment == Some(Alignment::Justify) && words(&ps[i].text) >= 12) {
        out.push(hit(Kind::Justified, Some(i), Some(whole(&ps[i].text))));
    }
    let small = |p: &Paragraph| {
        let arial = p.font.as_deref().is_some_and(|f| f.to_lowercase().contains("arial"));
        p.font_size_pt.is_some_and(|z| z < if arial { 9.9 } else { s.font_min - 0.1 })
    };
    if let Some(&i) = prose.iter().find(|&&i| small(&ps[i])) {
        let p = &ps[i];
        out.push(hit(Kind::FontSmall, Some(i), Some(whole(&p.text))).what(format!("{} point{}", p.font_size_pt.unwrap_or(0.0), p.font.as_deref().map(|f| format!(" {f}")).unwrap_or_default())));
    }
    if let Some(hs) = &doc.headers {
        let numbered = hs.iter().any(|h| h.page_number);
        if !numbered {
            out.push(hit(Kind::NoPageNumber, None, None));
        } else if st.title_page {
            // The title page shows a number when it has no header of its own and the running one is numbered.
            let firsts: Vec<&apa7::Header> = hs.iter().filter(|h| h.first_page).collect();
            let on_title = if firsts.is_empty() { true } else { firsts.iter().any(|h| h.page_number) };
            if on_title {
                out.push(hit(Kind::TitlePageNumbered, st.front.first().copied(), st.front.first().map(|&i| whole(&ps[i].text))));
            }
        }
    }
    if st.title_page && st.formatted {
        if let Some(&i) = st.front.iter().find(|&&i| matches!(ps[i].alignment, Some(Alignment::Left | Alignment::Right | Alignment::Justify))) {
            out.push(hit(Kind::TitleCenter, Some(i), Some(whole(&ps[i].text))));
        }
    }
}

fn spacing_name(x: f32) -> String {
    if x < 1.2 {
        "single-spaced".into()
    } else {
        format!("set at {} lines", (x * 100.0).round() / 100.0)
    }
}

/// Twips as inches for a message: 1080 is "0.75".
pub fn inches(t: i32) -> String {
    let s = format!("{:.2}", f64::from(t) / 1440.0);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The span of the word a note number follows, and the punctuation after it if any.
fn note_span(text: &str, at: usize) -> (usize, usize) {
    let cs: Vec<char> = text.chars().collect();
    let at = at.min(cs.len());
    let mut s = at;
    while s > 0 && !cs[s - 1].is_whitespace() {
        s -= 1;
    }
    let e = if cs.get(at).is_some_and(|c| !c.is_whitespace()) { at + 1 } else { at };
    (s, e.max(s + 1).min(cs.len().max(s)))
}

fn note_checks(doc: &Document, st: &Parts, s: &Settings, notes: &[NoteInfo], ents: &[Entry], out: &mut Vec<Hit>) {
    let ps = &doc.paragraphs;
    let numbered = doc.notes.as_ref().is_some_and(|n| !n.is_empty());
    if numbered {
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        for (k, n) in notes.iter().enumerate() {
            let text = &ps[n.paragraph].text;
            let cs: Vec<char> = text.chars().collect();
            let next = cs.get(n.at).copied();
            let prev = n.at.checked_sub(1).and_then(|p| cs.get(p)).copied();
            let span = Some(note_span(text, n.at));
            let num = (k + 1).to_string();
            if !seen.insert((n.paragraph, n.at)) {
                out.push(hit(Kind::NotesStacked, Some(n.paragraph), span).what(num.clone()));
            }
            // Both manuals allow a note number on a subhead, never on the title.
            if st.front.contains(&n.paragraph) {
                out.push(hit(Kind::NoteOnTitle, Some(n.paragraph), span).what(num.clone()));
            } else if next.is_some_and(|c| matches!(c, '.' | ',' | ';' | ':' | '?' | '!' | ')' | '”' | '’'))
                || next == Some('"') && prev.is_some_and(|c| !c.is_whitespace())
            {
                out.push(hit(Kind::NoteBeforePunct, Some(n.paragraph), span).what(num.clone()).more(next.unwrap().to_string()));
            } else if prev.is_some_and(|c| matches!(c, '—' | '–')) {
                out.push(hit(Kind::NoteAfterDash, Some(n.paragraph), span).what(num.clone()));
            }
        }
        if notes.iter().any(|n| n.endnote) && notes.iter().any(|n| !n.endnote) {
            out.push(hit(Kind::NoteKindsMixed, None, None));
        }
    }
    if s.system != System::Notes {
        return;
    }
    static NOTE_P: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:,|\))\s+(pp?\.)\s*\d").unwrap());
    static OP_CIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:op\.\s?cit\.?|loc\.\s?cit\.?)").unwrap());
    let mut titles_seen: HashSet<String> = HashSet::new();
    for (k, n) in notes.iter().enumerate() {
        let num = (k + 1).to_string();
        let at = Some(n.paragraph);
        let span = Some(if numbered { note_span(&ps[n.paragraph].text, n.at) } else { whole(&ps[n.paragraph].text) });
        let quote = clip_note(&n.text);
        if let Some(m) = NOTE_P.captures(n.text.split("http").next().unwrap_or(&n.text)).and_then(|c| c.get(1)) {
            // Quote just the page reference, such as "p. 60" or "pp. 12–14".
            let rest = &n.text[m.start()..];
            let end = rest.char_indices().skip(m.len()).find(|&(_, c)| !(c.is_ascii_digit() || c.is_whitespace() || matches!(c, '–' | '-'))).map_or(rest.len(), |(i, _)| i);
            out.push(hit(Kind::NotePage, at, span).what(num.clone()).more(rest[..end].trim_end_matches(['–', '-']).trim().to_string()));
        }
        if OP_CIT.is_match(&n.text) {
            out.push(hit(Kind::OpCit, at, span).what(num.clone()).more(quote.clone()));
        }
        if n.form == Form::Ibid {
            out.push(hit(Kind::Ibid, at, span).what(num.clone()));
            if !n.text.starts_with("Ibid.") {
                out.push(hit(Kind::IbidForm, at, span).what(num.clone()).more(quote.clone()));
            }
            if k > 0 && notes[k - 1].text.contains(';') {
                out.push(hit(Kind::IbidAfterSeveral, at, span).what(num.clone()));
            }
        }
        if let (Some(title), Some(key)) = (&n.title, &n.key) {
            let tw = words(key);
            if n.form == Form::Short && tw > 4 {
                out.push(hit(Kind::ShortTitleLong, at, span).what(num.clone()).more(title.clone()));
            }
            if n.form == Form::Full && titles_seen.contains(key) {
                out.push(hit(Kind::RepeatFull, at, span).what(num.clone()).more(title.clone()));
            }
            titles_seen.insert(key.clone());
        }
        if n.form == Form::Full && !ents.is_empty() {
            if let Some(sn) = &n.surname {
                let listed = ents.iter().any(|e| e.by_author && (e.key == *sn || e.key.split(' ').any(|w| w == sn)))
                    || n.key.as_ref().is_some_and(|k| ents.iter().any(|e| e.titles.iter().any(|t| t.starts_with(k.as_str()) || k.starts_with(t.as_str()))));
                if !listed {
                    out.push(hit(Kind::NoteNoEntry, at, span).what(num.clone()).more(quote.clone()));
                }
            }
        }
    }
}

/// Whether an author-date citation names one of these entries: by surname, or by title for a work with no author.
fn cites_entry(c: &Cite, ents: &[Entry]) -> bool {
    ents.iter().any(|e| e.key == c.first || (e.by_author && e.key.split(' ').next() == Some(c.first.as_str())) || (!e.by_author && e.titles.iter().any(|x| x.starts_with(&c.first))))
}

fn system_checks(doc: &Document, _st: &Parts, s: &Settings, notes: &[NoteInfo], cites: &[Cite], ents: &[Entry], out: &mut Vec<Hit>) {
    let ps = &doc.paragraphs;
    match s.system {
        System::Notes => {
            let parenthetical: Vec<&Cite> = cites.iter().filter(|c| !c.narrative).collect();
            let ad_list = ents.len() >= 2 && ents.iter().filter(|e| e.year_after_author.is_some()).count() * 2 >= ents.len();
            // One is enough when it names an author in the bibliography: (Fischer and Zimmer 2015, 78).
            let names_entry = parenthetical.iter().any(|c| cites_entry(c, ents));
            if parenthetical.len() >= 2 || names_entry || (ad_list && notes.is_empty()) {
                let (p, span, what) = match parenthetical.first() {
                    Some(c) => (Some(c.para), Some((ch(&ps[c.para].text, c.span.0), ch(&ps[c.para].text, c.span.1))), ps[c.para].text[c.span.0..c.span.1].to_string()),
                    None => (None, None, String::new()),
                };
                out.push(hit(Kind::AuthorDateInNotes, p, span).n(parenthetical.len()).what(what));
            }
        }
        System::AuthorDate => {
            if let Some(n) = notes.iter().find(|n| n.form == Form::Full) {
                let span = if doc.notes.is_some() { note_span(&ps[n.paragraph].text, n.at) } else { whole(&ps[n.paragraph].text) };
                out.push(hit(Kind::NotesInAuthorDate, Some(n.paragraph), Some(span)).n(notes.iter().filter(|n| n.form == Form::Full).count()).what(n.text.chars().take(90).collect::<String>()));
            }
        }
    }
}

fn cite_checks(doc: &Document, cites: &[Cite], ents: &[Entry], out: &mut Vec<Hit>) {
    let ps = &doc.paragraphs;
    let has_list = !ents.is_empty();
    for c in cites {
        let t = &ps[c.para].text;
        let cs = |a: usize, b: usize| Some((ch(t, a), ch(t, b)));
        let shown = &t[c.span.0..c.span.1];
        if let Some((a, b)) = c.comma {
            out.push(hit(Kind::CiteComma, Some(c.para), cs(a, b)).fix("").what(shown));
        }
        if let Some((a, b)) = c.p_mark {
            out.push(hit(Kind::CitePage, Some(c.para), cs(a, b)).fix("").what(shown));
        }
        if let Some((a, b)) = c.no_page_comma {
            out.push(hit(Kind::CitePageComma, Some(c.para), cs(a, b)).fix(", ").what(shown));
        }
        // "...later. (Zeller 2021, 87)": the citation belongs inside the sentence, before the period. A block quotation is the exception.
        if !c.narrative && !is_block(&ps[c.para]) && t[..c.span.0].ends_with('(') && t[c.span.1..].starts_with(')') {
            let before = t[..c.span.0 - 1].trim_end();
            let after = t[c.span.1 + 1..].trim_start();
            let word = before.trim_end_matches('.').rsplit(|ch: char| !ch.is_alphanumeric()).next().unwrap_or("");
            let sentence_end = before.ends_with('.') && before.len() + 1 < c.span.0 && word.chars().count() > 2 && !["etc", "al"].contains(&word);
            if sentence_end && (after.is_empty() || after.starts_with(|ch: char| ch.is_uppercase())) {
                let dot = before.len() - 1;
                out.push(hit(Kind::CiteAfterPeriod, Some(c.para), cs(dot, c.span.1 + 1)).fix(format!(" ({}).", shown)).what(shown));
            }
        }
        if let Some((a, b)) = c.amp {
            out.push(hit(Kind::CiteAmp, Some(c.para), cs(a, b)).fix("and").what(shown));
        }
        if c.many {
            out.push(hit(Kind::CiteEtAl, Some(c.para), cs(c.span.0, c.span.1)).what(shown));
        }
        if !has_list {
            continue;
        }
        let same: Vec<&Entry> = ents.iter().filter(|e| e.key == c.first || (e.by_author && e.key.split(' ').next() == Some(c.first.as_str())) || (!e.by_author && e.titles.iter().any(|x| x.starts_with(&c.first)))).collect();
        if same.is_empty() {
            out.push(hit(Kind::CiteNoEntry, Some(c.para), cs(c.span.0, c.span.1)).what(shown));
        } else if !same.iter().any(|e| e.year_after_author.as_deref().or(e.year.as_deref()).is_none_or(|y| fold(y) == fold(&c.year))) {
            let years: Vec<String> = same.iter().filter_map(|e| e.year_after_author.clone().or(e.year.clone())).collect();
            out.push(hit(Kind::CiteYear, Some(c.para), cs(c.span.0, c.span.1)).what(shown).more(years.join(", ")));
        }
    }
}

fn list_checks(doc: &Document, st: &Parts, s: &Settings, notes: &[NoteInfo], ents: &[Entry], out: &mut Vec<Hit>) {
    let ps = &doc.paragraphs;
    // Turabian (16.2) lets a paper with only a handful of sources go without a bibliography; three or fewer is left alone.
    let sources: HashSet<&str> = notes.iter().filter(|n| n.form == Form::Full).filter_map(|n| n.key.as_deref()).collect();
    let cites_used = s.system == System::AuthorDate || sources.len() > 3;
    let Some(l) = st.label else {
        if cites_used {
            out.push(hit(Kind::ListMissing, None, None));
        }
        return;
    };
    let label = ps[l].text.trim().trim_end_matches(':').trim();
    let want = if s.system == System::Notes { "bibliography" } else { "references" };
    if label.to_lowercase() != want {
        out.push(hit(Kind::ListLabel, Some(l), Some(whole(&ps[l].text))).what(label));
    }
    if ps[l].new_page == Some(false) {
        out.push(hit(Kind::ListNewPage, Some(l), Some(whole(&ps[l].text))));
    }
    if st.formatted && ps[l].alignment.is_some_and(|a| a != Alignment::Center) {
        out.push(hit(Kind::ListCenter, Some(l), Some(whole(&ps[l].text))));
    }
    let flat: Vec<&Entry> = ents.iter().filter(|e| ps[e.para].hanging_indent_twips.is_some() && first_line(&ps[e.para]).is_some_and(|f| f > -300)).collect();
    if let Some(e) = flat.first() {
        out.push(hit(Kind::Hanging, Some(e.para), Some(whole(&ps[e.para].text))).n(flat.len()).what(e.lead_text.clone()));
    }
    // Alphabetical by author or title; the same author's works by title (notes) or by year (author-date).
    for w in ents.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if b.dash {
            continue;
        }
        let out_of_order = if a.key == b.key {
            match s.system {
                System::AuthorDate => a.year_after_author.as_deref().zip(b.year_after_author.as_deref()).is_some_and(|(x, y)| fold(x) > fold(y)),
                System::Notes => false,
            }
        } else {
            a.key > b.key
        };
        if out_of_order {
            out.push(hit(Kind::Order, Some(b.para), Some(b.lead)).what(b.lead_text.clone()).more(a.lead_text.clone()));
        }
    }
    if let Some(e) = ents.iter().find(|e| e.dash) {
        out.push(hit(Kind::ThreeEm, Some(e.para), Some(e.lead)));
    }
    static NOTE_FACTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((?:[^()]*:\s*)?[^()]*,\s*(?:1[5-9]|20)\d{2}\)(?:,\s*\d+)?\.?\s*$").unwrap());
    static NO_ISSUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d+,\s*no\.\s*\d+\s*\(").unwrap());
    static DOI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:doi:\s*|doi\s+)(10\.\d{4,9}/\S+?)(?:[.,;]?(?:\s|$))").unwrap());
    static BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|\s)((?:www\.|doi\.org/|dx\.doi\.org/)\S+)").unwrap());
    static SHORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:bit\.ly|tinyurl\.com|goo\.gl|ow\.ly|shortdoi\.org|t\.co)/\S*").unwrap());
    static RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:[:,]|pp?\.)\s*(\d{1,5})(-)(\d{1,5})\b").unwrap());
    static PLACE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:\.\s+|\()(?P<place>[A-Z][A-Za-z.]+(?: [A-Z][A-Za-z.]+){0,2}(?:, [A-Z]{2}| [A-Z]{2})?):\s+(?P<pub>[^.:()]*(?:Press|University|Books|Publishing|Publishers|House|Review|Inc\.|Co\.|Company|Nelson|Norton|Knopf|Penguin|Routledge|Sage|Wiley|Continuum|NavPress)[^.:()]*)[,.)]").unwrap()
    });
    for e in ents {
        let t = &ps[e.para].text;
        let in_para = |b: usize, len: usize| -> Option<(usize, usize)> { (b + len <= t.len()).then(|| (ch(t, b), ch(t, b + len))) };
        match s.system {
            System::Notes => {
                if NOTE_FACTS.is_match(e.text.trim_end()) && e.year_after_author.is_none() {
                    out.push(hit(Kind::EntryLikeNote, Some(e.para), Some(whole(t))).what(e.lead_text.clone()));
                }
            }
            System::AuthorDate => {
                if e.year_after_author.is_none() {
                    out.push(hit(Kind::EntryDateOrder, Some(e.para), Some(e.lead)).what(e.lead_text.clone()));
                }
                if let Some(m) = NO_ISSUE.find(t) {
                    out.push(hit(Kind::EntryJournalNo, Some(e.para), in_para(m.start(), m.len())).what(m.as_str().trim_end_matches('(').trim().to_string()));
                }
            }
        }
        if let Some(c) = DOI.captures(t) {
            let m = c.get(0).unwrap();
            let d = c.get(1).unwrap();
            let end = d.end();
            out.push(hit(Kind::Doi, Some(e.para), in_para(m.start(), end - m.start())).fix(format!("https://doi.org/{}", d.as_str())).what(t[m.start()..end].to_string()));
        }
        if let Some(c) = BARE.captures(t) {
            let u = c.get(1).unwrap();
            let fixed = if u.as_str().starts_with("dx.") { format!("https://{}", &u.as_str()[3..]) } else { format!("https://{}", u.as_str()) };
            let fixed = fixed.trim_end_matches('.').to_string();
            let len = u.as_str().trim_end_matches('.').len();
            out.push(hit(Kind::UrlNoProtocol, Some(e.para), in_para(u.start(), len)).fix(fixed).what(u.as_str().trim_end_matches('.').to_string()));
        }
        if let Some(m) = SHORT.find(t) {
            out.push(hit(Kind::Shortener, Some(e.para), in_para(m.start(), m.len())).what(m.as_str()));
        }
        for c in RANGE.captures_iter(t.split("http").next().unwrap_or(t)) {
            let d = c.get(2).unwrap();
            out.push(hit(Kind::RangeHyphen, Some(e.para), Some((ch(t, c.get(1).unwrap().start()), ch(t, c.get(3).unwrap().end())))).fix(format!("{}–{}", &c[1], &c[3])).what(format!("{}{}{}", &c[1], d.as_str(), &c[3])));
        }
        if let Some(c) = PLACE.captures(t) {
            let year_ok = e.year.as_deref().and_then(|y| y.get(..4)).and_then(|y| y.parse::<u32>().ok()).is_none_or(|y| y >= 1900);
            if year_ok {
                let pl = c.name("place").unwrap();
                out.push(hit(Kind::PlaceOfPub, Some(e.para), in_para(pl.start(), pl.len() + 2)).fix("").what(format!("{}: ", pl.as_str())).more(c["pub"].trim().to_string()));
            }
        }
    }
    // Places of publication in notes, read in the notes themselves (no correction can be marked there).
    if s.system == System::Notes {
        for (k, n) in notes.iter().enumerate() {
            if let Some(c) = PLACE.captures(&n.text) {
                let span = if doc.notes.is_some() { note_span(&ps[n.paragraph].text, n.at) } else { whole(&ps[n.paragraph].text) };
                out.push(hit(Kind::PlaceOfPub, Some(n.paragraph), Some(span)).what(format!("{}: ", &c["place"])).more(format!("note {}", k + 1)));
            }
            for c in RANGE.captures_iter(n.text.split("http").next().unwrap_or(&n.text)) {
                let span = if doc.notes.is_some() { note_span(&ps[n.paragraph].text, n.at) } else { whole(&ps[n.paragraph].text) };
                out.push(hit(Kind::RangeHyphen, Some(n.paragraph), Some(span)).what(format!("{}-{}", &c[1], &c[3])).more(format!("note {}", k + 1)));
            }
        }
    }
    // Entries no note or citation points to.
    let mut used: HashSet<usize> = HashSet::new();
    match s.system {
        System::Notes => {
            if notes.is_empty() {
                return;
            }
            let cites = citations(doc, st);
            for (k, e) in ents.iter().enumerate() {
                let by_name = e.by_author && notes.iter().any(|n| n.surname.as_ref().is_some_and(|sn| e.key == *sn || e.key.split(' ').any(|w| w == sn)));
                let by_title = notes.iter().any(|n| n.key.as_ref().is_some_and(|nk| e.titles.iter().any(|t| !t.is_empty() && (t.starts_with(nk.as_str()) || nk.starts_with(t.as_str())))));
                let named = e.by_author && e.key.len() > 2 && notes.iter().any(|n| fold(&n.text).split(' ').any(|w| w == e.key));
                // A source cited in author-date form in a notes paper is cited, in the wrong system; that finding says so.
                let in_text = cites.iter().any(|c| !c.narrative && cites_entry(c, std::slice::from_ref(e)));
                if by_name || by_title || named || in_text {
                    used.insert(k);
                }
            }
        }
        System::AuthorDate => {
            let cites = citations(doc, st);
            for (k, e) in ents.iter().enumerate() {
                if cites.iter().any(|c| cites_entry(c, std::slice::from_ref(e))) {
                    used.insert(k);
                }
            }
        }
    }
    let mut by_key: HashMap<&str, usize> = HashMap::new();
    for (k, e) in ents.iter().enumerate() {
        if !used.contains(&k) && !e.dash {
            let n = by_key.entry(e.key.as_str()).or_default();
            *n += 1;
            out.push(hit(Kind::Uncited, Some(e.para), Some(e.lead)).what(e.lead_text.clone()).more(e.year_after_author.clone().or(e.year.clone()).unwrap_or_default()));
        }
    }
}

/// Run-in quotations: the character spans of text between double quotation marks.
fn quoted(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    for (b, c) in text.char_indices() {
        match c {
            '“' => open = Some(b),
            '”' => {
                if let Some(o) = open.take() {
                    out.push((o, b + c.len_utf8()));
                }
            }
            '"' => match open.take() {
                Some(o) => out.push((o, b + 1)),
                None => open = Some(b),
            },
            _ => {}
        }
    }
    out
}

fn quotations(doc: &Document, st: &Parts, s: &Settings, out: &mut Vec<Hit>) {
    let ps = &doc.paragraphs;
    static OUTSIDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"([^\s(])([”"])([.,])"#).unwrap());
    static CITE_AFTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"([.,])([”"])\s*\(([^()]{1,120}(?:1[5-9]|20)\d{2}[a-z]?[^()]{0,40})\)(\.?)"#).unwrap());
    for i in st.body(doc) {
        let p = &ps[i];
        let t = &p.text;
        if is_block(p) {
            let tt = t.trim();
            if tt.starts_with(['"', '“']) && tt.trim_end_matches(|c: char| c == '.' || c.is_ascii_digit() || c == ')' || c.is_whitespace()).contains(['"', '”']) {
                out.push(hit(Kind::BlockMarks, Some(i), Some(whole(t))));
            }
            continue;
        }
        for (a, b) in quoted(t) {
            let q = &t[a..b];
            let long_words = s.long_quote_words.is_some_and(|n| words(q) >= n);
            let long_chars = s.long_quote_chars.is_some_and(|n| q.chars().count() >= n);
            if long_words || long_chars {
                out.push(hit(Kind::LongRunIn, Some(i), Some((ch(t, a), ch(t, b)))).n(words(q)));
            }
        }
        for c in OUTSIDE.captures_iter(t) {
            let qm = c.get(2).unwrap();
            let pm = c.get(3).unwrap();
            // A straight mark is a closing one only after a word; a citation in parentheses after the quotation is the author-date form.
            out.push(hit(Kind::PunctOutside, Some(i), Some((ch(t, qm.start()), ch(t, pm.end())))).fix(format!("{}{}", pm.as_str(), qm.as_str())));
        }
        if s.system == System::AuthorDate {
            for c in CITE_AFTER.captures_iter(t) {
                let m = c.get(0).unwrap();
                let fix = format!("{} ({}){}", &c[2], &c[3], if &c[1] == "." || !c[4].is_empty() { "." } else { "" });
                out.push(hit(Kind::QuoteCitePeriod, Some(i), Some((ch(t, m.start()), ch(t, m.end())))).fix(fix).what(c[1].to_string()));
            }
        }
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn numbers(doc: &Document, st: &Parts, out: &mut Vec<Hit>) {
    let ps = &doc.paragraphs;
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[.?!][”\x22’)]?\s+)(\d[\d,.]*)(%?)\s+\w").unwrap());
    static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|[\s(])(\d{1,3})([\s.,;:)?!]|$)").unwrap());
    static DECADE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b((?:1[5-9]|20)\d0)['’]s\b").unwrap());
    static ORDINAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(January|February|March|April|May|June|July|August|September|October|November|December) (\d{1,2})(st|nd|rd|th)\b").unwrap());
    static FROM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?i:from|between) (\d[\d,]*)\s?[-–]\s?(\d[\d,]*)\b").unwrap());
    static CITED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^()]*\)").unwrap());
    for i in st.body(doc) {
        let t = &ps[i].text;
        if is_block(&ps[i]) {
            continue;
        }
        for c in START.captures_iter(t) {
            let n = c.get(1).unwrap();
            let v = n.as_str().trim_end_matches(['.', ',']);
            // A year may open a sentence.
            let year = v.len() == 4 && v.parse::<u32>().is_ok_and(|y| (1000..=2099).contains(&y));
            if !year {
                out.push(hit(Kind::StartNumeral, Some(i), Some((ch(t, n.start()), ch(t, n.start() + v.len())))).what(v));
            }
        }
        // Numbers inside parentheses are citations, page references or asides; leave them.
        let masked = CITED.replace_all(t, |m: &regex::Captures| " ".repeat(m[0].len()));
        for c in NUM.captures_iter(&masked) {
            let n = c.get(2).unwrap();
            let Ok(v) = n.as_str().parse::<u32>() else { continue };
            if !(1..=100).contains(&v) {
                continue;
            }
            let before = masked[..n.start()].trim_end();
            let after = masked[n.end()..].trim_start();
            let prev_word = before.rsplit(|c: char| c.is_whitespace()).next().unwrap_or("").trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
            let near = |s: &str| matches!(s.chars().next(), Some(':' | '-' | '–' | '/' | '%' | '°' | '$')) || s.starts_with(|c: char| c.is_ascii_digit());
            let skip_prev = ["page", "pages", "p", "pp", "chapter", "chap", "section", "sec", "figure", "fig", "table", "verse", "verses", "psalm", "no", "vol", "volume", "part", "line", "lines", "appendix", "step", "grade", "number", "act", "scene", "article", "amendment", "level", "week", "day", "phase", "chapters", "note", "notes", "footnote", "footnotes", "endnote", "endnotes", "item", "items", "question", "questions", "exhibit", "room", "route", "rule"];
            let skip_next = ["percent", "per", "a.m.", "p.m.", "am", "pm", "million", "billion", "trillion"];
            let next_word = after.split_whitespace().next().unwrap_or("").trim_matches(|c: char| !c.is_alphanumeric() && c != '.').to_lowercase();
            // A number in a run of numbers ("from 1 to 50", "1 through 3", "8½ x 11") is compared with its neighbour; leave it.
            let joins = ["to", "through", "and", "or", "x", "×", "by"];
            let digit = |w: &str| w.chars().any(|c| c.is_ascii_digit() || ('¼'..='¾').contains(&c));
            let mut back = before.split_whitespace().rev();
            let (p1, p2) = (back.next().unwrap_or(""), back.next().unwrap_or(""));
            let mut ahead = after.split_whitespace();
            let (n1, n2) = (ahead.next().unwrap_or(""), ahead.next().unwrap_or(""));
            let in_run = joins.contains(&p1.to_lowercase().as_str()) && digit(p2) || joins.contains(&n1.to_lowercase().as_str()) && digit(n2);
            if in_run
                || skip_prev.contains(&prev_word.as_str())
                || MONTHS.iter().any(|m| m.to_lowercase() == prev_word)
                || skip_next.contains(&next_word.as_str())
                || near(after)
                || before.ends_with(['$', '#', '-', '–', ':', '/'])
                || prev_word.chars().any(|c| c.is_ascii_digit())
                || prev_word.chars().next().is_some_and(|c| c.is_uppercase())
                || t[..n.start()].chars().last().is_some_and(|c| c.is_ascii_digit())
                || START.find_iter(t).any(|m| m.end() > n.start() && m.start() <= n.start())
            {
                continue;
            }
            // A capitalised name before the number ("English 626", "Romans 8") is a title or label, not a count.
            let orig_prev = t[..n.start()].trim_end().rsplit(char::is_whitespace).next().unwrap_or("");
            if orig_prev.starts_with(|c: char| c.is_uppercase()) {
                continue;
            }
            out.push(hit(Kind::SpellOut, Some(i), Some((ch(t, n.start()), ch(t, n.end())))).what(n.as_str()));
        }
        for c in DECADE.captures_iter(t) {
            let m = c.get(0).unwrap();
            out.push(hit(Kind::Decade, Some(i), Some((ch(t, m.start()), ch(t, m.end())))).fix(format!("{}s", &c[1])).what(m.as_str()));
        }
        for c in ORDINAL.captures_iter(t) {
            let m = c.get(0).unwrap();
            out.push(hit(Kind::Ordinal, Some(i), Some((ch(t, m.start()), ch(t, m.end())))).fix(format!("{} {}", &c[1], &c[2])).what(m.as_str()));
        }
        for c in FROM.captures_iter(t) {
            let m = c.get(0).unwrap();
            out.push(hit(Kind::FromDash, Some(i), Some((ch(t, m.start()), ch(t, m.end())))).what(m.as_str()));
        }
    }
}
