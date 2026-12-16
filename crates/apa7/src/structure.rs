//! Finds the parts of the paper: title, title page, body, reference list.

use crate::text::{normalize_name, word_count};
use crate::{Document, Paragraph};

/// Heading level from `heading_level` or from a "Heading N" style name.
pub fn level(p: &Paragraph) -> Option<u8> {
    if let Some(l) = p.heading_level {
        return Some(l);
    }
    let s = p.style.as_deref()?.trim().to_ascii_lowercase();
    let rest = s.strip_prefix("heading")?.trim();
    rest.parse::<u8>().ok().filter(|l| (1..=9).contains(l))
}

pub fn is_title_style(p: &Paragraph) -> bool {
    p.style
        .as_deref()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("title"))
}

pub fn is_heading(p: &Paragraph) -> bool {
    level(p).is_some()
}

/// The reference list label, if `text` is one. Returns the label as written.
pub fn ref_label(text: &str) -> Option<&str> {
    let t = text.trim().trim_end_matches(':').trim();
    let l = t.to_lowercase();
    matches!(
        l.as_str(),
        "references"
            | "reference list"
            | "reference"
            | "works cited"
            | "bibliography"
            | "literature cited"
    )
    .then_some(t)
}

fn is_appendix_like(text: &str) -> bool {
    let t = text.trim();
    if t.len() > 60 {
        return false;
    }
    let l = t.to_lowercase();
    l.starts_with("appendix")
        || ((l.starts_with("table ") || l.starts_with("figure "))
            && l.split_whitespace()
                .nth(1)
                .is_some_and(|w| w.chars().all(|c| c.is_ascii_alphanumeric())))
}

#[derive(Debug, Clone, Default)]
pub struct Structure {
    /// The title paragraph (on the title page, or the first line).
    pub title: Option<usize>,
    /// The title repeated at the top of the first page of text.
    pub repeated_title: Option<usize>,
    /// First paragraph after the title page.
    pub body_start: usize,
    pub abstract_label: Option<usize>,
    /// The "References" label.
    pub refs_label: Option<usize>,
    /// One past the last reference entry paragraph.
    pub refs_end: usize,
}

impl Structure {
    /// True for the label and the entries of the reference list.
    pub fn in_refs(&self, i: usize) -> bool {
        self.refs_label.is_some_and(|l| i >= l && i < self.refs_end)
    }

    /// True for paragraphs of running text where citations are looked for:
    /// past the title page and outside the reference list.
    pub fn is_text(&self, i: usize) -> bool {
        i >= self.body_start && !self.in_refs(i)
    }

    /// True for ordinary body paragraphs (no headings, labels, title or abstract).
    pub fn is_body_paragraph(&self, doc: &Document, i: usize) -> bool {
        let p = &doc.paragraphs[i];
        let t = p.text.trim();
        self.is_text(i)
            && !t.is_empty()
            && !is_heading(p)
            && !is_title_style(p)
            && Some(i) != self.repeated_title
            && Some(i) != self.abstract_label
            && self.abstract_label.map(|a| a + 1) != Some(i)
            && !t.to_lowercase().starts_with("keywords")
            && !is_appendix_like(t)
            // Table cells, and the note under a table or figure (flush left, APA 7.14).
            && p.in_table != Some(true)
            && !t.starts_with("Note.")
    }

    /// Indexes of the reference entry paragraphs.
    pub fn ref_entries(&self) -> std::ops::Range<usize> {
        match self.refs_label {
            Some(l) => l + 1..self.refs_end,
            None => 0..0,
        }
    }
}

pub fn analyze(doc: &Document) -> Structure {
    let ps = &doc.paragraphs;
    // Reference list: the last paragraph whose whole text is a reference label.
    let mut st = Structure {
        refs_label: ps.iter().rposition(|p| ref_label(&p.text).is_some()),
        ..Default::default()
    };
    if let Some(l) = st.refs_label {
        let mut end = l + 1;
        while end < ps.len() {
            let p = &ps[end];
            if is_heading(p) || is_title_style(p) || is_appendix_like(&p.text) {
                break;
            }
            end += 1;
        }
        st.refs_end = end;
    }

    // Title: a paragraph styled "Title", or else the first non-empty paragraph.
    let first = ps.iter().position(|p| !p.text.trim().is_empty());
    let styled = ps.iter().take(40).position(is_title_style);
    let title = styled.or(first);
    let Some(t) = title else {
        return st;
    };
    if Some(t) == st.refs_label || word_count(&ps[t].text) >= 40 {
        // The paper opens straight into running text: no title.
        st.body_start = t;
        return st;
    }
    st.title = Some(t);
    let title_key = normalize_name(&ps[t].text);
    let limit = st.refs_label.unwrap_or(ps.len());
    let after = || (t + 1..limit).filter(|&j| !ps[j].text.trim().is_empty());
    st.repeated_title = after().find(|&j| normalize_name(&ps[j].text) == title_key);
    st.abstract_label = after().find(|&j| ps[j].text.trim().eq_ignore_ascii_case("abstract"));
    let first_heading = after().find(|&j| is_heading(&ps[j]));
    let first_long = after().find(|&j| word_count(&ps[j].text) >= 40);
    st.body_start = [
        st.repeated_title,
        st.abstract_label,
        first_heading,
        first_long,
    ]
    .into_iter()
    .flatten()
    .min()
    .unwrap_or_else(|| {
        // Nothing but short lines: they are the title page until one is a sentence, or until the list when there is no text at all.
        let sentence = after().find(|&j| word_count(&ps[j].text) >= 8 && ps[j].text.trim_end().ends_with(['.', '!', '?', ')']));
        sentence.or(st.refs_label).unwrap_or(t + 1)
    });
    st
}
