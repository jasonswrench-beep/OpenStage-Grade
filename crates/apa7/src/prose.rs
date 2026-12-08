//! Prose habits: a sentence that starts with a numeral.

use crate::rules::make;
use crate::structure::Structure;
use crate::{Document, Finding};
use regex::Regex;
use std::sync::LazyLock;

static NUM_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("(?:^|[.!?][\"\u{201d}\u{2019})]?\\s+)(\\d[\\d,.]*\\d|\\d)").unwrap()
});
static LIST_ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\d+[.)]\s").unwrap());

/// Abbreviations that end with a period but do not end a sentence.
const ABBREV: &[&str] = &[
    "p", "pp", "para", "paras", "no", "vol", "ch", "chap", "fig", "eq", "e.g", "i.e", "vs", "al",
    "ed", "eds", "approx", "ca", "cf", "st", "dr", "mr", "ms", "mrs", "u.s", "sec", "ref", "nos",
    "app", "n.d",
];

pub fn check(doc: &Document, st: &Structure, out: &mut Vec<Finding>) {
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
