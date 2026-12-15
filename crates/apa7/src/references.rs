//! Reference list parsing and per-entry checks.

use crate::rules::{make, make_fix};
use crate::structure::Structure;
use crate::text::{initials, normalize_name, YearTok, YEAR};
use crate::{Document, Finding};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

static REF_YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\((?P<y>{YEAR})(?:,[^)]*)?\)")).unwrap());
static PERSON_SEG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:(?:van|von|de|der|den|da|di|du|la|le|del|della|ten|ter)\s+)*\p{Lu}[^,]{0,60},\s*\p{Lu}\.").unwrap()
});
/// A person written without the comma after the surname: "Hicks-Pass. S." or "Reece J., Taylor T.".
static PERSON_NO_COMMA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?P<s>\p{Lu}[\p{L}'’-]+)\.?\s+\p{Lu}\.").unwrap());
/// "[Personal communication]" or "Personal communication, May 3": the words standing alone, not in a title, and not the end of
/// "interpersonal communication".
static PERSONAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|[(\[,.]\s*)personal communication\s*(?:[)\],.]|with\b|$)").unwrap());
static TITLE_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.\s+\p{Lu}\p{Ll}").unwrap());
static AUTHOR_SPLIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.,\s*(?:(?:&|and)\s+)?|\.\s+&\s+").unwrap());
static RETRIEVED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bretrieved from\s+(?:https?://|www\.)\S+").unwrap());
static DOI_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\bdoi:\s*10\.\d{4,9}/\S+|https?://dx\.doi\.org/\S+|http://(?:www\.)?doi\.org/\S+",
    )
    .unwrap()
});
static BARE_DOI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b10\.\d{4,9}/\S+").unwrap());

/// One entry of the reference list (possibly spread over several paragraphs).
#[derive(Debug, Clone)]
pub struct RefEntry {
    /// (paragraph index, byte offset of that paragraph's text within `text`,
    /// byte offset of the trimmed text within the paragraph).
    pub parts: Vec<(usize, usize, usize)>,
    /// All parts joined with single spaces.
    pub text: String,
    pub year: Option<YearTok>,
    /// End of the author segment within `text`.
    pub authors_end: usize,
    pub is_group: bool,
    /// Normalised first author surname, or the whole group name.
    pub first_key: String,
    /// Initials of a group author ("apa"), if a group.
    pub initials: Option<String>,
    /// First author as written, for messages.
    pub first_display: String,
    pub authors_norm: String,
}

impl RefEntry {
    pub fn para(&self) -> usize {
        self.parts[0].0
    }

    /// Maps a byte span in `text` to (paragraph, span within that paragraph's text).
    pub fn locate(&self, s: usize, e: usize) -> (usize, (usize, usize)) {
        let i = self.parts.iter().rposition(|p| p.1 <= s).unwrap_or(0);
        let (para, off, lead) = self.parts[i];
        let part_end = self.parts.get(i + 1).map_or(self.text.len(), |p| p.1 - 1);
        let e = e.min(part_end).max(s);
        (para, (s - off + lead, e - off + lead))
    }

    pub fn label(&self) -> String {
        match &self.year {
            Some(y) => format!("{} ({})", self.first_display, y.display()),
            None => self.first_display.clone(),
        }
    }

    pub fn keys(&self) -> Vec<&str> {
        let mut k = vec![self.first_key.as_str()];
        if let Some(i) = &self.initials {
            if i.len() >= 2 {
                k.push(i);
            }
        }
        k
    }
}

fn looks_like_start(t: &str) -> bool {
    if PERSON_SEG.is_match(t) {
        return true;
    }
    t.chars().next().is_some_and(char::is_uppercase)
        && REF_YEAR.find(t).is_some_and(|m| m.start() < 300)
}

pub fn parse(doc: &Document, st: &Structure) -> Vec<RefEntry> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in st.ref_entries() {
        let t = doc.paragraphs[i].text.trim();
        if t.is_empty() {
            continue;
        }
        match groups.last_mut() {
            Some(g) if !looks_like_start(t) => g.push(i),
            _ => groups.push(vec![i]),
        }
    }
    groups.iter().map(|g| build(doc, g)).collect()
}

fn build(doc: &Document, idx: &[usize]) -> RefEntry {
    let mut text = String::new();
    let mut parts = Vec::new();
    for &i in idx {
        let raw = &doc.paragraphs[i].text;
        let lead = raw.len() - raw.trim_start().len();
        if !text.is_empty() {
            text.push(' ');
        }
        parts.push((i, text.len(), lead));
        text.push_str(raw.trim());
    }
    let ym = REF_YEAR.captures(&text);
    let (authors_end, year) = match &ym {
        Some(c) => (c.get(0).unwrap().start(), YearTok::parse(&c["y"])),
        None => (
            TITLE_START
                .find(&text)
                .map_or(text.len().min(80), |m| m.start() + 1),
            None,
        ),
    };
    let seg = text[..authors_end].trim();
    let slip = PERSON_NO_COMMA.captures(seg).filter(|_| !PERSON_SEG.is_match(seg));
    let is_group = !PERSON_SEG.is_match(seg) && slip.is_none();
    let (first_display, first_key) = if is_group {
        let name = seg.trim_end_matches(['.', ' ']);
        (name.to_string(), normalize_name(name))
    } else if let Some(c) = &slip {
        (c["s"].to_string(), normalize_name(&c["s"]))
    } else {
        let sur = seg.split(',').next().unwrap_or("").trim();
        (sur.to_string(), normalize_name(sur))
    };
    RefEntry {
        initials: is_group.then(|| initials(&first_display)),
        parts,
        year,
        authors_end,
        is_group,
        first_key,
        first_display,
        authors_norm: normalize_name(seg),
        text,
    }
}

/// Entries that break alphabetical order: everything outside the longest run of entries
/// that is already in order, so one misplaced entry is reported once.
fn out_of_order(entries: &[RefEntry]) -> Vec<usize> {
    let idx: Vec<usize> = (0..entries.len())
        .filter(|&k| !entries[k].first_key.is_empty())
        .collect();
    let n = idx.len();
    let mut best = vec![1usize; n];
    let mut prev = vec![usize::MAX; n];
    for i in 0..n {
        for j in 0..i {
            if entries[idx[j]].first_key <= entries[idx[i]].first_key && best[j] + 1 > best[i] {
                best[i] = best[j] + 1;
                prev[i] = j;
            }
        }
    }
    let mut keep = vec![false; n];
    if let Some(mut cur) = (0..n).max_by_key(|&i| (best[i], usize::MAX - i)) {
        loop {
            keep[cur] = true;
            if prev[cur] == usize::MAX {
                break;
            }
            cur = prev[cur];
        }
    }
    (0..n).filter(|&i| !keep[i]).map(|i| idx[i]).collect()
}

fn push(
    out: &mut Vec<Finding>,
    doc: &Document,
    e: &RefEntry,
    rule: &'static str,
    span: (usize, usize),
    msg: String,
) {
    let (para, sp) = e.locate(span.0, span.1);
    out.push(make(
        rule,
        Some(para),
        &doc.paragraphs[para].text,
        Some(sp),
        msg,
    ));
}

/// The comma between an italic journal title and its italic volume number stays in plain type: "Journal of Youth Studies, 8(2)".
pub(crate) fn journal_comma(doc: &Document, st: &Structure, out: &mut Vec<Finding>) {
    for i in st.ref_entries() {
        let p = &doc.paragraphs[i];
        let Some(spans) = &p.italic_spans else { continue };
        let it = |k: usize| spans.iter().any(|s| s.0 <= k && k < s.1);
        let cs: Vec<(usize, char)> = p.text.char_indices().collect();
        for k in 1..cs.len() {
            let after: String = cs[k + 1..].iter().map(|c| c.1).take(3).collect();
            let volume = after.trim_start().starts_with(|c: char| c.is_ascii_digit());
            if cs[k].1 == ',' && cs[k - 1].1.is_alphabetic() && it(k - 1) && it(k) && volume {
                out.push(make(
                    "ref.journal-comma-italic",
                    Some(i),
                    &p.text,
                    Some((cs[k].0, cs[k].0 + 1)),
                    "The comma after the journal title is italic. Set it in plain type; the title and volume number stay italic.".into(),
                ));
            }
        }
    }
}

pub fn check(doc: &Document, st: &Structure, entries: &[RefEntry], out: &mut Vec<Finding>) {
    // Label wording.
    if let Some(l) = st.refs_label {
        let text = &doc.paragraphs[l].text;
        let label = crate::structure::ref_label(text).unwrap_or("");
        if label != "References" {
            let start = text.len() - text.trim_start().len();
            out.push(make_fix(
                "refs.label",
                Some(l),
                text,
                (start, start + label.len()),
                format!("The reference list is labeled \"{label}\". APA 7 uses the single word \"References\" as the label."),
                "References".to_string(),
            ));
        }
    }

    let misplaced = out_of_order(entries);
    let mut by_author_year: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (k, e) in entries.iter().enumerate() {
        let seg = &e.text[..e.authors_end];
        let seg_span = (0, seg.trim_end().len());

        // Order.
        if misplaced.contains(&k) {
            let after = entries
                .iter()
                .enumerate()
                .filter(|(j, o)| {
                    !misplaced.contains(j) && !o.first_key.is_empty() && o.first_key <= e.first_key
                })
                .map(|(_, o)| o.first_display.as_str())
                .next_back();
            let place = match after {
                Some(a) => format!("it belongs after \"{a}\""),
                None => "it belongs nearer the start of the list".to_string(),
            };
            push(out, doc, e, "ref.order", seg_span, format!(
                "The entry for {} is out of alphabetical order; {place}. Entries are sorted by the first author's surname (or group name).",
                e.first_display
            ));
        }

        // Date.
        if e.year.is_none() {
            push(out, doc, e, "ref.missing-year", seg_span, format!(
                "The entry for {} has no date in parentheses after the author, such as (2020). or (n.d.).",
                e.first_display
            ));
        } else if let Some(y) = &e.year {
            by_author_year
                .entry((e.authors_norm.clone(), y.base.clone()))
                .or_default()
                .push(k);
        }

        // Authors: "&" before the last author, and "et al." in the list.
        let lower = seg.to_lowercase();
        if lower.contains("et al") {
            let s = lower.find("et al").unwrap_or(0);
            push(out, doc, e, "ref.et-al", (s, s + 5), format!(
                "The entry for {} uses \"et al.\". In the reference list APA 7 names every author up to 20.",
                e.first_display
            ));
        } else if !e.is_group && !seg.contains("...") && !seg.contains('\u{2026}') {
            let n = AUTHOR_SPLIT.split(seg).filter(|p| p.contains(',')).count();
            if n >= 2 && !seg.contains('&') {
                let msg = if lower.contains(" and ") {
                    format!("The entry for {} joins the authors with \"and\". Reference entries use \"&\" before the last author.", e.first_display)
                } else {
                    format!(
                        "The entry for {} lists {n} authors but has no \"&\" before the last one.",
                        e.first_display
                    )
                };
                push(out, doc, e, "ref.ampersand", seg_span, msg);
            }
        }

        // Retrieved from.
        if let Some(m) = RETRIEVED.find(&e.text) {
            push(out, doc, e, "ref.retrieved-from", (m.start(), m.start() + "retrieved from".len()), format!(
                "The entry for {} uses \"Retrieved from\" before the URL. APA 7 drops these words unless the page is designed to change and needs a retrieval date.",
                e.first_display
            ));
        }

        // DOI format.
        let doi = DOI_PREFIX
            .find(&e.text)
            .map(|m| (m.start(), m.end()))
            .or_else(|| {
                BARE_DOI
                    .find_iter(&e.text)
                    .find(|m| {
                        let before = e.text[..m.start()].to_lowercase();
                        !before.ends_with("doi.org/")
                    })
                    .map(|m| (m.start(), m.end()))
            });
        if let Some(span) = doi {
            push(out, doc, e, "ref.doi-format", span, format!(
                "The DOI in the entry for {} should be written as a link: https://doi.org/ followed by the number.",
                e.first_display
            ));
            // The link form of the DOI, when the flagged text holds the number.
            let flagged = &e.text[span.0..span.1];
            if let Some(i) = flagged.find("10.") {
                if let Some(last) = out.last_mut() {
                    last.fix = Some(format!("https://doi.org/{}", &flagged[i..]));
                }
            }
        }

        // Personal communication.
        if PERSONAL.is_match(&e.text) {
            push(out, doc, e, "ref.personal-communication", seg_span, format!(
                "The entry for {} looks like a personal communication. These are cited in the text only and do not go in the reference list.",
                e.first_display
            ));
        }
    }

    // Same author, same year, without letters.
    let mut dupes: Vec<&Vec<usize>> = by_author_year
        .values()
        .filter(|v| {
            v.len() >= 2
                && v.iter()
                    .any(|&k| entries[k].year.as_ref().is_some_and(|y| y.letter.is_none()))
        })
        .collect();
    dupes.sort();
    for v in dupes {
        let e = &entries[v[1]];
        let y = e.year.as_ref().map(|y| y.base.clone()).unwrap_or_default();
        let seg_len = e.text[..e.authors_end].trim_end().len();
        push(out, doc, e, "ref.same-author-year", (0, seg_len), format!(
            "There are {} entries by {} from {y}. Add letters after the year (for example {y}a and {y}b), ordered by title, and use the same letters in the citations.",
            v.len(), e.first_display
        ));
    }

    // Hanging indent (only when indents are known), reported once.
    let bad: Vec<&RefEntry> = entries
        .iter()
        .filter(|e| {
            let p = &doc.paragraphs[e.para()];
            if p.hanging_indent_twips.is_none() && p.first_line_indent_twips.is_none() {
                return false;
            }
            let hang = p
                .hanging_indent_twips
                .filter(|h| *h != 0)
                .or_else(|| p.first_line_indent_twips.filter(|f| *f < 0).map(|f| -f))
                .unwrap_or(0);
            !(600..=860).contains(&hang)
        })
        .collect();
    if let Some(first) = bad.first() {
        let p = first.para();
        let t = &doc.paragraphs[p].text;
        let msg = if bad.len() == 1 {
            "This reference entry does not have a 0.5 inch hanging indent.".to_string()
        } else {
            format!(
                "{} reference entries, starting here, do not have a 0.5 inch hanging indent.",
                bad.len()
            )
        };
        out.push(make("ref.hanging-indent", Some(p), t, None, msg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paragraph;

    fn entry(s: &str) -> RefEntry {
        let doc = Document {
            paragraphs: vec![Paragraph::new(s)],
            headers: None,
            margins: None,
            notes: None,
        };
        build(&doc, &[0])
    }

    #[test]
    fn parses_person_entry() {
        let e = entry("van der Berg, A., & Holt, P. (2019b). A title. Journal, 2(1), 1-2.");
        assert!(!e.is_group);
        assert_eq!(e.first_key, "van der berg");
        assert_eq!(e.year.as_ref().unwrap().display(), "2019b");
    }

    #[test]
    fn parses_group_entry() {
        let e = entry("American Psychological Association. (2020). Publication manual (7th ed.).");
        assert!(e.is_group);
        assert_eq!(e.first_key, "american psychological association");
        assert_eq!(e.initials.as_deref(), Some("apa"));
    }

    #[test]
    fn a_surname_without_its_comma_is_still_a_person() {
        // A slip in the entry should not also make every citation of it look unmatched.
        for (s, sur) in [("Hicks-Pass. S. (2009). A review. Journal, 5(6), 1-9.", "hicks-pass"), ("Reece J., Taylor T., & Campbell, N. (2012). Biology. Pearson.", "reece")] {
            let e = entry(s);
            assert!(!e.is_group, "{s}");
            assert_eq!(e.first_key, sur);
        }
        assert!(entry("World Health Organization. (2020). Report.").is_group);
    }

    #[test]
    fn entry_with_no_date() {
        let e = entry("Vance, T. Reading habits of teens. Youth Press.");
        assert!(e.year.is_none());
        assert_eq!(e.first_key, "vance");
    }

    #[test]
    fn continuation_lines_are_not_starts() {
        assert!(!looks_like_start("https://doi.org/10.5555/abc"));
        assert!(!looks_like_start("Journal of Things, 12(3), 45-67."));
        assert!(looks_like_start("Smith, J. (2020). Title."));
        assert!(looks_like_start("de la Cruz, M. (2020). Title."));
    }
}
