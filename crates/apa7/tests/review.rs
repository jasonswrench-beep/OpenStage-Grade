//! Integration tests on synthetic papers. All names, titles and sources are invented.

use apa7::{palette, review, review_as, rules, Alignment, Document, Finding, Header, PaperType, Paragraph, Severity};
use std::collections::HashSet;

const CLEAN: &str = include_str!("fixtures/clean_paper.md");
const PLANTED: &str = include_str!("fixtures/planted_errors.md");
const FALSE_POS: &str = include_str!("fixtures/false_positives.md");

/// The flagged text of a finding.
fn span(doc: &Document, f: &Finding) -> String {
    match (f.paragraph, f.start, f.end) {
        (Some(p), Some(s), Some(e)) => doc.paragraphs[p].text.chars().skip(s).take(e - s).collect(),
        _ => String::new(),
    }
}

fn describe(doc: &Document, fs: &[Finding]) -> String {
    fs.iter()
        .map(|f| format!("{} p{:?} [{}]", f.rule, f.paragraph, span(doc, f)))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn clean_paper_has_no_findings() {
    let doc = Document::from_text(CLEAN);
    let fs = review(&doc);
    assert!(
        fs.is_empty(),
        "unexpected findings:\n{}",
        describe(&doc, &fs)
    );
}

#[test]
fn false_positive_traps_stay_quiet() {
    let doc = Document::from_text(FALSE_POS);
    let fs = review(&doc);
    assert!(
        fs.is_empty(),
        "unexpected findings:\n{}",
        describe(&doc, &fs)
    );
}

#[test]
fn planted_errors_fire_exactly_where_expected() {
    let doc = Document::from_text(PLANTED);
    let fs = review(&doc);
    let p = |start: &str| {
        doc.paragraphs
            .iter()
            .position(|x| x.text.starts_with(start))
            .unwrap_or_else(|| panic!("no paragraph starting {start}"))
    };
    let mut expected: Vec<(&str, usize, &str)> = vec![
        ("cite.parenthetical-and", p("Researchers have"), "and"),
        ("cite.narrative-ampersand", p("Researchers have"), "&"),
        ("cite.et-al-format", p("One team"), "et al"),
        ("cite.missing-comma", p("One team"), "Tanaka 2018"),
        ("cite.et-al-format", p("One team"), "et. al."),
        (
            "cite.et-al-needed",
            p("A broad review"),
            "Abara, Lindgren, & Wexley",
        ),
        (
            "cite.quote-locator",
            p("A broad review"),
            "\"a muscle that weakens with disuse\"",
        ),
        ("cite.long-quote", p("One survey"), ""),
        (
            "cite.missing-reference",
            p("Earlier work"),
            "Grummond, 2012",
        ),
        (
            "cite.reference-mismatch",
            p("Earlier work"),
            "Pellegrino, 2011",
        ),
        ("prose.numeral-start", p("Earlier work"), "12"),
        ("refs.label", p("Reference List"), "Reference List"),
        ("ref.et-al", p("Abara, N."), "et al"),
        ("ref.ampersand", p("Ferreira, L."), "Ferreira, L., Blom, H."),
        (
            "ref.doi-format",
            p("Ferreira, L."),
            "doi:10.5555/cmr.2016.041",
        ),
        (
            "ref.order",
            p("Marchetti, R."),
            "Marchetti, R., & Oyelaran, F.",
        ),
        (
            "ref.doi-format",
            p("Marchetti, R."),
            "http://dx.doi.org/10.5555/mpl.2019.113",
        ),
        (
            "ref.same-author-year",
            p("Holloway, J. (2014). Rebuilding"),
            "Holloway, J.",
        ),
        ("refs.uncited", p("Quigley, S."), "Quigley, S."),
        ("ref.retrieved-from", p("Tanaka, H."), "Retrieved from"),
        ("ref.missing-year", p("Vance, T."), "Vance, T."),
    ];
    // Every page range in the reference list is typed with a hyphen.
    expected.extend((p("Abara, N.")..=p("Vance, T.")).filter(|i| doc.paragraphs[*i].text.contains(char::is_numeric) && doc.paragraphs[*i].text.contains("-")).map(|i| ("prose.range-dash", i, "-")));
    let mut actual: Vec<(&str, usize, String)> = fs
        .iter()
        .map(|f| {
            let s = if f.rule == "cite.long-quote" {
                String::new()
            } else {
                span(&doc, f)
            };
            (f.rule, f.paragraph.unwrap(), s)
        })
        .collect();
    let mut want: Vec<(&str, usize, String)> = expected
        .iter()
        .map(|(r, p, s)| (*r, *p, s.to_string()))
        .collect();
    actual.sort();
    want.sort();
    assert_eq!(actual, want, "\nfull output:\n{}", describe(&doc, &fs));

    // Severities come from the rule table.
    let missing = fs
        .iter()
        .find(|f| f.rule == "cite.missing-reference")
        .unwrap();
    assert_eq!(missing.severity, Severity::Error);
    let numeral = fs.iter().find(|f| f.rule == "prose.numeral-start").unwrap();
    assert_eq!(numeral.severity, Severity::Note);
}

#[test]
fn every_palette_code_exists_and_palette_is_sound() {
    let pal = palette();
    assert!(
        (25..=45).contains(&pal.len()),
        "palette has {} comments",
        pal.len()
    );
    let codes: HashSet<&str> = pal.iter().map(|c| c.code.as_str()).collect();
    assert_eq!(codes.len(), pal.len(), "duplicate palette codes");
    for r in rules() {
        assert!(
            codes.contains(r.palette_code.as_str()),
            "rule {} points to missing code {}",
            r.id,
            r.palette_code
        );
    }
    for c in &pal {
        assert!(
            c.code
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-'),
            "bad code {}",
            c.code
        );
        assert!(!c.title.is_empty() && !c.text.is_empty() && !c.tags.is_empty());
        for s in [&c.title, &c.text] {
            assert!(
                !s.contains('\u{2014}') && !s.contains('\u{2013}'),
                "dash in {}",
                c.code
            );
        }
    }
    // Findings from every fixture carry palette codes that exist.
    for src in [CLEAN, PLANTED, FALSE_POS] {
        for f in review(&Document::from_text(src)) {
            let code = f.palette_code.expect("palette code");
            assert!(
                codes.contains(code),
                "finding {} uses missing code {code}",
                f.rule
            );
        }
    }
    for f in review(&formatted(true)) {
        assert!(codes.contains(f.palette_code.unwrap()));
    }
}

#[test]
fn readme_has_no_em_dashes_and_lists_every_rule() {
    let readme = include_str!("../README.md");
    assert!(!readme.contains('\u{2014}'));
    for r in rules() {
        assert!(
            readme.contains(&format!("`{}`", r.id)),
            "README misses {}",
            r.id
        );
    }
}

// ---------- formatting ----------

fn para(text: &str, f: impl FnOnce(&mut Paragraph)) -> Paragraph {
    let mut p = Paragraph {
        text: text.to_string(),
        style: Some("Normal".into()),
        alignment: Some(Alignment::Left),
        line_spacing: Some(2.0),
        font: Some("Times New Roman".into()),
        font_size_pt: Some(12.0),
        bold: Some(false),
        italic: Some(false),
        first_line_indent_twips: Some(0),
        ..Default::default()
    };
    f(&mut p);
    p
}

const BODY: &str = "Commuter students often study on the bus, and the habit seems to help them keep up with weekly reading (Okonkwo, 2018).";

/// A formatted paper; `bad` plants one of each formatting problem.
fn formatted(bad: bool) -> Document {
    let centered_bold = |p: &mut Paragraph| {
        p.alignment = Some(Alignment::Center);
        p.bold = Some(true);
    };
    let paragraphs = vec![
        para("Reading on the Way to Class", |p| {
            p.style = Some("Title".into());
            centered_bold(p);
            if bad {
                p.alignment = Some(Alignment::Left);
                p.bold = Some(false);
            }
        }),
        para("Jordan Abeyta", |p| p.alignment = Some(Alignment::Center)),
        para("Reading on the Way to Class", centered_bold),
        para(BODY, |p| {
            p.first_line_indent_twips = Some(720);
            if bad {
                p.line_spacing = Some(1.0);
            }
        }),
        para("Method", |p| {
            p.style = Some("Heading 1".into());
            centered_bold(p);
            if bad {
                p.alignment = Some(Alignment::Left);
            }
        }),
        para(BODY, |p| p.first_line_indent_twips = Some(if bad { 0 } else { 720 })),
        para("Participants", |p| {
            p.style = Some(if bad { "Heading 3" } else { "Heading 2" }.into());
            p.bold = Some(true);
        }),
        para(BODY, |p| {
            p.first_line_indent_twips = Some(720);
            if bad {
                p.alignment = Some(Alignment::Justify);
            }
        }),
        para("References", |p| {
            centered_bold(p);
            if bad {
                p.bold = Some(false);
            }
        }),
        para("Okonkwo, B. (2018). Reading in transit. Journal of Commuter Studies, 3(2), 14–29. https://doi.org/10.5555/jcs.2018.032", |p| {
            p.first_line_indent_twips = None;
            p.hanging_indent_twips = Some(if bad { 0 } else { 720 });
        }),
    ];
    let mut doc = Document { paragraphs, headers: None, margins: None, notes: None };
    if bad {
        for p in &mut doc.paragraphs {
            p.font = Some("Comic Sans MS".into());
        }
    }
    doc
}

#[test]
fn well_formatted_paper_is_clean() {
    let doc = formatted(false);
    let fs = review(&doc);
    assert!(
        fs.is_empty(),
        "unexpected findings:\n{}",
        describe(&doc, &fs)
    );
}

#[test]
fn formatting_problems_are_found() {
    let doc = formatted(true);
    let fs = review(&doc);
    let mut got: Vec<(&str, usize)> = fs.iter().map(|f| (f.rule, f.paragraph.unwrap())).collect();
    got.sort();
    let mut want = vec![
        ("format.title", 0),
        ("format.font", 0),
        ("format.line-spacing", 3),
        ("format.heading-l1", 4),
        ("format.first-line-indent", 5),
        ("heading.skipped-level", 6),
        ("format.heading-level", 6),
        ("format.justified", 7),
        ("format.references-label", 8),
        ("ref.hanging-indent", 9),
    ];
    want.sort();
    assert_eq!(got, want, "\n{}", describe(&doc, &fs));
    let font = fs.iter().find(|f| f.rule == "format.font").unwrap();
    assert_eq!(font.severity, Severity::Note);
}

#[test]
fn plain_text_gets_no_formatting_findings() {
    let mut doc = formatted(true);
    for p in &mut doc.paragraphs {
        *p = Paragraph::new(p.text.clone());
    }
    let fs = review(&doc);
    assert!(
        fs.iter().all(|f| !f.rule.starts_with("format.")),
        "{}",
        describe(&doc, &fs)
    );
}

// ---------- citation details ----------

fn doc_with_refs(body: &[&str], refs: &[&str]) -> Document {
    let mut lines = vec!["A Short Test Paper".to_string()];
    lines.extend(body.iter().map(|s| s.to_string()));
    lines.push("References".into());
    lines.extend(refs.iter().map(|s| s.to_string()));
    Document::from_text(&lines.join("\n"))
}

#[test]
fn diacritics_and_hyphens_match_and_offsets_are_chars() {
    let doc = doc_with_refs(
        &["Müller (2020) disagreed with Muller-Haas (2019), and Ødegård (2018) agreed with neither."],
        &[
            "Muller, K. (2020). First title. Press.",
            "Müller-Haas, R. (2019). Second title. Press.",
        ],
    );
    let fs = review(&doc);
    assert_eq!(fs.len(), 1, "{}", describe(&doc, &fs));
    assert_eq!(fs[0].rule, "cite.missing-reference");
    assert_eq!(span(&doc, &fs[0]), "Ødegård (2018)");
}

#[test]
fn secondary_and_personal_communication_citations() {
    let doc = doc_with_refs(
        &["Early findings were mixed (Hargrove, 1998, as cited in Lindell, 2019). One teacher agreed (P. Ruiz, personal communication, May 2, 2025)."],
        &["Lindell, M. (2019). A review of reviews. Press."],
    );
    let fs = review(&doc);
    // Hargrove is the original work: only Lindell, the source actually read, belongs in
    // the list. The personal communication needs no entry.
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
    let doc = doc_with_refs(
        &["Hargrove (1998, as cited in Lindell, 2019) disagreed."],
        &["Lindell, M. (2019). A review of reviews. Press."],
    );
    let fs = review(&doc);
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn interpersonal_communication_is_not_a_personal_communication() {
    let doc = doc_with_refs(
        &["Talk helps (interpersonal communication; Nobody, 2020). It does (Ruiz, 2025)."],
        &["Ruiz, P. (2025). Interpersonal communication at work: Personal communication networks. Journal of Samples, 3(1), 1\u{2013}9."],
    );
    let fs = review(&doc);
    assert!(fs.iter().all(|f| f.rule != "ref.personal-communication"), "{}", describe(&doc, &fs));
    assert!(fs.iter().any(|f| f.rule == "cite.missing-reference"), "{}", describe(&doc, &fs));
}

#[test]
fn personal_communication_in_reference_list() {
    let doc = doc_with_refs(
        &["The coach explained the schedule (Ruiz, 2025)."],
        &["Ruiz, P. (2025). Personal communication with the author."],
    );
    let fs = review(&doc);
    assert!(
        fs.iter().any(|f| f.rule == "ref.personal-communication"),
        "{}",
        describe(&doc, &fs)
    );
}

#[test]
fn missing_reference_list() {
    let doc =
        Document::from_text("A Title\nSleep matters (Smith, 2020).\nMore text (Lee & Park, 2019).");
    let fs = review(&doc);
    assert_eq!(fs.len(), 1, "{}", describe(&doc, &fs));
    assert_eq!(fs[0].rule, "refs.missing-list");
    assert_eq!(fs[0].paragraph, None);
}

#[test]
fn year_letters_must_match() {
    let doc = doc_with_refs(
        &["Two papers (Ito, 2020a, 2020b) and a third (Ito, 2020)."],
        &[
            "Ito, N. (2020a). Alpha. Press.",
            "Ito, N. (2020b). Beta. Press.",
        ],
    );
    let fs = review(&doc);
    assert_eq!(fs.len(), 1, "{}", describe(&doc, &fs));
    assert_eq!(fs[0].rule, "cite.reference-mismatch");
    assert_eq!(span(&doc, &fs[0]), "Ito, 2020");
}

#[test]
fn reference_entries_split_across_lines_are_joined() {
    let doc = doc_with_refs(
        &["See the earlier report (Okeke & Brandt, 2016)."],
        &[
            "Okeke, A., & Brandt, S. (2016). A long title that wrapped onto",
            "a second line in the source file. Journal of Examples, 4(1), 1–9.",
            "https://doi.org/10.5555/je.2016.041",
        ],
    );
    let fs = review(&doc);
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn group_author_with_and_in_name_is_not_flagged() {
    let doc = doc_with_refs(
        &["Guidance changed (Council for Rest and Recovery, 2021)."],
        &["Council for Rest and Recovery. (2021). Guidance. https://www.example.org/guide"],
    );
    let fs = review(&doc);
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn findings_round_trip_through_json() {
    let doc = Document::from_text(PLANTED);
    let fs = review(&doc);
    let json = serde_json::to_string(&fs).unwrap();
    let back: Vec<Finding> = serde_json::from_str(&json).unwrap();
    assert_eq!(fs, back);
    let djson = serde_json::to_string(&formatted(true)).unwrap();
    assert!(djson.contains("\"justify\""));
    let d2: Document = serde_json::from_str(&djson).unwrap();
    assert_eq!(d2, formatted(true));
    // Paragraph fields are optional in JSON.
    let p: Paragraph = serde_json::from_str(r#"{"text":"Hello"}"#).unwrap();
    assert_eq!(p, Paragraph::new("Hello"));
}

#[test]
fn varied_citation_forms_match() {
    let doc = doc_with_refs(
        &[
            "In Halloran (2020), the idea first appears. According to the National Council on Rest (2018), it holds.",
            "The work of van der Berg (2019) extends it, and Halloran et al.'s (2021) replication agrees (Halloran et al., 2021, pp. 4–5).",
            "Two newer sources agree (Ostrowski, n.d.; Ostrowski, in press; see also NCR, 2018).",
        ],
        &[
            "Halloran, D. (2020). First. Press.",
            "Halloran, D., Weiss, F., & Quon, J. (2021). Second. Press.",
            "National Council on Rest. (2018). Guidance. https://www.example.org/ncr",
            "Ostrowski, L. (n.d.). Undated. https://www.example.org/o1",
            "Ostrowski, L. (in press). Forthcoming. Journal of Rest.",
            "van der Berg, A. (2019). Third. Press.",
        ],
    );
    let fs = review(&doc);
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn fixes_only_where_certain() {
    let doc = Document::from_text(PLANTED);
    let fs = review(&doc);
    let mut fixed = 0;
    for f in &fs {
        let Some(fix) = &f.fix else { continue };
        fixed += 1;
        let was = span(&doc, f);
        match f.rule {
            "cite.narrative-ampersand" => assert_eq!((was.as_str(), fix.as_str()), ("&", "and")),
            "cite.parenthetical-and" => assert_eq!((was.as_str(), fix.as_str()), ("and", "&")),
            "cite.et-al-format" => assert_eq!(fix, "et al."),
            "refs.label" => assert_eq!(fix, "References"),
            "prose.range-dash" => assert_eq!((was.as_str(), fix.as_str()), ("-", "–")),
            "ref.doi-format" => {
                assert!(fix.starts_with("https://doi.org/10."), "{fix}");
                assert!(was.contains(&fix["https://doi.org/".len()..]), "{was} -> {fix}");
            }
            other => panic!("{other} should not carry a fix"),
        }
    }
    assert!(fixed >= 3, "expected several fixes in the planted paper:\n{}", describe(&doc, &fs));
}

// ---------- student and professional papers ----------

const STUDENT: PaperType = PaperType { professional: false, abstract_required: false, running_head: false };
const PROFESSIONAL: PaperType = PaperType { professional: true, abstract_required: false, running_head: false };

fn head(text: &str, page_number: bool, first_page: bool) -> Header {
    Header { text: text.into(), page_number, first_page }
}

/// The rules that depend on the kind of paper, in the order found.
fn kind_rules(doc: &Document, want: &PaperType) -> Vec<&'static str> {
    review_as(doc, want).into_iter().map(|f| f.rule).filter(|r| r.starts_with("paper.") || r.starts_with("header.")).collect()
}

#[test]
fn a_complete_student_paper_is_clean_and_is_not_a_professional_one() {
    let mut doc = Document::from_text(CLEAN);
    doc.headers = Some(vec![head("", true, false)]);
    let fs = review_as(&doc, &STUDENT);
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
    let mut got = kind_rules(&doc, &PROFESSIONAL);
    got.sort();
    assert_eq!(got, ["header.running-head", "paper.abstract-missing", "paper.author-note", "paper.title-page"]);
    // What the instructor asks for on top.
    let mut got = kind_rules(&doc, &PaperType { abstract_required: true, running_head: true, ..STUDENT });
    got.sort();
    assert_eq!(got, ["header.running-head", "paper.abstract-missing"]);
}

#[test]
fn a_complete_professional_paper_is_clean_and_is_not_a_student_one() {
    let mut doc = Document::from_text(
        "Reading on the Way to Class\nJordan Abeyta\nDepartment of Education, Lakemont State University\nAuthor Note\nWe have no conflict of interest to disclose.\nAbstract\nA short summary of the paper.\nReading on the Way to Class\nThe body starts here.",
    );
    doc.headers = Some(vec![head("READING ON THE WAY", true, false)]);
    assert!(kind_rules(&doc, &PROFESSIONAL).is_empty(), "{:?}", review_as(&doc, &PROFESSIONAL));
    let fs = review_as(&doc, &STUDENT);
    let mut got = kind_rules(&doc, &STUDENT);
    got.sort();
    assert_eq!(got, ["header.running-head-student", "paper.author-note", "paper.title-page"]);
    assert!(fs.iter().any(|f| f.message.contains("a course number or a due date")));
}

#[test]
fn page_headers_are_checked_only_where_the_paper_has_pages() {
    let mut doc = Document::from_text(CLEAN);
    assert!(kind_rules(&doc, &STUDENT).is_empty());
    let mut with = |h: Vec<Header>, want: &PaperType| {
        doc.headers = Some(h);
        review_as(&doc, want).into_iter().filter(|f| f.rule.starts_with("header.")).map(|f| (f.rule, f.message)).collect::<Vec<_>>()
    };
    assert!(with(vec![head("", false, false)], &STUDENT)[0].1.starts_with("No page number"));
    assert!(with(vec![head("1", false, false)], &STUDENT)[0].1.contains("typed by hand"));
    assert!(with(vec![head("", false, true), head("", true, false)], &STUDENT)[0].1.starts_with("The first page has no page number"));
    // An APA 6 header: the label, lower case, and a long running head.
    let long = with(vec![head("Running head: Sleep quality and the many kinds of first-year adjustment", true, false)], &PROFESSIONAL);
    assert_eq!(long.iter().map(|x| x.0).collect::<Vec<_>>(), ["header.running-head", "header.running-head-form"]);
    assert!(long[1].1.contains("capital letters") && long[1].1.contains("the limit is 50"));
    let missing_first = with(vec![head("", true, true), head("SLEEP QUALITY", true, false)], &PROFESSIONAL);
    assert_eq!(missing_first.len(), 1);
    assert!(missing_first[0].1.contains("not on every page"));
}

#[test]
fn a_student_paper_without_a_title_page_is_told_so_once() {
    let doc = Document::from_text(FALSE_POS);
    assert_eq!(kind_rules(&doc, &STUDENT), ["paper.title-page"]);
}

#[test]
fn only_number_ranges_need_an_en_dash() {
    let doc = Document::from_text(
        "Title\nAuthor\nTitle\nDuring COVID-19, on 2020-01-15, scores on the MMPI-2 rose (Lee, 2020, pp. 12-18), see https://doi.org/10.1037/abc-123 and 555-123-4567.",
    );
    let got: Vec<_> = review(&doc).into_iter().filter(|f| f.rule == "prose.range-dash").collect();
    assert_eq!(got.len(), 1, "{got:?}");
    let text: Vec<char> = doc.paragraphs[3].text.chars().collect();
    assert_eq!(text[got[0].start.unwrap() - 2..got[0].end.unwrap() + 2].iter().collect::<String>(), "12-18");
}

#[test]
fn the_comma_after_an_italic_journal_title_is_plain() {
    let entry = "Abara, N. (2015). Attention in school. Journal of Youth Studies, 8(2), 10–24.";
    let title = entry.find("Journal").unwrap();
    let comma = entry.find("Studies,").unwrap() + "Studies".len();
    let paper = |spans: Option<Vec<(usize, usize)>>| {
        let mut doc = Document::from_text(&format!("Title\nAuthor\nTitle\nAttention matters (Abara, 2015).\n# References\n{entry}"));
        doc.paragraphs[5].italic_spans = spans;
        review(&doc).into_iter().filter(|f| f.rule == "ref.journal-comma-italic").collect::<Vec<_>>()
    };
    // Character positions: the entry is ASCII up to the comma.
    let wrong = paper(Some(vec![(title, comma + 3)]));
    assert_eq!(wrong.len(), 1);
    assert_eq!((wrong[0].start, wrong[0].end), (Some(comma), Some(comma + 1)));
    assert!(paper(Some(vec![(title, comma), (comma + 2, comma + 3)])).is_empty(), "title and volume italic, comma plain");
    assert!(paper(None).is_empty(), "plain text says nothing about italics");
}

#[test]
fn a_course_named_in_words_and_a_table_are_not_slips() {
    // "English 101" is a course number as much as "ENG 101"; a month and year is not.
    let with_course = |line: &str| {
        let doc = Document::from_text(&CLEAN.replace("PSY 210: Research Methods", line));
        review_as(&doc, &STUDENT).into_iter().filter(|f| f.rule == "paper.title-page").count()
    };
    assert_eq!(with_course("English 101: English Composition"), 0);
    assert_eq!(with_course("Biology 102: General Biology II"), 0);
    assert_eq!(with_course("Research Methods"), 1);
    assert_eq!(with_course("Research Methods, September 2021"), 1);
    // Table cells may be single-spaced and hold bare numerals; the note under a table is flush left.
    let mut doc = Document::from_text(CLEAN);
    let at = doc.paragraphs.iter().position(|p| p.text.starts_with("Delacroix et al. (2021)")).unwrap() + 1;
    let cell = |t: &str| Paragraph { text: t.into(), line_spacing: Some(1.0), first_line_indent_twips: Some(0), in_table: Some(true), ..Default::default() };
    doc.paragraphs.insert(at, cell("35S"));
    doc.paragraphs.insert(at + 1, cell("12 students slept less than six hours on most nights of the week during the term"));
    doc.paragraphs.insert(at + 2, Paragraph { text: "Note. Counts are from the spring survey of four campuses, collected before the second wave began.".into(), first_line_indent_twips: Some(0), ..Default::default() });
    let fs = review(&doc);
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn margins_and_the_reference_page_are_checked_where_the_paper_has_pages() {
    let mut doc = Document::from_text(CLEAN);
    let l = doc.paragraphs.iter().position(|p| p.text == "References").unwrap();
    let pick = |d: &Document| review(d).into_iter().filter(|f| f.rule == "format.margins" || f.rule == "format.references-page").map(|f| f.message).collect::<Vec<_>>();
    assert!(pick(&doc).is_empty());
    doc.margins = Some(vec![[1440, 1440, 1440, 1440]]);
    doc.paragraphs[l].new_page = Some(true);
    assert!(pick(&doc).is_empty());
    doc.margins = Some(vec![[1440, 1080, 1440, 1440]]);
    doc.paragraphs[l].new_page = Some(false);
    assert_eq!(pick(&doc), ["The right margin is 0.75 inch. APA 7 sets 1-inch margins on every side of the page.", "Start the reference list on a new page: put a page break before the label."]);
}

#[test]
fn works_with_no_author_are_found_by_their_title() {
    let doc = Document::from_text(
        "Spanking at Home\n# Findings\nOne survey linked spanking with an object to abuse (\"Study Shows,\" 2008, para. 8), as did another (as cited in \u{201c}Study Shows,\u{201d} 2008, para. 8). Colorado passed its law the same year (Henchman, 2014; Overview of Amendment 64, 2012; Flatow, 2013).\n# References\nFlatow, N. (2013). Six ways. Think Progress.\nHenchman, J. (2014). Taxing marijuana. Tax Foundation.\nOverview of amendment 64. (2012). Regulate Colorado. https://www.example.org/about\nStudy shows link between spanking and physical abuse. (2008). Child Law Practice, 27(7), 111-112.",
    );
    let fs: Vec<Finding> = review(&doc).into_iter().filter(|f| f.rule.starts_with("cite") || f.rule.starts_with("ref")).collect();
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn a_quoted_title_in_a_citation_keeps_its_and_and_its_inside_comma() {
    let doc = Document::from_text(
        "Rest and Play\n# Findings\nPlay mattered as much as rest (\"Rest and Play,\" 2019).\n# References\nRest and play in the first year. (2019). Campus Life, 3(1), 4-5.",
    );
    let fs: Vec<Finding> = review(&doc).into_iter().filter(|f| f.rule.starts_with("cite") || f.rule.starts_with("ref")).collect();
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn a_citation_with_parentheses_inside_parentheses_keeps_its_first_author() {
    let doc = Document::from_text(
        "Rest and Play\n# Findings\nPlay mattered as much as rest. (Krane and Robin (2020)) Others agree.\n# References\nKrane, M., & Robin, J. (2020). Rest and play. Campus Life, 3(1), 4\u{2013}5.",
    );
    let fs: Vec<Finding> = review(&doc).into_iter().filter(|f| f.rule.starts_with("cite.m") || f.rule.starts_with("refs")).collect();
    assert!(fs.is_empty(), "{}", describe(&doc, &fs));
}

#[test]
fn a_title_page_straight_before_the_list_is_a_title_page() {
    // A list of sources with no annotations: nothing between the title page and the references but short lines.
    let text = "Sleep and Learning\nRin Okafor\nDepartment of Samples\nCMM 360, Sample Course\nDecember 2, 2026\n# References\nAdams, R. (2021). Sleep. Sample Press.";
    let title = |t: &str| review_as(&Document::from_text(t), &PaperType::default()).into_iter().filter(|f| f.rule == "paper.title-page").count();
    assert_eq!(title(text), 0);
    // Its text is not taken for a title page, however short.
    assert_eq!(title("Sleep and Learning\nSleep is good for every student who learns at school.\n# References\nAdams, R. (2021). Sleep. Sample Press."), 1);
}

#[test]
fn letters_with_a_stroke_sort_with_their_plain_letter() {
    let order = |names: [&str; 4]| {
        let list: String = names.iter().map(|n| format!("\n{n}, K. (2019). Rest. Sample Press.")).collect();
        review(&Document::from_text(&format!("Rest and Play\n# References{list}"))).into_iter().filter(|f| f.rule == "ref.order").count()
    };
    assert_eq!(order(["Krane", "\u{141}ukasik", "\u{d8}stby", "Tocar"]), 0);
    assert_eq!(order(["Krane", "Tocar", "Zhou", "\u{141}ukasik"]), 1);
}
