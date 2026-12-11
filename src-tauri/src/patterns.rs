// SPDX-License-Identifier: Apache-2.0
//! Writing patterns: passages written in ways commonly associated with AI writing and AI editing. This is NOT an AI detector. A pattern
//! can suggest possible AI use; it never shows that a student used AI, and there is no score or likelihood. Each finding is worded as
//! writing advice, for the instructor to weigh. Everything runs on this computer with fixed word lists; nothing is sent.
//!
//! The word and phrase lists draw on the avoid-ai-writing skill by Conor Bronsdon (MIT licence); see NOTICE.

use crate::grammar::Suggested;
use crate::work::Para;
use serde::{Deserialize, Serialize};

/// Opens every comment for the student, in Jason's words, and says plainly that it proves nothing.
pub const LEAD: &str = "This type of writing is commonly associated with AI writing and AI editing. That does not show that AI was used.";

/// The nine patterns: rule name, a short label for the instructor, and the advice that follows `LEAD` in the student's comment.
pub const PATTERNS: [(&str, &str, &str); 9] = [
    ("pattern-chat", "Text left over from a chat tool",
        "Phrases like this one are what a chat tool says in its answers, not what a paper says. Take it out, and make sure the sentences around it are in your own words."),
    ("pattern-stock", "Stock phrase",
        "Stock phrases like this one take up room without saying anything specific. Say the point directly, in your own words."),
    ("pattern-words", "Several words that AI tools overuse in one paragraph",
        "Words such as these turn up far more often in AI-generated text than in student writing. Use plainer words that say exactly what you mean."),
    ("pattern-source", "A claim about research or experts with no citation",
        "A claim that studies or experts say something needs a source. Name the study or the expert and cite it, or leave the claim out."),
    ("pattern-not-but", "“Not X, but Y” framing, used more than once",
        "Framing point after point as “not this, but that” makes the writing sound formulaic. Consider stating the point directly."),
    ("pattern-ing", "A trailing “-ing” phrase that comments on the sentence",
        "A closing phrase such as “highlighting the importance of” tells the reader that something matters without showing why. Consider explaining the connection in a sentence of its own."),
    ("pattern-transitions", "Formal transitions opening sentence after sentence",
        "Opening several sentences close together with words like Moreover and Furthermore makes the writing sound mechanical. Consider letting the ideas connect on their own, and keep these words for where they help."),
    ("pattern-dashes", "Many em dashes",
        "Heavy use of em dashes is one of the habits linked with AI writing. Consider commas, parentheses, a colon or a new sentence in some places."),
    ("pattern-rhythm", "Sentences all about the same length",
        "When most sentences are about the same length, the writing sounds flat. Consider varying your sentence length, with some short sentences among the longer ones."),
];

const CHAT: [&str; 22] = [
    "as an ai language model", "as an ai model", "as an ai assistant", "as of my last update", "as of my last knowledge update", "as of my knowledge cutoff",
    "my knowledge cutoff", "i hope this helps", "i hope this essay", "certainly! here", "certainly, here is", "certainly, here's", "sure! here",
    "here is a revised", "here's a revised", "let's break this down", "let's break it down", "let's think step by step", "let me know if you",
    "feel free to ask", "great question", "regenerate response",
];

const STOCK: [&str; 30] = [
    "plays a crucial role", "plays a pivotal role", "plays a vital role", "play a crucial role", "play a pivotal role", "play a vital role",
    "in today's fast-paced world", "in today's rapidly changing world", "in today's digital age", "in today's world", "in an era where",
    "cannot be overstated", "it is important to note that", "it is worth noting that", "it's important to note that", "it's worth noting that",
    "through the lens of", "at the intersection of", "navigate the complexities", "navigating the complexities", "a rich tapestry",
    "a testament to", "delve into", "delves into", "delving into", "has gained significant traction", "offers a unique perspective",
    "a nuanced understanding", "it is essential to understand", "the ever-evolving landscape",
];

/// Words AI tools overuse. One alone is ordinary; two or more in a paragraph are raised.
const WORDS: [&str; 52] = [
    "delve", "delves", "delved", "delving", "tapestry", "realm", "testament", "pivotal", "underscore", "underscores", "underscored",
    "underscoring", "meticulous", "meticulously", "seamless", "seamlessly", "ever-evolving", "multifaceted", "intricate", "intricacies",
    "embark", "embarks", "embarking", "beacon", "landscape", "holistic", "holistically", "synergy", "synergies", "interplay", "myriad",
    "plethora", "paramount", "showcase", "showcases", "showcasing", "bustling", "vibrant", "nuanced", "foster", "fosters", "fostering",
    "harness", "harnessing", "elevate", "elevates", "transformative", "burgeoning", "nestled", "leverage", "leverages", "leveraging",
];

const SOURCE: [&str; 16] = [
    "studies show", "studies have shown", "studies suggest", "studies indicate", "research shows", "research has shown", "research suggests",
    "research indicates", "a growing body of research", "experts agree", "experts say", "experts suggest", "experts believe",
    "scientists agree", "researchers agree", "it is widely believed",
];

const ING: [&str; 12] = [
    "highlighting", "underscoring", "reflecting", "showcasing", "emphasizing", "illustrating", "signaling", "signalling", "symbolizing",
    "cementing", "solidifying", "paving",
];

const OPENERS: [&str; 7] = ["moreover", "furthermore", "additionally", "in addition", "notably", "importantly", "ultimately"];

/// Words before a full stop that do not end a sentence.
const ABBREVIATIONS: [&str; 16] = ["al", "e.g", "i.e", "etc", "vs", "dr", "mr", "mrs", "ms", "p", "pp", "no", "vol", "ed", "eds", "st"];

fn lower(cs: &[char]) -> Vec<char> {
    cs.iter().map(|c| if *c == '’' { '\'' } else { c.to_lowercase().next().unwrap_or(*c) }).collect()
}

fn letter(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric())
}

/// Where a phrase stands as whole words in lower-cased text: (start, end) in characters.
fn find(lc: &[char], phrase: &str) -> Vec<(usize, usize)> {
    let p: Vec<char> = phrase.chars().collect();
    let mut out = Vec::new();
    if p.is_empty() || p.len() > lc.len() {
        return out;
    }
    for i in 0..=lc.len() - p.len() {
        if lc[i..i + p.len()] == p[..] && !(i > 0 && letter(lc.get(i - 1))) && !(letter(p.last()) && letter(lc.get(i + p.len()))) {
            out.push((i, i + p.len()));
        }
    }
    out
}

/// The sentences of a paragraph as character ranges, each without the spaces around it.
fn sentences(cs: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    let mut i = 0;
    while i < cs.len() {
        if matches!(cs[i], '.' | '?' | '!') {
            let mut end = i + 1;
            while end < cs.len() && matches!(cs[end], '”' | '"' | '’' | '\'' | ')' | '.' | '?' | '!') {
                end += 1;
            }
            let next = cs[end..].iter().position(|c| !c.is_whitespace()).map(|k| end + k);
            let spaced = end < cs.len() && cs[end].is_whitespace();
            let starts = next.is_some_and(|k| cs[k].is_uppercase() || matches!(cs[k], '“' | '"' | '(' | '[') || cs[k].is_numeric());
            let word: String = cs[from..i].iter().rev().take_while(|c| c.is_alphanumeric() || **c == '.').collect::<Vec<_>>().into_iter().rev().collect();
            let abbreviation = cs[i] == '.' && (ABBREVIATIONS.contains(&word.to_lowercase().as_str()) || word.chars().count() == 1 && word.chars().all(char::is_uppercase));
            if (next.is_none() || spaced && starts) && !abbreviation {
                out.push((from, end));
                from = next.unwrap_or(cs.len());
                i = from;
                continue;
            }
        }
        i += 1;
    }
    if cs[from..].iter().any(|c| !c.is_whitespace()) {
        out.push((from, cs.len()));
    }
    out.into_iter()
        .map(|(a, b)| {
            let a = a + cs[a..b].iter().take_while(|c| c.is_whitespace()).count();
            let b = b - cs[a..b].iter().rev().take_while(|c| c.is_whitespace()).count();
            (a, b)
        })
        .filter(|(a, b)| a < b)
        .collect()
}

fn word_count(cs: &[char]) -> usize {
    cs.iter().collect::<String>().split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count()
}

/// A citation in the sentence: something in parentheses with a number or "n.d." in it, such as (Lee, 2020), Lee (2020) or (Lee 12).
fn cited(lc: &[char]) -> bool {
    let s: String = lc.iter().collect();
    let mut rest = s.as_str();
    while let Some(open) = rest.find(['(', '[']) {
        let after = &rest[open + 1..];
        let inside = &after[..after.find([')', ']']).unwrap_or(after.len())];
        if inside.chars().any(|c| c.is_ascii_digit()) || inside.contains("n.d.") {
            return true;
        }
        rest = after;
    }
    false
}

/// A writing pattern the instructor can switch on or off: one of the nine (named in `builtin`), or one of the course's own.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Pattern {
    pub id: Option<i64>,
    /// For one of the nine, its rule name in `PATTERNS`. It can be switched off, not changed or deleted.
    #[serde(default)]
    pub builtin: Option<String>,
    /// For one of the course's own: words or phrases separated by semicolons, such as "tapestry; in the realm of". Case does not matter.
    /// For one of the nine: its label, for showing only.
    pub words: String,
    /// The advice that follows `LEAD` in the student's comment. For one of the nine it is shown only, never stored.
    pub advice: String,
    pub enabled: bool,
}

/// The rule name of one of the course's own patterns.
pub fn own_rule(id: i64) -> String {
    format!("pattern-own-{id}")
}

/// The phrases of an own pattern's words, lower-cased as `find` reads text.
pub fn own_phrases(words: &str) -> Vec<String> {
    words
        .split(';')
        .map(|w| w.split_whitespace().collect::<Vec<_>>().join(" ").replace('’', "'").to_lowercase())
        .filter(|w| w.chars().any(|c| c.is_alphanumeric()))
        .collect()
}

fn label(rule: &str) -> &'static str {
    PATTERNS.iter().find(|p| p.0 == rule).map_or("", |p| p.1)
}

/// The comment for the student about a pattern: `LEAD`, then the advice.
pub fn note(rule: &str) -> Option<String> {
    PATTERNS.iter().find(|p| p.0 == rule).map(|p| format!("{LEAD} {}", p.2))
}

fn found(rule: &str, paragraph: usize, cs: &[char], start: usize, end: usize, detail: String) -> Suggested {
    let quote: String = cs[start..end].iter().collect();
    let message = if detail.is_empty() { format!("{}.", label(rule)) } else { format!("{}: {detail}", label(rule)) };
    Suggested { rule: rule.into(), paragraph, start, end, quote, message, fix: None, catalog_id: None, comment_id: None, note: note(rule) }
}

/// Looks for the patterns in a paper's own words: not its headings, title page, quotations or reference list. `patterns` are the course's
/// settings: one of the nine listed as switched off is skipped (one not listed runs), and the course's own that are on run too.
pub fn check(paras: &[Para], patterns: &[Pattern]) -> Vec<Suggested> {
    let on = |rule: &str| !patterns.iter().any(|p| p.builtin.as_deref() == Some(rule) && !p.enabled);
    let own: Vec<(String, Vec<String>, String)> = patterns
        .iter()
        .filter(|p| p.builtin.is_none() && p.enabled && !p.advice.trim().is_empty())
        .filter_map(|p| Some((own_rule(p.id?), own_phrases(&p.words), format!("{LEAD} {}", p.advice.trim()))))
        .collect();
    let mut out: Vec<Suggested> = Vec::new();
    let mut not_but: Vec<Suggested> = Vec::new();
    // Every sentence of the paper's own prose: paragraph, start, end, words, and whether it opens with a formal transition.
    let mut all: Vec<(usize, usize, usize, usize, Option<(usize, usize)>)> = Vec::new();
    let mut dashes: Vec<(usize, usize)> = Vec::new();
    let mut words = 0;
    for (i, p) in paras.iter().enumerate() {
        if crate::grammar::is_reference_heading(&p.text) {
            break;
        }
        let trimmed = p.text.trim_end();
        let prose = p.heading_level.is_none() && (trimmed.ends_with(['.', '?', '!', '”', '"', ')', ':']) || p.text.split_whitespace().count() > 12);
        if !prose {
            continue;
        }
        let cs: Vec<char> = p.text.chars().collect();
        let lc = lower(&cs);
        let quotes = crate::grammar::quoted(&cs);
        let free = |a: usize, b: usize| !quotes.iter().any(|q| a < q.1 && q.0 < b);
        words += word_count(&cs);

        for (list, rule) in [(&CHAT[..], "pattern-chat"), (&STOCK[..], "pattern-stock")] {
            let mut hits: Vec<(usize, usize)> = list.iter().flat_map(|ph| find(&lc, ph)).filter(|(a, b)| free(*a, *b)).collect();
            hits.sort();
            // A longer phrase found inside a shorter one's place is raised once.
            hits.dedup_by(|b, a| b.0 < a.1);
            out.extend(hits.into_iter().map(|(a, b)| found(rule, i, &cs, a, b, String::new())));
        }
        for (rule, phrases, note) in &own {
            let mut hits: Vec<(usize, usize)> = phrases.iter().flat_map(|ph| find(&lc, ph)).filter(|(a, b)| free(*a, *b)).collect();
            hits.sort();
            hits.dedup_by(|b, a| b.0 < a.1);
            for (a, b) in hits {
                let quote: String = cs[a..b].iter().collect();
                out.push(Suggested {
                    rule: rule.clone(),
                    paragraph: i,
                    start: a,
                    end: b,
                    message: format!("A pattern of your own: “{quote}”."),
                    quote,
                    fix: None,
                    catalog_id: None,
                    comment_id: None,
                    note: Some(note.clone()),
                });
            }
        }

        let mut hot: Vec<(usize, usize)> = WORDS.iter().flat_map(|w| find(&lc, w)).filter(|(a, b)| free(*a, *b)).collect();
        hot.sort();
        if hot.len() >= 2 {
            let mut names: Vec<String> = Vec::new();
            for (a, b) in &hot {
                let w: String = lc[*a..*b].iter().collect();
                if !names.contains(&w) {
                    names.push(w);
                }
            }
            let list = names.iter().map(|w| format!("“{w}”")).collect::<Vec<_>>().join(", ");
            out.push(found("pattern-words", i, &cs, hot[0].0, hot[0].1, format!("{list}.")));
        }

        let spans = sentences(&cs);
        for (k, &(a, b)) in spans.iter().enumerate() {
            let s = &lc[a..b];
            let n = word_count(&cs[a..b]);
            // "Studies show... Lee (2020) found..." gives its source in the next sentence.
            if !cited(s) && !spans.get(k + 1).is_some_and(|q| cited(&lc[q.0..q.1])) {
                if let Some((x, y)) = SOURCE.iter().flat_map(|ph| find(s, ph)).min() {
                    if free(a + x, a + y) {
                        out.push(found("pattern-source", i, &cs, a + x, a + y, "no citation in the sentence.".into()));
                    }
                }
            }
            // "It's not X, it's Y", "isn't just X, it's Y", "not just X, but Y" ("not only... but also" is ordinary and left alone).
            let first = ["it's not ", "it is not ", "this is not ", "isn't just ", "is not just ", "not just ", "not merely ", "not simply ", "not about "]
                .iter()
                .filter_map(|ph| find(s, ph.trim_end()).first().copied())
                .min();
            if let Some((x, y)) = first {
                let later: String = s[y..].iter().collect();
                let turn = [", but ", ", it's ", ", it is ", "; it's ", "; it is ", ", they're ", ", it was ", "—it", "— it", ", but rather "]
                    .iter()
                    .filter_map(|t| later.find(t).map(|k| later[..k].chars().count() + t.chars().count()))
                    .min();
                if let Some(t) = turn {
                    if free(a + x, a + y + t) {
                        not_but.push(found("pattern-not-but", i, &cs, a + x, (a + y + t).min(b), String::new()));
                    }
                }
            }
            for w in ING {
                for (x, _) in find(s, w) {
                    let comma = s[..x].iter().rev().find(|c| !c.is_whitespace()) == Some(&',');
                    let end = b - cs[a..b].iter().rev().take_while(|c| matches!(c, '.' | '!' | '?' | '”' | '"')).count();
                    if comma && a + x < end && free(a + x, end) {
                        out.push(found("pattern-ing", i, &cs, a + x, end, String::new()));
                    }
                }
            }
            let opener = OPENERS.iter().find_map(|o| find(s, o).first().copied().filter(|(x, _)| *x == 0)).map(|(x, y)| (a + x, a + y));
            all.push((i, a, b, n, opener));
        }
        for (k, c) in cs.iter().enumerate() {
            if *c == '—' && free(k, k + 1) {
                dashes.push((i, k));
            }
        }
    }

    if not_but.len() >= 2 {
        let times = not_but.len();
        for mut s in not_but {
            s.message = format!("{} ({times} times in the paper).", label("pattern-not-but"));
            out.push(s);
        }
    }

    // A formal transition is raised when another opened one of the three sentences before it.
    for (k, s) in all.iter().enumerate() {
        let Some((x, y)) = s.4 else { continue };
        if all[k.saturating_sub(3)..k].iter().any(|t| t.4.is_some()) {
            let cs: Vec<char> = paras[s.0].text.chars().collect();
            out.push(found("pattern-transitions", s.0, &cs, x, y, "another opens one of the three sentences before it.".into()));
        }
    }

    // More than about one em dash per 300 words, and at least three.
    if dashes.len() >= 3 && dashes.len() * 300 > words {
        let (i, k) = dashes[0];
        let cs: Vec<char> = paras[i].text.chars().collect();
        out.push(found("pattern-dashes", i, &cs, k, k + 1, format!("{} in about {words} words. This is the first.", dashes.len())));
    }

    // Most sentences close to the same length: raised for the paper when it has enough sentences, else for a long paragraph.
    // Student paragraphs commonly vary by about 30 percent around their average length; only much more even ones are raised.
    let even = |lens: &[usize], most: f64| {
        let n = lens.len() as f64;
        let mean = lens.iter().sum::<usize>() as f64 / n;
        let sd = (lens.iter().map(|l| (*l as f64 - mean).powi(2)).sum::<f64>() / n).sqrt();
        mean >= 12.0 && sd / mean < most
    };
    let lens: Vec<usize> = all.iter().map(|s| s.3).collect();
    let first_of = |s: &(usize, usize, usize, usize, Option<(usize, usize)>)| {
        let cs: Vec<char> = paras[s.0].text.chars().collect();
        (s.0, s.1, s.2, cs)
    };
    if lens.len() >= 12 && even(&lens, 0.2) {
        let mean = lens.iter().sum::<usize>() / lens.len();
        let (i, a, b, cs) = first_of(&all[0]);
        out.push(found("pattern-rhythm", i, &cs, a, b, format!("the paper's {} sentences average {mean} words, with little variety. Shown at the first sentence.", lens.len())));
    } else {
        let mut k = 0;
        while k < all.len() {
            let para = all[k].0;
            let group: Vec<_> = all[k..].iter().take_while(|s| s.0 == para).collect();
            let lens: Vec<usize> = group.iter().map(|s| s.3).collect();
            if lens.len() >= 5 && even(&lens, 0.15) {
                let (i, a, b, cs) = first_of(group[0]);
                out.push(found("pattern-rhythm", i, &cs, a, b, format!("this paragraph's {} sentences are all close to {} words.", lens.len(), lens.iter().sum::<usize>() / lens.len())));
            }
            k += group.len();
        }
    }

    out.retain(|s| s.rule.starts_with("pattern-own-") || on(&s.rule));
    out.sort_by_key(|s| (s.paragraph, s.start, s.end));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper(texts: &[&str]) -> Vec<Para> {
        texts.iter().map(|t| Para { text: (*t).into(), ..Default::default() }).collect()
    }

    fn rules(texts: &[&str]) -> Vec<String> {
        check(&paper(texts), &[]).into_iter().map(|s| s.rule).collect()
    }

    #[test]
    fn every_comment_says_it_proves_nothing() {
        for p in PATTERNS {
            let n = note(p.0).unwrap();
            assert!(n.starts_with("This type of writing is commonly associated with AI writing and AI editing. That does not show that AI was used."), "{n}");
            assert!(!n.contains('—') && !n.contains('%'), "{n}");
        }
    }

    #[test]
    fn chat_leftovers_stock_phrases_and_word_clusters_are_found() {
        let r = rules(&["Certainly! Here is a revised essay about schools. Teachers play a vital role in learning.", "It is a pivotal moment, and the results underscore the point."]);
        assert_eq!(r, vec!["pattern-chat", "pattern-stock", "pattern-words"]);
        // One overused word alone is ordinary.
        assert!(rules(&["The survey was a pivotal step for the class."]).is_empty());
        // Words inside quotation marks are the source's, not the student's.
        assert!(rules(&["Lee called it “a rich tapestry of pivotal moments” in the interview (Lee, 2020)."]).is_empty());
    }

    #[test]
    fn a_claim_about_research_needs_a_citation_in_its_sentence() {
        assert_eq!(rules(&["Studies show that sleep helps memory."]), vec!["pattern-source"]);
        assert!(rules(&["Studies show that sleep helps memory (Walker, 2017)."]).is_empty());
        assert!(rules(&["Research suggests, as Walker (2017) found, that sleep matters."]).is_empty());
        assert!(rules(&["Studies show that sleep helps memory. Walker (2017) tested this with students."]).is_empty());
    }

    #[test]
    fn not_but_framing_counts_only_when_repeated() {
        assert!(rules(&["It's not just a tool, it's a habit."]).is_empty());
        assert!(rules(&["Students used not only notes but also videos. Not only that, but they practised."]).is_empty());
        let r = rules(&["It's not just a tool, it's a habit.", "Learning is not about grades, but about growth."]);
        assert_eq!(r, vec!["pattern-not-but", "pattern-not-but"]);
    }

    #[test]
    fn trailing_ing_phrases_transitions_and_dashes() {
        let s = check(&paper(&["The scores rose sharply, highlighting the importance of practice."]), &[]);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].quote, "highlighting the importance of practice");
        assert!(rules(&["Highlighting the point helps readers."]).is_empty());

        let r = rules(&["Moreover, the class grew. The room was small. Furthermore, the hours were long.", "Additionally, staff left."]);
        assert_eq!(r, vec!["pattern-transitions", "pattern-transitions"]);
        assert!(rules(&["Moreover, the class grew. The room was small. It was cold. The lights failed. Furthermore, the hours were long."]).is_empty());

        assert_eq!(rules(&["The plan—simple as it was—failed. The team—tired—left."]), vec!["pattern-dashes"]);
        assert!(rules(&["The plan—simple as it was—failed in the end, and the team left the building after a long and tiring day of work."]).is_empty());
    }

    #[test]
    fn even_sentence_lengths_are_noted_and_varied_ones_are_not() {
        let even = "The students in the study met every week to talk about the reading and the work. ";
        assert_eq!(rules(&[&even.repeat(5)]), vec!["pattern-rhythm"]);
        assert_eq!(rules(&[&even.repeat(12)]), vec!["pattern-rhythm"]);
        let varied = "They met. The students in the study met every week to talk about the reading, the writing and the many other things that came up. Why? ";
        assert!(rules(&[&varied.repeat(5)]).is_empty());
    }

    #[test]
    fn own_patterns_run_with_their_advice_and_the_nine_can_be_switched_off() {
        let text = "In the realm of sport, the Tapestry of practice plays a crucial role. A “tapestry” in a quotation is left alone.";
        let own = Pattern { id: Some(12), words: " tapestry ;in the  realm of; ; ".into(), advice: "Say this plainly.".into(), enabled: true, ..Default::default() };
        let s = check(&paper(&[text]), &[own.clone()]);
        let mine: Vec<_> = s.iter().filter(|x| x.rule == "pattern-own-12").collect();
        assert_eq!(mine.iter().map(|x| x.quote.as_str()).collect::<Vec<_>>(), ["In the realm of", "Tapestry"]);
        assert_eq!(mine[0].note.as_deref(), Some(format!("{LEAD} Say this plainly.").as_str()));
        assert!(mine[1].message.contains("“Tapestry”"));
        assert!(s.iter().any(|x| x.rule == "pattern-stock"));
        // Switched off: the course's own pattern, and one of the nine.
        let off = Pattern { enabled: false, ..own };
        let stock = Pattern { builtin: Some("pattern-stock".into()), enabled: false, ..Default::default() };
        assert!(check(&paper(&[text]), &[off, stock]).iter().all(|x| x.rule != "pattern-own-12" && x.rule != "pattern-stock"));
        assert_eq!(own_phrases("a;; b  c ;’tis"), ["a", "b c", "'tis"]);
    }

    #[test]
    fn abbreviations_do_not_end_sentences() {
        let cs: Vec<char> = "Lee et al. found it. Dr. Smith agreed, e.g. in 2020. Then J. Kim left.".chars().collect();
        assert_eq!(sentences(&cs).len(), 3);
    }

    #[test]
    fn headings_titles_and_references_are_left_alone() {
        let mut p = paper(&["Studies Show a Pivotal Landscape", "Body text is plain.", "References", "Studies show (n.d.). A pivotal landscape."]);
        p[0].heading_level = Some(1);
        assert!(check(&p, &[]).is_empty());
    }

    #[test]
    fn the_clean_sample_paper_is_quiet() {
        let md = include_str!("../../crates/apa7/tests/fixtures/clean_paper.md");
        let paras: Vec<Para> = md.split("\n\n").map(|t| Para { text: t.trim().trim_start_matches('#').trim().into(), heading_level: t.trim_start().starts_with('#').then_some(1), ..Default::default() }).collect();
        let found = check(&paras, &[]);
        assert!(found.is_empty(), "{found:#?}");
    }

    /// Counts only: run with GRADE_TRIAL_DIR set to a folder of real papers, which never leave the computer or the repository.
    #[test]
    #[ignore]
    fn trial_on_private_papers() {
        let dir = std::env::var("GRADE_TRIAL_DIR").expect("set GRADE_TRIAL_DIR to a folder of .docx files");
        let mut n: std::collections::BTreeMap<String, usize> = Default::default();
        for f in std::fs::read_dir(dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "docx")) {
            let got = check(&crate::work::read_docx_bytes(&std::fs::read(f.path()).unwrap()).unwrap(), &[]);
            println!("a paper: {} findings", got.len());
            got.into_iter().for_each(|s| *n.entry(s.rule).or_default() += 1);
        }
        println!("{n:#?}");
    }
}
