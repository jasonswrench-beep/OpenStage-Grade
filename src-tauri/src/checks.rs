// SPDX-License-Identifier: Apache-2.0
//! What an assignment asks the style review to check. An assignment can follow a style only in part: its references, say, while its
//! pages follow the instructor's own template. And it can be an annotated bibliography, where every source is followed by the student's
//! notes on it. The reviews expect a paper with its list at the end, so such a paper is handed to them in that order (the annotations,
//! then the sources as the list), and what they find is put back where it stands in the student's file.

use apa7::{Document, Paragraph};
use regex::Regex;
use std::sync::LazyLock;

/// The parts of a style an assignment can leave out.
pub const PARTS: [&str; 5] = ["references", "citations", "layout", "title", "numbers"];

/// The part of the style a rule belongs to.
pub fn part_of(rule: &str) -> &'static str {
    let rule = ["mla.", "cms.", "tur."].iter().find_map(|s| rule.strip_prefix(s)).unwrap_or(rule);
    match rule {
        "format.title" => return "title",
        "refs.label" => return "references",
        "ref.personal-communication" => return "citations",
        // How the list sits on the page, rather than how a source is written.
        "ref.hanging-indent" | "wc.hanging" | "wc.spacing" | "wc.new-page" | "wc.label-center" | "list.hanging" | "list.new-page" | "list.center" => return "layout",
        _ => {}
    }
    let (group, name) = rule.split_once('.').unwrap_or((rule, ""));
    match group {
        "ref" | "wc" => "references",
        "list" if name.starts_with("missing") || name.starts_with("uncited") => "citations",
        "list" => "references",
        "refs" | "cite" | "notes" | "quote" | "system" => "citations",
        "paper" | "title" => "title",
        "prose" | "number" => "numbers",
        _ => "layout",
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Checks {
    /// The PARTS not checked.
    pub off: Vec<String>,
    /// Each source is followed by an annotation.
    pub annotated: bool,
}

/// Rules that do not fit an annotated bibliography: its sources need no citation, and its annotations are indented as blocks.
const NOT_ANNOTATED: &[&str] = &[
    "refs.uncited", "refs.missing-list", "format.first-line-indent",
    "mla.cite.unused-entry", "mla.cite.no-list", "mla.format.indent",
    "cms.list.uncited-bib", "cms.list.uncited-ref", "cms.list.missing", "cms.format.indent", "cms.system.notes",
    "tur.list.uncited-bib", "tur.list.uncited-ref", "tur.list.missing-bib", "tur.list.missing-ref", "tur.format.indent", "tur.system.notes",
];

impl Checks {
    /// The paper as the review should read it.
    pub fn prepare(&self, doc: Document, style: &str) -> Prepared {
        let split = if self.annotated { split(&doc, style) } else { None };
        match split {
            Some((doc, from, by_topic)) => Prepared { doc, from: Some(from), by_topic },
            None => Prepared { doc, from: None, by_topic: false },
        }
    }

    pub fn wants(&self, rule: &str) -> bool {
        !self.off.iter().any(|p| p == part_of(rule)) && !(self.annotated && NOT_ANNOTATED.contains(&rule))
    }
}

pub struct Prepared {
    pub doc: Document,
    /// For a paper put in another order: where each paragraph came from (paragraph, characters before it). None for the label added.
    from: Option<Vec<Option<(usize, usize)>>>,
    /// Sources grouped under headings, so the list as a whole is not in alphabetical order.
    by_topic: bool,
}

impl Prepared {
    /// Where something found in paragraph `p` stands in the student's file, and how far its characters move. None if it is about the
    /// label that was added, or about the order of a list kept by topic.
    pub fn place(&self, rule: &str, p: Option<usize>) -> Option<(Option<usize>, usize)> {
        if self.by_topic && matches!(rule, "ref.order" | "mla.wc.order" | "cms.list.order" | "cms.list.order-years" | "tur.list.order" | "tur.list.order-ref") {
            return None;
        }
        match (&self.from, p) {
            (Some(from), Some(p)) => from.get(p).copied().flatten().map(|(src, off)| (Some(src), off)),
            _ => Some((p, 0)),
        }
    }
}

/// Keeps the findings an assignment asked for, each at its place in the student's file.
#[macro_export]
macro_rules! settle {
    ($found:expr, $checks:expr, $prep:expr) => {{
        let mut v: Vec<_> = $found
            .into_iter()
            .filter(|f| $checks.wants(f.rule))
            .filter_map(|mut f| {
                let (p, by) = $prep.place(f.rule, f.paragraph)?;
                f.paragraph = p;
                f.start = f.start.map(|x| x + by);
                f.end = f.end.map(|x| x + by);
                Some(f)
            })
            .collect();
        v.sort_by_key(|f| (f.paragraph.map_or(0, |p| p + 1), f.start.unwrap_or(0)));
        v
    }};
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Telling sources from annotations

fn re(s: &str) -> Regex {
    Regex::new(s).expect("a fixed pattern")
}
/// "Citation:", "Source 2:", "3." or "[4]" before a source.
static LABEL: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^\s*(?:(?:(?:apa|mla|full|complete|chicago)\s+)*(?:citation|reference|source|entry|article|bibliography entry)\s*(?:\(?#?\s*\d{1,2}\)?)?\s*[:.\u{2013}\u{2014}-]\s*|\d{1,2}[.)]\s+|\[\d{1,2}\]\s*)"));
/// A date in parentheses, as APA and author-date lists give it.
static DATE: LazyLock<Regex> = LazyLock::new(|| re(r"\((?:(?:1[5-9]|20)\d\d[a-z]?|n\.\s?d\.|in press)(?:[,/\u{2013}-][^)]{0,30})?\)"));
static INITIALS: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:(?:van|von|de|der|den|da|di|du|la|le|del|della|ten|ter)\s+)*\p{Lu}[\p{L}'\u{2019} -]{0,50},?\s+\p{Lu}\."));
/// "Adams, Rita T., and Lee Cole." up to the stop after the names.
static NAMES: LazyLock<Regex> = LazyLock::new(|| re(r"^\p{Lu}[\p{L}'\u{2019}-]+(?: \p{Lu}[\p{L}'\u{2019}-]+)?, \p{Lu}[\p{L}.'\u{2019}-]*(?:,? (?:and |& )?\p{Lu}[\p{L}.'\u{2019}-]*)*(?:,? et al)?(?:, (?:editors?|eds?|translators?|trans))?\.?\s"));
/// A title in quotation marks with something after it that is not a sentence going on.
static QUOTED: LazyLock<Regex> = LazyLock::new(|| re("^[\"\u{201c}][^\"\u{201d}]{4,250}[\"\u{201d}]\\.?\\s+\\p{Lu}"));
static YEAR: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:1[5-9]|20)\d\d\b|\bn\.\s?d\."));
/// What a source has and a sentence seldom does: a link, volume(issue), or page numbers after a comma or a colon.
static SIGNAL: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)https?://|www\.|doi\.org|\bdoi:|\d+\s?\(\d+(?:[\u{2013}-]\d+)?\)|\bvol\. ?\d|\bno\. ?\d|[,:] ?(?:pp?\. ?)?\d+[\u{2013}-]\d+|\b(?:press|publishers?|publishing|books)\b[,.]"));
static LINK: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(?:(?:retrieved|available) from:?\s+)?(?:https?://|www\.|doi:)\S+\.?$"));
/// A title in quotation marks, anywhere in a line.
static TITLE: LazyLock<Regex> = LazyLock::new(|| re("[\"\u{201c}][^\"\u{201d}]{4,250}[\"\u{201d}]"));
/// Words that open a sentence and can look like a surname before a comma.
const OPENERS: &[&str] = &["However", "Overall", "Additionally", "Furthermore", "Finally", "First", "Second", "Third", "Also", "Therefore", "Moreover", "Lastly", "Next", "Then", "In", "While", "Although", "Thus", "Hence", "Similarly", "Likewise", "Instead", "Still", "Yet", "Today", "Here"];

fn words(s: &str) -> usize {
    s.split_whitespace().count()
}

/// Whether the words before a date or a title are all names and initials, however they are punctuated ("Smith. J, & Lee. K."), with a
/// surname first and an initial somewhere, so that "Adams, Baker, and Cole (2019) studied" is not taken for one.
fn only_names(before: &str) -> bool {
    const SMALL: &[&str] = &["and", "et", "al", "van", "von", "de", "der", "den", "da", "di", "du", "la", "le", "del", "della", "ten", "ter", "eds", "ed"];
    let bare: Vec<&str> = before.split(|c: char| c.is_whitespace() || matches!(c, ',' | '.')).map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).filter(|w| !w.is_empty()).collect();
    let initial = |w: &str| w.chars().count() == 1 && w.chars().all(char::is_uppercase);
    bare.len() <= 60
        && bare.first().is_some_and(|w| w.chars().count() > 1 && w.chars().next().is_some_and(char::is_uppercase) && !OPENERS.contains(w))
        && bare.iter().skip(1).any(|w| initial(w))
        && bare.iter().all(|w| SMALL.contains(w) || (w.chars().next().is_some_and(char::is_uppercase) && !w.chars().any(|c| c.is_ascii_digit())))
}

/// Whether text starts with names, a date in parentheses and a stop, as nothing but a source does: "Smith, J., & Lee, K. (2020)."
pub(crate) fn starts_source(text: &str) -> bool {
    let t = text.trim();
    let t = t[LABEL.find(t).map_or(0, |m| m.end())..].trim_start();
    DATE.find(t).is_some_and(|d| only_names(&t[..d.start()]) && t[d.end()..].trim_start().starts_with('.'))
}

/// Whether text has what ends a source: a link, or pages after a volume.
pub(crate) fn has_signal(text: &str) -> bool {
    SIGNAL.is_match(text)
}

/// Characters of `text` before the source itself: a label such as "Citation:", or nothing.
fn label_chars(text: &str) -> usize {
    LABEL.find(text).map_or(0, |m| text[..m.end()].chars().count())
}

/// Whether a line of text opens the way a source does: names, then a date or a stop.
pub(crate) fn opens_source(line: &str) -> bool {
    let t = line.trim();
    let t = t[LABEL.find(t).map_or(0, |m| m.end())..].trim_start();
    !OPENERS.contains(&t.split([',', ' ']).next().unwrap_or("")) && ((INITIALS.is_match(t) && DATE.is_match(t)) || NAMES.is_match(t))
}

/// Whether a line opens with a label for a source ("Citation:", "Source 2:") and then one.
pub(crate) fn labels_source(line: &str) -> bool {
    LABEL.is_match(line.trim()) && opens_source(line)
}

/// Whether a paragraph (or a line of one) is a source rather than an annotation. A source that is missing a piece still counts; a
/// sentence that names an author and a year does not.
fn is_source(text: &str, hanging: bool) -> bool {
    let lead = text.trim_start();
    let label = LABEL.find(lead).map_or(0, |m| m.end());
    let t = lead[label..].trim();
    if !(4..=130).contains(&words(t)) || OPENERS.contains(&t.split([',', ' ']).next().unwrap_or("")) {
        return false;
    }
    let signal = SIGNAL.is_match(t);
    if let Some(d) = DATE.find(t) {
        let (before, after) = (t[..d.start()].trim_end(), t[d.end()..].trim_start());
        let stops = after.starts_with('.');
        if INITIALS.is_match(t) && words(before) <= 60 && (stops || signal) {
            return true;
        }
        // A group, or a title standing first: "World Health Organization. (2020)."
        if only_names(before) && signal && (stops || words(t) <= 60) {
            return true;
        }
        let one = before.strip_suffix('.').is_some_and(|b| !b.contains(". "));
        if one && words(before) <= 20 && (stops || signal) {
            return true;
        }
    }
    let dated = YEAR.is_match(t);
    // Names, then a title in quotation marks, as MLA and Chicago give it: "Adams, Rita. \u{201c}Sleep.\u{201d} ..."
    let titled = TITLE.find(t).is_some_and(|q| {
        let before = t[..q.start()].trim_end();
        (1..=12).contains(&words(before)) && before.ends_with([',', '.']) && before.split_whitespace().all(|w| w == "and" || w == "&" || w == "et" || w.starts_with("al") || w.starts_with(char::is_uppercase))
    });
    let named = NAMES.is_match(t) || INITIALS.is_match(t);
    (named && signal) || (titled && signal && dated && words(t) <= 60) || (QUOTED.is_match(t) && signal && dated) || (hanging && signal && dated)
}

/// A piece of one paragraph of the file: the whole of it, or one line of a paragraph typed with line breaks.
struct Piece {
    src: usize,
    /// Characters of the paragraph before the piece, and its length in characters.
    at: usize,
    len: usize,
    source: bool,
}

fn pieces(doc: &Document) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for (src, p) in doc.paragraphs.iter().enumerate() {
        let n = p.text.chars().count();
        let hanging = p.hanging_indent_twips.unwrap_or(0) > 0 || p.first_line_indent_twips.unwrap_or(0) < 0;
        let lines: Vec<&str> = p.text.split('\n').collect();
        let done = |l: &str| {
            let l = l.trim_end();
            l.ends_with(['.', ')']) || l.rsplit(' ').next().is_some_and(|w| w.starts_with("http") || w.starts_with("doi"))
        };
        // The source and its annotation in one paragraph, with a line break between them.
        if lines.len() > 1 && lines.iter().any(|l| is_source(l, hanging) && done(l)) {
            let mut at = 0;
            for l in lines {
                let len = l.chars().count();
                if !l.trim().is_empty() {
                    let source = is_source(l, hanging) || (LINK.is_match(l.trim()) && out.last().is_some_and(|x| x.source && x.src == src));
                    out.push(Piece { src, at, len, source });
                }
                at += len + 1;
            }
            continue;
        }
        // A link on a line of its own after a source is the end of that source.
        let source = p.heading_level.is_none() && (is_source(&p.text, hanging) || (LINK.is_match(p.text.trim()) && out.last().is_some_and(|x| x.source)));
        out.push(Piece { src, at: 0, len: n, source });
    }
    for x in out.iter_mut().filter(|x| x.source) {
        let text: String = doc.paragraphs[x.src].text.chars().skip(x.at).take(x.len).collect();
        let by = label_chars(&text);
        x.at += by;
        x.len -= by;
    }
    out
}

/// How many sources an annotated bibliography was found to have.
pub fn sources(doc: &Document) -> usize {
    pieces(doc).iter().filter(|p| p.source && !LINK.is_match(piece_text(doc, p).trim())).count()
}

fn piece_text(doc: &Document, p: &Piece) -> String {
    doc.paragraphs[p.src].text.chars().skip(p.at).take(p.len).collect()
}

fn cut(p: &Paragraph, x: &Piece) -> Paragraph {
    let inside = |&(s, e): &(usize, usize)| {
        let (s, e) = (s.max(x.at), e.min(x.at + x.len));
        (s < e).then(|| (s - x.at, e - x.at))
    };
    Paragraph {
        text: p.text.chars().skip(x.at).take(x.len).collect(),
        italic_spans: p.italic_spans.as_ref().map(|v| v.iter().filter_map(inside).collect()),
        ..p.clone()
    }
}

/// The paper with its annotations first and its sources after them under the style's own list label, where each paragraph came from,
/// and whether the sources are grouped under headings. None when no source can be told apart.
#[allow(clippy::type_complexity)]
fn split(doc: &Document, style: &str) -> Option<(Document, Vec<Option<(usize, usize)>>, bool)> {
    let list_label = |t: &str| {
        let t = t.trim().trim_end_matches(':').to_lowercase();
        matches!(t.as_str(), "references" | "reference list" | "reference" | "works cited" | "work cited" | "works consulted" | "bibliography" | "selected bibliography" | "sources" | "sources cited" | "literature cited")
    };
    let all = pieces(doc);
    let first = all.iter().position(|p| p.source)?;
    let last = all.iter().rposition(|p| p.source)?;
    let by_topic = all[first..last].iter().any(|p| doc.paragraphs[p.src].heading_level.is_some());
    let mut paragraphs = Vec::new();
    let mut from = Vec::new();
    for p in all.iter().filter(|p| !p.source) {
        let src = &doc.paragraphs[p.src];
        // The paper's own label is left out, so the one added below is the only one.
        if list_label(&src.text) {
            continue;
        }
        // An annotation set in from the margin is not a block quotation.
        let left_indent_twips = if p.src > all[first].src { None } else { src.left_indent_twips };
        paragraphs.push(Paragraph { left_indent_twips, ..cut(src, p) });
        from.push(Some((p.src, p.at)));
    }
    let label = match style {
        "mla9" => "Works Cited",
        "chicago18" | "turabian10" => "Bibliography",
        _ => "References",
    };
    paragraphs.push(Paragraph::new(label));
    from.push(None);
    for p in all.iter().filter(|p| p.source) {
        // A source in the cell of a template's table is read like any other.
        paragraphs.push(Paragraph { in_table: doc.paragraphs[p.src].in_table.map(|_| false), ..cut(&doc.paragraphs[p.src], p) });
        from.push(Some((p.src, p.at)));
    }
    let notes = doc.notes.as_ref().map(|notes| {
        let moved = |n: &apa7::Note| {
            let i = all.iter().position(|p| p.src == n.paragraph && n.at >= p.at && n.at <= p.at + p.len)?;
            let to = from.iter().position(|f| *f == Some((all[i].src, all[i].at)))?;
            Some(apa7::Note { paragraph: to, at: n.at - all[i].at, ..n.clone() })
        };
        notes.iter().filter_map(moved).collect()
    });
    Some((Document { paragraphs, headers: doc.headers.clone(), margins: doc.margins.clone(), notes }, from, by_topic))
}

#[cfg(test)]
#[path = "bib_run.rs"]
mod bib_run;

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(lines: &[&str]) -> Document {
        Document { paragraphs: lines.iter().map(|t| Paragraph { italic_spans: Some(vec![]), ..Paragraph::new(*t) }).collect(), ..Default::default() }
    }

    #[test]
    fn every_rule_belongs_to_a_part() {
        for r in apa7::rules() {
            assert!(PARTS.contains(&part_of(&r.id)), "{}", r.id);
        }
        for (rule, part) in [
            ("ref.doi-format", "references"), ("ref.hanging-indent", "layout"), ("mla.wc.hanging", "layout"), ("refs.uncited", "citations"), ("format.title", "title"), ("header.running-head", "layout"), ("prose.numeral-start", "numbers"),
            ("mla.wc.url-protocol", "references"), ("mla.headings.skipped", "layout"), ("mla.title.missing", "title"), ("mla.quote.long", "citations"),
            ("cms.list.uncited-bib", "citations"), ("cms.list.order", "references"), ("cms.notes.ibid", "citations"), ("tur.number.decade", "numbers"), ("tur.list.missing-ref", "citations"),
        ] {
            assert_eq!(part_of(rule), part, "{rule}");
        }
    }

    #[test]
    fn sources_are_told_from_annotations() {
        for s in [
            "Adams, R. T. (2021). Sleep and memory in college. Journal of Sample Studies, 12(3), 45-60.",
            "Adams, R. T., & Baker, L. (2019, May 3). Naps at school. Sample Press.",
            "Citation: Adams, R. T. (2021). Sleep and memory. Sample Press.",
            "2. World Health Organization. (2020). Sleep and health. https://example.org/sleep",
            "Adams R. T. (2021) Sleep and memory. Journal of Sample Studies, 12(3), 45-60.",
            "Adams, R. T. Sleep and memory in college. Journal of Sample Studies, 12(3), 45-60.",
            "Adams, Rita T. \u{201c}Sleep and Memory.\u{201d} Journal of Sample Studies, vol. 12, no. 3, 2021, pp. 45\u{2013}60.",
            "Adams, Rita, and Lee Baker. Naps at School. Sample Press, 2019.",
            "\u{201c}Why Sleep Matters.\u{201d} Sample News, 4 May 2021, www.example.org/sleep.",
            // Names punctuated the wrong way round, or not at all.
            "Adams. R, & Baker. L. (2021). Sleep and memory. Journal of Sample Studies, 12(3), 45-60. https://doi.org/10.1/a",
            "Adams. R. . (2021). Sleep and memory. Journal of Sample Studies, 12(3), 45-60.",
            "Adams, Baker, R., Cole, L. (2021). Sleep and memory. Journal of Sample Studies, 12(3), 45-60.",
            "Adams R, Baker L, Cole M (2021) Sleep and memory. Journal of Sample Studies 12(3):45-60",
            "Adams, \u{201c}Sleep and Memory,\u{201d} Journal of Sample Studies, vol. 12, no. 3, 2021, https://example.org/a",
            "Rita T. Adams, \u{201c}Sleep and Memory,\u{201d} Journal of Sample Studies, vol. 12, no. 3, 2021, pp. 45-60.",
        ] {
            assert!(is_source(s, false), "{s}");
        }
        for s in [
            "Adams (2021) studied 200 students and found that sleep helped recall.",
            "This book explains how naps help. Baker and Cole (2019) agree with Adams (2021).",
            "However, Adams (2021) does not say which students slept well, 45-60 of them.",
            "According to Adams, R. T. is a name that comes up often in 2021 studies.",
            "The study is credible. It was published by Sample Press, a known publisher, in 2021.",
            "\u{201c}Sleep matters,\u{201d} writes Adams (2021), and I agree with the point.",
            "Adams, Baker, and Cole studied 200 students in 2021, and 45-60 of them slept badly.",
            "Adams, Baker, and Cole (2019) studied 200 students, and 45-60 of them slept badly.",
            "In this study, R. T. Adams (2021) looked at pages 45-60 of a diary.",
            "Adams calls this \u{201c}the long night of the student\u{201d} in 2021, and 45-60 of them agreed.",
            "Summary and evaluation:",
            "Topic: Sleep and Learning",
        ] {
            assert!(!is_source(s, false), "{s}");
        }
    }

    const BIB: [&str; 10] = [
        "Sleep and Learning",
        "Research question: Does sleep help students learn?",
        "Annotated Bibliography",
        "Baker, L., and Cole, M. (2019). Naps at school. Sample Press.",
        "Summary:",
        "This book explains how naps help. Dunn (2017) is not in this list.",
        "Citation: Adams, R. T. (2021). Sleep and memory in college. Journal of Sample Studies, 12(3), 45\u{2013}60. doi:10.1234/abcd",
        "Summary:",
        "Adams (2021) studied 200 students. Baker and Cole (2019) agree.",
        "Evans, P. (2018). Dreams. Sample Press.\nEvans is a professor, so I trust this one.",
    ];

    fn apa(d: &Document, c: &Checks) -> Vec<(&'static str, Option<usize>, String)> {
        let prep = c.prepare(d.clone(), "apa7");
        let found = settle!(apa7::review(&prep.doc), c, prep);
        found
            .into_iter()
            .map(|f| {
                let text: Vec<char> = f.paragraph.map(|p| d.paragraphs[p].text.chars().collect()).unwrap_or_default();
                (f.rule, f.paragraph, f.start.zip(f.end).map(|(s, e)| text[s..e].iter().collect()).unwrap_or_default())
            })
            .collect()
    }

    #[test]
    fn an_annotated_bibliography_is_checked_where_it_stands() {
        let d = doc(&BIB);
        assert_eq!(sources(&d), 3);
        let c = Checks { annotated: true, ..Default::default() };
        let got = apa(&d, &c);
        let has = |rule: &str, p: usize| got.iter().find(|f| f.0 == rule && f.1 == Some(p)).unwrap_or_else(|| panic!("{rule} in {p}: {got:?}")).2.clone();
        assert!(has("ref.doi-format", 6).contains("doi:10.1234/abcd"));
        assert!(has("cite.missing-reference", 5).contains("Dunn (2017)"));
        has("ref.ampersand", 3);
        assert!(got.iter().any(|f| f.0 == "ref.order"), "{got:?}");
        // Nothing about uncited sources, a missing list, or anything said of the annotations as if they were sources.
        assert!(got.iter().all(|f| !NOT_ANNOTATED.contains(&f.0) && !f.0.contains("label")), "{got:?}");
        assert!(got.iter().filter(|f| f.0.starts_with("ref.")).all(|f| matches!(f.1, Some(3 | 6 | 9))), "{got:?}");
        // Read as an ordinary paper, the same text is said to have no reference list.
        assert!(apa(&d, &Checks::default()).iter().any(|f| f.0 == "refs.missing-list"));
    }

    #[test]
    fn sources_under_topic_headings_need_no_single_order() {
        let mut d = doc(&BIB);
        d.paragraphs.insert(6, Paragraph { heading_level: Some(2), ..Paragraph::new("Memory") });
        let got = apa(&d, &Checks { annotated: true, ..Default::default() });
        assert!(got.iter().all(|f| f.0 != "ref.order"), "{got:?}");
        assert!(got.iter().any(|f| f.0 == "ref.doi-format" && f.1 == Some(7)));
    }

    #[test]
    fn parts_switched_off_are_not_reported() {
        let d = doc(&BIB);
        let c = Checks { off: vec!["references".into()], annotated: true };
        let got = apa(&d, &c);
        assert!(got.iter().all(|f| part_of(f.0) != "references") && got.iter().any(|f| f.0 == "cite.missing-reference"), "{got:?}");
        assert!(apa(&d, &Checks { off: PARTS.iter().map(|p| p.to_string()).collect(), annotated: true }).is_empty());
    }

    #[test]
    fn the_other_styles_read_an_annotated_bibliography_too() {
        let d = doc(&[
            "Sleep and Learning",
            "Adams, Rita T. \u{201c}Sleep and Memory.\u{201d} Journal of Sample Studies, vol. 12, no. 3, 2021, pp. 45\u{2013}60.",
            "This article studies 200 students and how sleep helped them.",
            "Baker, Lee. Naps at School. Sample Press, 2019.",
            "Baker explains naps for teachers and gives a plan for a school day.",
        ]);
        assert_eq!(sources(&d), 2);
        let c = Checks { annotated: true, ..Default::default() };
        let rules = |style: &str| -> Vec<(&'static str, Option<usize>)> {
            let prep = c.prepare(d.clone(), style);
            match style {
                "mla9" => settle!(mla9::review(&prep.doc), c, prep).into_iter().map(|f| (f.rule, f.paragraph)).collect(),
                "turabian10" => settle!(turabian10::review(&prep.doc, chicago18::System::Notes), c, prep).into_iter().map(|f| (f.rule, f.paragraph)).collect(),
                _ => settle!(chicago18::review(&prep.doc, chicago18::System::Notes), c, prep).into_iter().map(|f| (f.rule, f.paragraph)).collect(),
            }
        };
        for style in ["mla9", "chicago18", "turabian10"] {
            let got = rules(style);
            assert!(got.iter().all(|f| !f.0.contains("uncited") && !f.0.contains("unused") && !f.0.contains("missing-bib") && !f.0.contains("label")), "{style}: {got:?}");
        }
    }

    /// Run with BIB_TRIAL_DIR set to a folder of annotated bibliographies (.docx, .pdf), kept off the repository. Prints the sources found
    /// and the findings of the APA review.
    #[test]
    #[ignore]
    fn annotated_trial_on_private_papers() {
        let dir = std::env::var("BIB_TRIAL_DIR").expect("set BIB_TRIAL_DIR to a folder of annotated bibliographies");
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).collect();
        files.sort();
        for f in files {
            let ext = crate::work::kind_of(&f);
            let bytes = std::fs::read(&f).unwrap();
            let paras = match crate::work::paragraphs_of(&ext, &bytes) {
                Ok(v) => v,
                Err(e) => {
                    println!("== {}: {e}", f.display());
                    continue;
                }
            };
            let d = crate::work::to_apa(&paras);
            println!("== {}: {} sources", f.file_name().unwrap().to_string_lossy(), sources(&d));
            for p in pieces(&d) {
                println!("  {} {}", if p.source { "SOURCE" } else { "      " }, piece_text(&d, &p).chars().take(90).collect::<String>());
            }
            for x in crate::work::apa_findings(&ext, &bytes, &apa7::PaperType::default(), &Checks { annotated: true, ..Default::default() }).unwrap() {
                println!("  - {} p{:?} {}", x.rule, x.paragraph, x.message);
            }
        }
    }
}
