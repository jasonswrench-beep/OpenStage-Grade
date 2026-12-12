# apa7

An APA 7 review engine for OpenStage Grade. The app extracts a student paper
(.docx, .txt, .md) into paragraphs, calls `review`, and shows the findings beside the rubric.
Each finding can point to a ready-made comment in the bundled palette that the instructor can
insert into feedback.

Findings are advisory. The engine tries to stay quiet when it is unsure, and the instructor
always decides.

Everything runs locally. The crate makes no network calls and has no I/O of its own.

## What it checks

1. **Citations against the reference list, both directions.** It finds the reference list
   (a paragraph whose text is "References" or "Reference List"; "Bibliography" and "Works
   Cited" are also recognised and flagged), joins entries that were split over several lines,
   and parses in-text citations: parenthetical `(Smith, 2020)`, `(Smith & Jones, 2020)`,
   `(Smith et al., 2020)`, several at once `(Smith, 2020; Lee, 2019a)`, locators (`p. 4`,
   `pp. 4-5`, `para. 2`), `n.d.`, `in press`, prefixes (`see`, `e.g.,`, `as cited in`),
   group authors with abbreviations `(American Psychological Association [APA], 2020)` and
   later `(APA, 2020)`, and narrative citations `Smith (2020)`, `Smith and Jones (2020)`,
   `Smith et al. (2020)`, `Smith's (2020)`. Matching uses the first author's surname (or the
   group name or its initials), the year and the year letter. Diacritics, apostrophes and
   dash styles are ignored when matching. Personal communications are not matched.
2. **Citation form:** `&` in a narrative citation, "and" inside parentheses, `et al` written
   wrongly, three or more authors listed instead of "et al.", a missing comma before the
   year, a direct quotation with no page or paragraph number, and quotations of 40 words or
   more run into the text.
3. **Reference entries:** alphabetical order, a missing date, "Retrieved from" before a URL,
   DOIs not written as `https://doi.org/...`, a missing hanging indent, a missing `&` before
   the last author, "et al." in an entry, the same author and year twice without letters,
   and personal communications in the list.
4. **Paper formatting** (only for fields that are `Some`): double spacing, font and size,
   0.5 inch first-line indent of body paragraphs, Level 1 to 3 heading format, skipped
   heading levels, the "References" label, the title (bold and centered), and justified
   text. A title missing altogether is reported for any input.
5. **Prose:** a sentence that starts with a numeral.

Plain text input (no formatting fields) yields only text-level findings.

## API

```rust
pub fn review(doc: &Document) -> Vec<Finding>;
pub fn review_as(doc: &Document, paper: &PaperType) -> Vec<Finding>; // and what a student or professional paper needs
pub fn palette() -> Vec<PaletteComment>;   // parsed from palette.json (include_str!)
pub fn rules() -> Vec<RuleSummary>;        // every rule id, severity and palette code

pub struct Document { pub paragraphs: Vec<Paragraph> }
impl Document { pub fn from_text(text: &str) -> Document } // one paragraph per non-blank line, "#" headings

pub struct Paragraph {
    pub text: String,
    pub style: Option<String>,             // "Heading 1", "Title", "Normal"
    pub heading_level: Option<u8>,         // 1..5
    pub alignment: Option<Alignment>,      // Left, Center, Right, Justify
    pub first_line_indent_twips: Option<i32>, // negative means hanging
    pub hanging_indent_twips: Option<i32>,
    pub left_indent_twips: Option<i32>,    // whole-paragraph indent (block quotations)
    pub line_spacing: Option<f32>,         // 2.0 = double
    pub font: Option<String>,
    pub font_size_pt: Option<f32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
}
impl Paragraph { pub fn new(text: impl Into<String>) -> Paragraph }

pub enum Severity { Error, Warning, Note }

pub struct Finding {
    pub rule: &'static str,
    pub severity: Severity,
    pub paragraph: Option<usize>,          // None = whole paper
    pub start: Option<usize>,              // char offsets (not bytes) in that paragraph's text
    pub end: Option<usize>,
    pub message: String,
    pub palette_code: Option<&'static str>,
}

pub struct PaletteComment { pub code: String, pub title: String, pub text: String, pub tags: Vec<String> }
pub struct RuleSummary { pub id: String, pub severity: Severity, pub palette_code: String, pub summary: String }
```

All public types derive serde `Serialize` and `Deserialize`. Enums serialise in lowercase
(`"error"`, `"center"`). Every `Paragraph` field except `text` may be left out of JSON.
`Finding` deserialises only known rule ids and palette codes. Findings come back sorted:
whole-paper findings first, then by paragraph and position.

Indents are in twips: 1440 twips = 1 inch, so 0.5 inch = 720. Indents from 600 to 860 twips
are accepted as 0.5 inch; line spacing within 0.1 of 2.0 counts as double.

## Rule ids

| Rule id | Severity | Palette code | What it means |
|---|---|---|---|
| `cite.missing-reference` | Error | `apa-missing-ref` | In-text citation with no matching reference entry |
| `cite.reference-mismatch` | Warning | `apa-cite-mismatch` | Author is in the list, but the year or year letter differs |
| `refs.uncited` | Error | `apa-uncited-ref` | Reference entry never cited in the text |
| `refs.missing-list` | Error | `apa-no-ref-list` | Citations but no reference list |
| `refs.label` | Warning | `apa-ref-label` | List labeled something other than "References" |
| `cite.narrative-ampersand` | Warning | `apa-narrative-and` | `&` in a narrative citation |
| `cite.parenthetical-and` | Warning | `apa-paren-amp` | "and" inside a parenthetical citation |
| `cite.et-al-format` | Warning | `apa-etal-format` | `et al`, `et. al.` and similar |
| `cite.et-al-needed` | Warning | `apa-etal` | Three or more authors listed in a citation |
| `cite.missing-comma` | Warning | `apa-cite-comma` | `(Smith 2020)` |
| `cite.quote-locator` | Warning | `apa-quote-page` | Direct quotation without page or paragraph number |
| `cite.long-quote` | Warning | `apa-block-quote` | Quotation of 40 or more words in the running text |
| `ref.order` | Warning | `apa-ref-order` | Entry out of alphabetical order (reported once per misplaced entry) |
| `ref.missing-year` | Error | `apa-ref-date` | No `(2020).` or `(n.d.).` after the authors |
| `ref.retrieved-from` | Note | `apa-retrieved` | "Retrieved from" before a URL |
| `ref.doi-format` | Warning | `apa-doi` | `doi:10...`, `http://dx.doi.org/...` or a bare DOI |
| `ref.hanging-indent` | Warning | `apa-hanging-indent` | Entries without a 0.5 inch hanging indent (one finding for all) |
| `ref.ampersand` | Warning | `apa-ref-amp` | No `&` before the last author |
| `ref.et-al` | Note | `apa-ref-authors` | "et al." in a reference entry |
| `ref.same-author-year` | Warning | `apa-same-year` | Same author and year twice without a, b letters |
| `ref.personal-communication` | Warning | `apa-personal-comm` | Personal communication in the reference list |
| `format.line-spacing` | Warning | `apa-double-space` | Not double spaced (one finding for all) |
| `format.font` | Note | `apa-font` | Font or size outside the APA 7 suggestions (one per font) |
| `format.first-line-indent` | Warning | `apa-indent` | Body paragraphs without a 0.5 inch first-line indent (one finding for all) |
| `format.heading-l1` | Warning | `apa-heading-l1` | Level 1 heading not centered and bold |
| `format.heading-level` | Warning | `apa-headings` | Level 2 or 3 heading not flush left and bold (Level 3 also italic) |
| `format.references-label` | Warning | `apa-ref-label` | "References" label not centered and bold |
| `format.references-page` | Warning | `apa-ref-newpage` | Reference list not starting on a new page (Word papers only) |
| `format.margins` | Warning | `apa-margins` | Page margins other than 1 inch (Word papers only) |
| `format.title` | Warning | `apa-title` | Title not centered and bold |
| `format.justified` | Warning | `apa-left-align` | Justified text (one finding for all) |
| `paper.title-missing` | Warning | `apa-title` | The paper opens with running text and no title |
| `heading.skipped-level` | Note | `apa-headings` | For example Level 1 followed by Level 3 |
| `paper.title-page` | Warning | `apa-title-page` | With `review_as`: no title page, a student one without a course number or due date, or a professional one with a course number |
| `paper.author-note` | Note | `apa-author-note` | With `review_as`: missing from a professional paper, or present in a student paper |
| `paper.abstract-missing` | Warning | `apa-abstract` | With `review_as`: professional paper, or the assignment asks for one |
| `header.page-number` | Warning | `apa-page-numbers` | With `review_as`: no automatic page number in the header, or none on the first page |
| `header.running-head` | Warning | `apa-running-head` | With `review_as`: missing where needed, not on every page, or labelled "Running head" |
| `header.running-head-student` | Note | `apa-running-head-student` | With `review_as`: a student paper's header says more than the page number |
| `header.running-head-form` | Warning | `apa-running-head-form` | With `review_as`: not in capitals, or over 50 characters |
| `ref.journal-comma-italic` | Warning | `apa-journal-comma` | Italic comma between journal title and volume (Word files only) |
| `prose.range-dash` | Warning | `apa-range-dash` | Hyphen between the numbers of a range (pages 12-18), not in a DOI or address |
| `prose.numeral-start` | Note | `apa-numeral-start` | Sentence starts with a numeral |

The palette also has general comments with no automatic rule: `apa-ref-newpage`,
`apa-secondary`, `apa-group-author`, `apa-margins`, `apa-page-numbers`, `apa-title-page`.

## How the paper is read

* **Title:** the first paragraph styled "Title", or else the first non-blank paragraph
  (unless it is 40 words or longer, in which case the paper has no title).
* **Title page:** everything before the first of these: the title repeated, an "Abstract"
  label, the first heading, or the first paragraph of 40 words or more. Citations and body
  formatting are not checked on the title page.
* **Reference list:** from the last "References" label up to the next heading, "Appendix",
  "Table N" or "Figure N" line. A line that does not look like the start of an entry (no
  `Surname, I.` and no `(year)` near the start) is joined to the entry before it.

## Limitations

* Page breaks, headers, margins and page numbers are not visible in paragraph text, so those
  rules exist only as palette comments.
* A capitalised word right before a year in parentheses, such as `Ohio (2019)`, is read as a
  narrative citation and may be reported as missing from the references (as a citation
  error the instructor can dismiss).
* Group authors with commas in their names, and citations nested inside other parentheses,
  are not parsed.
* For secondary sources (`as cited in`), only the work after "as cited in" is matched
  against the reference list; the original work is not checked.
* Alphabetical order compares first authors only (not later authors or years).

## Tests

```sh
cd crates/apa7
cargo test
cargo clippy --all-targets
```

The fixtures in `tests/fixtures/` are synthetic papers with invented authors and sources:
a clean paper (no findings expected), a paper with planted errors (each check fires exactly
where expected), and a set of false-positive traps (years in prose, statistics in
parentheses, `Table 2 (2020 data)` and similar).

## License

Apache-2.0
