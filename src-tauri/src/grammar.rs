// SPDX-License-Identifier: Apache-2.0
//! The grammar check: suggestions for the instructor, each with a correction, a Grammar comment from the catalog, or both. It runs on this
//! computer with the Harper engine (Apache 2.0), which has no network code. Nothing is changed or sent; the instructor decides on each one.
//!
//! Only the rules in `templates/grammar-map.csv` run (columns Rule, Comment; an empty comment means a correction only). Names,
//! quotations and the reference list are left alone, since those are not the student's own wording to correct.

use crate::work::Para;
use harper_core::linting::{LintGroup, Suggestion};
use harper_core::parsers::PlainEnglish;
use harper_core::spell::FstDictionary;
use harper_core::{Dialect, Document};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

const MAP_CSV: &str = include_str!("../../templates/grammar-map.csv");
const SPELLING: &str = "SpellCheck";
pub const LONG_SENTENCE: &str = "LongSentences";

/// A change to the paper's text, in characters of the paragraph. `start == end` inserts.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Fix {
    pub start: usize,
    pub end: usize,
    pub quote: String,
    pub replacement: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Suggested {
    pub rule: String,
    pub paragraph: usize,
    /// The passage it is about, in characters of the paragraph.
    pub start: usize,
    pub end: usize,
    pub quote: String,
    pub message: String,
    pub fix: Option<Fix>,
    /// The Grammar comment it goes with, such as GR-099.
    pub catalog_id: Option<String>,
}

/// The rules that run, each with its Grammar comment if it has one.
pub fn rules() -> &'static HashMap<String, Option<String>> {
    static M: OnceLock<HashMap<String, Option<String>>> = OnceLock::new();
    M.get_or_init(|| {
        csv::ReaderBuilder::new()
            .from_reader(MAP_CSV.as_bytes())
            .records()
            .map(|r| {
                let r = r.expect("templates/grammar-map.csv is valid CSV");
                (r[0].trim().to_string(), Some(r[1].trim().to_uppercase()).filter(|s| !s.is_empty()))
            })
            .collect()
    })
}

/// The passages inside quotation marks. A mark that is never closed quotes nothing.
fn quoted(cs: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, char)> = None;
    for (i, c) in cs.iter().enumerate() {
        match (*c, open) {
            ('“', _) => open = Some((i, '”')),
            ('"', None) => open = Some((i, '"')),
            (c, Some((from, close))) if c == close => {
                out.push((from, i + 1));
                open = None;
            }
            _ => {}
        }
    }
    out
}

fn is_reference_heading(text: &str) -> bool {
    matches!(text.trim().trim_end_matches(':').to_lowercase().as_str(), "references" | "reference" | "reference list" | "works cited" | "bibliography")
}

/// Names, abbreviations and symbols are not spelling mistakes to raise.
fn worth_spelling(word: &str) -> bool {
    word.chars().count() > 2 && word.chars().all(|c| c.is_lowercase() || c == '\'' || c == '’')
}

/// Harper marks words in its messages with backticks; students and instructors read quotation marks.
fn plain(message: &str) -> String {
    let mut open = false;
    message
        .chars()
        .map(|c| {
            if c != '`' {
                return c;
            }
            open = !open;
            if open { '“' } else { '”' }
        })
        .collect()
}

fn fix_for(cs: &[char], start: usize, end: usize, s: &Suggestion) -> Option<Fix> {
    let curly = cs.contains(&'’') || !cs.contains(&'\'');
    let text = |v: &[char]| v.iter().map(|c| if *c == '\'' && curly { '’' } else { *c }).collect::<String>();
    let (start, end, replacement) = match s {
        Suggestion::ReplaceWith(v) => (start, end, text(v)),
        Suggestion::InsertAfter(v) => (end, end, text(v)),
        // Taking a word out takes one of the spaces around it too.
        Suggestion::Remove => {
            let gap = start > 0 && cs[start - 1] == ' ' && cs.get(end).is_none_or(|c| !c.is_alphanumeric());
            (if gap { start - 1 } else { start }, end, String::new())
        }
    };
    let quote: String = cs[start..end].iter().collect();
    (quote != replacement).then_some(Fix { start, end, quote, replacement })
}

/// Checks a paper. `serial_comma` is for styles that call for one (all the built-in manuals do).
pub fn check(paras: &[Para], serial_comma: bool) -> Vec<Suggested> {
    // Made afresh each time: the engine remembers passages it has seen, and a student's words should not stay in memory.
    let mut engine = LintGroup::new_curated(FstDictionary::curated(), Dialect::American);
    engine.set_all_rules_to(Some(false));
    for rule in rules().keys().filter(|r| serial_comma || r.as_str() != "OxfordComma") {
        engine.config.set_rule_enabled(rule, true);
    }

    let mut out: Vec<Suggested> = Vec::new();
    let mut misspelt: HashMap<String, (usize, usize)> = HashMap::new(); // the word: its first suggestion, and how often it is used
    for (i, p) in paras.iter().enumerate() {
        if is_reference_heading(&p.text) {
            break;
        }
        let cs: Vec<char> = p.text.chars().collect();
        if p.text.trim().is_empty() {
            continue;
        }
        // Headings and title-page lines are not sentences; only their spelling is checked.
        let sentence = p.heading_level.is_none() && (p.text.trim_end().ends_with(['.', '?', '!', '”', '"', ')', ':']) || p.text.split_whitespace().count() > 12);
        let quotes = quoted(&cs);
        let doc = Document::new_curated(&p.text, &PlainEnglish);
        let mut found: Vec<(u8, Suggested)> = Vec::new();
        for (rule, lints) in engine.organized_lints(&doc) {
            let Some(comment) = rules().get(&rule) else { continue };
            if !sentence && rule != SPELLING {
                continue;
            }
            for l in lints {
                let (start, end) = (l.span.start, l.span.end);
                if start >= end || end > cs.len() || quotes.iter().any(|q| start < q.1 && q.0 < end && rule != LONG_SENTENCE) {
                    continue;
                }
                let quote: String = cs[start..end].iter().collect();
                if quote != l.get_str(doc.get_source()) || (rule == SPELLING && !worth_spelling(&quote)) {
                    continue;
                }
                let mut catalog_id = comment.clone();
                // One rule covers several pairs of words; the comment is for the pair found.
                let w = quote.to_lowercase();
                if rule == "NounVerbConfusion" {
                    catalog_id = if w.starts_with("affect") || w.starts_with("effect") {
                        Some("GR-115".into())
                    } else if w.starts_with("advi") {
                        Some("GR-116".into())
                    } else {
                        // Its other pairs raise too many sound sentences ("Many believe that" for "belief").
                        continue;
                    };
                } else if rule == "ToLoseTooLoose" && w.contains("loose") {
                    catalog_id = Some("GR-133".into());
                } else if rule == "OpenCompounds" && w == "alot" {
                    catalog_id = Some("GR-145".into());
                } else if rule == "PronounContraction" && !w.starts_with("you") {
                    catalog_id = Some("GR-057".into());
                }
                let fix = l.suggestions.first().and_then(|s| fix_for(&cs, start, end, s));
                // The most particular rule wins where two see the same words, and spelling comes last.
                let rank = if rule == SPELLING { u8::MAX } else { l.priority.min(u8::MAX - 1) };
                found.push((rank, Suggested { rule: rule.clone(), paragraph: i, start, end, quote, message: plain(&l.message), fix, catalog_id }));
            }
        }
        found.sort_by_key(|(rank, s)| (*rank, s.start));
        let mut kept: Vec<Suggested> = Vec::new();
        for (_, s) in found {
            if s.rule == LONG_SENTENCE || !kept.iter().any(|k| k.rule != LONG_SENTENCE && s.start < k.end && k.start < s.end) {
                kept.push(s);
            }
        }
        kept.sort_by_key(|s| (s.start, s.end));
        for s in kept {
            if s.rule == SPELLING {
                // A word the dictionary lacks may be the paper's own topic, so each is raised once, not every time it is used.
                if let Some(seen) = misspelt.get_mut(&s.quote) {
                    seen.1 += 1;
                    continue;
                }
                misspelt.insert(s.quote.clone(), (out.len(), 1));
            }
            out.push(s);
        }
    }
    for (at, times) in misspelt.into_values() {
        let s = &mut out[at];
        s.message = "Not in the dictionary. It may be misspelled, or a term of the subject.".into();
        if times > 1 {
            s.message += &format!(" It is used {times} times; this is the first.");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Vec<Suggested> {
        check(&text.split('\n').map(|t| Para { text: t.into(), ..Default::default() }).collect::<Vec<_>>(), true)
    }

    /// The paragraph after the suggested correction.
    fn fixed(text: &str, s: &Suggested) -> String {
        let cs: Vec<char> = text.chars().collect();
        let f = s.fix.as_ref().unwrap();
        assert_eq!(cs[f.start..f.end].iter().collect::<String>(), f.quote);
        cs[..f.start].iter().collect::<String>() + &f.replacement + &cs[f.end..].iter().collect::<String>()
    }

    #[test]
    fn every_rule_exists_and_goes_with_a_grammar_comment() {
        let engine = LintGroup::new_curated(FstDictionary::curated(), Dialect::American);
        for (rule, id) in rules() {
            assert!(engine.contains_key(rule), "{rule} is not a rule of the engine");
            if let Some(id) = id {
                assert_eq!(crate::catalog::get(id).map(|e| e.subject.as_str()), Some("Grammar"), "{rule} goes with {id}");
            }
        }
        for id in ["GR-057", "GR-115", "GR-116", "GR-133", "GR-145"] {
            assert_eq!(crate::catalog::get(id).map(|e| e.subject.as_str()), Some("Grammar"));
        }
    }

    #[test]
    fn common_slips_get_a_correction_and_the_right_comment() {
        for (text, want, id) in [
            ("She could of finished the assignment early.", "She could have finished the assignment early.", "GR-091"),
            ("The data came from an university in Ohio.", "The data came from a university in Ohio.", "GR-099"),
            ("Most students sleep less then they need.", "Most students sleep less than they need.", "GR-123"),
            ("Many believe that the internet effects attention spans.", "Many believe that the internet affects attention spans.", "GR-115"),
            ("The authors read the the survey twice.", "The authors read the survey twice.", "GR-091"),
            ("There is alot of research on sleep.", "There is a lot of research on sleep.", "GR-145"),
            ("She would have stayed if she had went home first.", "She would have stayed if she had gone home first.", "GR-026"),
            ("The teacher recieved an award.", "The teacher received an award.", "GR-091"),
        ] {
            let got = run(text);
            assert_eq!(got.len(), 1, "{text}: {got:?}");
            assert_eq!(fixed(text, &got[0]), want);
            assert_eq!(got[0].catalog_id.as_deref(), Some(id), "{text}");
        }
    }

    #[test]
    fn names_quotations_and_references_are_left_alone() {
        assert!(run("Halvorsen and Núñez (2019) agreed with Okafor et al. (2020, p. 4).").is_empty());
        assert!(run("One student wrote, “I could of recieved a better grade,” and left.").is_empty());
        assert!(run("The study ended there.\nReferences\nHalvorsen, K. (2019). Teh recieved view of an university.").is_empty());
        // Characters before the passage that take more than one byte do not move it.
        let text = "The “café” survey — as planned — was an university project.";
        let got = run(text);
        assert_eq!(fixed(text, &got[0]), "The “café” survey — as planned — was a university project.");
    }

    #[test]
    fn a_topic_word_is_raised_once_and_messages_have_no_backticks() {
        let got = run("Some people try zorbling at home.\nOthers say zorbling is hard.\nThen zorbling ended, and they could of stopped.");
        assert_eq!(got.iter().filter(|s| s.quote == "zorbling").count(), 1);
        assert!(got[0].message.contains("used 3 times"), "{}", got[0].message);
        assert!(got.iter().all(|s| !s.message.contains('`')));
    }

    #[test]
    fn the_clean_sample_paper_is_quiet() {
        let text = include_str!("../../crates/apa7/tests/fixtures/clean_paper.md");
        let paras: Vec<Para> = text.lines().map(|l| Para { text: l.trim_start_matches('#').trim().into(), heading_level: l.starts_with('#').then_some(1), ..Default::default() }).collect();
        let got = check(&paras, true);
        assert!(got.is_empty(), "{got:#?}");
    }

    /// A trial on real papers kept outside the repository: prints counts by rule only, never the text.
    #[test]
    #[ignore]
    fn trial_on_private_papers() {
        let dir = std::env::var("GRADE_TRIAL_DIR").expect("set GRADE_TRIAL_DIR to a folder of .docx files");
        let mut n: std::collections::BTreeMap<String, usize> = Default::default();
        for f in std::fs::read_dir(dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "docx")) {
            let t = std::time::Instant::now();
            let got = check(&crate::work::read_docx_bytes(&std::fs::read(f.path()).unwrap()).unwrap(), true);
            println!("a paper: {} suggestions in {:?}", got.len(), t.elapsed());
            got.into_iter().for_each(|s| *n.entry(s.rule).or_default() += 1);
        }
        println!("{n:#?}");
    }
}
