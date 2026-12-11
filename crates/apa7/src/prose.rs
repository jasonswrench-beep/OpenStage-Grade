//! Prose habits: a sentence that starts with a numeral, and a hyphen where a range of numbers takes an en dash.

use crate::rules::{make, make_fix};
use crate::structure::Structure;
use crate::{Document, Finding};
use regex::Regex;
use std::sync::LazyLock;

static NUM_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("(?:^|[.!?][\"\u{201d}\u{2019})]?\\s+)(\\d[\\d,.]*\\d|\\d)").unwrap()
});
/// Two numbers joined by a hyphen, and not part of a longer chain (a date such as 2020-01-15, a phone number) or of a word (COVID-19).
static RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[^\w\-\u{2013}./:])\d+(-)\d+(?:$|[^\w\-\u{2013}/])").unwrap());
static LIST_ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\d+[.)]\s").unwrap());

/// Abbreviations that end with a period but do not end a sentence.
const ABBREV: &[&str] = &[
    "p", "pp", "para", "paras", "no", "vol", "ch", "chap", "fig", "eq", "e.g", "i.e", "vs", "al",
    "ed", "eds", "approx", "ca", "cf", "st", "dr", "mr", "ms", "mrs", "u.s", "sec", "ref", "nos",
    "app", "n.d",
];

pub fn check(doc: &Document, st: &Structure, out: &mut Vec<Finding>) {
    range_dash(doc, st, out);
    numeral_start(doc, st, out);
}

/// Page, date and number ranges take an en dash in the text and in the reference list (APA 6.6).
fn range_dash(doc: &Document, st: &Structure, out: &mut Vec<Finding>) {
    for (i, p) in doc.paragraphs.iter().enumerate() {
        if !(st.is_body_paragraph(doc, i) || st.ref_entries().contains(&i)) {
            continue;
        }
        let text = &p.text;
        for c in RANGE.captures_iter(text) {
            let dash = c.get(1).unwrap();
            // Inside a DOI, URL or other address, a hyphen is part of the address.
            let word_start = text[..dash.start()].rfind(char::is_whitespace).map_or(0, |k| k + 1);
            let word_end = text[dash.end()..].find(char::is_whitespace).map_or(text.len(), |k| dash.end() + k);
            let word = &text[word_start..word_end];
            if word.contains('/') || word.to_lowercase().contains("doi") || word.contains("www") {
                continue;
            }
            out.push(make_fix(
                "prose.range-dash",
                Some(i),
                text,
                (dash.start(), dash.end()),
                "Use an en dash (–), not a hyphen, between the numbers of a range.".into(),
                "\u{2013}".into(),
            ));
        }
    }
}

fn numeral_start(doc: &Document, st: &Structure, out: &mut Vec<Finding>) {
    for (i, p) in doc.paragraphs.iter().enumerate() {
        if !st.is_body_paragraph(doc, i) {
            continue;
        }
        let text = &p.text;
        let lead = text.len() - text.trim_start().len();
        for c in NUM_START.captures_iter(text) {
            let whole = c.get(0).unwrap();
            let num = c.get(1).unwrap();
            if whole.start() == lead && num.start() == lead {
                if LIST_ITEM.is_match(text) {
                    continue;
                }
            } else {
                let before = &text[..whole.start()];
                let word = before
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .trim_start_matches(['(', '"', '\u{201c}'])
                    .to_lowercase();
                if word.chars().count() <= 1 || ABBREV.contains(&word.as_str()) {
                    continue;
                }
            }
            out.push(make(
                "prose.numeral-start",
                Some(i),
                text,
                Some((num.start(), num.end())),
                format!("This sentence starts with the numeral \"{}\". Spell the number out or reword the sentence so it does not come first.", num.as_str()),
            ));
        }
    }
}
