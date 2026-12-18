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
use harper_core::{Dialect, Document, Token, TokenKind, TokenStringExt};
use serde::{Deserialize, Serialize};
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
    /// For a check of the course's own: the comment in the course's library it goes with.
    pub comment_id: Option<i64>,
    /// For a writing pattern: the comment for the student, written by Grade (not a library comment).
    pub note: Option<String>,
}

/// A check the instructor can switch on or off: words to look for in each sentence, and the library comment that goes with them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: Option<i64>,
    /// One of `KINDS`.
    pub kind: String,
    /// Words or phrases separated by semicolons, such as "it; them". Case does not matter.
    pub words: String,
    pub comment_id: Option<i64>,
    /// For a check that comes with Grade, its name in `BUILTIN`. It can be changed or switched off, not deleted.
    #[serde(default)]
    pub builtin: Option<String>,
    pub enabled: bool,
}

/// What a check looks for, with the wording used in the comments template's Look for column.
pub const KINDS: [(&str, &str); 4] = [
    ("starts", "Sentence starts with"),
    ("starts-verb", "Sentence starts with, then a verb"),
    ("ends", "Sentence ends with"),
    ("phrase", "Word or phrase"),
];

/// The kind for a Look for value, such as "Sentence ends with" (or the kind's own short name).
pub fn kind_from_label(s: &str) -> Option<&'static str> {
    let l = s.trim().trim_end_matches(':').trim().to_lowercase();
    KINDS.iter().find(|k| k.0 == l || k.1.to_lowercase() == l).map(|k| k.0)
}

pub fn kind_label(kind: &str) -> &'static str {
    KINDS.iter().find(|k| k.0 == kind).map_or("", |k| k.1)
}

/// The checks that come with Grade: name, kind, words, the Grammar comment, and what the suggestion says.
pub const BUILTIN: [(&str, &str, &str, &str, &str); 4] = [
    ("this-then-verb", "starts-verb", "This; These", "GR-017", "starts the sentence with no noun to say what it stands for."),
    ("it-first", "starts", "It", "GR-015", "starts the sentence. Make sure readers know what it stands for."),
    ("it-last", "ends", "it; them", "GR-016", "ends the sentence. Make sure readers know what it stands for."),
    ("this-last", "ends", "this; that", "GR-017", "ends the sentence. Make sure readers know what it stands for."),
];

fn norm(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’').replace('’', "'").to_lowercase()
}

/// The phrases in a check's words, each as its words in lower case.
pub fn phrases(words: &str) -> Vec<Vec<String>> {
    words.split(';').map(|w| w.split_whitespace().map(norm).filter(|x| !x.is_empty()).collect::<Vec<_>>()).filter(|v| !v.is_empty()).collect()
}

fn is_word(t: &Token) -> bool {
    matches!(t.kind, TokenKind::Word(_))
}

/// Where each check finds its words in a paragraph: (start, end, the check), in characters.
fn own_checks<'a>(doc: &Document, checks: &'a [Check]) -> Vec<(usize, usize, &'a Check)> {
    let mut out = Vec::new();
    let text = |t: &Token| norm(&doc.get_span_content_str(&t.span));
    for s in doc.iter_sentences() {
        let words: Vec<&Token> = s.iter().filter(|t| is_word(t)).collect();
        if words.is_empty() {
            continue;
        }
        let texts: Vec<String> = words.iter().map(|t| text(t)).collect();
        // A citation in parentheses at the end does not end the sentence's own words: "...changed it (Lee, 2020)."
        let mut depth = 0i32;
        let mut last = None;
        for t in s.iter().rev() {
            match doc.get_span_content_str(&t.span).as_str() {
                ")" => depth += 1,
                "(" => depth -= 1,
                _ if is_word(t) && depth <= 0 => {
                    last = words.iter().position(|w| w.span == t.span);
                    break;
                }
                _ => {}
            }
        }
        let at = |i: usize, p: &[String]| i + p.len() <= texts.len() && texts[i..i + p.len()] == *p;
        for c in checks.iter().filter(|c| c.enabled) {
            for p in phrases(&c.words) {
                let n = p.len();
                let mut hits: Vec<(usize, usize)> = Vec::new(); // first and last word
                match c.kind.as_str() {
                    "starts" if at(0, &p) => hits.push((0, n - 1)),
                    "starts-verb" if at(0, &p) => {
                        // The next word, past any adverb ("This, however, is..."), is a verb: nothing names what "This" stands for.
                        let next = words.iter().enumerate().skip(n).find(|(_, t)| !matches!(&t.kind, TokenKind::Word(Some(m)) if format!("{:?}", m.pos_tag) == "Some(ADV)"));
                        if let Some((k, TokenKind::Word(Some(m)))) = next.map(|(k, t)| (k, &t.kind)) {
                            // "This annotated bibliography", "This growing problem": a participle before a noun describes the noun,
                            // and the noun says what "This" is.
                            let describes = (texts[k].ends_with("ed") || texts[k].ends_with("ing"))
                                && words.get(k + 1).is_some_and(|t| matches!(&t.kind, TokenKind::Word(Some(m)) if matches!(format!("{:?}", m.pos_tag).as_str(), "Some(NOUN)" | "Some(PROPN)")));
                            if matches!(format!("{:?}", m.pos_tag).as_str(), "Some(VERB)" | "Some(AUX)") && !describes {
                                hits.push((0, k));
                            }
                        }
                    }
                    "ends" => {
                        if let Some(l) = last.filter(|l| l + 1 >= n && at(l + 1 - n, &p)) {
                            hits.push((l + 1 - n, l));
                        }
                    }
                    "phrase" => hits.extend((0..texts.len()).filter(|i| at(*i, &p)).map(|i| (i, i + n - 1))),
                    _ => {}
                }
                out.extend(hits.into_iter().map(|(a, b)| (words[a].span.start, words[b].span.end, c)));
            }
        }
    }
    out
}

fn own_message(c: &Check, quote: &str) -> String {
    if let Some(b) = BUILTIN.iter().find(|b| Some(b.0) == c.builtin.as_deref()) {
        let first = quote.split_whitespace().next().unwrap_or(quote);
        return format!("“{}” {}", if c.kind == "starts-verb" { first } else { quote }, b.4);
    }
    match c.kind.as_str() {
        "starts" => format!("The sentence starts with “{quote}”."),
        "starts-verb" => format!("“{quote}” starts the sentence: a verb follows with no noun before it."),
        "ends" => format!("The sentence ends with “{quote}”."),
        _ => format!("“{quote}” is one of the words you look for."),
    }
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
pub(crate) fn quoted(cs: &[char]) -> Vec<(usize, usize)> {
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

pub(crate) fn is_reference_heading(text: &str) -> bool {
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
/// A paragraph that is a source on its own, as in an annotated bibliography, where sources stand among the student's annotations with no
/// reference-list heading above them: names, a date in parentheses, and a link or page numbers. Its words are the source's, not the
/// student's.
fn is_source_entry(text: &str) -> bool {
    crate::checks::starts_source(text) && crate::checks::has_signal(text) && text.split_whitespace().count() <= 80
}

/// Where links and DOIs stand in a paragraph, in characters: "https://doi.org/10.5555/jchs.2023.0182" is not words to spell.
fn links(text: &str) -> Vec<(usize, usize)> {
    static LINK: OnceLock<regex::Regex> = OnceLock::new();
    let re = LINK.get_or_init(|| regex::Regex::new(r"(?i)(?:https?://|www\.|\bdoi:\s?)\S+|\b10\.\d{4,9}/\S+").expect("a fixed pattern"));
    let chars = |b: usize| text[..b].chars().count();
    re.find_iter(text).map(|m| (chars(m.start()), chars(m.end()))).collect()
}

/// `checks` are the course's own checks and the built-in ones; those switched off are skipped.
pub fn check(paras: &[Para], serial_comma: bool, checks: &[Check]) -> Vec<Suggested> {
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
        if p.text.trim().is_empty() || is_source_entry(&p.text) {
            continue;
        }
        let links = links(&p.text);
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
                if start >= end
                    || end > cs.len()
                    || quotes.iter().any(|q| start < q.1 && q.0 < end && rule != LONG_SENTENCE)
                    || links.iter().any(|q| start < q.1 && q.0 < end && rule != LONG_SENTENCE)
                {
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
                found.push((rank, Suggested { rule: rule.clone(), paragraph: i, start, end, quote, message: plain(&l.message), fix, catalog_id, comment_id: None, note: None }));
            }
        }
        if sentence {
            for (start, end, c) in own_checks(&doc, checks) {
                if quotes.iter().any(|q| start < q.1 && q.0 < end) {
                    continue;
                }
                let quote: String = cs[start..end].iter().collect();
                let message = own_message(c, &quote);
                found.push((u8::MAX - 1, Suggested { rule: format!("check-{}", c.id.unwrap_or(0)), paragraph: i, start, end, quote, message, fix: None, catalog_id: None, comment_id: c.comment_id, note: None }));
            }
        }
        found.sort_by_key(|(rank, s)| (*rank, s.start));
        let mut kept: Vec<Suggested> = Vec::new();
        for (_, s) in found {
            // A sentence-length note and the course's own checks stand beside other suggestions.
            let beside = |r: &str| r == LONG_SENTENCE || r.starts_with("check-");
            if beside(&s.rule) || !kept.iter().any(|k| !beside(&k.rule) && s.start < k.end && k.start < s.end) {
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
        check(&text.split('\n').map(|t| Para { text: t.into(), ..Default::default() }).collect::<Vec<_>>(), true, &[])
    }

    fn built_in() -> Vec<Check> {
        BUILTIN.iter().enumerate().map(|(i, b)| Check { id: Some(i as i64 + 1), kind: b.1.into(), words: b.2.into(), comment_id: Some(100 + i as i64), builtin: Some(b.0.into()), enabled: true }).collect()
    }

    /// The passages the given checks find in one paragraph.
    fn own(text: &str, checks: &[Check]) -> Vec<String> {
        check(&[Para { text: text.into(), ..Default::default() }], true, checks).into_iter().filter(|s| s.rule.starts_with("check-")).map(|s| s.quote).collect()
    }

    /// Harper's rule packs are the only thing that uses crates/zip8, the stand-in for an unsafe zip version.
    #[test]
    fn the_zip_stand_in_writes_and_reads() {
        use harper_core::weirpack::{Weirpack, WeirpackManifest};
        let manifest = WeirpackManifest::from_reader(r#"{"author":"a","version":"1","description":"d","license":"l"}"#.as_bytes()).unwrap();
        let mut pack = Weirpack::new(manifest);
        pack.add_rule("One", "expr main test");
        let bytes = pack.to_bytes().unwrap();
        assert_eq!(Weirpack::from_bytes(&bytes).unwrap().rules, pack.rules);
        assert!(Weirpack::from_bytes(&bytes[..bytes.len() / 2]).is_err(), "a cut-off file is refused");
    }

    #[test]
    fn the_built_in_checks_find_vague_this_and_it() {
        let b = built_in();
        assert_eq!(own("This shows that sleep matters. This study shows more.", &b), ["This shows"]);
        assert_eq!(own("This, however, is wrong. This change matters.", &b), ["This, however, is"]);
        assert_eq!(own("This annotated bibliography looks at sleep. This growing problem matters.", &b), Vec::<String>::new());
        assert_eq!(own("It is clear that students sleep less.", &b), ["It"]);
        assert_eq!(own("The authors changed it. Later they kept them (Lee, 2020).", &b), ["it", "them"]);
        assert_eq!(own("Readers will notice this.", &b), ["this"]);
        assert_eq!(own("One student wrote, “It changed this.”", &b), Vec::<String>::new());
        let got = check(&[Para { text: "It ended.".into(), ..Default::default() }], true, &b);
        assert_eq!((got[0].comment_id, got[0].message.as_str()), (Some(101), "“It” starts the sentence. Make sure readers know what it stands for."));
        let off: Vec<Check> = b.into_iter().map(|c| Check { enabled: false, ..c }).collect();
        assert!(own("It is clear. This shows it.", &off).is_empty());
    }

    #[test]
    fn a_check_of_ones_own_finds_its_words_anywhere_and_in_any_case() {
        let mine = [Check { id: Some(9), kind: "phrase".into(), words: "in conclusion; utilize".into(), comment_id: Some(5), builtin: None, enabled: true }];
        assert_eq!(own("In conclusion, we utilize data. Others Utilize it, in conclusion.", &mine), ["In conclusion", "utilize", "Utilize", "in conclusion"]);
        assert_eq!(kind_from_label("Sentence ends with:"), Some("ends"));
        assert_eq!(kind_from_label("sentence starts with, then a verb"), Some("starts-verb"));
        assert_eq!(kind_from_label("Somewhere"), None);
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
            ("The teacher recieved an award.", "The teacher received an award.", ""),
        ] {
            let got = run(text);
            assert_eq!(got.len(), 1, "{text}: {got:?}");
            assert_eq!(fixed(text, &got[0]), want);
            // A misspelling gets the edit only: no comment of its own.
            assert_eq!(got[0].catalog_id.as_deref(), Some(id).filter(|i| !i.is_empty()), "{text}");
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
    fn sources_and_links_in_an_annotated_bibliography_are_left_alone() {
        // A source with no reference-list heading above it, then the student's annotation, which is still read.
        let paras: Vec<Para> = [
            "Alvarez, R., & Kim, J. (2023). Late-night scrolling and sleep quality in first-year students. Journal of Campus Health Studies, 18(2), 45\u{2013}61. https://doi.org/10.5555/jchs.2023.0182",
            "The authors surveyed students about there phones and sleep.",
        ]
        .iter()
        .map(|t| Para { text: (*t).into(), ..Default::default() })
        .collect();
        let got = check(&paras, true, &[]);
        assert!(got.iter().all(|s| s.paragraph == 1), "{got:?}");
        assert!(got.iter().any(|s| s.quote == "there"), "{got:?}");
        // A link inside a sentence of the student's own is not spelled either.
        assert!(run("The study is at https://doi.org/10.5555/jchs.2023.0182 and it was clear.").iter().all(|s| !s.quote.contains("jchs") && s.quote != "doi"));
        assert_eq!(links("See doi:10.1/x and www.ex.org."), [(4, 14), (19, 30)]);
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
        let got = check(&paras, true, &[]);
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
            let got = check(&crate::work::read_docx_bytes(&std::fs::read(f.path()).unwrap()).unwrap(), true, &[]);
            println!("a paper: {} suggestions in {:?}", got.len(), t.elapsed());
            got.into_iter().for_each(|s| *n.entry(s.rule).or_default() += 1);
        }
        println!("{n:#?}");
    }
}
