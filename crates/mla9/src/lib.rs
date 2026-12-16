// SPDX-License-Identifier: Apache-2.0
//! # mla9
//!
//! An MLA 9 review engine for OpenStage Grade. The app extracts a student paper into the same [`Document`] the APA 7 engine reads,
//! calls [`review`], and shows the findings beside the rubric. Each finding names a stable rule id and the built-in MLA comment
//! (MLA-001 and on) that fits it; every one of those comments points the student to the section of the MLA Handbook that says why.
//!
//! What gets checked:
//!
//! * the first page: the four-line heading at the top left, and a centered, plain title;
//! * the page header (Word files): the surname and an automatic page number;
//! * formatting (Word files): double spacing, a readable size, half-inch first-line indents, no justified text, no skipped heading levels;
//! * in-text citations against Works Cited, both ways, and citation form: no year, no comma or "p." before the page, "and" rather
//!   than "&", "et al." for three or more authors, the author not repeated, a title for two works by one author;
//! * quotations: more than four lines run into the text, a block quotation in quotation marks or with its citation before the final
//!   period, and a period before the citation of a short quotation;
//! * Works Cited: its label, hanging indents, spacing, alphabetical order, APA habits (initials, a year in parentheses, 15(2)), and
//!   "https://" at the start of a web address that is not a DOI.
//!
//! Findings are advisory and the engine prefers to stay quiet when it is unsure. It makes no network calls and has no I/O of its own.

use apa7::{Alignment, Document, Paragraph};
pub use apa7::Severity;
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// One thing the engine noticed. Offsets count characters (not bytes) in the text of paragraph `paragraph`; a finding about the
/// whole paper has no paragraph. Serialised like the APA 7 engine's findings, so the app shows both the same way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub rule: &'static str,
    pub severity: Severity,
    pub paragraph: Option<usize>,
    pub start: Option<usize>,
    pub end: Option<usize>,
    /// Plain-language explanation for the instructor.
    pub message: String,
    /// The catalog ID of the built-in MLA comment for the student, such as "MLA-009".
    pub palette_code: Option<&'static str>,
    /// Text that replaces `start..end` to correct the problem, given only where the correction is certain.
    pub fix: Option<String>,
}

/// One rule: its id, severity, the built-in comment that goes with it, and what it looks for.
pub struct Rule {
    pub id: &'static str,
    pub severity: Severity,
    pub comment: &'static str,
    pub summary: &'static str,
}

const fn rule(id: &'static str, severity: Severity, comment: &'static str, summary: &'static str) -> Rule {
    Rule { id, severity, comment, summary }
}

use Severity::{Error, Note, Warning};

pub const RULES: &[Rule] = &[
    rule("mla.heading.lines", Warning, "MLA-001", "The first-page heading is not four lines: name, instructor, course, date."),
    rule("mla.heading.align", Warning, "MLA-001", "The first-page heading is not at the left margin."),
    rule("mla.title.missing", Warning, "MLA-001", "No centered title after the heading."),
    rule("mla.title.format", Note, "MLA-001", "The title is not centered, or is bold, italic or in quotation marks."),
    rule("mla.header.page", Warning, "MLA-002", "No automatic page number in the page header."),
    rule("mla.header.name", Note, "MLA-002", "The page header does not give the surname."),
    rule("mla.format.spacing", Warning, "MLA-003", "Paragraphs that are not double-spaced."),
    rule("mla.format.margins", Warning, "MLA-003", "Page margins that are not 1 inch."),
    rule("mla.format.font-size", Note, "MLA-003", "Text in a size other than about 12 point."),
    rule("mla.format.indent", Note, "MLA-003", "Body paragraphs without a half-inch first-line indent."),
    rule("mla.format.justified", Note, "MLA-003", "Justified body paragraphs."),
    rule("mla.headings.skipped", Note, "MLA-004", "A heading level is skipped."),
    rule("mla.cite.missing-entry", Error, "MLA-032", "A citation with no Works Cited entry."),
    rule("mla.cite.unused-entry", Warning, "MLA-033", "A Works Cited entry that is not cited."),
    rule("mla.cite.no-list", Error, "MLA-029", "Citations but no Works Cited list."),
    rule("mla.cite.author-year", Warning, "MLA-009", "A citation with a year, APA style."),
    rule("mla.cite.comma-page", Warning, "MLA-009", "A comma or \"p.\" between the author and the page."),
    rule("mla.cite.ampersand", Warning, "MLA-011", "\"&\" in a citation."),
    rule("mla.cite.many-authors", Warning, "MLA-011", "Three or more authors named instead of \"et al.\""),
    rule("mla.cite.author-repeated", Note, "MLA-008", "The author named in the sentence and again in the citation."),
    rule("mla.cite.same-author", Warning, "MLA-010", "Two works by the author, and the citation gives no title."),
    rule("mla.quote.long", Warning, "MLA-018", "A quotation of more than four lines run into the text."),
    rule("mla.quote.block-marks", Note, "MLA-018", "A block quotation in quotation marks."),
    rule("mla.quote.block-citation", Note, "MLA-018", "A block quotation's citation comes before the final period."),
    rule("mla.quote.period", Warning, "MLA-017", "A period before the citation of a short quotation."),
    rule("mla.wc.label", Warning, "MLA-029", "The list is not labelled Works Cited."),
    rule("mla.wc.label-center", Note, "MLA-029", "The Works Cited label is not centered."),
    rule("mla.wc.new-page", Warning, "MLA-029", "Works Cited does not start on a new page."),
    rule("mla.wc.hanging", Warning, "MLA-030", "Works Cited entries without a hanging indent."),
    rule("mla.wc.spacing", Note, "MLA-030", "Works Cited entries that are not double-spaced."),
    rule("mla.wc.order", Warning, "MLA-031", "Works Cited entries out of alphabetical order."),
    rule("mla.wc.apa-author", Warning, "MLA-036", "An author written with initials, APA style."),
    rule("mla.wc.apa-date", Warning, "MLA-035", "A year in parentheses after the author, APA style."),
    rule("mla.wc.vol-issue", Warning, "MLA-038", "Volume and issue written as 15(2)."),
    rule("mla.wc.url-protocol", Note, "MLA-041", "A web address that starts with http:// or https:// (not a DOI)."),
];

/// The rules shown in the Citations panel: matching citations and Works Cited entries.
pub const CITATION_RULES: [&str; 3] = ["mla.cite.missing-entry", "mla.cite.unused-entry", "mla.cite.no-list"];

fn find(rule: &'static str, paragraph: Option<usize>, span: Option<(usize, usize)>, message: String, fix: Option<String>) -> Finding {
    let r = RULES.iter().find(|r| r.id == rule).expect("every rule is listed");
    Finding {
        rule: r.id,
        severity: r.severity,
        paragraph,
        start: span.map(|s| s.0),
        end: span.map(|s| s.1),
        message,
        palette_code: Some(r.comment),
        fix,
    }
}

// ------------------------------------------------------------------ text helpers

fn words(s: &str) -> usize {
    s.split_whitespace().count()
}

/// Character offset of byte offset `b` in `s`.
fn ch(s: &str, b: usize) -> usize {
    s[..b].chars().count()
}

/// The whole paragraph as a character span, without the spaces around it.
fn whole(s: &str) -> (usize, usize) {
    let lead = s.chars().take_while(|c| c.is_whitespace()).count();
    (lead, s.trim_end().chars().count().max(lead))
}

/// Lower case, accents and apostrophes dropped, punctuation turned into single spaces.
fn fold(s: &str) -> String {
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

/// A folded title without a leading article.
fn title_key(s: &str) -> String {
    let f = fold(s);
    for a in ["the ", "a ", "an "] {
        if let Some(rest) = f.strip_prefix(a) {
            return rest.to_string();
        }
    }
    f
}

const QUOTES: [char; 4] = ['"', '“', '”', '\''];

fn is_heading(p: &Paragraph) -> bool {
    p.heading_level.is_some() || p.style.as_deref().is_some_and(|s| s.trim().to_lowercase().starts_with("heading"))
}

fn heading_level(p: &Paragraph) -> Option<u8> {
    p.heading_level.or_else(|| p.style.as_deref()?.trim().to_lowercase().strip_prefix("heading")?.trim().parse().ok())
}

fn is_block(p: &Paragraph) -> bool {
    p.left_indent_twips.is_some_and(|x| x >= 500)
}

fn blank(p: &Paragraph) -> bool {
    p.text.trim().is_empty()
}

/// A whole number in words, for sorting: MLA alphabetizes a title that starts with a numeral as if it were spelled out.
fn number_words(n: u64) -> String {
    const ONES: [&str; 20] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen",
        "sixteen", "seventeen", "eighteen", "nineteen",
    ];
    const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    match n {
        0..=19 => ONES[n as usize].into(),
        20..=99 => format!("{}{}", TENS[(n / 10) as usize], if n % 10 > 0 { format!(" {}", ONES[(n % 10) as usize]) } else { String::new() }),
        100..=999 => format!("{} hundred{}", ONES[(n / 100) as usize], if n % 100 > 0 { format!(" {}", number_words(n % 100)) } else { String::new() }),
        1000..=999_999 => format!("{} thousand{}", number_words(n / 1000), if n % 1000 > 0 { format!(" {}", number_words(n % 1000)) } else { String::new() }),
        _ => n.to_string(),
    }
}

/// The key an entry sorts by: its folded opening, a leading numeral spelled out.
fn sort_key(folded: &str) -> String {
    let digits: String = folded.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse::<u64>() {
        Ok(n) if !digits.is_empty() => format!("{}{}", number_words(n), &folded[digits.len()..]),
        _ => folded.to_string(),
    }
}

/// The label of an endnotes section, which comes between the text and Works Cited.
fn notes_label(text: &str) -> bool {
    matches!(text.trim().trim_end_matches(':').trim().to_lowercase().as_str(), "notes" | "note" | "endnotes" | "end notes")
}

static CAPTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:Fig\.|Figure|Table|Image|Plate|Ex\.|Example)\s+\d+|^(?:Source|Note):").unwrap());

/// A figure or table caption (Fig. 1. ..., Table 2 ...), which is not a body paragraph.
fn is_caption(p: &Paragraph) -> bool {
    CAPTION.is_match(p.text.trim_start())
}

fn list_label(text: &str) -> bool {
    let t = text.trim().trim_end_matches(':').trim().to_lowercase();
    matches!(
        t.as_str(),
        "works cited" | "work cited" | "works consulted" | "references" | "reference list" | "bibliography" | "sources" | "sources cited" | "literature cited"
    )
}

// ------------------------------------------------------------------ the parts of the paper

#[derive(Debug, Default)]
struct Parts {
    heading: Vec<usize>,
    title: Option<usize>,
    body_start: usize,
    label: Option<usize>,
    entries: Vec<usize>,
    /// One past the last paragraph of the text: the label, or the end.
    text_end: usize,
    /// Whether the source says how paragraphs are aligned (a Word file).
    formatted: bool,
    /// The endnotes after the text, before Works Cited: they cite and name sources too.
    notes: Vec<usize>,
}

impl Parts {
    fn body(&self, doc: &Document) -> Vec<usize> {
        // Table cells are not body paragraphs.
        (self.body_start..self.text_end)
            .filter(|&i| !blank(&doc.paragraphs[i]) && !is_heading(&doc.paragraphs[i]) && doc.paragraphs[i].in_table != Some(true))
            .collect()
    }

    /// The paragraphs that may cite sources: the body and the endnotes.
    fn citing(&self, doc: &Document) -> Vec<usize> {
        let mut v = self.body(doc);
        v.extend(self.notes.iter().copied().filter(|&i| !blank(&doc.paragraphs[i])));
        v
    }
}

fn parts(doc: &Document) -> Parts {
    let ps = &doc.paragraphs;
    let mut st = Parts { formatted: ps.iter().any(|p| p.alignment.is_some()), ..Default::default() };
    st.label = ps.iter().rposition(|p| list_label(&p.text));
    st.text_end = st.label.unwrap_or(ps.len());
    // Endnotes end the text too.
    if let Some(n) = (0..st.text_end).rev().find(|&i| notes_label(&ps[i].text)) {
        st.notes = (n + 1..st.text_end).collect();
        st.text_end = n;
    }
    if let Some(l) = st.label {
        st.entries = (l + 1..ps.len()).take_while(|&i| !is_heading(&ps[i])).filter(|&i| !blank(&ps[i])).collect();
    }
    let lines: Vec<usize> = (0..st.text_end).filter(|&i| !blank(&ps[i])).collect();
    // Heading lines and titles are short and do not end like a sentence.
    let short = |i: usize| words(&ps[i].text) <= 15 && !is_heading(&ps[i]) && !ps[i].text.trim_end().ends_with(['.', '!', ')']);
    let centered = if st.formatted {
        lines.iter().take(8).copied().find(|&i| ps[i].alignment == Some(Alignment::Center) && words(&ps[i].text) <= 25)
    } else {
        None
    };
    if let Some(t) = centered {
        st.heading = lines.iter().copied().take_while(|&i| i < t).collect();
        st.title = Some(t);
    } else {
        let lead: Vec<usize> = lines.iter().copied().take_while(|&i| short(i)).take(7).collect();
        if lead.len() >= 5 {
            st.title = lead.last().copied();
            st.heading = lead[..lead.len() - 1].to_vec();
        } else {
            st.heading = lead;
        }
    }
    st.body_start = st.title.or(st.heading.last().copied()).map_or(0, |i| i + 1).min(st.text_end);
    st
}

// ------------------------------------------------------------------ review

/// Reviews an MLA 9 paper. Findings about the whole paper come first, then the rest in reading order.
pub fn review(doc: &Document) -> Vec<Finding> {
    let st = parts(doc);
    let entries = parse_entries(doc, &st);
    let mut out = Vec::new();
    first_page(doc, &st, &mut out);
    format(doc, &st, &mut out);
    citations(doc, &st, &entries, &mut out);
    quotations(doc, &st, &entries, &mut out);
    works_cited(doc, &st, &entries, &mut out);
    out.sort_by_key(|f| (f.paragraph.map_or(0, |p| p + 1), f.start.unwrap_or(0)));
    out
}

fn first_page(doc: &Document, st: &Parts, out: &mut Vec<Finding>) {
    let ps = &doc.paragraphs;
    let Some(&first) = (0..st.text_end).filter(|&i| !blank(&ps[i])).collect::<Vec<_>>().first() else { return };
    match st.heading.len() {
        0 => out.push(find(
            "mla.heading.lines",
            Some(first),
            Some(whole(&ps[first].text)),
            "The paper does not open with the heading MLA puts at the top left of the first page: your name, your instructor's name, the course, and the date, each on its own line.".into(),
            None,
        )),
        4 => {}
        n => out.push(find(
            "mla.heading.lines",
            Some(st.heading[0]),
            Some(whole(&ps[st.heading[0]].text)),
            format!("The heading at the top of the first page has {n} line{}. MLA gives four: your name, your instructor's name, the course, and the date.", if n == 1 { "" } else { "s" }),
            None,
        )),
    }
    if let Some(&i) = st.heading.iter().find(|&&i| matches!(ps[i].alignment, Some(Alignment::Center | Alignment::Right))) {
        out.push(find("mla.heading.align", Some(i), Some(whole(&ps[i].text)), "The first-page heading goes at the left margin.".into(), None));
    }
    match st.title {
        None if st.formatted && !st.heading.is_empty() => out.push(find(
            "mla.title.missing",
            Some(*st.heading.last().unwrap()),
            Some(whole(&ps[*st.heading.last().unwrap()].text)),
            "No centered title follows the heading.".into(),
            None,
        )),
        Some(t) => {
            let p = &ps[t];
            let text = p.text.trim();
            let mut wrong = Vec::new();
            if p.alignment.is_some_and(|a| a != Alignment::Center) {
                wrong.push("not centered");
            }
            if p.bold == Some(true) {
                wrong.push("bold");
            }
            if p.italic == Some(true) {
                wrong.push("italic");
            }
            if text.starts_with(QUOTES) && text.ends_with(QUOTES) {
                wrong.push("in quotation marks");
            }
            if !wrong.is_empty() {
                out.push(find(
                    "mla.title.format",
                    Some(t),
                    Some(whole(&p.text)),
                    format!("The title should be centered, in plain type, with no quotation marks. This one is {}.", wrong.join(" and ")),
                    None,
                ));
            }
        }
        None => {}
    }
    if let Some(headers) = &doc.headers {
        if !headers.iter().any(|h| h.page_number) {
            out.push(find("mla.header.page", None, None, "The page header has no automatic page number. MLA puts your surname and the page number at the top right of every page.".into(), None));
        } else if let Some(&h0) = st.heading.first() {
            let surname = ps[h0].text.split_whitespace().last().map(|w| w.trim_matches(|c: char| !c.is_alphabetic())).unwrap_or("");
            if surname.chars().count() > 1 && !headers.iter().filter(|h| h.page_number).any(|h| fold(&h.text).split(' ').any(|w| w == fold(surname))) {
                out.push(find("mla.header.name", None, None, format!("The page header does not give the surname ({surname}) before the page number."), None));
            }
        }
    }
}

/// Twips as inches for a message: 1152 is "0.8".
fn inches(t: i32) -> String {
    let s = format!("{:.2}", f64::from(t) / 1440.0);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn format(doc: &Document, st: &Parts, out: &mut Vec<Finding>) {
    let ps = &doc.paragraphs;
    // One inch on every side, give or take a little for rounding in the word processor.
    if let Some(m) = doc.margins.iter().flatten().find(|m| m.iter().any(|&v| (v - 1440).abs() > 30)) {
        let off: Vec<String> = ["top", "right", "bottom", "left"]
            .iter()
            .zip(m)
            .filter(|(_, v)| (**v - 1440).abs() > 30)
            .map(|(side, v)| format!("the {side} margin is {} inch", inches(*v)))
            .collect();
        let mut said = off.join(", ");
        if let Some(c) = said.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        out.push(find("mla.format.margins", None, None, format!("{said}. MLA sets 1-inch margins on every side."), None));
    }
    let body = st.body(doc);
    let text_paras: Vec<usize> = (0..st.text_end).filter(|&i| !blank(&ps[i])).collect();
    let not_double: Vec<usize> = text_paras.iter().copied().filter(|&i| ps[i].line_spacing.is_some_and(|s| s < 1.9)).collect();
    if let Some(&i) = not_double.first() {
        let n = not_double.len();
        out.push(find(
            "mla.format.spacing",
            Some(i),
            Some(whole(&ps[i].text)),
            format!("{n} paragraph{} {} not double-spaced. MLA double-spaces the whole paper, the heading and quotations included. This is the first.", if n == 1 { "" } else { "s" }, if n == 1 { "is" } else { "are" }),
            None,
        ));
    }
    if let Some(&i) = body.iter().find(|&&i| ps[i].font_size_pt.is_some_and(|s| !(10.9..=13.1).contains(&s))) {
        out.push(find(
            "mla.format.font-size",
            Some(i),
            Some(whole(&ps[i].text)),
            format!("This text is in {} point. MLA asks for a readable font in a standard size, such as 12 point.", ps[i].font_size_pt.unwrap_or(0.0)),
            None,
        ));
    }
    let prose: Vec<usize> = body.iter().copied().filter(|&i| !is_block(&ps[i]) && !is_caption(&ps[i]) && words(&ps[i].text) >= 12).collect();
    let unindented: Vec<usize> = prose.iter().copied().filter(|&i| ps[i].first_line_indent_twips.is_some_and(|x| !(600..=800).contains(&x))).collect();
    if let Some(&i) = unindented.first() {
        let n = unindented.len();
        out.push(find(
            "mla.format.indent",
            Some(i),
            Some(whole(&ps[i].text)),
            format!("{n} body paragraph{} {} not start with a half-inch first-line indent. This is the first.", if n == 1 { "" } else { "s" }, if n == 1 { "does" } else { "do" }),
            None,
        ));
    }
    if let Some(&i) = prose.iter().find(|&&i| ps[i].alignment == Some(Alignment::Justify)) {
        out.push(find("mla.format.justified", Some(i), Some(whole(&ps[i].text)), "Body text is justified. MLA leaves the right margin uneven.".into(), None));
    }
    let mut last = 0u8;
    for i in st.body_start..st.text_end {
        if let Some(l) = heading_level(&ps[i]) {
            if l > last + 1 {
                out.push(find("mla.headings.skipped", Some(i), Some(whole(&ps[i].text)), format!("This heading is level {l}, after level {last}. Heading levels go one step at a time."), None));
            }
            last = l;
        }
    }
}

// ------------------------------------------------------------------ Works Cited entries

#[derive(Debug, Clone)]
struct Entry {
    para: usize,
    /// Folded author (surname or group) or, for a work with no author, its title.
    key: String,
    by_author: bool,
    /// The author or title as written, as a character span.
    lead: (usize, usize),
    /// The surname as written (for finding it in the text).
    surname: String,
    /// The folded titles in the entry (the quoted title, the title after the author), for a citation by short title.
    titles: Vec<String>,
    /// Whether the author is a person ("Morrison, Toni."), not a group or government ("United States, Department of ...").
    personal: bool,
}

static QUOTED_TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"["“]([^"”]{2,200})["”]"#).unwrap());

/// The titles in an entry's text after its first `skip` bytes: a quoted one, and the words after the author up to the next period.
fn titles_of(t: &str, skip: usize) -> Vec<String> {
    let rest = &t[skip.min(t.len())..];
    let mut out: Vec<String> = QUOTED_TITLE.captures_iter(rest).take(2).map(|c| title_key(c.get(1).unwrap().as_str())).collect();
    let after = rest.trim_start_matches(|c: char| c == '.' || c == ',' || c.is_whitespace());
    // The given names end at the first period; the title runs to the next one.
    let after = after.split_once(". ").map_or(after, |(_, b)| b);
    if let Some(title) = after.split(['.', ':']).next() {
        if !title.starts_with(['"', '“']) && words(title) >= 1 {
            out.push(title_key(title));
        }
    }
    out.retain(|x| !x.is_empty());
    out
}

/// Whether Works Cited paragraph `k` (an index into `st.entries`) carries on the entry above it, one split over two paragraphs.
fn continues(doc: &Document, st: &Parts, k: usize) -> bool {
    k > 0 && !doc.paragraphs[st.entries[k - 1]].text.trim_end().ends_with(['.', '?', '!'])
}

fn parse_entries(doc: &Document, st: &Parts) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for (k, &i) in st.entries.iter().enumerate() {
        if continues(doc, st, k) {
            continue;
        }
        let text = &doc.paragraphs[i].text;
        let t = text.trim_start();
        let off = text.len() - t.len();
        if t.starts_with(['-', '—', '–']) {
            // "---. Another Title." repeats the author above.
            if let Some(prev) = out.last().cloned() {
                let end = t.find(|c: char| !matches!(c, '-' | '—' | '–' | '.')).unwrap_or(t.len());
                let mut titles = titles_of(t, end);
                titles.extend(QUOTED_TITLE.captures(&t[end..]).map(|c| title_key(c.get(1).unwrap().as_str())));
                if let Some(first) = t[end..].trim_start().split(['.', ':']).next().filter(|x| !x.starts_with(['"', '“'])) {
                    titles.push(title_key(first));
                }
                titles.retain(|x| !x.is_empty());
                out.push(Entry { para: i, lead: (ch(text, off), ch(text, off + end)), titles, ..prev });
            }
            continue;
        }
        if t.starts_with(['"', '“']) {
            let open = t.chars().next().map_or(1, char::len_utf8);
            let close = t[open..].char_indices().find(|(_, c)| matches!(c, '"' | '”')).map_or(t.len(), |(k, c)| open + k + c.len_utf8());
            let key = title_key(&t[..close]);
            out.push(Entry { para: i, titles: vec![key.clone()], key, by_author: false, lead: (ch(text, off), ch(text, off + close)), surname: String::new(), personal: false });
            continue;
        }
        let cut = t.find([',', '.']).unwrap_or(t.len());
        let lead = &t[..cut];
        // A long first element is a title (a book with no author), not a name.
        let by_author = words(lead) <= 6;
        let key = if by_author { fold(lead) } else { title_key(lead) };
        // "Morrison, Toni." and "Eliot, T. S." name a person: a few given names, then a period.
        let given = t[cut..].strip_prefix(", ").and_then(|r| r.split_once('.').map(|(g, _)| g)).unwrap_or("");
        let personal = by_author && !given.is_empty() && words(given) <= 4 && given.split_whitespace().all(|w| w.starts_with(char::is_uppercase));
        let mut titles = titles_of(t, cut);
        if !by_author {
            titles.push(key.clone());
        }
        out.push(Entry { para: i, key, by_author, lead: (ch(text, off), ch(text, off + cut)), surname: if by_author { lead.trim().to_string() } else { String::new() }, titles, personal });
    }
    out
}

// ------------------------------------------------------------------ in-text citations

static PAREN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()]{1,150})\)").unwrap());
static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:qtd\.|quoted|see also|see|cf\.)(?:\s+in)?\s+").unwrap());
static APA_YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?P<a>[^\d]+?),?\s+(?P<y>(?:1[5-9]|20)\d{2}[a-z]?|n\.\s?d\.)(?:,\s*(?:p|pp|para)\.\s*\S+)?$").unwrap());
static LOC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?P<sep>,?\s*)(?P<loc>(?P<p>pp?\.\s*)?\d+[a-z]?(?:\s*[-–]\s*\d+)?(?:,\s*\d+(?:\s*[-–]\s*\d+)?)*|(?:pars?|chs?|secs?|lines?|ll?|bk|vol)\.?\s*\d[\d.\-–, ]*|\d{1,2}:\d{2}(?::\d{2})?(?:\s*[-–]\s*\d{1,2}(?::\d{2}){0,2})?(?:,\s*\d{1,2}:\d{2}(?::\d{2})?(?:\s*[-–]\s*\d{1,2}(?::\d{2}){0,2})?)*)$",
    )
    .unwrap()
});

const CONNECTORS: [&str; 16] = ["and", "&", "et", "al.", "al", "of", "the", "de", "van", "von", "der", "da", "la", "le", "du", "for"];
const NOT_AUTHORS: [&str; 8] = ["figure", "fig.", "table", "appendix", "e.g.,", "e.g.", "i.e.,", "i.e."];

/// Whether `a` reads as the author or title part of a citation.
fn author_like(a: &str) -> bool {
    let a = a.trim();
    if a.is_empty() {
        return true;
    }
    if NOT_AUTHORS.iter().any(|n| a.to_lowercase().starts_with(n)) || words(a) > 10 {
        return false;
    }
    if a.starts_with(['"', '“']) {
        return true;
    }
    let first = a.chars().next().unwrap();
    first.is_uppercase()
        && a.split_whitespace().all(|w| {
            let w = w.trim_matches(|c: char| c == ',' || c == '"' || c == '“' || c == '”');
            w.is_empty() || w.chars().next().is_some_and(|c| c.is_uppercase() || c == '"' || c == '“') || CONNECTORS.contains(&w.to_lowercase().as_str())
        })
}

/// The first author (or the title) a citation names, folded for matching.
fn first_name(a: &str) -> (String, bool) {
    let a = a.trim();
    if a.starts_with(['"', '“']) {
        let inner = QUOTED_TITLE.captures(a).map_or(a, |c| c.get(1).unwrap().as_str());
        return (title_key(inner), false);
    }
    let mut end = a.len();
    for cut in [" and ", " & ", ",", " et al"] {
        if let Some(k) = a.find(cut) {
            end = end.min(k);
        }
    }
    (fold(&a[..end]), true)
}

/// Whether a citation's author names the entry's author.
fn author_matches(e: &Entry, name: &str) -> bool {
    !name.is_empty() && e.by_author && (e.key == name || e.key.starts_with(&format!("{name} ")))
}

/// Whether a citation's author or short title points to the entry: its author, or the start of one of its titles.
fn matches(e: &Entry, name: &str, by_author: bool) -> bool {
    if name.is_empty() {
        return false;
    }
    if by_author && author_matches(e, name) {
        return true;
    }
    let word_start = |t: &String| t == name || t.starts_with(&format!("{name} "));
    e.titles.iter().any(word_start) || (!e.by_author && (word_start(&e.key) || name.starts_with(&e.key)))
}

/// A citation found in the text: where its parentheses are, and each part between semicolons.
struct Cite {
    para: usize,
    /// Byte span of the whole parenthesis, brackets included.
    span: (usize, usize),
    parts: Vec<Part>,
}

struct Part {
    /// Byte span of the part in the paragraph.
    span: (usize, usize),
    author: String,
    /// Byte span of the author or title in the paragraph.
    author_span: (usize, usize),
    loc: Option<String>,
    /// Byte span from the end of the author to the end of the part: the separator and the location.
    sep_loc: (usize, usize),
    comma: bool,
    p_mark: bool,
    year: bool,
}

fn citations_in(doc: &Document, st: &Parts, entries: &[Entry]) -> Vec<Cite> {
    let mut out = Vec::new();
    for i in st.citing(doc) {
        let text = &doc.paragraphs[i].text;
        for m in PAREN.captures_iter(text) {
            let inner = m.get(1).unwrap();
            let mut parts = Vec::new();
            let mut at = inner.start();
            for raw in inner.as_str().split(';') {
                let (s, e) = (at, at + raw.len());
                at = e + 1;
                let lead = raw.len() - raw.trim_start().len();
                let mut p0 = s + lead;
                let mut body = raw.trim();
                if let Some(pm) = PREFIX.find(body) {
                    p0 += pm.end();
                    body = &body[pm.end()..];
                }
                if body.is_empty() {
                    continue;
                }
                if let Some(y) = APA_YEAR.captures(body) {
                    let a = y.name("a").unwrap().as_str().trim();
                    if author_like(a) && !a.is_empty() {
                        parts.push(Part {
                            span: (p0, p0 + body.len()),
                            author: a.into(),
                            author_span: (p0, p0 + a.len()),
                            loc: None,
                            sep_loc: (p0 + a.len(), p0 + body.len()),
                            comma: false,
                            p_mark: false,
                            year: true,
                        });
                    }
                    continue;
                }
                let (author, loc, sep_at, comma, p_mark) = match LOC.captures(body) {
                    // "ch 297" in "(Wonderlich 297)" is not a chapter: a word locator needs a space or comma before it.
                    Some(c) if !(c.name("sep").unwrap().as_str().is_empty() && c.name("p").is_none() && c.name("loc").unwrap().as_str().starts_with(char::is_alphabetic)) => {
                        let sep = c.name("sep").unwrap();
                        (body[..sep.start()].trim_end(), Some(c.name("loc").unwrap().as_str().to_string()), sep.start(), sep.as_str().contains(','), c.name("p").is_some())
                    }
                    _ => (body, None, body.len(), false, false),
                };
                if !author_like(author) {
                    continue;
                }
                let (name, by_author) = first_name(author);
                // Words alone in parentheses are a citation only when they name an entry.
                if loc.is_none() && !entries.iter().any(|e| matches(e, &name, by_author)) {
                    continue;
                }
                parts.push(Part {
                    span: (p0, p0 + body.len()),
                    author: author.into(),
                    author_span: (p0, p0 + author.len()),
                    loc,
                    sep_loc: (p0 + sep_at.min(author.len()), p0 + body.len()),
                    comma,
                    p_mark,
                    year: false,
                });
            }
            if !parts.is_empty() {
                out.push(Cite { para: i, span: (m.get(0).unwrap().start(), m.get(0).unwrap().end()), parts });
            }
        }
    }
    out
}

fn citations(doc: &Document, st: &Parts, entries: &[Entry], out: &mut Vec<Finding>) {
    let ps = &doc.paragraphs;
    let cites = citations_in(doc, st, entries);
    let mut used = vec![false; entries.len()];
    let mut reported_no_list = false;
    for c in &cites {
        let text = &ps[c.para].text;
        let cspan = |s: (usize, usize)| Some((ch(text, s.0), ch(text, s.1)));
        let single = c.parts.len() == 1;
        for p in &c.parts {
            if p.year {
                out.push(find(
                    "mla.cite.author-year",
                    Some(c.para),
                    cspan(p.span),
                    "This citation gives a year, as APA does. An MLA citation gives the author and the page, with no year and no comma, as in (Vega 42).".into(),
                    None,
                ));
            }
            if (p.comma || p.p_mark) && !p.author.is_empty() && p.loc.as_deref().is_some_and(|l| l.starts_with(|c: char| c.is_ascii_digit() || c == 'p')) {
                let page = p.loc.as_deref().unwrap().trim_start_matches("pp.").trim_start_matches("p.").trim();
                out.push(find(
                    "mla.cite.comma-page",
                    Some(c.para),
                    cspan(p.sep_loc),
                    format!("MLA puts no comma and no \"p.\" between the author and the page: ({} {page}).", p.author),
                    Some(format!(" {page}")),
                ));
            } else if p.p_mark && p.author.is_empty() {
                let page = p.loc.as_deref().unwrap().trim_start_matches("pp.").trim_start_matches("p.").trim();
                out.push(find("mla.cite.comma-page", Some(c.para), cspan(p.sep_loc), format!("MLA gives the page with no \"p.\": ({page})."), Some(page.into())));
            }
            if let Some(k) = p.author.find(" & ") {
                let a = p.author_span.0 + k + 1;
                out.push(find("mla.cite.ampersand", Some(c.para), cspan((a, a + 1)), "MLA writes \"and\" between two authors' names, not \"&\".".into(), Some("and".into())));
            }
            if !p.author.starts_with(['"', '“']) && !p.author.contains("et al") {
                let names = p.author.replace(" & ", ", ").replace(", and ", ", ").replace(" and ", ", ");
                if names.split(", ").filter(|n| !n.trim().is_empty()).count() >= 3 {
                    out.push(find(
                        "mla.cite.many-authors",
                        Some(c.para),
                        cspan(p.author_span),
                        "For a work with three or more authors, MLA gives the first author's surname and \"et al.\"".into(),
                        None,
                    ));
                }
            }
            if p.author.is_empty() {
                continue;
            }
            let (name, by_author) = first_name(&p.author);
            let whole = fold(&text[p.span.0..p.span.1]);
            let found: Vec<usize> = (0..entries.len()).filter(|&k| matches(&entries[k], &name, by_author) || entries[k].key == whole).collect();
            for &k in &found {
                used[k] = true;
            }
            if st.label.is_none() {
                if !reported_no_list {
                    out.push(find("mla.cite.no-list", None, None, "The paper cites sources but has no Works Cited list.".into(), None));
                    reported_no_list = true;
                }
                continue;
            }
            if found.is_empty() {
                out.push(find(
                    "mla.cite.missing-entry",
                    Some(c.para),
                    cspan(p.author_span),
                    format!("No Works Cited entry starts with \"{}\".", p.author.trim_matches(QUOTES)),
                    None,
                ));
                continue;
            }
            let titled = p.author.contains(['"', '“']) || p.author.contains(',');
            let by_name: Vec<usize> = found.iter().copied().filter(|&k| author_matches(&entries[k], &name)).collect();
            if by_author && !titled && by_name.len() >= 2 {
                out.push(find(
                    "mla.cite.same-author",
                    Some(c.para),
                    cspan(p.author_span),
                    format!("Works Cited has {} works by {}. Add a short title so readers know which one, as in ({}, \"Short Title\" 12).", by_name.len(), p.author, p.author),
                    None,
                ));
            }
            // "Vega argues ... (Vega 42)": the name is already in the sentence.
            // Only for a person: "the United States" in a sentence is not the government author named again.
            if single && by_author && p.loc.is_some() && !by_name.is_empty() && by_name.iter().all(|&k| entries[k].personal) {
                // Names inside other parentheses, such as an earlier "(qtd. in Copeland 132)", do not count.
                let before = PAREN.replace_all(&text[..c.span.0], " ");
                let sentence = [". ", "? ", "! "].iter().filter_map(|s| before.rfind(s)).max().map_or(&*before, |k| &before[k + 2..]);
                let surname = p.author.split(',').next().unwrap_or("").split(" and ").next().unwrap_or("").split(" et al").next().unwrap_or("").trim();
                if surname.chars().count() > 1 && format!(" {} ", fold(&sentence)).contains(&format!(" {} ", fold(surname))) {
                    out.push(find(
                        "mla.cite.author-repeated",
                        Some(c.para),
                        cspan((p.author_span.0, p.sep_loc.0 + (p.sep_loc.1 - p.sep_loc.0 - p.loc.as_deref().map_or(0, str::len)))),
                        format!("{surname} is named in the sentence, so the citation needs only the page."),
                        Some(String::new()),
                    ));
                }
            }
        }
    }
    // An entry named in the text ("Vega argues ... (42)") is cited too.
    let prose: String = st.citing(doc).iter().map(|&i| ps[i].text.as_str()).collect::<Vec<_>>().join(" ");
    let folded = format!(" {} ", fold(&prose));
    for (k, e) in entries.iter().enumerate() {
        if used[k] {
            continue;
        }
        let phrase = |k: &str| {
            let head: Vec<&str> = k.split(' ').take(4).collect();
            !k.is_empty() && folded.contains(&format!(" {} ", head.join(" ")))
        };
        let named = if e.by_author && !e.key.contains(' ') {
            !e.surname.is_empty() && prose.split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| w == e.surname || fold(w) == e.key)
        } else {
            phrase(&e.key) || e.titles.iter().any(|t| words(t) >= 2 && phrase(t))
        };
        if !named {
            let text = &ps[e.para].text;
            let lead: String = text.chars().skip(e.lead.0).take(e.lead.1 - e.lead.0).collect();
            out.push(find(
                "mla.cite.unused-entry",
                Some(e.para),
                Some(e.lead),
                format!("This entry ({}) is not cited or named in the paper.", lead.trim().trim_matches(QUOTES)),
                None,
            ));
        }
    }
}

// ------------------------------------------------------------------ quotations

/// The quoted stretches of a paragraph, as byte spans including the marks.
fn quoted(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, char)> = None;
    let mut prev: Option<char> = None;
    for (b, c) in text.char_indices() {
        match (open, c) {
            (None, '“') => open = Some((b, '”')),
            (None, '"') if prev.is_none_or(|p| p.is_whitespace() || p == '(' || p == '—') => open = Some((b, '"')),
            (Some((s, close)), c) if c == close => {
                out.push((s, b + c.len_utf8()));
                open = None;
            }
            _ => {}
        }
        prev = Some(c);
    }
    out
}

static PERIOD_CITE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\.(["”])\s*\(([^()]{1,100})\)(\.?)"#).unwrap());
static BLOCK_CITE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([^\s.?!])\s*\(([^()]{1,100})\)\s*\.\s*$").unwrap());

fn quotations(doc: &Document, st: &Parts, entries: &[Entry], out: &mut Vec<Finding>) {
    let ps = &doc.paragraphs;
    let cite_like = |c: &str| c.chars().any(|x| x.is_ascii_digit()) || {
        let (name, by_author) = first_name(c);
        entries.iter().any(|e| matches(e, &name, by_author))
    };
    for i in st.body(doc) {
        let text = &ps[i].text;
        if is_block(&ps[i]) {
            let t = text.trim();
            if t.starts_with(['"', '“']) && t.trim_end_matches(|c: char| c != '"' && c != '”').len() > t.len() / 2 {
                out.push(find("mla.quote.block-marks", Some(i), Some(whole(text)), "A block quotation takes no quotation marks; the indent shows it is quoted.".into(), None));
            }
            if let Some(m) = BLOCK_CITE.captures(text) {
                let from = m.get(1).unwrap().end();
                let c = m.get(2).unwrap().as_str();
                if cite_like(c) {
                    out.push(find(
                        "mla.quote.block-citation",
                        Some(i),
                        Some((ch(text, from), ch(text, text.trim_end().len()))),
                        "In a block quotation the citation comes after the final period, as in: ... end of the quotation. (Vega 42)".into(),
                        Some(format!(". ({c})")),
                    ));
                }
            }
            continue;
        }
        for (s, e) in quoted(text) {
            // A typed line holds about 90 characters, so more than about 380 runs past four lines.
            let n = text[s..e].chars().count();
            if n > 380 {
                out.push(find(
                    "mla.quote.long",
                    Some(i),
                    Some((ch(text, s), ch(text, e))),
                    format!("This quotation runs {} words, more than four typed lines. Set it off as a block quotation, indented half an inch, with no quotation marks.", words(&text[s..e])),
                    None,
                ));
            }
        }
        for m in PERIOD_CITE.captures_iter(text) {
            let c = m.get(2).unwrap().as_str();
            if !cite_like(c) {
                continue;
            }
            let all = m.get(0).unwrap();
            // ". . ." at the end of a quotation is an ellipsis, not the sentence's period.
            let before = text[..all.start()].trim_end();
            if before.ends_with(". .") || before.ends_with("..") || before.ends_with('…') {
                continue;
            }
            let q = m.get(1).unwrap().as_str();
            out.push(find(
                "mla.quote.period",
                Some(i),
                Some((ch(text, all.start()), ch(text, all.end()))),
                "The period goes after the citation, not inside the quotation marks: ... end of the quotation\" (Vega 42).".into(),
                Some(format!("{q} ({c}).")),
            ));
        }
    }
}

// ------------------------------------------------------------------ Works Cited

static APA_AUTHOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\p{Lu}[\p{L}'’\-]+(?: \p{Lu}[\p{L}'’\-]+)?, (?:\p{Lu}\.\s?){1,3}(?:,|\s*\(|\s*&|$)").unwrap());
static APA_DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^[^"“]{2,160}?(\((?:1[5-9]|20)\d{2}[a-z]?(?:, [A-Z][a-z]+(?: \d{1,2})?)?\)|\(n\.\s?d\.\))\."#).unwrap());
static VOL_ISSUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{1,4})\((\d{1,4}(?:[-–]\d{1,4})?)\)").unwrap());
static PROTOCOL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bhttps?://(\S+)").unwrap());

fn works_cited(doc: &Document, st: &Parts, entries: &[Entry], out: &mut Vec<Finding>) {
    let ps = &doc.paragraphs;
    let Some(l) = st.label else { return };
    let label = ps[l].text.trim().trim_end_matches(':').trim();
    let want = if st.entries.len() == 1 { "Work Cited" } else { "Works Cited" };
    if !matches!(label.to_lowercase().as_str(), "works cited" | "work cited" | "works consulted") {
        out.push(find(
            "mla.wc.label",
            Some(l),
            Some(whole(&ps[l].text)),
            format!("MLA labels the list \"{want}\", not \"{label}\"."),
            Some(want.into()),
        ));
    }
    if ps[l].alignment.is_some_and(|a| a != Alignment::Center) {
        out.push(find("mla.wc.label-center", Some(l), Some(whole(&ps[l].text)), "Center the Works Cited label.".into(), None));
    }
    if ps[l].new_page == Some(false) {
        out.push(find("mla.wc.new-page", Some(l), Some(whole(&ps[l].text)), "Start Works Cited on a new page: put a page break before the label.".into(), None));
    }
    let firsts: Vec<usize> = (0..st.entries.len()).filter(|&k| !continues(doc, st, k)).map(|k| st.entries[k]).collect();
    let flat: Vec<usize> = firsts
        .iter()
        .copied()
        .filter(|&i| ps[i].first_line_indent_twips.is_some() && !(ps[i].first_line_indent_twips.unwrap_or(0) <= -300 || ps[i].hanging_indent_twips.is_some_and(|h| h >= 300)))
        .collect();
    if let Some(&i) = flat.first() {
        let n = flat.len();
        out.push(find(
            "mla.wc.hanging",
            Some(i),
            Some(whole(&ps[i].text)),
            format!("{n} of {} entries {} no hanging indent. This is the first.", firsts.len(), if n == 1 { "has" } else { "have" }),
            None,
        ));
    }
    let single: Vec<usize> = st.entries.iter().copied().filter(|&i| ps[i].line_spacing.is_some_and(|s| s < 1.9)).collect();
    if let Some(&i) = single.first() {
        out.push(find("mla.wc.spacing", Some(i), Some(whole(&ps[i].text)), format!("{} entries are not double-spaced. This is the first.", single.len()), None));
    }
    // Alphabetical by what each entry starts with; "---." entries follow their author and are left out.
    let mut prev: Option<(String, usize)> = None;
    for e in entries {
        let text = ps[e.para].text.trim_start();
        if text.starts_with(['-', '—', '–']) {
            continue;
        }
        let key = sort_key(&if e.by_author { fold(text) } else { title_key(text) });
        if let Some((p, pi)) = &prev {
            if key < *p {
                let before: String = ps[*pi].text.trim().chars().take(30).collect();
                out.push(find(
                    "mla.wc.order",
                    Some(e.para),
                    Some(e.lead),
                    format!("Entries go in alphabetical order. This one should come before \"{before}...\"."),
                    None,
                ));
                continue;
            }
        }
        prev = Some((key, e.para));
    }
    for &i in &st.entries {
        let text = &ps[i].text;
        if let Some(m) = APA_AUTHOR.find(text) {
            let end = text[..m.end()].trim_end_matches([',', '(', '&', ' ']).len();
            out.push(find(
                "mla.wc.apa-author",
                Some(i),
                Some((ch(text, m.start() + (m.as_str().len() - m.as_str().trim_start().len())), ch(text, end))),
                "MLA spells out the author's name as it appears in the source (Vega, Ana), not with initials as APA does.".into(),
                None,
            ));
        }
        if let Some(c) = APA_DATE.captures(text) {
            let g = c.get(1).unwrap();
            out.push(find(
                "mla.wc.apa-date",
                Some(i),
                Some((ch(text, g.start()), ch(text, g.end()))),
                "A year in parentheses after the author is APA style. In MLA the date comes later, with the publication details.".into(),
                None,
            ));
        }
        for c in VOL_ISSUE.captures_iter(text) {
            let g = c.get(0).unwrap();
            let (v, n) = (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str());
            out.push(find(
                "mla.wc.vol-issue",
                Some(i),
                Some((ch(text, g.start()), ch(text, g.end()))),
                format!("MLA writes the volume and issue out: vol. {v}, no. {n}."),
                Some(format!("vol. {v}, no. {n}")),
            ));
        }
        for c in PROTOCOL.captures_iter(text) {
            let rest = c.get(1).unwrap().as_str().to_lowercase();
            if rest.starts_with("doi.org/") || rest.starts_with("dx.doi.org/") {
                continue;
            }
            let g = c.get(0).unwrap();
            let proto = c.get(1).unwrap().start();
            out.push(find(
                "mla.wc.url-protocol",
                Some(i),
                Some((ch(text, g.start()), ch(text, proto))),
                "MLA usually leaves http:// or https:// off a web address (but keeps https:// before a DOI).".into(),
                Some(String::new()),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apa7::Header;

    fn para(text: &str) -> Paragraph {
        Paragraph::new(text)
    }

    fn doc(texts: &[&str]) -> Document {
        Document { paragraphs: texts.iter().map(|t| para(t)).collect(), headers: None, margins: None, notes: None }
    }

    fn rules(d: &Document) -> Vec<&'static str> {
        review(d).into_iter().map(|f| f.rule).collect()
    }

    const BODY: &str = "Ana Vega argues that sleep shapes how students remember lectures (42). Later work agrees that rest matters more than review (Okafor and Lee 7).";

    fn clean() -> Vec<&'static str> {
        vec![
            "Maria Ruiz",
            "Professor Chen",
            "English 101",
            "12 December 2026",
            "Sleep and Memory",
            BODY,
            "Works Cited",
            "Okafor, Ben, and Kim Lee. \"Rest and Recall.\" Journal of Sleep, vol. 4, no. 2, 2020, pp. 1-9.",
            "Vega, Ana. Sleep and the Student Mind. Norton, 2019.",
        ]
    }

    #[test]
    fn every_rule_has_a_comment_and_a_unique_id() {
        let mut ids: Vec<&str> = RULES.iter().map(|r| r.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), RULES.len());
        assert!(RULES.iter().all(|r| r.comment.starts_with("MLA-")));
        assert!(CITATION_RULES.iter().all(|c| RULES.iter().any(|r| r.id == *c)));
    }

    #[test]
    fn a_clean_paper_is_quiet() {
        assert_eq!(rules(&doc(&clean())), Vec::<&str>::new());
    }

    #[test]
    fn the_heading_and_title() {
        let mut t = clean();
        t.drain(1..3);
        assert_eq!(rules(&doc(&t)), ["mla.heading.lines"]);
        let mut d = doc(&clean());
        for p in d.paragraphs.iter_mut() {
            p.alignment = Some(Alignment::Left);
        }
        d.paragraphs[4].alignment = Some(Alignment::Center);
        d.paragraphs[6].alignment = Some(Alignment::Center);
        d.paragraphs[4].bold = Some(true);
        let f = review(&d);
        assert_eq!(f.iter().map(|x| x.rule).collect::<Vec<_>>(), ["mla.title.format"]);
        assert!(f[0].message.contains("bold"));
        d.paragraphs[4].alignment = Some(Alignment::Left);
        assert!(review(&d)[0].message.contains("not centered and bold"));
        d.paragraphs.remove(4);
        assert_eq!(rules(&d), ["mla.title.missing"]);
    }

    #[test]
    fn the_page_header() {
        let mut d = doc(&clean());
        d.headers = Some(vec![Header { text: "Ruiz".into(), page_number: true, first_page: false }]);
        assert!(rules(&d).is_empty());
        d.headers = Some(vec![Header { text: "SLEEP AND MEMORY".into(), page_number: true, first_page: false }]);
        assert_eq!(rules(&d), ["mla.header.name"]);
        d.headers = Some(vec![]);
        assert_eq!(rules(&d), ["mla.header.page"]);
    }

    #[test]
    fn formatting_from_a_word_file() {
        let mut d = doc(&clean());
        for p in d.paragraphs.iter_mut() {
            p.alignment = Some(Alignment::Left);
            p.line_spacing = Some(2.0);
            p.first_line_indent_twips = Some(0);
            p.font_size_pt = Some(12.0);
        }
        d.paragraphs[4].alignment = Some(Alignment::Center);
        d.paragraphs[6].alignment = Some(Alignment::Center);
        d.paragraphs[5].first_line_indent_twips = Some(720);
        d.paragraphs[7].first_line_indent_twips = Some(-720);
        d.paragraphs[8].first_line_indent_twips = Some(-720);
        assert!(rules(&d).is_empty(), "{:?}", review(&d));
        d.paragraphs[5].line_spacing = Some(1.0);
        d.paragraphs[5].first_line_indent_twips = Some(0);
        d.paragraphs[5].font_size_pt = Some(10.0);
        d.paragraphs[5].alignment = Some(Alignment::Justify);
        d.paragraphs[8].first_line_indent_twips = Some(0);
        d.paragraphs[6].alignment = Some(Alignment::Left);
        let got = rules(&d);
        for r in ["mla.format.spacing", "mla.format.indent", "mla.format.font-size", "mla.format.justified", "mla.wc.hanging", "mla.wc.label-center"] {
            assert!(got.contains(&r), "{r} in {got:?}");
        }
    }

    #[test]
    fn margins_and_works_cited_page() {
        let mut d = doc(&clean());
        let l = d.paragraphs.iter().position(|p| p.text == "Works Cited").unwrap();
        // A plain-text paper says nothing about pages, so neither check runs.
        assert!(!rules(&d).iter().any(|r| *r == "mla.format.margins" || *r == "mla.wc.new-page"));
        d.margins = Some(vec![[1440, 1440, 1440, 1440]]);
        d.paragraphs[l].new_page = Some(true);
        assert!(!rules(&d).iter().any(|r| *r == "mla.format.margins" || *r == "mla.wc.new-page"));
        d.margins = Some(vec![[1440, 1152, 1440, 1440]]);
        d.paragraphs[l].new_page = Some(false);
        let f = review(&d);
        assert_eq!(f.iter().find(|x| x.rule == "mla.format.margins").unwrap().message, "The right margin is 0.8 inch. MLA sets 1-inch margins on every side.");
        assert!(f.iter().any(|x| x.rule == "mla.wc.new-page" && x.paragraph == Some(l)));
    }

    #[test]
    fn citations_against_works_cited() {
        let mut t = clean();
        t[5] = "Sleep matters (Vega 42). Rest helps too (Okafor and Lee 7). Nobody wrote this (Smith 3).";
        t.push("Zhou, Wei. Unread Book. Penguin, 2018.");
        let f = review(&doc(&t));
        let missing = f.iter().find(|x| x.rule == "mla.cite.missing-entry").unwrap();
        let at = t[5].find("Smith").unwrap();
        assert_eq!((missing.start, missing.end), (Some(at), Some(at + 5)));
        let unused = f.iter().find(|x| x.rule == "mla.cite.unused-entry").unwrap();
        assert!(unused.message.contains("Zhou"));
        assert_eq!(f.len(), 2, "{f:?}");
        // Named in the text, an entry is cited even when the citation gives only the page.
        t[5] = "Zhou shows this (3). Vega agrees (42), and so do Okafor and Lee (7).";
        assert!(rules(&doc(&t)).is_empty());
        let mut no_list = clean();
        no_list.truncate(6);
        assert_eq!(rules(&doc(&no_list)), ["mla.cite.no-list"]);
    }

    #[test]
    fn citation_form() {
        let mut t = clean();
        let check = |t: &mut Vec<&'static str>, body: &'static str| {
            t[5] = body;
            review(&doc(t)).into_iter().filter(|f| !f.rule.ends_with("unused-entry")).map(|f| (f.rule, f.fix)).collect::<Vec<_>>()
        };
        assert_eq!(check(&mut t, "Sleep matters (Vega, 2019)."), [("mla.cite.author-year", None)]);
        assert_eq!(check(&mut t, "Sleep matters (Vega, p. 42)."), [("mla.cite.comma-page", Some(" 42".to_string()))]);
        assert_eq!(check(&mut t, "Sleep matters (Vega, 42)."), [("mla.cite.comma-page", Some(" 42".to_string()))]);
        assert_eq!(check(&mut t, "Rest helps (Okafor & Lee 7)."), [("mla.cite.ampersand", Some("and".to_string()))]);
        assert_eq!(check(&mut t, "Vega argues that sleep matters (Vega 42)."), [("mla.cite.author-repeated", Some(String::new()))]);
        assert_eq!(check(&mut t, "Sleep matters (Vega, ch. 2) and (Okafor et al. 3)."), []);
        let f = review(&doc(&{
            let mut t = clean();
            t[5] = "Vega argues that sleep matters (Vega 42).";
            t
        }));
        let r = f.iter().find(|x| x.rule == "mla.cite.author-repeated").unwrap();
        let text = "Vega argues that sleep matters (Vega 42).";
        let span: String = text.chars().skip(r.start.unwrap()).take(r.end.unwrap() - r.start.unwrap()).collect();
        assert_eq!(span, "Vega ");
        let mut t = clean();
        t[5] = "Three wrote it (Okafor, Lee, and Park 7). Vega wrote twice (Vega 12).";
        t.push("Vega, Ana. Waking Hours. Norton, 2021.");
        let got = rules(&doc(&t));
        assert!(got.contains(&"mla.cite.many-authors") && got.contains(&"mla.cite.same-author"), "{got:?}");
        t[5] = "Vega wrote twice (Vega, Waking Hours 12) and so on (Vega, \"Sleep\" 3). Okafor and Lee agree (7).";
        assert!(!rules(&doc(&t)).contains(&"mla.cite.same-author"));
        // Figures, examples and abbreviations are not citations.
        t[5] = "See the chart (Figure 2) and the agency (NASA). Her later book agrees (Vega, Waking Hours 4). Okafor and Lee too (7).";
        assert!(rules(&doc(&t)).is_empty(), "{:?}", review(&doc(&t)));
    }

    #[test]
    fn quotations() {
        let mut t = clean();
        t[5] = "Vega writes that \"sleep is memory's workshop.\" (42). Okafor and Lee agree (7).";
        let f = review(&doc(&t));
        assert_eq!(f.iter().map(|x| (x.rule, x.fix.clone())).collect::<Vec<_>>(), [("mla.quote.period", Some("\" (42).".to_string()))]);
        let long = format!("Vega writes, \"{}\" (42). Okafor and Lee agree (7).", "sleep shapes memory ".repeat(24).trim_end());
        t[5] = Box::leak(long.into_boxed_str());
        assert_eq!(rules(&doc(&t)), ["mla.quote.long"]);
        let mut d = doc(&clean());
        d.paragraphs.insert(6, Paragraph { left_indent_twips: Some(720), ..para("\"Sleep is the workshop of memory, and every night it rebuilds what the day began\" (Vega 42).") });
        let got = rules(&d);
        assert_eq!(got, ["mla.quote.block-marks", "mla.quote.block-citation"]);
        let f = review(&d);
        assert_eq!(f[1].fix.as_deref(), Some(". (Vega 42)"));
    }

    #[test]
    fn what_the_test_papers_taught() {
        // Endnotes and captions are not body paragraphs; citations by short title find their entries; "ch" inside a name is not a
        // chapter; an ellipsis is not a misplaced period; a numeral sorts as a word; a country named in a sentence is not the author.
        let t = vec![
            "Maria Ruiz",
            "Professor Chen",
            "English 101",
            "12 December 2026",
            "Sleep and Memory",
            "Vega calls sleep the mind's workshop (Nothing 15), a view shared by others (\"Speak\" 25) and by Wonderlich (Wonderlich 297).",
            "Fig. 1. A chart of sleep hours (Vega, Nothing 3).",
            "Most of the studies were done in the United States and published there (United States 61). One writer adds, \"the rest . . .\" (Vega, \"Speak\" 7), and stops.",
            "Twelve students agreed (\"12 Rested\"). One study is quoted at second hand (qtd. in Lee 4): \"sleep is work\" (Lee 4).",
            "Notes",
            "1. A note with no indent at all, which is fine for this check to leave alone because it is an endnote. See also Hinnant.",
            "Works Cited",
            "Hinnant, Charles. Sleep Stories. Norton, 2004.",
            "Lee, Kim. Rest. Norton, 2010.",
            "\"12 Rested.\" Sleep Weekly, 2 Jan. 2020.",
            "United States, Department of Health and Human Services. Sleep Data. 2019.",
            "Vega, Ana. Nothing Ever Dies: Sleep and the Mind. Norton, 2019.",
            "---. \"Speak of the Night.\" Sleep Review, vol. 2, no. 1, 2020, pp. 20-30.",
            "Wonderlich, Anna, and Kim Lee. \"Childhood and Sleep",
            "in Adults.\" Journal of Rest, vol. 3, no. 1, 2021, pp. 290-99.",
        ];
        let mut d = doc(&t);
        for p in d.paragraphs.iter_mut() {
            p.first_line_indent_twips = Some(720);
        }
        d.paragraphs[6].first_line_indent_twips = Some(0);
        d.paragraphs[10].first_line_indent_twips = Some(0);
        for i in 12..=19 {
            d.paragraphs[i].first_line_indent_twips = Some(-720);
        }
        d.paragraphs[19].first_line_indent_twips = Some(0);
        assert!(review(&d).is_empty(), "{:#?}", review(&d));
        // A page with no author still loses its "p.": (p. 12) becomes (12).
        let t = ["Sleep matters, a lot more than we think it does in the end (p. 12).", "Works Cited", "Vega, Ana. Sleep. Norton, 2019."];
        assert!(review(&doc(&t)).iter().any(|f| f.rule == "mla.cite.comma-page"));
    }

    #[test]
    fn works_cited_entries() {
        let mut t = clean();
        t[6] = "References";
        t[7] = "Okafor, B., & Lee, K. (2020). Rest and recall. Journal of Sleep, 4(2), 1-9. https://example.org/rest";
        t[8] = "Vega, Ana. Sleep and the Student Mind. Norton, 2019. https://doi.org/10.1/x";
        let f = review(&doc(&t));
        let got: Vec<_> = f.iter().map(|x| (x.rule, x.fix.clone())).collect();
        assert_eq!(
            got,
            [
                ("mla.wc.label", Some("Works Cited".to_string())),
                ("mla.wc.apa-author", None),
                ("mla.wc.apa-date", None),
                ("mla.wc.vol-issue", Some("vol. 4, no. 2".to_string())),
                ("mla.wc.url-protocol", Some(String::new())),
            ]
        );
        let url = f.last().unwrap();
        let span: String = t[7].chars().skip(url.start.unwrap()).take(url.end.unwrap() - url.start.unwrap()).collect();
        assert_eq!(span, "https://");
        let mut t = clean();
        t.swap(7, 8);
        assert_eq!(rules(&doc(&t)), ["mla.wc.order"]);
        assert_eq!(fold("\u{141}ukasik, \u{d8}stby"), "lukasik ostby");
        // A title-first entry sorts by its title without the article; "---" follows its author.
        let mut t = clean();
        t[5] = "Sleep matters (Vega, Sleep 42; \"Rest Matters\" 2; Okafor and Lee 7; Vega, Waking 3).";
        t.insert(8, "\"The Rest Matters.\" Sleep Weekly, 2 Jan. 2020, p. 2.");
        t.push("---. Waking Hours. Norton, 2021.");
        assert!(rules(&doc(&t)).is_empty(), "{:?}", review(&doc(&t)));
    }
}
