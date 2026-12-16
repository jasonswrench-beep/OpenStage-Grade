// SPDX-License-Identifier: Apache-2.0
//! The words of a student's PDF as paragraphs, for the checks that read text. A PDF keeps only letters at places on a page, so lines and
//! paragraphs are worked out from where the words stand. Fonts, spacing and margins are not reported: checks that need them stay quiet
//! rather than guess. The PDF itself is only read.

use crate::project::Result;
use crate::rubric_import::{pdf_words_with, Word};
use crate::work::Para;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone)]
struct Line {
    words: Vec<Word>,
    y: f64,
    size: f64,
    page: usize,
}

impl Line {
    fn x1(&self) -> f64 {
        self.words.iter().map(|w| w.x1).fold(0.0, f64::max)
    }
    fn x0(&self) -> f64 {
        self.words.first().map_or(0.0, |w| w.x0)
    }
    fn text(&self) -> String {
        let mut s = String::new();
        let mut end: Option<f64> = None;
        for w in &self.words {
            // A raised note number is not one of the sentence's words, as in a Word file's text.
            if self.words.len() > 1 && w.size < self.size * 0.8 && w.y < self.y - self.size * 0.1 && w.text.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if end.is_some_and(|e| w.x0 - e > self.size * 0.12) {
                s.push(' ');
            }
            s.push_str(&w.text);
            end = Some(w.x1);
        }
        s
    }
}

/// The paragraphs of a PDF. An error says why when there is no text to read: a scan, a password, or letters that cannot be decoded.
pub fn read(bytes: &[u8]) -> Result<Vec<Para>> {
    read_with(bytes, true)
}

/// The paragraphs as Grade read them while it misread the letter widths of some PDFs and lost spaces: only for finding where comments made
/// then were put.
pub fn read_before_widths(bytes: &[u8]) -> Result<Vec<Para>> {
    read_with(bytes, false)
}

fn read_with(bytes: &[u8], widths: bool) -> Result<Vec<Para>> {
    let pages = pdf_words_with(bytes, widths)?;
    let mut lines: Vec<Line> = Vec::new();
    for (page, words) in pages.into_iter().enumerate() {
        lines.extend(page_lines(words, page));
    }
    let lines = notes_last(without_running_lines(lines));
    let out: Vec<Para> = paragraphs(&lines).into_iter().map(|text| Para { text, ..Default::default() }).collect();
    let (mut letters, mut unknown) = (0usize, 0usize);
    for c in out.iter().flat_map(|p| p.text.chars()) {
        letters += usize::from(c.is_alphanumeric());
        unknown += usize::from(c == '\u{fffd}' || c.is_control() || ('\u{e000}'..='\u{f8ff}').contains(&c));
    }
    if letters == 0 {
        return Err("This PDF has no text to read. It may be a scan or a picture of a page. You can still read it and score it here.".into());
    }
    if unknown * 10 > letters {
        return Err("This PDF's letters cannot be read as text, so it cannot be checked. You can still read it and score it here.".into());
    }
    Ok(out)
}

fn page_lines(mut words: Vec<Word>, page: usize) -> Vec<Line> {
    words.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut lines: Vec<Line> = Vec::new();
    for w in words {
        match lines.last_mut() {
            // A raised note number or a lowered letter belongs to the line beside it.
            Some(l) if (w.y - l.y).abs() < l.size.max(w.size) * 0.5 => {
                if w.size > l.size {
                    (l.y, l.size) = (w.y, w.size);
                }
                l.words.push(w);
            }
            _ => lines.push(Line { y: w.y, size: w.size, words: vec![w], page }),
        }
    }
    for l in &mut lines {
        l.words.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    }
    lines
}

static LINK_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:https?:|www\.|doi)").unwrap());
static LIST_ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\d{1,2}|[a-z])[.)]\s").unwrap());
static PAGE_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:page\s*)?[-–]?\s*\d{1,4}\s*[-–]?(?:\s*(?:of|/)\s*\d{1,4})?$").unwrap());

/// Takes out page numbers, and the header or footer lines that repeat at the same height from page to page.
fn without_running_lines(mut lines: Vec<Line>) -> Vec<Line> {
    let words_only = |l: &Line| l.text().chars().filter(|c| !c.is_ascii_digit()).collect::<String>().trim().to_lowercase();
    // Twice, for a header of two lines.
    for _ in 0..2 {
        let pages = lines.last().map_or(0, |l| l.page + 1);
        let mut edges: Vec<usize> = Vec::new();
        for p in 0..pages {
            edges.extend(lines.iter().position(|l| l.page == p));
            edges.extend(lines.iter().rposition(|l| l.page == p));
        }
        edges.sort_unstable();
        edges.dedup();
        let drop: Vec<usize> = edges
            .iter()
            .copied()
            .filter(|&i| {
                let l = &lines[i];
                PAGE_NUMBER.is_match(l.text().trim())
                    || edges.iter().any(|&j| lines[j].page != l.page && (lines[j].y - l.y).abs() < 5.0 && words_only(&lines[j]) == words_only(l))
            })
            .collect();
        let mut i = 0;
        lines.retain(|_| {
            i += 1;
            !drop.contains(&(i - 1))
        });
    }
    lines
}

/// Moves footnotes (the smaller lines that end a page) after the paper, so a sentence that runs over the page is not cut by them.
fn notes_last(lines: Vec<Line>) -> Vec<Line> {
    let mut sizes: Vec<f64> = lines.iter().map(|l| l.size).collect();
    sizes.sort_by(f64::total_cmp);
    let Some(usual) = sizes.get(sizes.len() / 2).copied() else { return lines };
    let small = |l: &Line| l.size < usual * 0.92;
    // Notes start with their number or mark, or go on from the page before. A title page in small type is not one.
    let marked = |l: &Line| l.words.first().is_some_and(|w| w.text.starts_with(|c: char| c.is_ascii_digit() || "*\u{2020}\u{2021}\u{a7}\u{b9}\u{b2}\u{b3}".contains(c)));
    let mut is_note = vec![false; lines.len()];
    let mut end = 0;
    let mut before = false;
    while end < lines.len() {
        let start = end;
        end += lines[start..].iter().take_while(|l| l.page == lines[start].page).count();
        let from = end - lines[start..end].iter().rev().take_while(|l| small(l)).count();
        before = from < end && (marked(&lines[from]) || before);
        is_note[from..end].fill(before);
    }
    let (notes, body): (Vec<_>, Vec<_>) = lines.into_iter().zip(is_note).partition(|x| x.1);
    body.into_iter().chain(notes).map(|x| x.0).collect()
}

fn paragraphs(lines: &[Line]) -> Vec<String> {
    let mut ends: Vec<f64> = lines.iter().map(Line::x1).collect();
    ends.sort_by(f64::total_cmp);
    // The right margin: where the longest lines end, leaving out the odd one that sticks out.
    let right = ends.get((ends.len().saturating_sub(1)) * 98 / 100).copied().unwrap_or(0.0);
    let gap = |i: usize| (i > 0 && i < lines.len() && lines[i].page == lines[i - 1].page).then(|| lines[i].y - lines[i - 1].y);
    let mut out: Vec<String> = Vec::new();
    let mut first = 0;
    for (i, l) in lines.iter().enumerate() {
        let text = tidy(&l.text());
        if i == 0 || starts_paragraph(lines, i, first, right, &gap) {
            first = i;
            out.push(text);
            continue;
        }
        let cur = out.last_mut().expect("the first line starts a paragraph");
        let last = cur.rsplit(' ').next().unwrap_or("");
        let link = last.starts_with("http") || last.contains("doi.org") || last.starts_with("www.");
        // A word with a hyphen, or a link, broken across lines.
        let joined = (cur.ends_with(['-', '\u{2013}']) && last.chars().count() > 1) || (link && cur.ends_with(['/', '_', '=', '&', '?']));
        if !joined {
            cur.push(' ');
        }
        cur.push_str(&text);
    }
    out.retain(|t| !t.trim().is_empty());
    out
}

/// Whether line `i` starts a paragraph. `first` is the first line of the paragraph it would otherwise continue.
fn starts_paragraph(lines: &[Line], i: usize, first: usize, right: f64, gap: &dyn Fn(usize) -> Option<f64>) -> bool {
    let (prev, l) = (&lines[i - 1], &lines[i]);
    if prev.size / l.size > 1.15 || l.size / prev.size > 1.15 {
        return true;
    }
    // A template's own label after a finished sentence: "Summary:" alone, or "How I will use it: ..." outside a source, where a place and
    // a publisher look the same.
    let text = l.text();
    if crate::checks::labels_source(&text) {
        return true;
    }
    // A source after a finished sentence, wherever the lines stand. Its names can run on to the next lines before the date.
    let ended = prev.text().trim_end().ends_with(['.', '!', '?', ')', '"', '\u{201d}']) || ends_in_link(&prev.text());
    if ended && crate::checks::starts_source(&lines[i..lines.len().min(i + 4)].iter().map(Line::text).collect::<Vec<_>>().join(" ")) {
        return true;
    }
    let body: String = lines[first..i].iter().map(Line::text).collect::<Vec<_>>().join(" ");
    // Nothing follows the link that ends a source but its annotation.
    let sentence = text.starts_with(char::is_uppercase) && text.split_whitespace().count() >= 3 && text.split_whitespace().next().is_some_and(|w| w.len() == 1 || w.contains(char::is_lowercase));
    if sentence && ends_in_link(&prev.text()) && !prev.text().trim_end().ends_with(['/', '_', '=', '&', '?', '-']) && crate::checks::starts_source(&body) {
        return true;
    }
    // An annotation whose first line goes in as far as the source above it hangs: the line after it is back at the margin.
    if ended
        && i > first
        && l.x0() > lines[first].x0() + l.size
        && lines.get(i + 1).is_some_and(|n| n.page != l.page || n.y > l.y)
        && lines.get(i + 1).is_some_and(|n| (n.x0() - lines[first].x0()).abs() < 2.0 && !crate::checks::opens_source(&n.text()))
        && text.starts_with(char::is_uppercase)
        && crate::checks::starts_source(&body)
        && crate::checks::has_signal(&body)
    {
        return true;
    }
    if prev.text().ends_with(['.', '!', '?', ':']) && text.chars().next().is_some_and(char::is_uppercase) {
        let label = text.split_once(':').map(|(label, rest)| (label.split_whitespace().count(), rest.trim().is_empty()));
        let in_source = crate::checks::opens_source(&lines[first].text());
        if label.is_some_and(|(n, alone)| n <= 5 && (alone || !in_source)) {
            return true;
        }
    }
    // Space between paragraphs. The spacing inside this paragraph is the measure once it has two lines, and its neighbours until then.
    if let Some(g) = gap(i) {
        let inside = (first + 1..i).filter_map(gap).next();
        let usual = inside.or_else(|| [gap(i - 1), gap(i + 1)].into_iter().flatten().reduce(f64::min));
        if usual.is_some_and(|u| g > u * 1.35) {
            return true;
        }
    }
    // The line before stopped although the next word would have fitted on it.
    // Unless a source plainly goes on: no stop, then a small letter, after a line that is most of the way across.
    let left = lines.iter().map(Line::x0).fold(f64::MAX, f64::min);
    let across = prev.x1() - left > (right - left) * 0.6;
    if crate::checks::starts_source(&body) && !ended && !LINK_START.is_match(&text) && text.starts_with(char::is_lowercase) && across {
        return false;
    }
    // So does a sentence that stopped short in the middle: "... the reliance on" and then "self-reports", or "27(1-4)," and then "84-101."
    let unfinished = !ended || prev.text().trim_end().ends_with("et al.");
    if unfinished && across && !LINK_START.is_match(&text) && !LIST_ITEM.is_match(&text) && text.starts_with(|c: char| c.is_lowercase() || c.is_ascii_digit()) {
        return false;
    }
    let word = l.words.first().map_or(0.0, |w| w.x1 - w.x0);
    // The lines of a title page are centered: one is as wide as it is, wherever it ends. Lines set in on both sides start at one place.
    let centered = |l: &Line| l.x0() > left + l.size && ((l.x0() - left) - (right - l.x1())).abs() < l.size;
    let end = if centered(prev) && centered(l) && (prev.x0() - l.x0()).abs() > 2.0 { left + prev.x1() - prev.x0() } else { prev.x1() };
    if end + l.size * 0.25 + word < right - 2.0 {
        return true;
    }
    // A full last line. Then the indents tell: a hanging indent comes back to the margin, and a first line goes in from it while the
    // line after it returns.
    let step = l.size;
    if i - first >= 2 && lines[first].x0() + step < prev.x0() && (l.x0() - lines[first].x0()).abs() < 2.0 {
        return true;
    }
    // A source after a line that is full: the one before it is a source too, or the next line hangs under it.
    let in_list = || crate::checks::opens_source(&lines[first].text()) || lines.get(i + 1).is_some_and(|n| n.x0() > l.x0() + step);
    if (l.x0() - lines[first].x0()).abs() < 2.0 && crate::checks::opens_source(&text) && in_list() {
        return true;
    }
    i - first >= 2 && l.x0() > prev.x0() + step && lines.get(i + 1).is_none_or(|n| n.x0() + step < l.x0())
}

fn ends_in_link(s: &str) -> bool {
    s.split_whitespace().next_back().is_some_and(|w| w.contains("http") || w.contains("doi.org") || w.starts_with("www.") || w.starts_with("10."))
}

fn tidy(s: &str) -> String {
    s.replace('\u{fb00}', "ff").replace('\u{fb01}', "fi").replace('\u{fb02}', "fl").replace('\u{fb03}', "ffi").replace('\u{fb04}', "ffl").replace('\u{ad}', "").trim().to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A synthetic PDF in 12-point Courier (every letter 7.2 points wide): pages of lines at (x, y from the top).
    pub(crate) fn pdf(pages: &[Vec<(f32, f32, &str)>]) -> Vec<u8> {
        use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};
        let mut pdf = Pdf::new();
        let (catalog, tree, font) = (Ref::new(1), Ref::new(2), Ref::new(3));
        let page_ref = |i: usize| Ref::new(10 + 2 * i as i32);
        let body_ref = |i: usize| Ref::new(11 + 2 * i as i32);
        pdf.catalog(catalog).pages(tree);
        pdf.pages(tree).kids((0..pages.len()).map(page_ref)).count(pages.len() as i32);
        for (i, lines) in pages.iter().enumerate() {
            let mut p = pdf.page(page_ref(i));
            p.media_box(Rect::new(0.0, 0.0, 612.0, 792.0)).parent(tree).contents(body_ref(i));
            p.resources().fonts().pair(Name(b"F1"), font);
            p.finish();
            let mut c = Content::new();
            for (x, y, t) in lines {
                c.begin_text().set_font(Name(b"F1"), 12.0).next_line(*x, 792.0 - y).show(Str(t.as_bytes())).end_text();
            }
            pdf.stream(body_ref(i), &c.finish());
        }
        pdf.type1_font(font).base_font(Name(b"Courier"));
        pdf.finish()
    }

    /// A synthetic PDF as Google Docs writes one: every word drawn on its own, letters named by number, and the letters' widths given as a
    /// run ("32 126 250": all a quarter of the size) beside a default of 500. Lines are (x, y from the top, size, words).
    pub(crate) fn google_pdf(pages: &[Vec<(f32, f32, f32, &str)>]) -> Vec<u8> {
        use pdf_writer::{types::{CidFontType, SystemInfo, UnicodeCmap}, Content, Finish, Name, Pdf, Rect, Ref, Str};
        let mut pdf = Pdf::new();
        let (catalog, tree, font, cid, about, map) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4), Ref::new(5), Ref::new(6));
        let page_ref = |i: usize| Ref::new(10 + 2 * i as i32);
        let body_ref = |i: usize| Ref::new(11 + 2 * i as i32);
        let system = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
        pdf.catalog(catalog).pages(tree);
        pdf.pages(tree).kids((0..pages.len()).map(page_ref)).count(pages.len() as i32);
        for (i, lines) in pages.iter().enumerate() {
            let mut p = pdf.page(page_ref(i));
            p.media_box(Rect::new(0.0, 0.0, 612.0, 792.0)).parent(tree).contents(body_ref(i));
            p.resources().fonts().pair(Name(b"F1"), font);
            p.finish();
            let mut c = Content::new();
            for (x, y, size, t) in lines {
                let mut at = *x;
                for w in t.split(' ') {
                    let codes: Vec<u8> = w.bytes().flat_map(|b| [0, b]).collect();
                    c.begin_text().set_font(Name(b"F1"), *size).next_line(at, 792.0 - y).show(Str(&codes)).end_text();
                    at += (w.len() + 1) as f32 * size * 0.25;
                }
            }
            pdf.stream(body_ref(i), &c.finish());
        }
        pdf.type0_font(font).base_font(Name(b"Sample")).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(map);
        let mut f = pdf.cid_font(cid);
        f.subtype(CidFontType::Type2).base_font(Name(b"Sample")).system_info(system).font_descriptor(about).default_width(500.0);
        f.widths().same(32, 126, 250.0);
        f.finish();
        pdf.font_descriptor(about).name(Name(b"Sample"));
        let mut u = UnicodeCmap::<u16>::new(Name(b"Custom"), system);
        (32u8..127).for_each(|b| u.pair(b as u16, b as char));
        pdf.cmap(map, &u.finish());
        pdf.finish()
    }

    fn texts(bytes: &[u8]) -> Vec<String> {
        read(bytes).unwrap().into_iter().map(|p| p.text).collect()
    }

    #[test]
    fn finds_paragraphs_in_double_spaced_text_and_hanging_references() {
        let b = pdf(&[
            vec![
                (72.0, 40.0, "Lee 1"),
                (250.0, 96.0, "Sleep and Learning"),
                (108.0, 124.0, "Sleep helps students remember what they studied, and a"),
                (72.0, 152.0, "well-rested student does better. This line is here to go on"),
                (72.0, 180.0, "for a while so that the last line is full to the right side."),
                (108.0, 208.0, "A second paragraph starts with an indent after a full-"),
                (72.0, 236.0, "length line and it goes on to the next page without a stop or"),
            ],
            vec![
                (72.0, 40.0, "Lee 2"),
                (72.0, 96.0, "at all."),
                (270.0, 124.0, "References"),
                (72.0, 152.0, "Adams, R. T. (2021). Sleep and memory in the college years."),
                (108.0, 180.0, "Journal of Samples, 12(3), 45-60. https://doi.org/10.12/"),
                (108.0, 208.0, "abcd"),
                (72.0, 236.0, "Baker, L. (2019). Naps at school and other times. Sam Press."),
                (72.0, 264.0, "Cole, M. (2018). A longer title that goes on over the line of"),
                (108.0, 292.0, "type. Sample Press."),
            ],
        ]);
        assert_eq!(
            texts(&b),
            [
                "Sleep and Learning",
                "Sleep helps students remember what they studied, and a well-rested student does better. This line is here to go on for a while so that the last line is full to the right side.",
                "A second paragraph starts with an indent after a full-length line and it goes on to the next page without a stop or at all.",
                "References",
                "Adams, R. T. (2021). Sleep and memory in the college years. Journal of Samples, 12(3), 45-60. https://doi.org/10.12/abcd",
                "Baker, L. (2019). Naps at school and other times. Sam Press.",
                "Cole, M. (2018). A longer title that goes on over the line of type. Sample Press.",
            ]
        );
    }

    #[test]
    fn finds_paragraphs_set_apart_by_space() {
        let full = "This is a full line of text that reaches the right margin ok";
        let b = pdf(&[vec![(72.0, 72.0, full), (72.0, 86.0, full), (72.0, 112.0, full), (72.0, 126.0, "and ends."), (72.0, 152.0, full)]]);
        assert_eq!(texts(&b), [format!("{full} {full}"), format!("{full} and ends."), full.to_string()]);
    }

    #[test]
    fn a_templates_labels_start_paragraphs() {
        let b = pdf(&[vec![
            (72.0, 72.0, "Citation: Adams, R. (2021). Sleep. Sample Journal, 2(3), 4."),
            (72.0, 100.0, "Summary:"),
            (72.0, 128.0, "Adams (2021) studied students and how long they had slept."),
            (72.0, 156.0, "How I will use it: for the first point I make in my speech."),
            (72.0, 184.0, "Citation: Cole, M., and Baker, L. (2019). Naps. Sam Press."),
        ]]);
        assert_eq!(texts(&b).len(), 5, "{:?}", texts(&b));
    }

    /// The layout many instructors ask for: a source with a hanging indent, then annotations whose first lines go in just as far.
    #[test]
    fn sources_and_indented_annotations_come_apart_when_their_last_lines_are_full() {
        let b = pdf(&[vec![
            (72.0, 72.0, "Adams, R. T., & Baker, L. (2021). Sleep and memory in school."),
            (108.0, 100.0, "Journal of Samples, 12(3), 45-60. https://doi.org/10.12/a"),
            (108.0, 128.0, "The goal of this study was to see how sleep helps and it is"),
            (72.0, 156.0, "a study of students who slept and students who did not sleep."),
            (108.0, 184.0, "They asked two hundred students to keep a diary of sleep and"),
            (72.0, 212.0, "found that those who slept did better on tests all the year."),
            (72.0, 240.0, "Cole. M, & Dunn. P, & Evans. R, & Foster. L, & Grant. S, & "),
            (108.0, 268.0, "Hill. T. (2019). Naps at school. Sample Letters, 4(1), 1-9."),
            (108.0, 296.0, "Naps are short, and this study says that they help students"),
            (72.0, 324.0, "who are tired."),
        ]]);
        let t = texts(&b);
        assert_eq!(t.len(), 5, "{t:#?}");
        assert!(t[0].ends_with("10.12/a") && t[1].starts_with("The goal") && t[2].starts_with("They asked") && t[3].starts_with("Cole. M") && t[4].ends_with("who are tired."), "{t:#?}");
    }

    #[test]
    fn an_annotation_after_a_full_line_that_ends_in_a_link_is_apart() {
        let b = pdf(&[vec![
            (72.0, 72.0, "Adams, R. T., & Baker, L. (2021). Sleep and memory in school."),
            (108.0, 100.0, "Journal of Samples, 12(3), 45-60. https://doi.org/10.12/a"),
            (108.0, 128.0, "The goal of this study was to see how sleep helps and it is"),
            (108.0, 156.0, "a study of students who slept."),
        ]]);
        assert_eq!(texts(&b).len(), 2, "{:?}", texts(&b));
    }

    #[test]
    fn a_source_that_goes_on_is_not_cut_at_a_short_line() {
        let b = pdf(&[vec![(72.0, 72.0, "This line is full and it reaches all the way to the margin ok."), (72.0, 100.0, "Adams, R. T. (2021). Sleep and memory in the"), (72.0, 128.0, "college years. Sample Press.")]]);
        assert_eq!(texts(&b).len(), 2, "{:?}", texts(&b));
    }

    #[test]
    fn a_google_docs_pdf_keeps_its_spaces() {
        let b = google_pdf(&[vec![(72.0, 72.0, 12.0, "Adams et al. (2016) studied how students sleep.")]]);
        assert_eq!(texts(&b), ["Adams et al. (2016) studied how students sleep."]);
        // What the PDF library makes of it by itself: should this ever pass with the spaces in, spell_out_widths can go.
        assert!(!read_before_widths(&b).unwrap()[0].text.contains("Adams et"));
    }

    const FULL: &str = "This line of the body is long enough to reach all the way to the right margin of the page, where the words have to wrap on to the";

    #[test]
    fn a_title_page_in_small_type_stays_first_and_notes_still_go_last() {
        let body = |y: f32| (72.0, y, 12.0, FULL);
        let b = google_pdf(&[
            vec![(200.0, 200.0, 10.0, "Sleep and Learning"), (240.0, 228.0, 10.0, "Rin Okafor"), (220.0, 256.0, 10.0, "December 2, 2026")],
            vec![body(72.0), body(100.0), body(128.0), body(156.0), (72.0, 700.0, 9.0, "1 A note under the page.")],
            vec![body(72.0), body(100.0), body(128.0), (72.0, 156.0, 12.0, "next line.")],
        ]);
        let t = texts(&b);
        assert_eq!(&t[..3], ["Sleep and Learning", "Rin Okafor", "December 2, 2026"], "{t:#?}");
        assert_eq!(t.len(), 5, "{t:#?}");
        assert!(t[3].ends_with("next line.") && t[4] == "1 A note under the page.", "{t:#?}");
    }

    #[test]
    fn a_wrapped_line_that_opens_small_or_with_a_number_goes_on() {
        let short = "The researchers asked the same questions again of a group of students and then they surveyed";
        let b = google_pdf(&[vec![
            (72.0, 72.0, 12.0, FULL),
            (72.0, 100.0, 12.0, short),
            (72.0, 128.0, 12.0, "512 working adults, which limits the reliance on"),
            (72.0, 156.0, 12.0, "It is a new paragraph after a line that stops early."),
            (72.0, 184.0, 12.0, short),
            (72.0, 212.0, 12.0, "2. A numbered item is apart."),
            (72.0, 300.0, 12.0, FULL),
        ]]);
        let t = texts(&b);
        assert_eq!(t.len(), 5, "{t:#?}");
        assert!(t[0].ends_with("surveyed 512 working adults, which limits the reliance on") && t[3].starts_with("2. A"), "{t:#?}");
    }

    #[test]
    fn centered_lines_of_a_title_page_come_apart() {
        let mid = |y: f32, t: &'static str| (72.0 + (FULL.len() - t.len()) as f32 * 1.5, y, 12.0, t);
        let b = google_pdf(&[
            vec![mid(72.0, "A Very Long Title of a Paper About How Students Sleep and Learn and Work and Rest at School and at Home in the Fall Term"), mid(100.0, "Rin Okafor Adaeze"), mid(128.0, "CMM 360")],
            vec![(72.0, 72.0, 12.0, FULL), (72.0, 100.0, 12.0, FULL)],
        ]);
        assert_eq!(texts(&b).len(), 4, "{:#?}", texts(&b));
    }

    #[test]
    fn says_when_there_is_nothing_to_read() {
        assert!(read(&pdf(&[vec![]])).unwrap_err().contains("no text to read"));
        assert!(read(b"%PDF-1.4 broken").is_err());
    }

    /// Run with PDF_TRIAL_DIR set to a folder of Word papers with the PDFs Word saved from them, kept off the repository. Prints how many
    /// of each paper's paragraphs come out of the PDF as they are in the Word file, and the first that do not.
    #[test]
    #[ignore]
    fn pdf_trial_on_private_papers() {
        let dir = std::env::var("PDF_TRIAL_DIR").expect("set PDF_TRIAL_DIR to a folder of .docx and .pdf pairs");
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "docx")).collect();
        files.sort();
        let flat = |v: Vec<Para>| -> Vec<String> { v.iter().map(|p| p.text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()).collect() };
        for f in files {
            let word = flat(crate::work::paragraphs_of("docx", &std::fs::read(&f).unwrap()).unwrap());
            let pdf = match read(&std::fs::read(f.with_extension("pdf")).unwrap()) {
                Ok(v) => flat(v),
                Err(e) => {
                    println!("== {}: {e}", f.display());
                    continue;
                }
            };
            let missed: Vec<&String> = word.iter().filter(|t| !pdf.contains(t)).collect();
            println!("== {}: {} of {} ({} in the PDF)", f.file_name().unwrap().to_string_lossy(), word.len() - missed.len(), word.len(), pdf.len());
            for t in missed.iter().take(5) {
                let start: String = t.chars().take(25).collect();
                println!("   WORD {}\n   PDF  {}", t.chars().take(170).collect::<String>(), pdf.iter().find(|x| x.contains(start.trim())).map_or("(not found)".into(), |x| x.chars().take(170).collect::<String>()));
            }
        }
    }
}
