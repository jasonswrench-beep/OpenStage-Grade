// SPDX-License-Identifier: Apache-2.0
//! # turabian10
//!
//! A Turabian (A Manual for Writers of Research Papers, Theses, and Dissertations, 10th edition) review engine for OpenStage
//! Grade. The app extracts a student paper into the same [`Document`] the APA 7 engine reads (with the paper's footnotes and
//! endnotes), calls [`review`] with the assignment's citation system, and shows the findings beside the rubric. Each finding names
//! a stable rule id and the built-in Turabian comment (TUR-001 and on) that fits it; every one of those comments points the student
//! to the section of Turabian that says why.
//!
//! Turabian adapts the Chicago Manual for students, so the paper is read the way the Chicago engine reads it ([`chicago18::detect`]);
//! the rules, thresholds, wording and sections here are Turabian's own. Where the two differ, Turabian's rule applies: its paper
//! format (appendix A: title page, single-spaced block quotations and bibliography entries, page numbers), a block quotation from
//! five lines, 12-point type, a hyphen allowed in number ranges, and "ibid." allowed when it is written correctly.
//!
//! What gets checked:
//!
//! * paper format (Word files): margins, double spacing, single-spaced block quotations and list entries, indents, one space between
//!   sentences, flush-left text, type size, page numbers and an unnumbered title page, a centred title page (A.1-A.3);
//! * notes: where the note number stands, one number to a place, none on the title, no "p.", "ibid." written correctly and never
//!   after a note with several sources, no "op. cit.", short notes with a short title, a full note given once (16.3-16.4, 17.1.7);
//! * the citation system: author-date citations in a notes paper, or source notes in an author-date paper (15.4, 18.3.3);
//! * author-date citations: no comma before the year, no "p.", "and" not "&", "et al.", and agreement with the reference list
//!   both ways (18.1.2, 18.2);
//! * the bibliography or reference list: its presence, label and page, hanging indents, order, entries written as notes, the year
//!   after the author, issue numbers, DOIs, URLs, and places of publication;
//! * quotations: five lines or more run into the text, a block in quotation marks, periods and commas outside the closing quotation
//!   mark, and a period before an author-date citation (21.12.2.1, 25.2);
//! * numbers: a numeral opening a sentence, numerals under one hundred in prose, "1990's", "March 4th", "from 45-50" (23.1-23.3).
//!
//! Turabian says the instructor's guidelines come first, so format findings are suggestions. The engine makes no network calls and
//! has no I/O of its own.

pub use apa7::{Document, Severity};
pub use chicago18::detect::System;
use chicago18::detect::{self, Hit, Kind, Settings};
use serde::Serialize;

/// One thing the engine noticed, in the same shape as the other engines' findings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub rule: &'static str,
    pub severity: Severity,
    pub paragraph: Option<usize>,
    pub start: Option<usize>,
    pub end: Option<usize>,
    /// Plain-language explanation for the instructor.
    pub message: String,
    /// The catalog ID of the built-in Turabian comment for the student, such as "TUR-004".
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
    rule("tur.format.margins", Warning, "TUR-030", "Page margins under 1 inch."),
    rule("tur.format.spacing", Warning, "TUR-032", "Text paragraphs that are not double-spaced."),
    rule("tur.format.block-spacing", Note, "TUR-033", "A block quotation that is not single-spaced."),
    rule("tur.format.list-spacing", Note, "TUR-034", "Bibliography or reference-list entries that are not single-spaced."),
    rule("tur.format.indent", Note, "TUR-035", "Paragraphs with no first-line indent."),
    rule("tur.format.space-indent", Note, "TUR-035", "A first-line indent typed with the space bar."),
    rule("tur.format.two-spaces", Note, "TUR-036", "Two spaces after a sentence."),
    rule("tur.format.justified", Note, "TUR-037", "Justified text rather than flush left."),
    rule("tur.format.font-size", Note, "TUR-038", "Body text smaller than 12 point (10 point in Arial)."),
    rule("tur.format.page-number", Warning, "TUR-030", "No automatic page number in the header or footer."),
    rule("tur.format.title-page-number", Note, "TUR-030", "A page number on the title page."),
    rule("tur.title.center", Note, "TUR-039", "A title-page line that is not centered."),
    rule("tur.notes.before-punct", Warning, "TUR-004", "A note number before punctuation or a closing quotation mark."),
    rule("tur.notes.after-dash", Warning, "TUR-004", "A note number after a dash."),
    rule("tur.notes.on-title", Note, "TUR-040", "A note number on the title."),
    rule("tur.notes.stacked", Warning, "TUR-041", "Two note numbers at the same place."),
    rule("tur.notes.page", Note, "TUR-042", "\"p.\" or \"pp.\" before a page number in a note."),
    rule("tur.notes.ibid-form", Note, "TUR-043", "\"Ibid.\" not capitalized or without its period."),
    rule("tur.notes.ibid-several", Warning, "TUR-043", "\"Ibid.\" after a note that cites more than one source."),
    rule("tur.notes.op-cit", Warning, "TUR-043", "\"Op. cit.\" or \"loc. cit.\" in a note."),
    rule("tur.notes.short-title", Note, "TUR-006", "A short note whose title is more than four words."),
    rule("tur.notes.repeat-full", Note, "TUR-006", "A full note repeated for a source already cited."),
    rule("tur.notes.no-entry", Note, "TUR-044", "A source cited in full in a note with no bibliography entry."),
    rule("tur.system.author-date", Warning, "TUR-001", "Author-date citations in a notes-and-bibliography paper."),
    rule("tur.system.notes", Warning, "TUR-045", "Source notes in an author-date paper."),
    rule("tur.list.missing-bib", Note, "TUR-046", "Notes but no bibliography."),
    rule("tur.list.missing-ref", Error, "TUR-047", "Author-date citations but no reference list."),
    rule("tur.list.label", Warning, "TUR-048", "The list is not labeled Bibliography (notes) or References (author-date)."),
    rule("tur.list.new-page", Note, "TUR-048", "The list does not start on a new page."),
    rule("tur.list.center", Note, "TUR-048", "The list's label is not centered."),
    rule("tur.list.hanging", Warning, "TUR-049", "Entries without a hanging indent."),
    rule("tur.list.order", Warning, "TUR-008", "Bibliography entries out of alphabetical order."),
    rule("tur.list.order-ref", Warning, "TUR-050", "Reference-list entries out of order."),
    rule("tur.list.three-em", Note, "TUR-051", "A 3-em dash in place of a repeated name."),
    rule("tur.list.like-note", Warning, "TUR-007", "A bibliography entry written like a note."),
    rule("tur.list.date-order", Warning, "TUR-018", "A reference-list entry without the year right after the author."),
    rule("tur.list.journal-issue", Note, "TUR-052", "An issue written \"no. 4 (2024)\" in a reference list."),
    rule("tur.list.doi", Note, "TUR-053", "A DOI written as doi: rather than https://doi.org/."),
    rule("tur.list.url-protocol", Note, "TUR-053", "A web address without https://."),
    rule("tur.list.place", Note, "TUR-054", "A place of publication, which Turabian no longer requires."),
    rule("tur.list.uncited-bib", Note, "TUR-055", "A bibliography entry that no note cites."),
    rule("tur.list.uncited-ref", Warning, "TUR-017", "A reference-list entry that no citation names."),
    rule("tur.cite.comma", Warning, "TUR-014", "A comma between the author and the year."),
    rule("tur.cite.page", Warning, "TUR-014", "\"p.\" or \"pp.\" in an author-date citation."),
    rule("tur.cite.page-comma", Warning, "TUR-014", "No comma between the year and the page."),
    rule("tur.cite.after-period", Warning, "TUR-063", "A citation placed after the period that ends its sentence."),
    rule("tur.cite.ampersand", Warning, "TUR-056", "\"&\" between authors."),
    rule("tur.cite.et-al", Warning, "TUR-056", "Three or more authors named instead of \"et al.\""),
    rule("tur.cite.no-entry", Error, "TUR-016", "A citation with no reference-list entry."),
    rule("tur.cite.year", Warning, "TUR-016", "A citation whose year does not match the entry."),
    rule("tur.quote.long", Warning, "TUR-024", "A run-in quotation of five lines or more."),
    rule("tur.quote.block-marks", Warning, "TUR-024", "A block quotation in quotation marks."),
    rule("tur.quote.punct-outside", Warning, "TUR-057", "A period or comma outside the closing quotation mark."),
    rule("tur.quote.cite-period", Warning, "TUR-058", "A period or comma before the closing quotation mark and the author-date citation."),
    rule("tur.number.start", Note, "TUR-059", "A numeral at the start of a sentence."),
    rule("tur.number.spell-out", Note, "TUR-028", "A numeral for a number from one to one hundred in prose."),
    rule("tur.number.decade", Note, "TUR-060", "An apostrophe in a decade (1990's)."),
    rule("tur.number.ordinal-date", Note, "TUR-061", "An ordinal in a date (March 4th)."),
    rule("tur.number.from-dash", Note, "TUR-062", "\"from\" or \"between\" with a dash."),
];

/// The rules shown in the Citations panel: matching citations and notes with the list.
pub const CITATION_RULES: [&str; 7] =
    ["tur.cite.no-entry", "tur.cite.year", "tur.list.missing-bib", "tur.list.missing-ref", "tur.list.uncited-bib", "tur.list.uncited-ref", "tur.notes.no-entry"];

/// Five full lines of 12-point text on a 6.5-inch line (about 86 characters to a line), so that only a clear case is flagged.
const FIVE_LINES: usize = 430;

/// The settings Turabian reads a paper with.
pub fn settings(system: System) -> Settings {
    Settings { system, font_min: 12.0, long_quote_words: None, long_quote_chars: Some(FIVE_LINES), flush_after_heading: false }
}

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

/// Reviews a student paper against Turabian, 10th edition, in the given citation system.
pub fn review(doc: &Document, system: System) -> Vec<Finding> {
    detect::detect(doc, &settings(system)).iter().filter_map(|h| finding(h, system)).collect()
}

fn finding(h: &Hit, system: System) -> Option<Finding> {
    let notes = system == System::Notes;
    let first = if h.n > 1 { " This is the first." } else { "" };
    Some(match h.kind {
        Kind::Margins => find("tur.format.margins", h, format!("{} Turabian asks for margins of at least 1 inch on every side (section A.2.1).", sentence(&h.what))),
        Kind::Spacing => find(
            "tur.format.spacing",
            h,
            format!("{} {} {}. Turabian double-spaces the text (section A.2.3).{first}", plural(h.n, "paragraph", "paragraphs"), if h.n == 1 { "is" } else { "are" }, h.what),
        ),
        Kind::BlockSpacing => find("tur.format.block-spacing", h, "This block quotation is not single-spaced. Turabian single-spaces block quotations (sections A.2.3 and 25.2.2.1).".into()),
        Kind::ListSpacing => find(
            "tur.format.list-spacing",
            h,
            format!("{} {} not single-spaced. Turabian single-spaces each entry and leaves a blank line between entries (section A.2.3).{first}", plural(h.n, "entry", "entries"), if h.n == 1 { "is" } else { "are" }),
        ),
        Kind::FontSmall => find("tur.format.font-size", h, format!("This text is in {}. Turabian asks for at least 12 point Times New Roman, or 10 point Arial (section A.2.2).", h.what)),
        Kind::Indent => find(
            "tur.format.indent",
            h,
            format!("{} {} not start with a first-line indent. Turabian indents the first line of each paragraph half an inch (section A.2.3).{first}", plural(h.n, "paragraph", "paragraphs"), if h.n == 1 { "does" } else { "do" }),
        ),
        Kind::SpaceIndent => find("tur.format.space-indent", h, "This indent is typed with the space bar. Set a half-inch first-line indent instead (section A.2.3).".into()),
        Kind::TwoSpaces => find("tur.format.two-spaces", h, format!("Two spaces after a sentence. Turabian uses one (section A.2.3).{}", chicago18::repeats(h.n))),
        Kind::Justified => find("tur.format.justified", h, "This text is justified. Turabian sets text flush left with a ragged right margin (section A.1.1.2).".into()),
        Kind::NoPageNumber => find("tur.format.page-number", h, "The header and footer have no automatic page number. Turabian numbers the pages, centered or flush right, in the header or footer (section A.2.4).".into()),
        Kind::TitlePageNumbered => find("tur.format.title-page-number", h, "The title page shows a page number. Turabian does not number a class paper's title page (section A.2.4.1).".into()),
        Kind::TitleCenter => find("tur.title.center", h, "This title-page line is not centered. Turabian centers every line of the title page (section A.2.5).".into()),
        Kind::NoteBeforePunct => find(
            "tur.notes.before-punct",
            h,
            format!("Note {} comes before the \"{}\" that follows it. A note number follows punctuation and a closing quotation mark (section 16.3.2).", h.what, h.more),
        ),
        Kind::NoteAfterDash => find("tur.notes.after-dash", h, format!("Note {} follows a dash. A note number goes before a dash (section 16.3.2).", h.what)),
        Kind::NoteOnTitle => find("tur.notes.on-title", h, format!("Note {} is on the title. A note for the whole paper goes unnumbered, or its number follows the first sentence (section 16.3.2).", h.what)),
        Kind::NotesStacked => find("tur.notes.stacked", h, format!("Note {} stands at the same place as the note before it. Use one number and put all the citations in a single note (section 16.3.2).", h.what)),
        Kind::NotePage => find("tur.notes.page", h, format!("Note {} puts \"p.\" or \"pp.\" before the page number (\"{}\"). Turabian gives the page number alone (section 17.1.7.1).", h.what, h.more)),
        Kind::IbidForm if notes => find("tur.notes.ibid-form", h, format!("Note {} writes ibid. as \"{}\". It is \"Ibid.\": capitalized, not italic, with a period (section 16.4.2).", h.what, cut(&h.more, 20))),
        Kind::IbidAfterSeveral => find("tur.notes.ibid-several", h, format!("Note {} uses \"ibid.\" after a note that cites more than one source. Use a short note instead (section 16.4.2).", h.what)),
        Kind::OpCit => find("tur.notes.op-cit", h, format!("Note {} uses \"op. cit.\" or \"loc. cit.\" Turabian uses a short note instead (section 16.4.2).", h.what)),
        Kind::ShortTitleLong => find(
            "tur.notes.short-title",
            h,
            format!("Note {} is a short note but repeats the whole title, {}. A short title keeps four words or fewer (section 16.4.1).", h.what, quote(&h.more)),
        ),
        Kind::RepeatFull => find("tur.notes.repeat-full", h, format!("Note {} gives the full citation of {} again. Later notes use the short form (section 16.4).", h.what, quote(&h.more))),
        Kind::NoteNoEntry if notes => find(
            "tur.notes.no-entry",
            h,
            format!("Note {} cites a source the bibliography does not list: {}. Some sources, such as news items, websites and scripture, may be left out (section 16.2.3).", h.what, h.more),
        ),
        Kind::AuthorDateInNotes => find(
            "tur.system.author-date",
            h,
            format!("The assignment uses notes and bibliography, but the text has {} in author-date form, such as ({}). Use one system (section 15.4).", plural(h.n, "citation", "citations"), h.what),
        ),
        Kind::NotesInAuthorDate => find(
            "tur.system.notes",
            h,
            format!("The assignment uses author-date citations, but {} {} a source in a note. Sources go in parenthetical citations; notes are for comments (section 18.3.3).", plural(h.n, "note", "notes"), if h.n == 1 { "cites" } else { "cite" }),
        ),
        Kind::ListMissing if notes => find("tur.list.missing-bib", h, "The paper has notes but no bibliography. Turabian includes both unless there are only a few sources or the instructor says otherwise (section 16.2).".into()),
        Kind::ListMissing => find("tur.list.missing-ref", h, "The paper has author-date citations but no reference list labeled References. Author-date papers require one (section 18.2).".into()),
        Kind::ListLabel => {
            let want = if notes { "Bibliography" } else { "References" };
            find("tur.list.label", h, format!("The list is labeled \"{}\". In this citation system Turabian labels it \"{want}\" (section A.3.3.5).", h.what))
        }
        Kind::ListNewPage => find("tur.list.new-page", h, "The list's label is not at the top of a new page (section A.3.3.5).".into()),
        Kind::ListCenter => find("tur.list.center", h, "The list's label is not centered (section A.2.5).".into()),
        Kind::Hanging => find("tur.list.hanging", h, format!("{} Turabian sets each entry with a half-inch hanging indent (section A.3.3.5).", chicago18::hanging(h))),
        Kind::Order if notes => find("tur.list.order", h, format!("{} comes after {}, out of alphabetical order (section 16.2.2.1).", quote(&h.what), quote(&h.more))),
        Kind::Order => find("tur.list.order-ref", h, format!("{} comes after {}. Entries go alphabetically, and one author's works by year (section 18.2.1.1).", quote(&h.what), quote(&h.more))),
        Kind::ThreeEm => find("tur.list.three-em", h, format!("A 3-em dash stands for a repeated name. Turabian now repeats the name in each entry (section {}).", if notes { "16.2.2.2" } else { "18.2.1.2" })),
        Kind::EntryLikeNote if notes => find("tur.list.like-note", h, format!("The entry for {} puts the publisher and year in parentheses, as a note does. A bibliography entry separates its parts with periods (section 16.1.2).", h.what)),
        Kind::EntryDateOrder if !notes => find("tur.list.date-order", h, format!("The entry for {} does not give the year right after the author. In a reference list the year follows the name (section 18.1.1).", h.what)),
        Kind::EntryJournalNo if !notes => find("tur.list.journal-issue", h, format!("\"{}\" gives the issue as in a bibliography. A reference list writes the issue in parentheses, as in 86 (4) (section 19.2.5).", h.what)),
        Kind::Doi => find("tur.list.doi", h, format!("\"{}\": Turabian writes a DOI as a web address beginning https://doi.org/ (section 15.5.1.3).", h.what)),
        Kind::UrlNoProtocol => find("tur.list.url-protocol", h, format!("\"{}\" leaves off the start of the web address. Turabian gives URLs in full, beginning with https:// (section 15.5.1.3).", h.what)),
        Kind::PlaceOfPub => find(
            "tur.list.place",
            h,
            format!("\"{}\" gives a place of publication{}{}. Turabian no longer requires it for books published since 1900 (section 17.1.6.1).", h.what.trim_end(), if h.more.starts_with("note") { format!(" in {}", h.more) } else { String::new() }, chicago18::places(h.n)),
        ),
        Kind::Uncited if notes => find("tur.list.uncited-bib", h, format!("No note cites {}. A bibliography may list works consulted, but check that one was meant (section 16.2.1).", h.what)),
        Kind::Uncited => find("tur.list.uncited-ref", h, format!("No citation names {} ({}). Check whether the list should include works not cited (section 18.2).", h.what, h.more)),
        Kind::CiteComma => find("tur.cite.comma", h, format!("({}) has a comma between the author and the year. Turabian writes (Nolan 2024, 37) (section 18.1.2).", h.what)),
        Kind::CitePage => find("tur.cite.page", h, format!("({}) puts \"p.\" before the page. Turabian gives the page alone after a comma (section 18.1.2).", h.what)),
        Kind::CitePageComma => find("tur.cite.page-comma", h, format!("({}) has no comma between the year and the page. Turabian puts one there, as in (Nolan 2024, 37) (section 18.1.2).", h.what)),
        Kind::CiteAfterPeriod => find("tur.cite.after-period", h, format!("({}) comes after the period, so it seems to belong to the next sentence. Put it before the period (section 18.3.1).", h.what)),
        Kind::CiteAmp => find("tur.cite.ampersand", h, format!("({}) joins the authors with \"&\". Turabian uses \"and\" (section 19.1.1 and figure 18.1).", h.what)),
        Kind::CiteEtAl => find("tur.cite.et-al", h, format!("({}) names three or more authors. Turabian gives the first author and \"et al.\" (section 19.1.1 and figure 18.1).", h.what)),
        Kind::CiteNoEntry => find("tur.cite.no-entry", h, format!("The citation \"{}\" has no matching reference-list entry (section 18.2).", h.what)),
        Kind::CiteYear => find("tur.cite.year", h, format!("The citation \"{}\" does not match the year in the reference list ({}) (section 18.2).", h.what, h.more)),
        Kind::LongRunIn => find("tur.quote.long", h, format!("This quotation runs to {} words, about five lines or more. Turabian sets it as a single-spaced block (section 25.2.2.1).", h.n)),
        Kind::BlockMarks => find("tur.quote.block-marks", h, "This block quotation is in quotation marks. A block quotation takes none (section 25.2.2.1).".into()),
        Kind::PunctOutside => find("tur.quote.punct-outside", h, "A period or comma outside the closing quotation mark. Turabian puts them inside (section 21.12.2.1).".into()),
        Kind::QuoteCitePeriod if !notes => find(
            "tur.quote.cite-period",
            h,
            format!("The \"{}\" comes before the closing quotation mark and the citation. Close the quotation, give the citation, then the punctuation (section 25.2.1.1).", h.what),
        ),
        Kind::StartNumeral => find("tur.number.start", h, format!("This sentence begins with the numeral {}. Spell it out or reword the sentence (section 23.1.2.1).", h.what)),
        Kind::SpellOut => find("tur.number.spell-out", h, format!("\"{}\" in prose: Turabian spells out whole numbers from one to one hundred in the humanities and social sciences (section 23.1.1).", h.what)),
        Kind::Decade => find("tur.number.decade", h, format!("\"{}\": a decade takes no apostrophe (section 23.3.2).", h.what)),
        Kind::Ordinal => find("tur.number.ordinal-date", h, format!("\"{}\": Turabian writes the day of a date as a plain number (section 23.3.1).", h.what)),
        Kind::FromDash => find("tur.number.from-dash", h, format!("\"{}\": after \"from\" or \"between\", use \"to\" or \"and\", not a dash (section 23.2.4).", h.what)),
        // Chicago's manuscript rules that Turabian does not share (tab indents, a hyphen in ranges), ibid. itself, and checks of
        // the other citation system.
        _ => return None,
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use chicago18::tests_support::*;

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
    fn clean_papers_are_quiet() {
        let doc = notes_paper();
        let fs = review(&doc, System::Notes);
        assert!(fs.is_empty(), "{}", describe(&doc, &fs));
        let doc = author_date_paper();
        let fs = review(&doc, System::AuthorDate);
        assert!(fs.is_empty(), "{}", describe(&doc, &fs));
    }

    #[test]
    fn turabian_differs_from_chicago_where_it_says_so() {
        // A hyphen in a page range and a correct "Ibid." are fine in Turabian; Chicago asks for an en dash and discourages ibid.
        let mut doc = notes_paper();
        doc.paragraphs[6].text = doc.paragraphs[6].text.replace('\u{2013}', "-");
        doc.paragraphs[3].text = format!("\t{}", doc.paragraphs[3].text);
        doc.paragraphs[3].first_line_indent_twips = Some(0);
        doc.paragraphs[3].text.push_str(" It still holds.");
        let mut ns = doc.notes.clone().unwrap();
        ns[1] = note(&doc, 3, "agreed with that view.", &ns[1].text.clone(), "");
        ns.push(note(&doc, 3, "still holds.", "Ibid., 46.", ""));
        doc.notes = Some(ns);
        let fs = review(&doc, System::Notes);
        assert!(fs.is_empty(), "{}", describe(&doc, &fs));
        let chicago = chicago18::review(&doc, System::Notes);
        for want in ["cms.notes.ibid", "cms.list.range-dash"] {
            assert!(chicago.iter().any(|f| f.rule == want), "{want}");
        }
        // Single-spaced block quotations and entries; a double-spaced block, a numbered title page.
        let mut doc = notes_paper();
        let long = "word ".repeat(70);
        doc.paragraphs.insert(4, apa7::Paragraph { left_indent_twips: Some(720), first_line_indent_twips: Some(0), ..w(&long) });
        doc.paragraphs[7].line_spacing = Some(2.0);
        doc.headers = Some(vec![apa7::Header { text: String::new(), page_number: true, first_page: false }]);
        let fs = review(&doc, System::Notes);
        let r = rules(&fs);
        for want in ["tur.format.block-spacing", "tur.format.list-spacing", "tur.format.title-page-number"] {
            assert!(r.contains(&want), "{want} missing:\n{}", describe(&doc, &fs));
        }
        // Five lines run into the text is a block quotation in Turabian, a hundred words in Chicago.
        let mut doc = notes_paper();
        doc.paragraphs[3].text = format!("{} \u{201c}{}\u{201d} she wrote.", doc.paragraphs[3].text, "considerable ".repeat(36));
        assert!(rules(&review(&doc, System::Notes)).contains(&"tur.quote.long"));
        assert!(!chicago18::review(&doc, System::Notes).iter().any(|f| f.rule == "cms.quote.long"));
    }

    #[test]
    fn author_date_slips_are_found() {
        let mut doc = author_date_paper();
        doc.paragraphs[3].text = format!(
            "{} One study called sleep \u{201c}the quiet teacher.\u{201d} (Vega, 2019, p. 44). Others disagreed (Abel & Moss 2018; Zhou 2021).",
            "Researchers have long argued that rest matters as much as study for students who want to learn well over a term."
        );
        doc.paragraphs.push(entry("Hart, Joan. Lost Hours. Norton, 2015."));
        let fs = review(&doc, System::AuthorDate);
        let r = rules(&fs);
        for want in ["tur.quote.cite-period", "tur.cite.comma", "tur.cite.page", "tur.cite.ampersand", "tur.cite.no-entry", "tur.cite.year", "tur.list.uncited-ref", "tur.list.date-order"] {
            assert!(r.contains(&want), "{want} missing:\n{}", describe(&doc, &fs));
        }
        assert!(fs.iter().all(|f| f.message.contains("(section ")), "{}", describe(&doc, &fs));
    }

    #[test]
    fn every_rule_names_a_turabian_comment() {
        for r in RULES {
            assert!(r.comment.starts_with("TUR-"), "{}", r.id);
        }
        let ids: std::collections::HashSet<&str> = RULES.iter().map(|r| r.id).collect();
        assert_eq!(ids.len(), RULES.len());
        for c in CITATION_RULES {
            assert!(ids.contains(c), "{c}");
        }
    }
}
