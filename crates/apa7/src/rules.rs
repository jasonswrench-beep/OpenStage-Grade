//! The rule table: every rule id, its severity and its palette comment.

use crate::text::char_idx;
use crate::{Finding, Severity};
use serde::Deserialize;

pub(crate) struct RuleInfo {
    pub id: &'static str,
    pub severity: Severity,
    pub palette_code: &'static str,
    pub summary: &'static str,
}

const fn r(
    id: &'static str,
    severity: Severity,
    palette_code: &'static str,
    summary: &'static str,
) -> RuleInfo {
    RuleInfo {
        id,
        severity,
        palette_code,
        summary,
    }
}

use Severity::{Error, Note, Warning};

pub(crate) const RULES: &[RuleInfo] = &[
    // Citations against the reference list.
    r(
        "cite.missing-reference",
        Error,
        "apa-missing-ref",
        "In-text citation with no matching reference entry.",
    ),
    r(
        "cite.reference-mismatch",
        Warning,
        "apa-cite-mismatch",
        "Author found in the reference list, but the year or year letter differs.",
    ),
    r(
        "refs.uncited",
        Error,
        "apa-uncited-ref",
        "Reference entry that is never cited in the text.",
    ),
    r(
        "refs.missing-list",
        Error,
        "apa-no-ref-list",
        "The paper cites sources but has no reference list.",
    ),
    r(
        "refs.label",
        Warning,
        "apa-ref-label",
        "Reference list label is not \"References\".",
    ),
    // Citation form.
    r(
        "cite.narrative-ampersand",
        Warning,
        "apa-narrative-and",
        "\"&\" used in a narrative citation instead of \"and\".",
    ),
    r(
        "cite.parenthetical-and",
        Warning,
        "apa-paren-amp",
        "\"and\" used inside a parenthetical citation instead of \"&\".",
    ),
    r(
        "cite.et-al-format",
        Warning,
        "apa-etal-format",
        "\"et al.\" written incorrectly (missing period, extra period or spacing).",
    ),
    r(
        "cite.et-al-needed",
        Warning,
        "apa-etal",
        "Three or more authors listed in a citation instead of \"et al.\".",
    ),
    r(
        "cite.missing-comma",
        Warning,
        "apa-cite-comma",
        "No comma between author and year in a parenthetical citation.",
    ),
    r(
        "cite.quote-locator",
        Warning,
        "apa-quote-page",
        "Direct quotation cited without a page or paragraph number.",
    ),
    r(
        "cite.long-quote",
        Warning,
        "apa-block-quote",
        "Quotation of more than 40 words run into the text instead of a block quotation.",
    ),
    // Reference entries.
    r(
        "ref.order",
        Warning,
        "apa-ref-order",
        "Reference entries not in alphabetical order by first author.",
    ),
    r(
        "ref.missing-year",
        Error,
        "apa-ref-date",
        "Reference entry with no date in parentheses after the authors.",
    ),
    r(
        "ref.retrieved-from",
        Note,
        "apa-retrieved",
        "\"Retrieved from\" before a URL for a source that does not change.",
    ),
    r(
        "ref.doi-format",
        Warning,
        "apa-doi",
        "DOI not written as https://doi.org/...",
    ),
    r(
        "ref.hanging-indent",
        Warning,
        "apa-hanging-indent",
        "Reference entries without a 0.5 inch hanging indent.",
    ),
    r(
        "ref.ampersand",
        Warning,
        "apa-ref-amp",
        "Missing \"&\" before the last author in a reference entry.",
    ),
    r(
        "ref.et-al",
        Note,
        "apa-ref-authors",
        "\"et al.\" used in a reference entry (APA 7 lists up to 20 authors).",
    ),
    r(
        "ref.same-author-year",
        Warning,
        "apa-same-year",
        "Same author and year twice without a, b letters.",
    ),
    r(
        "ref.personal-communication",
        Warning,
        "apa-personal-comm",
        "Personal communication listed in the reference list.",
    ),
    // Paper formatting.
    r(
        "format.line-spacing",
        Warning,
        "apa-double-space",
        "Text not double spaced.",
    ),
    r(
        "format.font",
        Note,
        "apa-font",
        "Font or size not one of the APA 7 suggestions.",
    ),
    r(
        "format.first-line-indent",
        Warning,
        "apa-indent",
        "Body paragraphs without a 0.5 inch first-line indent.",
    ),
    r(
        "format.heading-l1",
        Warning,
        "apa-heading-l1",
        "Level 1 heading not centered and bold.",
    ),
    r(
        "format.heading-level",
        Warning,
        "apa-headings",
        "Level 2 or 3 heading not formatted as APA 7 describes.",
    ),
    r(
        "format.references-label",
        Warning,
        "apa-ref-label",
        "\"References\" label not centered and bold.",
    ),
    r(
        "format.references-page",
        Warning,
        "apa-ref-newpage",
        "Reference list does not start on a new page.",
    ),
    r(
        "format.margins",
        Warning,
        "apa-margins",
        "Page margins that are not 1 inch.",
    ),
    r(
        "format.title",
        Warning,
        "apa-title",
        "Paper title not centered and bold.",
    ),
    r(
        "format.justified",
        Warning,
        "apa-left-align",
        "Justified text instead of left-aligned, ragged right.",
    ),
    r(
        "paper.title-missing",
        Warning,
        "apa-title",
        "No title found at the start of the paper.",
    ),
    r(
        "heading.skipped-level",
        Note,
        "apa-headings",
        "Heading level skipped (for example Level 1 straight to Level 3).",
    ),
    // The kind of paper: student or professional.
    r(
        "paper.title-page",
        Warning,
        "apa-title-page",
        "Title page missing, or without what a student or professional paper needs.",
    ),
    r(
        "paper.author-note",
        Note,
        "apa-author-note",
        "Author note missing from a professional paper, or present in a student paper.",
    ),
    r(
        "paper.abstract-missing",
        Warning,
        "apa-abstract",
        "No abstract in a professional paper, or where the assignment asks for one.",
    ),
    r(
        "header.page-number",
        Warning,
        "apa-page-numbers",
        "No automatic page number in the page header.",
    ),
    r(
        "header.running-head",
        Warning,
        "apa-running-head",
        "Running head missing where one is needed, not on every page, or labelled.",
    ),
    r(
        "header.running-head-student",
        Note,
        "apa-running-head-student",
        "Running head on a student paper that does not need one.",
    ),
    r(
        "header.running-head-form",
        Warning,
        "apa-running-head-form",
        "Running head not in capitals, or longer than 50 characters.",
    ),
    // Prose.
    r(
        "ref.journal-comma-italic",
        Warning,
        "apa-journal-comma",
        "Italic comma between the journal title and the volume number (Word files only).",
    ),
    r(
        "prose.range-dash",
        Warning,
        "apa-range-dash",
        "Hyphen between the numbers of a range, where an en dash belongs.",
    ),
    r(
        "prose.numeral-start",
        Note,
        "apa-numeral-start",
        "Sentence starts with a numeral.",
    ),
];

pub(crate) fn info(id: &str) -> &'static RuleInfo {
    RULES
        .iter()
        .find(|r| r.id == id)
        .unwrap_or_else(|| panic!("unknown rule id {id}"))
}

/// Builds a finding. `span` is a byte range within `text`; it is converted to char offsets.
pub(crate) fn make(
    rule: &'static str,
    paragraph: Option<usize>,
    text: &str,
    span: Option<(usize, usize)>,
    message: String,
) -> Finding {
    let ri = info(rule);
    let (start, end) = match span {
        Some((s, e)) => {
            let s = s.min(text.len());
            let e = e.clamp(s, text.len());
            (Some(char_idx(text, s)), Some(char_idx(text, e)))
        }
        None => (None, None),
    };
    Finding {
        rule: ri.id,
        severity: ri.severity,
        paragraph,
        start,
        end,
        message,
        palette_code: Some(ri.palette_code),
        fix: None,
    }
}

/// A finding with a suggested replacement for its span.
pub(crate) fn make_fix(
    rule: &'static str,
    paragraph: Option<usize>,
    text: &str,
    span: (usize, usize),
    message: String,
    fix: String,
) -> Finding {
    Finding { fix: Some(fix), ..make(rule, paragraph, text, Some(span), message) }
}

/// Owned form of [`Finding`] used when deserialising; rule ids and palette codes are
/// looked up in the rule table so they can stay `&'static str`.
#[derive(Deserialize)]
pub(crate) struct FindingData {
    rule: String,
    severity: Severity,
    #[serde(default)]
    paragraph: Option<usize>,
    #[serde(default)]
    start: Option<usize>,
    #[serde(default)]
    end: Option<usize>,
    message: String,
    #[serde(default)]
    palette_code: Option<String>,
    #[serde(default)]
    fix: Option<String>,
}

impl TryFrom<FindingData> for Finding {
    type Error = String;

    fn try_from(d: FindingData) -> Result<Self, String> {
        let rule = RULES
            .iter()
            .find(|r| r.id == d.rule)
            .map(|r| r.id)
            .ok_or_else(|| format!("unknown rule id {}", d.rule))?;
        let palette_code = match d.palette_code {
            None => None,
            Some(c) => Some(
                RULES
                    .iter()
                    .find(|r| r.palette_code == c)
                    .map(|r| r.palette_code)
                    .ok_or_else(|| format!("unknown palette code {c}"))?,
            ),
        };
        Ok(Finding {
            rule,
            severity: d.severity,
            paragraph: d.paragraph,
            start: d.start,
            end: d.end,
            message: d.message,
            palette_code,
            fix: d.fix,
        })
    }
}
