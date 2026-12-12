// SPDX-License-Identifier: Apache-2.0
//! # chicago18
//!
//! A Chicago Manual of Style (18th edition) review engine for OpenStage Grade. The app extracts a student paper into the same
//! [`Document`] the APA 7 engine reads (with the paper's footnotes and endnotes), calls [`review`] with the assignment's citation
//! system, and shows the findings beside the rubric. Each finding names a stable rule id and the built-in Chicago comment (CHI-001
//! and on) that fits it; every one of those comments points the student to the section of the Chicago Manual that says why.
//!
//! What gets checked:
//!
//! * manuscript format (Word files): 1-inch margins, double spacing, first-line indents (not spaces, not a return in mid-sentence),
//!   one space between sentences, flush-left text, a readable size, automatic page numbers (2.9-2.20);
//! * notes: where the note number stands, one number to a place, none on the title, no "p.", "ibid." (which Chicago 18
//!   discourages), "op. cit.", short notes with a short title, and a full note given once (13.29-13.39, 14.50);
//! * the citation system: author-date citations in a notes paper, or source notes in an author-date paper (13.2, 13.128);
//! * author-date citations: no comma before the year, no "p.", "and" not "&", "et al.", and agreement with the reference list
//!   both ways (13.107-13.117);
//! * the bibliography or reference list: its label, hanging indents, order, entries written as notes, the year after the author,
//!   DOIs, URLs, en dashes in page ranges, and places of publication;
//! * quotations: a hundred words or more run into the text, a block in quotation marks, periods and commas outside the closing
//!   quotation mark, and a period before an author-date citation (6.9, 12.10, 13.120);
//! * numbers: a numeral opening a sentence, numerals under one hundred in prose, "1990's", "March 4th", "from 45-50" (9.2-9.62).
//!
//! The Chicago Manual has no rules of its own for student papers; its format rules are those for manuscripts (chapter 2), and the
//! messages say so. Findings are advisory, and the engine prefers to stay quiet when unsure. It makes no network calls and has no
//! I/O of its own.

pub mod detect;

pub use apa7::{Document, Severity};
pub use detect::System;
use detect::{Hit, Kind, Settings};
use serde::Serialize;

/// One thing the engine noticed. Offsets count characters (not bytes) in the text of paragraph `paragraph`; a finding about the
/// whole paper has no paragraph. Serialised like the other engines' findings, so the app shows them all the same way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub rule: &'static str,
    pub severity: Severity,
    pub paragraph: Option<usize>,
    pub start: Option<usize>,
    pub end: Option<usize>,
    /// Plain-language explanation for the instructor.
    pub message: String,
    /// The catalog ID of the built-in Chicago comment for the student, such as "CHI-009".
    pub palette_code: Option<&'static str>,
    /// Text that replaces `start..end` to correct the problem, given only where the correction is certain.
    pub fix: Option<String>,
}

/// One rule: its id, severity, the built-in comment that goes with it, and what it looks for.
pub struct Rule {
    pub id: &'static str,
    pub severity: Severity,
    pub comment: &'static str,
    pub summary: &'static str,
}

const fn rule(id: &'static str, severity: Severity, comment: &'static str, summary: &'static str) -> Rule {
    Rule { id, severity, comment, summary }
}

use Severity::{Error, Note, Warning};

pub const RULES: &[Rule] = &[
    rule("cms.format.margins", Warning, "CHI-093", "Page margins under 1 inch."),
    rule("cms.format.spacing", Warning, "CHI-093", "Text paragraphs that are not double-spaced."),
    rule("cms.format.font-size", Note, "CHI-093", "Body text smaller than 11 point (10 point in Arial)."),
    rule("cms.format.indent", Note, "CHI-101", "Paragraphs with no first-line indent."),
    rule("cms.format.space-indent", Note, "CHI-094", "A first-line indent typed with the space bar."),
    rule("cms.format.hard-return", Warning, "CHI-102", "A paragraph broken in mid-sentence with the Enter key."),
    rule("cms.format.two-spaces", Note, "CHI-103", "Two spaces after a sentence or colon."),
    rule("cms.format.justified", Note, "CHI-104", "Justified text rather than flush left."),
    rule("cms.format.page-number", Warning, "CHI-105", "No automatic page number in the header or footer."),
    rule("cms.notes.before-punct", Warning, "CHI-009", "A note number before punctuation or a closing quotation mark."),
    rule("cms.notes.after-dash", Warning, "CHI-009", "A note number after a dash."),
    rule("cms.notes.on-title", Note, "CHI-106", "A note number on the title."),
    rule("cms.notes.stacked", Warning, "CHI-013", "Two note numbers at the same place."),
    rule("cms.notes.page", Note, "CHI-107", "\"p.\" or \"pp.\" before a page number in a note."),
    rule("cms.notes.ibid", Note, "CHI-108", "\"Ibid.\", which Chicago 18 discourages in favor of a short note."),
    rule("cms.notes.ibid-form", Note, "CHI-108", "\"Ibid.\" not capitalized or without its period."),
    rule("cms.notes.ibid-several", Warning, "CHI-012", "\"Ibid.\" after a note that cites more than one source."),
    rule("cms.notes.op-cit", Warning, "CHI-109", "\"Op. cit.\" or \"loc. cit.\" in a note."),
    rule("cms.notes.short-title", Note, "CHI-011", "A short note whose title is more than four words."),
    rule("cms.notes.repeat-full", Note, "CHI-011", "A full note repeated for a source already cited."),
    rule("cms.notes.kinds-mixed", Note, "CHI-110", "Footnotes and endnotes in the same paper."),
    rule("cms.notes.no-entry", Note, "CHI-111", "A source cited in full in a note with no bibliography entry."),
    rule("cms.system.author-date", Warning, "CHI-001", "Author-date citations in a notes-and-bibliography paper."),
    rule("cms.system.notes", Warning, "CHI-029", "Source notes in an author-date paper."),
    rule("cms.list.missing", Error, "CHI-112", "Author-date citations but no reference list."),
    rule("cms.list.label", Note, "CHI-113", "The list is not labeled Bibliography (notes) or References (author-date)."),
    rule("cms.list.hanging", Warning, "CHI-114", "Entries without a hanging indent."),
    rule("cms.list.order", Warning, "CHI-015", "Entries out of alphabetical order."),
    rule("cms.list.order-years", Warning, "CHI-024", "An author's works out of date order in a reference list."),
    rule("cms.list.three-em", Note, "CHI-016", "A 3-em dash in place of a repeated name."),
    rule("cms.list.like-note", Warning, "CHI-014", "A bibliography entry written like a note."),
    rule("cms.list.date-order", Warning, "CHI-024", "A reference-list entry without the year right after the author."),
    rule("cms.list.journal-issue", Note, "CHI-115", "An issue written \"no. 4 (2024)\" in a reference list."),
    rule("cms.list.doi", Note, "CHI-004", "A DOI written as doi: rather than https://doi.org/."),
    rule("cms.list.url-protocol", Note, "CHI-116", "A web address without https://."),
    rule("cms.list.shortener", Note, "CHI-117", "A shortened link (bit.ly and the like)."),
    rule("cms.list.range-dash", Note, "CHI-118", "A hyphen rather than an en dash in a page range."),
    rule("cms.list.place", Note, "CHI-034", "A place of publication, which Chicago 18 no longer requires."),
    rule("cms.list.uncited-bib", Note, "CHI-119", "A bibliography entry that no note cites."),
    rule("cms.list.uncited-ref", Warning, "CHI-120", "A reference-list entry that no citation names."),
    rule("cms.cite.comma", Warning, "CHI-020", "A comma between the author and the year."),
    rule("cms.cite.page", Warning, "CHI-020", "\"p.\" or \"pp.\" in an author-date citation."),
    rule("cms.cite.page-comma", Warning, "CHI-020", "No comma between the year and the page."),
    rule("cms.cite.after-period", Warning, "CHI-123", "A citation placed after the period that ends its sentence."),
    rule("cms.cite.ampersand", Warning, "CHI-025", "\"&\" between authors."),
    rule("cms.cite.et-al", Warning, "CHI-025", "Three or more authors named instead of \"et al.\""),
    rule("cms.cite.no-entry", Error, "CHI-023", "A citation with no reference-list entry."),
    rule("cms.cite.year", Warning, "CHI-023", "A citation whose year does not match the entry."),
    rule("cms.quote.long", Note, "CHI-065", "A run-in quotation of a hundred words or more."),
    rule("cms.quote.block-marks", Warning, "CHI-065", "A block quotation in quotation marks."),
    rule("cms.quote.punct-outside", Warning, "CHI-083", "A period or comma outside the closing quotation mark."),
    rule("cms.quote.cite-period", Warning, "CHI-073", "A period or comma before the closing quotation mark and the author-date citation."),
    rule("cms.number.start", Note, "CHI-088", "A numeral at the start of a sentence."),
    rule("cms.number.spell-out", Note, "CHI-087", "A numeral for a number from one to one hundred in prose."),
    rule("cms.number.decade", Note, "CHI-121", "An apostrophe in a decade (1990's)."),
    rule("cms.number.ordinal-date", Note, "CHI-122", "An ordinal in a date (March 4th)."),
    rule("cms.number.from-dash", Note, "CHI-082", "\"from\" or \"between\" with a dash."),
];

/// The rules shown in the Citations panel: matching citations and notes with the list.
pub const CITATION_RULES: [&str; 6] = ["cms.cite.no-entry", "cms.cite.year", "cms.list.missing", "cms.list.uncited-bib", "cms.list.uncited-ref", "cms.notes.no-entry"];

fn find(rule: &'static str, h: &Hit, message: String) -> Finding {
    let r = RULES.iter().find(|r| r.id == rule).expect("every rule is listed");
    Finding {
        rule: r.id,
        severity: r.severity,
        paragraph: h.paragraph,
        start: h.span.map(|s| s.0),
        end: h.span.map(|s| s.1),
        message,
        palette_code: Some(r.comment),
        fix: h.fix.clone(),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The settings Chicago reads a paper with.
pub fn settings(system: System) -> Settings {
    Settings { system, font_min: 11.0, long_quote_words: Some(100), long_quote_chars: None, flush_after_heading: true }
}

/// Reviews a paper against the Chicago Manual of Style, 18th edition, in the given citation system.
pub fn review(doc: &Document, system: System) -> Vec<Finding> {
    detect::detect(doc, &settings(system)).iter().filter_map(|h| finding(h, system)).collect()
}

fn finding(h: &Hit, system: System) -> Option<Finding> {
    let notes = system == System::Notes;
    let first = if h.n > 1 { " This is the first." } else { "" };
    Some(match h.kind {
        Kind::Margins => find("cms.format.margins", h, format!("{} Chicago asks for margins of at least 1 inch on every side (section 2.12).", sentence(&h.what))),
        Kind::Spacing => find(
            "cms.format.spacing",
            h,
            format!("{} {} {}. Chicago double-spaces the text of a manuscript (section 2.10).{first}", plural(h.n, "paragraph", "paragraphs"), if h.n == 1 { "is" } else { "are" }, h.what),
        ),
        Kind::FontSmall => find("cms.format.font-size", h, format!("This text is in {}. Chicago asks for at least 11 point, or 10 point in Arial (section 2.9).", h.what)),
        Kind::Indent => find(
            "cms.format.indent",
            h,
            format!("{} {} not start with a first-line indent. Chicago indents the first line of each paragraph (section 2.15).{first}", plural(h.n, "paragraph", "paragraphs"), if h.n == 1 { "does" } else { "do" }),
        ),
        Kind::SpaceIndent => find("cms.format.space-indent", h, "This indent is typed with the space bar. Chicago sets indents with the indent setting or a tab, never spaces (section 2.15).".into()),
        Kind::HardReturn => find(
            "cms.format.hard-return",
            h,
            format!("A paragraph mark breaks this sentence: the next line carries on in lower case. {} like this. Chicago lets the word processor break lines (section 2.15).", plural(h.n, "line ends", "lines end")),
        ),
        Kind::TwoSpaces => find("cms.format.two-spaces", h, format!("Two spaces after a sentence or colon. Chicago uses one (section 2.11).{}", repeats(h.n))),
        Kind::Justified => find("cms.format.justified", h, "This text is justified. Chicago sets text flush left with a ragged right margin (section 2.13).".into()),
        Kind::NoPageNumber => find("cms.format.page-number", h, "The header and footer have no automatic page number. Chicago numbers the pages with the word processor's page numbering (section 2.20).".into()),
        Kind::NoteBeforePunct => find(
            "cms.notes.before-punct",
            h,
            format!("Note {} comes before the \"{}\" that follows it. A note number follows punctuation and a closing quotation mark (section 13.29).", h.what, h.more),
        ),
        Kind::NoteAfterDash => find("cms.notes.after-dash", h, format!("Note {} follows a dash. A note number goes before a dash (section 13.29).", h.what)),
        Kind::NoteOnTitle => find("cms.notes.on-title", h, format!("Note {} is on the title. A note that applies to the whole paper goes unnumbered, or its number moves to the first sentence (section 13.30).", h.what)),
        Kind::NotesStacked => find("cms.notes.stacked", h, format!("Note {} stands at the same place as the note before it. Use one note and separate the citations with semicolons (section 13.31).", h.what)),
        Kind::NotePage => find("cms.notes.page", h, format!("Note {} puts \"p.\" or \"pp.\" before the page number (\"{}\"). Chicago gives the page number alone (section 14.50).", h.what, h.more)),
        Kind::Ibid if notes => find("cms.notes.ibid", h, format!("Note {} uses \"ibid.\" Chicago 18 discourages it and recommends a short note instead: surname, short title, page (section 13.37).", h.what)),
        Kind::IbidForm if notes => find("cms.notes.ibid-form", h, format!("Note {} writes ibid. as \"{}\". When it is used, it is \"Ibid.\": capitalized, roman, with a period (section 13.37).", h.what, cut(&h.more, 20))),
        Kind::IbidAfterSeveral => find("cms.notes.ibid-several", h, format!("Note {} uses \"ibid.\" after a note that cites more than one source, so readers cannot tell which it means (section 13.37).", h.what)),
        Kind::OpCit => find("cms.notes.op-cit", h, format!("Note {} uses \"op. cit.\" or \"loc. cit.\" Chicago uses a short note instead (section 13.39).", h.what)),
        Kind::ShortTitleLong => find(
            "cms.notes.short-title",
            h,
            format!("Note {} is a short note but repeats the whole title, {}. A short title keeps four words or fewer (section 13.36).", h.what, quote(&h.more)),
        ),
        Kind::RepeatFull => find("cms.notes.repeat-full", h, format!("Note {} gives the full citation of {} again. After the first note, a short note does (section 13.32).", h.what, quote(&h.more))),
        Kind::NoteKindsMixed => find("cms.notes.kinds-mixed", h, "The paper has both footnotes and endnotes. Chicago uses one kind unless both are truly needed (section 2.26).".into()),
        Kind::NoteNoEntry if notes => find("cms.notes.no-entry", h, format!("Note {} cites a source the bibliography does not list: {}. Some sources, such as news items and websites, may be left out (section 13.66).", h.what, h.more)),
        Kind::AuthorDateInNotes => find(
            "cms.system.author-date",
            h,
            format!("The assignment uses notes and bibliography, but the text has {} in author-date form, such as ({}). Use one system (section 13.2).", plural(h.n, "citation", "citations"), h.what),
        ),
        Kind::NotesInAuthorDate => find(
            "cms.system.notes",
            h,
            format!("The assignment uses author-date citations, but {} {} a source in a note. Author-date papers cite sources in the text and keep notes for comments (section 13.128).", plural(h.n, "note", "notes"), if h.n == 1 { "cites" } else { "cite" }),
        ),
        Kind::ListMissing if !notes => find("cms.list.missing", h, "The paper has author-date citations but no reference list labeled References (section 13.102).".into()),
        Kind::ListLabel => {
            let (want, sec) = if notes { ("Bibliography", "13.68") } else { ("References", "13.111") };
            if !notes && h.what.eq_ignore_ascii_case("works cited") || notes && (h.what.eq_ignore_ascii_case("works cited") || h.what.eq_ignore_ascii_case("selected bibliography")) {
                return None;
            }
            find("cms.list.label", h, format!("The list is labeled \"{}\". In this citation system Chicago labels it \"{want}\" (section {sec}).", h.what))
        }
        Kind::Hanging => find("cms.list.hanging", h, format!("{} Chicago sets each entry with a hanging indent (section 2.28).", hanging(h))),
        Kind::Order => find("cms.list.order", h, format!("{} comes after {}, out of alphabetical order (section 13.69).", quote(&h.what), quote(&h.more))),
        Kind::ThreeEm => find("cms.list.three-em", h, "A 3-em dash stands for a repeated name. Chicago 18 recommends repeating the name (section 13.72).".into()),
        Kind::EntryLikeNote if notes => find("cms.list.like-note", h, format!("The entry for {} puts the publisher and year in parentheses, as a note does. A bibliography entry separates its parts with periods (section 13.22).", h.what)),
        Kind::EntryDateOrder if !notes => find("cms.list.date-order", h, format!("The entry for {} does not give the year right after the author. In a reference list the year follows the name (section 13.102).", h.what)),
        Kind::EntryJournalNo if !notes => find("cms.list.journal-issue", h, format!("\"{}\" gives the issue as in a bibliography. A reference list writes the issue in parentheses, as in 86 (4) (section 13.110).", h.what)),
        Kind::Doi => find("cms.list.doi", h, format!("\"{}\": Chicago writes a DOI as a web address beginning https://doi.org/ (section 13.7).", h.what)),
        Kind::UrlNoProtocol => find("cms.list.url-protocol", h, format!("\"{}\" leaves off the start of the web address. Chicago gives URLs in full, beginning with https:// (section 13.12).", h.what)),
        Kind::Shortener => find("cms.list.shortener", h, format!("\"{}\" is a shortened link. Chicago asks for the full URL (section 13.11).", h.what)),
        Kind::RangeHyphen => find(
            "cms.list.range-dash",
            h,
            format!(
                "The range {}{} uses a hyphen{}. Chicago joins inclusive numbers with an en dash (section 9.62).",
                h.what,
                if h.more.is_empty() { String::new() } else { format!(" in {}", h.more) },
                if h.n > 1 { format!(", one of {} ranges with a hyphen in the notes and the list", h.n) } else { String::new() }
            ),
        ),
        Kind::PlaceOfPub => find(
            "cms.list.place",
            h,
            format!("\"{}\" gives a place of publication{}{}. Chicago 18 no longer requires it for books published since 1900 (section 14.30).", h.what.trim_end(), if h.more.starts_with("note") { format!(" in {}", h.more) } else { String::new() }, places(h.n)),
        ),
        Kind::Uncited if notes => find("cms.list.uncited-bib", h, format!("No note cites {}. If it was consulted rather than cited, the list can be called a selected bibliography (section 13.68).", h.what)),
        Kind::Uncited => find("cms.list.uncited-ref", h, format!("No citation names {} ({}). Each reference-list entry matches a citation in the text (section 13.115).", h.what, h.more)),
        Kind::CiteComma => find("cms.cite.comma", h, format!("({}) has a comma between the author and the year. Chicago puts nothing between them, as in (Chen 2022, 18) (section 13.116).", h.what)),
        Kind::CitePage => find("cms.cite.page", h, format!("({}) puts \"p.\" before the page. Chicago gives the page alone after a comma (section 13.117).", h.what)),
        Kind::CitePageComma => find("cms.cite.page-comma", h, format!("({}) has no comma between the year and the page. Chicago puts one there, as in (Chen 2022, 18) (section 13.117).", h.what)),
        Kind::CiteAfterPeriod => find("cms.cite.after-period", h, format!("({}) comes after the period, so it seems to belong to the next sentence. Put it before the period (section 13.119).", h.what)),
        Kind::CiteAmp => find("cms.cite.ampersand", h, format!("({}) joins the authors with \"&\". Chicago uses \"and\" (section 13.107).", h.what)),
        Kind::CiteEtAl => find("cms.cite.et-al", h, format!("({}) names three or more authors. Chicago gives the first author and \"et al.\" (section 13.107).", h.what)),
        Kind::CiteNoEntry => find("cms.cite.no-entry", h, format!("The citation \"{}\" has no matching reference-list entry (section 13.115).", h.what)),
        Kind::CiteYear => find("cms.cite.year", h, format!("The citation \"{}\" does not match the year in the reference list ({}) (section 13.115).", h.what, h.more)),
        Kind::LongRunIn => find("cms.quote.long", h, format!("This quotation runs to {} words in the text. Chicago generally sets a quotation of a hundred words or more as a block (section 12.10).", h.n)),
        Kind::BlockMarks => find("cms.quote.block-marks", h, "This block quotation is in quotation marks. A block quotation takes none (section 12.31).".into()),
        Kind::PunctOutside => find("cms.quote.punct-outside", h, "A period or comma outside the closing quotation mark. Chicago puts them inside (section 6.9).".into()),
        Kind::QuoteCitePeriod if !notes => find(
            "cms.quote.cite-period",
            h,
            format!("The \"{}\" comes before the closing quotation mark and the citation. Close the quotation, give the citation, then the punctuation (section 13.120).", h.what),
        ),
        Kind::StartNumeral => find("cms.number.start", h, format!("This sentence begins with the numeral {}. Spell it out or reword the sentence (section 9.5).", h.what)),
        Kind::SpellOut => find("cms.number.spell-out", h, format!("\"{}\" in prose: Chicago spells out whole numbers from zero to one hundred in general writing (section 9.2).", h.what)),
        Kind::Decade => find("cms.number.decade", h, format!("\"{}\": a decade takes no apostrophe (section 9.35).", h.what)),
        Kind::Ordinal => find("cms.number.ordinal-date", h, format!("\"{}\": Chicago writes the day of a date as a plain number (section 9.33).", h.what)),
        Kind::FromDash => find("cms.number.from-dash", h, format!("\"{}\": after \"from\" or \"between\", use \"to\" or \"and\", not a dash (section 6.83).", h.what)),
        // Student-paper matters Chicago leaves to Turabian or the instructor, and checks of the other citation system.
        _ => return None,
    })
}

/// " The paper does this 37 times; this is the first.", when there are several.
pub fn repeats(n: usize) -> String {
    if n > 1 {
        format!(" The paper does this {n} times; this is the first.")
    } else {
        String::new()
    }
}

/// ", one of 6 places given in the notes and the list", when there are several.
pub fn places(n: usize) -> String {
    if n > 1 {
        format!(", one of {n} places given in the notes and the list")
    } else {
        String::new()
    }
}

/// "The entry for Dean has no hanging indent." or "3 entries have no hanging indent, starting with Dean."
pub fn hanging(h: &Hit) -> String {
    if h.n == 1 {
        format!("The entry for {} has no hanging indent.", h.what)
    } else {
        format!("{} entries have no hanging indent, starting with {}.", h.n, h.what)
    }
}

fn sentence(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => format!("{}{}.", f.to_uppercase(), c.as_str()),
        None => String::new(),
    }
}

fn quote(s: &str) -> String {
    format!("\u{201c}{}\u{201d}", cut(s, 80))
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}\u{2026}", s.chars().take(n).collect::<String>().trim_end())
    }
}

#[doc(hidden)]
pub mod tests_support;

#[cfg(test)]
mod tests;
