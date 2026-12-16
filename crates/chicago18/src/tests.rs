// SPDX-License-Identifier: Apache-2.0
//! Synthetic papers only: no student writing is used here.

use super::*;
use crate::tests_support::*;
use apa7::{Header, Note, Paragraph};

fn rules(fs: &[Finding]) -> Vec<&'static str> {
    fs.iter().map(|f| f.rule).collect()
}

fn describe(doc: &Document, fs: &[Finding]) -> String {
    fs.iter()
        .map(|f| {
            let t: String = f.paragraph.map(|p| doc.paragraphs[p].text.chars().skip(f.start.unwrap_or(0)).take(f.end.unwrap_or(0).saturating_sub(f.start.unwrap_or(0))).collect()).unwrap_or_default();
            format!("{} p{:?} [{t}] {}", f.rule, f.paragraph, f.message)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_clean_notes_paper_is_quiet() {
    let doc = notes_paper();
    let fs = review(&doc, System::Notes);
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn note_slips_are_found() {
    let mut doc = notes_paper();
    doc.paragraphs[3].text = format!("{BODY} Later work agreed with that view. A second study\u{2014}a small one\u{2014}did not. Others agreed, as before.");
    let t = doc.paragraphs[3].text.clone();
    let at = |s: &str| t[..t.find(s).unwrap() + s.len()].chars().count();
    let n = |at: usize, text: &str, it: &str| {
        let s = text.find(it).map(|b| text[..b].chars().count());
        Note { paragraph: 3, at, endnote: false, text: text.into(), italic_spans: s.map(|s| vec![(s, s + it.chars().count())]).unwrap_or_default() }
    };
    let mut ns = doc.notes.clone().unwrap();
    // Before the period, after a dash, "p.", ibid in lower case, op. cit., a long short title, a full note repeated.
    ns.push(n(at("that view"), "Vega, Sleep, p. 50.", "Sleep"));
    ns.push(n(at("A second study\u{2014}"), "ibid 51.", ""));
    ns.push(n(at("a small one\u{2014}did not."), "Zhou, op. cit., 46.", ""));
    ns.push(n(at("Others agreed,"), "Vega, Sleep and the Student Day, 60.", "Sleep and the Student Day"));
    ns.push(n(at("as before."), "Ana Vega, Sleep and the Student Day (New York: Norton, 2019), 61.", "Sleep and the Student Day"));
    doc.notes = Some(ns);
    let fs = review(&doc, System::Notes);
    let r = rules(&fs);
    for want in [
        "cms.notes.before-punct",
        "cms.notes.page",
        "cms.notes.after-dash",
        "cms.notes.ibid",
        "cms.notes.ibid-form",
        "cms.notes.op-cit",
        "cms.notes.short-title",
        "cms.notes.repeat-full",
        "cms.list.place",
    ] {
        assert!(r.contains(&want), "{want} missing:\n{}", describe(&doc, &fs));
    }
    // Each finding names a section of the Chicago Manual.
    assert!(fs.iter().all(|f| f.message.contains("(section ")), "{}", describe(&doc, &fs));
    // The "p." message quotes just the page reference.
    let page = fs.iter().find(|f| f.rule == "cms.notes.page").unwrap();
    assert!(page.message.contains("(\"p. 50\")"), "{}", page.message);
}

#[test]
fn the_bibliography_is_checked_against_the_notes() {
    let mut doc = notes_paper();
    doc.paragraphs.push(entry("Abel, Ruth. Night Work. Knopf, 2001."));
    doc.paragraphs.push(Paragraph { hanging_indent_twips: Some(0), first_line_indent_twips: Some(0), ..entry("Moss, Kay. Day Work (Knopf, 2003).") });
    let fs = review(&doc, System::Notes);
    let r = rules(&fs);
    for want in ["cms.list.uncited-bib", "cms.list.order", "cms.list.hanging", "cms.list.like-note"] {
        assert!(r.contains(&want), "{want} missing:\n{}", describe(&doc, &fs));
    }
}

#[test]
fn letters_with_a_stroke_sort_with_their_plain_letter() {
    let order = |last: bool| {
        let mut doc = notes_paper();
        let vega = doc.paragraphs.iter().position(|p| p.text.starts_with("Vega, Ana. Sleep")).unwrap();
        let at = if last { doc.paragraphs.len() } else { vega };
        doc.paragraphs.insert(at, entry("\u{141}ukasik, Ewa. Day Work. Knopf, 2003."));
        review(&doc, System::Notes).iter().filter(|f| f.rule == "cms.list.order").count()
    };
    assert_eq!((order(false), order(true)), (0, 1));
}

#[test]
fn a_clean_author_date_paper_is_quiet() {
    let doc = author_date_paper();
    let fs = review(&doc, System::AuthorDate);
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn author_date_slips_are_found() {
    let mut doc = author_date_paper();
    doc.paragraphs[3].text = format!(
        "{BODY} One study called sleep \u{201c}the quiet teacher.\u{201d} (Vega, 2019, p. 44). Others disagreed (Abel & Moss 2018; Kim, Lee, and Park 2021; Zhou 2021)."
    );
    doc.paragraphs.push(entry("Hart, Joan. Lost Hours. Norton, 2015."));
    doc.paragraphs.push(entry("Zhou, Lin. 2021. \u{201c}Rest Again.\u{201d} History Today 8, no. 2 (2021): 3\u{2013}9."));
    let fs = review(&doc, System::AuthorDate);
    let r = rules(&fs);
    for want in [
        "cms.quote.cite-period",
        "cms.cite.comma",
        "cms.cite.page",
        "cms.cite.ampersand",
        "cms.cite.et-al",
        "cms.cite.no-entry",
        "cms.list.uncited-ref",
        "cms.list.date-order",
        "cms.list.journal-issue",
    ] {
        assert!(r.contains(&want), "{want} missing:\n{}", describe(&doc, &fs));
    }
    let comma = fs.iter().find(|f| f.rule == "cms.cite.comma").unwrap();
    assert_eq!(comma.fix.as_deref(), Some(""));
}

#[test]
fn the_wrong_citation_system_is_noticed() {
    let doc = author_date_paper();
    let fs = review(&doc, System::Notes);
    assert!(rules(&fs).contains(&"cms.system.author-date"), "{}", describe(&doc, &fs));
    let doc = notes_paper();
    let fs = review(&doc, System::AuthorDate);
    assert!(rules(&fs).contains(&"cms.system.notes"), "{}", describe(&doc, &fs));
}

#[test]
fn manuscript_format_is_checked_in_word_papers() {
    let mut doc = notes_paper();
    doc.margins = Some(vec![[1440, 1080, 1440, 1440]]);
    doc.paragraphs[3].line_spacing = Some(1.5);
    doc.paragraphs[3].first_line_indent_twips = Some(0);
    doc.paragraphs[3].text = format!("{BODY}  Later work agreed with that view and went on");
    doc.paragraphs.insert(4, w("to say much more about rest, sleep, and the length of the school day than anyone had before."));
    doc.headers = Some(vec![Header::default()]);
    let fs = review(&doc, System::Notes);
    let r = rules(&fs);
    for want in ["cms.format.margins", "cms.format.spacing", "cms.format.indent", "cms.format.two-spaces", "cms.format.hard-return", "cms.format.page-number"] {
        assert!(r.contains(&want), "{want} missing:\n{}", describe(&doc, &fs));
    }
    let two = fs.iter().find(|f| f.rule == "cms.format.two-spaces").unwrap();
    assert_eq!(two.fix.as_deref(), Some(" "));
    // The first paragraph after a heading may start flush left.
    let mut doc = notes_paper();
    doc.paragraphs.insert(3, centred("Later Work"));
    doc.paragraphs[4].first_line_indent_twips = Some(0);
    let fs = review(&doc, System::Notes);
    assert!(!rules(&fs).contains(&"cms.format.indent"), "{}", describe(&doc, &fs));
}

#[test]
fn quotations_and_numbers() {
    let mut doc = notes_paper();
    let long = "word ".repeat(105);
    doc.paragraphs[3].text = format!("{BODY} She wrote \u{201c}{long}\u{201d} and then \u{201c}rest\u{201d}. 12 students slept late in the 1990's, from 1990-1995, on March 4th, and in the end 45 of them said so.");
    let fs = review(&doc, System::Notes);
    let r = rules(&fs);
    for want in ["cms.quote.long", "cms.quote.punct-outside", "cms.number.start", "cms.number.decade", "cms.number.from-dash", "cms.number.ordinal-date", "cms.number.spell-out"] {
        assert!(r.contains(&want), "{want} missing:\n{}", describe(&doc, &fs));
    }
    assert_eq!(fs.iter().find(|f| f.rule == "cms.quote.punct-outside").unwrap().fix.as_deref(), Some(".\u{201d}"));
    assert_eq!(fs.iter().find(|f| f.rule == "cms.number.decade").unwrap().fix.as_deref(), Some("1990s"));
}

#[test]
fn every_rule_names_a_chicago_comment() {
    for r in RULES {
        assert!(r.comment.starts_with("CHI-"), "{}", r.id);
    }
    let ids: std::collections::HashSet<&str> = RULES.iter().map(|r| r.id).collect();
    assert_eq!(ids.len(), RULES.len());
    for c in CITATION_RULES {
        assert!(ids.contains(c), "{c}");
    }
}

#[test]
fn numbers_in_a_run_or_after_a_label_are_left_alone() {
    let mut doc = notes_paper();
    doc.paragraphs[3].text = format!("{BODY} Notes 1 through 3 cite books, the notes run from 1 to 50, and the sheets were 8\u{bd} x 11 inches.");
    let fs = review(&doc, System::Notes);
    assert!(!rules(&fs).contains(&"cms.number.spell-out"), "{}", describe(&doc, &fs));
    // Repeated double spaces are one finding that counts them.
    doc.paragraphs[3].text = format!("{BODY}  One.  Two.  Three.");
    let fs = review(&doc, System::Notes);
    let two: Vec<&Finding> = fs.iter().filter(|f| f.rule == "cms.format.two-spaces").collect();
    assert_eq!(two.len(), 1, "{}", describe(&doc, &fs));
    assert!(two[0].message.contains("3 times"), "{}", two[0].message);
}

#[test]
fn a_page_without_its_comma_and_a_citation_after_the_period() {
    let mut doc = author_date_paper();
    doc.paragraphs[2].text = format!("{BODY} Students slept less in exam weeks (Vega 2019 42), and Zhou (2020) found the same in letters. Rest helped. (Zhou 2020, 45)");
    // A block quotation puts its citation after the final period; that is right.
    let mut block = w("Rest is not idleness but the ground of every later effort, and the record shows it plainly. (Vega 2019, 50)");
    block.left_indent_twips = Some(720);
    block.first_line_indent_twips = Some(0);
    doc.paragraphs.insert(4, block);
    let fs = review(&doc, System::AuthorDate);
    let r = rules(&fs);
    let comma = fs.iter().find(|f| f.rule == "cms.cite.page-comma").unwrap_or_else(|| panic!("{}", describe(&doc, &fs)));
    assert_eq!(comma.fix.as_deref(), Some(", "));
    let after: Vec<&Finding> = fs.iter().filter(|f| f.rule == "cms.cite.after-period").collect();
    assert_eq!(after.len(), 1, "{}", describe(&doc, &fs));
    assert_eq!(after[0].fix.as_deref(), Some(" (Zhou 2020, 45)."));
    // A citation with no comma before the page is still a citation of Vega.
    assert!(!r.contains(&"cms.list.uncited-ref"), "{}", describe(&doc, &fs));
}

#[test]
fn one_author_date_citation_of_a_listed_source_in_a_notes_paper() {
    let mut doc = notes_paper();
    doc.paragraphs.push(entry("Hart, Joan. Lost Hours. Norton, 2015."));
    doc.paragraphs[3].text.push_str(" Hart agreed (Hart 2015, 3).");
    let fs = review(&doc, System::Notes);
    let r = rules(&fs);
    assert!(r.contains(&"cms.system.author-date"), "{}", describe(&doc, &fs));
    assert!(!r.contains(&"cms.list.uncited-bib"), "Hart is cited, in the wrong system:\n{}", describe(&doc, &fs));
    // A parenthesis that names no listed author is left alone.
    let mut doc = notes_paper();
    doc.paragraphs[3].text.push_str(" Sleep matters (Brown 2015, 3).");
    assert!(!rules(&review(&doc, System::Notes)).contains(&"cms.system.author-date"));
}
