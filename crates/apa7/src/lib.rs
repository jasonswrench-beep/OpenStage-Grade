//! # apa7
//!
//! An APA 7 review engine for OpenStage Grade.
//!
//! The app extracts a student paper into [`Paragraph`]s, builds a [`Document`] and calls
//! [`review`]. The result is a list of [`Finding`]s: advisory notes the instructor can read
//! beside the rubric. Each finding names a stable rule id and, when one fits, the code of a
//! ready-made comment from the [`palette`] that the instructor can paste into feedback.
//!
//! What gets checked:
//!
//! * in-text citations against the reference list, in both directions;
//! * the form of citations (`&` versus "and", "et al.", commas, page numbers for quotes);
//! * reference entries (order, dates, DOIs, "Retrieved from", `&` before the last author);
//! * paper formatting, but only for the formatting fields the caller filled in, so plain
//!   text input gets text-level findings only;
//! * with [`review_as`], what a student paper or a professional paper has on its title page and in
//!   its page header, and its author note and abstract;
//! * a couple of prose habits (a sentence that starts with a numeral).
//!
//! Nothing here is final: the instructor decides. The engine prefers to stay quiet rather
//! than flag something that is probably fine.

use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

mod citations;
mod format;
mod paper;
mod prose;
mod references;
mod rules;
mod structure;
mod text;

pub use text::plain_lower;

/// Paragraph alignment, as set in the word processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    Left,
    Center,
    Right,
    Justify,
}

/// One paragraph of the student paper.
///
/// Only `text` is required. Every formatting field is optional: leave it `None` when the
/// source format does not say (plain text, Markdown) and the matching formatting checks are
/// skipped. Indents are in twips (1440 twips = 1 inch, so 0.5 inch = 720).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paragraph {
    /// The paragraph text, without the trailing paragraph mark.
    pub text: String,
    /// Word style name, such as "Heading 1", "Title" or "Normal". `None` for plain text.
    pub style: Option<String>,
    /// Heading level 1 to 5 when known (from the style or from Markdown `#` marks).
    pub heading_level: Option<u8>,
    /// Paragraph alignment.
    pub alignment: Option<Alignment>,
    /// First-line indent in twips. A negative value means a hanging indent.
    pub first_line_indent_twips: Option<i32>,
    /// Hanging indent in twips (positive number).
    pub hanging_indent_twips: Option<i32>,
    /// Left indent of the whole paragraph in twips (used to recognise block quotations).
    pub left_indent_twips: Option<i32>,
    /// Line spacing as a multiple: 1.0 is single, 2.0 is double.
    pub line_spacing: Option<f32>,
    /// Font family name, such as "Times New Roman".
    pub font: Option<String>,
    /// Font size in points.
    pub font_size_pt: Option<f32>,
    /// Whether the whole paragraph is bold.
    pub bold: Option<bool>,
    /// Whether the whole paragraph is italic.
    pub italic: Option<bool>,
    /// The italic stretches of the text, as character ranges (start, end). `None` when the source does not say (plain text,
    /// Markdown), and the checks that need italics are skipped.
    pub italic_spans: Option<Vec<(usize, usize)>>,
    /// Whether the paragraph starts a new page (a page break or a section break before it). `None` when the source has no
    /// pages (plain text, Markdown), and the checks that need it are skipped.
    pub new_page: Option<bool>,
    /// Whether the paragraph is a cell of a table. `None` when the source has no tables (plain text, Markdown).
    pub in_table: Option<bool>,
}

impl Paragraph {
    /// A paragraph with text only and no formatting information.
    pub fn new(text: impl Into<String>) -> Self {
        Paragraph {
            text: text.into(),
            ..Default::default()
        }
    }
}

/// A student paper as a list of paragraphs, in reading order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub paragraphs: Vec<Paragraph>,
    /// The page headers, one for each different header the paper uses. `None` when the source has no
    /// pages (plain text, Markdown), and the header checks are skipped.
    #[serde(default)]
    pub headers: Option<Vec<Header>>,
    /// The page margins of each section, in twips: top, right, bottom, left. `None` when the source has no pages.
    #[serde(default)]
    pub margins: Option<Vec<[i32; 4]>>,
    /// The footnotes and endnotes, in the order their numbers appear in the text. `None` when the source cannot hold
    /// notes (plain text, Markdown), and the note checks are skipped.
    #[serde(default)]
    pub notes: Option<Vec<Note>>,
}

/// A footnote or endnote and where its number stands in the text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The paragraph that holds the note number.
    pub paragraph: usize,
    /// Where the note number stands in that paragraph's text, in characters: the number follows the character before it.
    pub at: usize,
    /// An endnote rather than a footnote.
    pub endnote: bool,
    /// The note's own text, without its number.
    pub text: String,
    /// The italic stretches of the note's text, as character ranges (start, end).
    #[serde(default)]
    pub italic_spans: Vec<(usize, usize)>,
}

/// One page header.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    /// The header's words, without the automatic page number.
    pub text: String,
    /// Whether it holds an automatic page number.
    pub page_number: bool,
    /// Whether it is a separate header for the first page.
    pub first_page: bool,
}

/// Which kind of paper APA 7 should expect. The default is a student paper with nothing extra asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaperType {
    /// A professional paper (a manuscript for publication) rather than a student paper.
    pub professional: bool,
    /// The instructor asks for an abstract. Always expected of a professional paper.
    pub abstract_required: bool,
    /// The instructor asks for a running head. Always expected of a professional paper.
    pub running_head: bool,
}

impl Document {
    /// Builds a document from plain text or simple Markdown.
    ///
    /// Each non-blank line becomes one paragraph. A line that starts with one to six `#`
    /// marks followed by a space becomes a heading of that level (levels above 5 count as 5).
    /// No formatting fields are set, so only text-level checks will run.
    pub fn from_text(text: &str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let paragraphs = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|line| {
                let hashes = line.chars().take_while(|c| *c == '#').count();
                if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
                    Paragraph {
                        text: line[hashes..].trim().to_string(),
                        heading_level: Some(hashes.min(5) as u8),
                        ..Default::default()
                    }
                } else {
                    Paragraph::new(line)
                }
            })
            .collect();
        Document { paragraphs, headers: None, margins: None, notes: None }
    }
}

/// How serious a finding is.
///
/// * `Error`: very likely wrong under APA 7 (for example a citation with no reference).
/// * `Warning`: probably wrong, worth a look.
/// * `Note`: a softer point or a style preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Note,
}

/// One thing the engine noticed.
///
/// `start` and `end` are character offsets (Unicode scalar values, not bytes) into the
/// text of paragraph `paragraph`. Findings about the whole paper have `paragraph: None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// Stable rule id, such as `"cite.missing-reference"`. See [`rules`].
    pub rule: &'static str,
    pub severity: Severity,
    /// Index into [`Document::paragraphs`].
    pub paragraph: Option<usize>,
    /// Start of the flagged text, in characters.
    pub start: Option<usize>,
    /// End of the flagged text (exclusive), in characters.
    pub end: Option<usize>,
    /// Plain-language explanation for the instructor.
    pub message: String,
    /// Code of the matching palette comment, if any. Always a code that exists in [`palette`].
    pub palette_code: Option<&'static str>,
    /// Text that replaces `start..end` to correct the problem. Given only where the correction is certain (an ampersand, "et al.", the
    /// reference list label, a DOI link), so it can be offered as a tracked change for the student to accept or reject.
    pub fix: Option<String>,
}

/// Deserialises only known rule ids and palette codes, so `rule` and `palette_code` can
/// stay `&'static str`.
impl<'de> Deserialize<'de> for Finding {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let data = rules::FindingData::deserialize(d)?;
        Finding::try_from(data).map_err(serde::de::Error::custom)
    }
}

/// A ready-made APA comment the instructor can insert into feedback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaletteComment {
    /// Short lowercase code, typed after a slash in the app (for example `apa-etal`).
    pub code: String,
    /// Short title for menus.
    pub title: String,
    /// The comment itself, addressed to the student.
    pub text: String,
    /// Topic tags for filtering.
    pub tags: Vec<String>,
}

/// Description of one rule the engine can report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSummary {
    pub id: String,
    pub severity: Severity,
    pub palette_code: String,
    pub summary: String,
}

static PALETTE: LazyLock<Vec<PaletteComment>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../palette.json")).expect("palette.json must be valid")
});

/// The APA comment palette bundled with the crate (parsed from `palette.json`).
pub fn palette() -> Vec<PaletteComment> {
    PALETTE.clone()
}

/// Every rule the engine can report, with its severity and palette code.
pub fn rules() -> Vec<RuleSummary> {
    rules::RULES
        .iter()
        .map(|r| RuleSummary {
            id: r.id.to_string(),
            severity: r.severity,
            palette_code: r.palette_code.to_string(),
            summary: r.summary.to_string(),
        })
        .collect()
}

/// Reviews a paper and returns findings, ordered by paragraph and position.
///
/// Findings that concern the whole paper (`paragraph: None`) come first. Nothing that depends on the kind of
/// paper is checked; see [`review_as`].
pub fn review(doc: &Document) -> Vec<Finding> {
    run(doc, None)
}

/// Like [`review`], and also checks what a student or professional paper should have.
pub fn review_as(doc: &Document, paper: &PaperType) -> Vec<Finding> {
    run(doc, Some(paper))
}

fn run(doc: &Document, paper: Option<&PaperType>) -> Vec<Finding> {
    let st = structure::analyze(doc);
    let entries = references::parse(doc, &st);
    let mut out = Vec::new();
    references::check(doc, &st, &entries, &mut out);
    references::journal_comma(doc, &st, &mut out);
    citations::check(doc, &st, &entries, &mut out);
    format::check(doc, &st, &entries, &mut out);
    prose::check(doc, &st, &mut out);
    if let Some(want) = paper {
        paper::check(doc, &st, want, &mut out);
    }
    out.sort_by_key(|f| (f.paragraph.map_or(0, |p| p + 1), f.start.unwrap_or(0)));
    out
}
