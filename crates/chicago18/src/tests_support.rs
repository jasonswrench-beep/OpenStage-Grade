// SPDX-License-Identifier: Apache-2.0
//! Synthetic papers for this crate's tests and the Turabian engine's: no student writing is used here.

use apa7::{Alignment, Document, Header, Note, Paragraph};

/// A body paragraph as Word would give it: left-aligned, double-spaced, half-inch indent, 12 point.
pub fn w(text: &str) -> Paragraph {
    Paragraph {
        text: text.into(),
        style: Some("Normal".into()),
        alignment: Some(Alignment::Left),
        first_line_indent_twips: Some(720),
        hanging_indent_twips: Some(0),
        left_indent_twips: Some(0),
        line_spacing: Some(2.0),
        font: Some("Times New Roman".into()),
        font_size_pt: Some(12.0),
        bold: Some(false),
        italic: Some(false),
        italic_spans: Some(vec![]),
        new_page: Some(false),
        in_table: Some(false),
        ..Paragraph::new("")
    }
}

pub fn centred(text: &str) -> Paragraph {
    Paragraph { alignment: Some(Alignment::Center), first_line_indent_twips: Some(0), ..w(text) }
}

pub fn page(mut p: Paragraph) -> Paragraph {
    p.new_page = Some(true);
    p
}

/// A list entry: single-spaced with a half-inch hanging indent.
pub fn entry(text: &str) -> Paragraph {
    Paragraph { first_line_indent_twips: Some(720), hanging_indent_twips: Some(720), left_indent_twips: Some(720), line_spacing: Some(1.0), ..w(text) }
}

/// A note whose number follows the first `after` in paragraph `paragraph`, with its italic title.
pub fn note(doc: &Document, paragraph: usize, after: &str, text: &str, italic: &str) -> Note {
    let t = &doc.paragraphs[paragraph].text;
    let at = t[..t.find(after).unwrap() + after.len()].chars().count();
    let italic_spans = if italic.is_empty() {
        vec![]
    } else {
        let s = text[..text.find(italic).unwrap()].chars().count();
        vec![(s, s + italic.chars().count())]
    };
    Note { paragraph, at, endnote: false, text: text.into(), italic_spans }
}

pub fn word_doc(paragraphs: Vec<Paragraph>) -> Document {
    Document {
        paragraphs,
        headers: Some(vec![Header { text: String::new(), page_number: false, first_page: true }, Header { text: String::new(), page_number: true, first_page: false }]),
        margins: Some(vec![[1440; 4]]),
        notes: Some(vec![]),
    }
}

pub const BODY: &str = "Researchers have long argued that rest matters as much as study for students who want to learn well over a term.";

pub fn notes_paper() -> Document {
    let mut doc = word_doc(vec![
        centred("Rest and Learning"),
        centred("Ana Student\nHIS 101: Modern History\nMarch 3, 2025"),
        page(w(&format!("{BODY} Sleep, one historian wrote, \u{201c}shapes the day.\u{201d}"))),
        w(&format!("{BODY} Later work agreed with that view.")),
        page(centred("Bibliography")),
        entry("Vega, Ana. Sleep and the Student Day. Norton, 2019."),
        entry("Zhou, Lin. \u{201c}Rest in the Archive.\u{201d} Journal of History 12, no. 3 (2020): 44\u{2013}60. https://doi.org/10.1000/xyz."),
    ]);
    let n1 = note(&doc, 2, "the day.\u{201d}", "Ana Vega, Sleep and the Student Day (Norton, 2019), 42.", "Sleep and the Student Day");
    let n2 = note(&doc, 3, "agreed with that view.", "Lin Zhou, \u{201c}Rest in the Archive,\u{201d} Journal of History 12, no. 3 (2020): 45.", "");
    doc.notes = Some(vec![n1, n2]);
    doc
}

pub fn author_date_paper() -> Document {
    word_doc(vec![
        centred("Rest and Learning"),
        centred("Ana Student\nHIS 101: Modern History\nMarch 3, 2025"),
        page(w(&format!("{BODY} Students slept less in exam weeks (Vega 2019, 42), and Zhou (2020) found the same in letters."))),
        w(&format!("{BODY} One study called sleep \u{201c}the quiet teacher\u{201d} (Vega 2019, 44).")),
        page(centred("References")),
        entry("Vega, Ana. 2019. Sleep and the Student Day. Norton."),
        entry("Zhou, Lin. 2020. \u{201c}Rest in the Archive.\u{201d} Journal of History 12 (3): 44\u{2013}60. https://doi.org/10.1000/xyz."),
    ])
}

