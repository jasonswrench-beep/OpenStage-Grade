// SPDX-License-Identifier: Apache-2.0
//! Grading workbook import: a rubric and canned comments read from named sheets of an Excel workbook.
//!
//! The rubric sheet is read one row per level, with columns the instructor maps (the app guesses from the headings):
//! Criterion, Sub-row (optional), Max (optional), Level, Score, Description (optional). A blank Criterion or Sub-row cell repeats the one
//! above it, as merged cells in a workbook read. The comments sheet uses the comment-library headings (Text, Code, Title, Tags), and may
//! also have Criterion and Level columns that tie each comment to the rubric being imported. Comment text is kept exactly as written.

use crate::office::{self, Table};
use crate::project::{Criterion, Level, Result, Rubric, Subrow};
use crate::score::{parse_milli, Milli};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Which column (0-based) holds each part of the rubric. Only Criterion, Level and Score are required.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RubricMapping {
    pub criterion: Option<usize>,
    pub subrow: Option<usize>,
    pub max: Option<usize>,
    pub level: Option<usize>,
    pub score: Option<usize>,
    pub description: Option<usize>,
    /// The criterion's own description (shown on the form), on any of its lines.
    #[serde(default)]
    pub criterion_description: Option<usize>,
    /// The criterion's weight in percent, for a weighted rubric.
    #[serde(default)]
    pub weight: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetInfo {
    pub name: String,
    /// Rows below the heading row.
    pub rows: usize,
    pub headers: Vec<String>,
    /// The first few rows under the headings.
    pub preview: Table,
    /// "rubric", "comments" or "" (neither recognised).
    pub kind: String,
    pub mapping: RubricMapping,
}

fn norm(h: &str) -> String {
    h.trim().to_lowercase().replace(['_', '-'], " ")
}

/// The column whose heading matches one of `names`, trying each name in order so the most specific wins.
fn find(headers: &[String], names: &[&str], taken: &[Option<usize>]) -> Option<usize> {
    let hs: Vec<String> = headers.iter().map(|h| norm(h)).collect();
    names.iter().find_map(|n| hs.iter().enumerate().position(|(i, h)| h == n && !taken.contains(&Some(i))))
}

pub fn guess_mapping(headers: &[String]) -> RubricMapping {
    let mut m = RubricMapping::default();
    m.criterion = find(headers, &["criterion", "criteria", "category", "area", "skill", "trait"], &[]);
    m.subrow = find(headers, &["sub row", "subrow", "sub criterion", "part", "item", "element"], &[m.criterion]);
    m.level = find(headers, &["level", "rating", "performance level", "level name", "mark"], &[m.criterion, m.subrow]);
    m.max = find(headers, &["max", "max pts", "max points", "maximum", "points possible", "possible", "out of", "max score"], &[m.criterion, m.subrow, m.level]);
    m.score = find(headers, &["score", "level score", "points", "pts", "level points", "value"], &[m.criterion, m.subrow, m.level, m.max]);
    m.criterion_description = find(headers, &["criterion description", "criteria description"], &[m.criterion, m.subrow, m.level, m.max, m.score]);
    m.description = find(headers, &["description", "descriptor", "level description", "details"], &[m.criterion, m.subrow, m.level, m.max, m.score, m.criterion_description]);
    m.weight = find(headers, &["weight", "weight (%)", "weight %", "percent", "percentage"], &[m.criterion, m.subrow, m.level, m.max, m.score, m.description, m.criterion_description]);
    m
}

fn is_comment_sheet(headers: &[String]) -> bool {
    find(headers, &["text", "comment", "comments", "feedback"], &[]).is_some()
}

/// Every sheet of the workbook, with a guess at which holds the rubric and which the comments.
pub fn sheets(path: &Path) -> Result<Vec<SheetInfo>> {
    let mut out = Vec::new();
    for (name, _) in office::xlsx_sheets(path)? {
        let table = trimmed(office::read_xlsx_sheet(path, &name)?);
        let headers = table.first().cloned().unwrap_or_default();
        let mapping = guess_mapping(&headers);
        let kind = if mapping.criterion.is_some() && mapping.level.is_some() && mapping.score.is_some() {
            "rubric"
        } else if is_comment_sheet(&headers) {
            "comments"
        } else {
            ""
        };
        out.push(SheetInfo {
            rows: table.len().saturating_sub(1),
            preview: table.iter().skip(1).take(5).cloned().collect(),
            headers,
            kind: kind.into(),
            mapping,
            name,
        });
    }
    Ok(out)
}

/// Drops rows with nothing in them and anything above the first row that has text in two or more cells (a title line over the table).
pub fn trimmed(table: Table) -> Table {
    let rows: Table = table.into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    let start = rows.iter().position(|r| r.iter().filter(|c| !c.trim().is_empty()).count() >= 2).unwrap_or(0);
    rows.into_iter().skip(start).collect()
}

/// A number from a cell. Excel keeps numbers in binary, so a cell typed as 2.3 can be stored as 2.2999999999999998; such values are
/// brought to the nearest thousandth of a point once, here, and every later step is whole-number arithmetic.
pub fn cell_milli(s: &str) -> Option<Milli> {
    let t = s.trim().trim_end_matches(|c: char| c.is_alphabetic() || c == '.' || c.is_whitespace());
    let t = if t.is_empty() { s.trim() } else { t };
    parse_milli(t).or_else(|| t.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| (v * 1000.0).round() as Milli))
}

/// "A", "A. Title", "A) Title", "A: Title" and "A - Title" give a letter and a title; anything else is a title only.
fn split_letter(s: &str) -> (Option<String>, String) {
    let t = s.trim();
    let b = t.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return (None, t.to_string());
    }
    let letter = Some((b[0] as char).to_ascii_uppercase().to_string());
    if b.len() == 1 {
        return (letter, String::new());
    }
    if matches!(b[1], b'.' | b')' | b':') {
        return (letter, t[2..].trim().to_string());
    }
    if let Some(rest) = t[1..].strip_prefix(" - ") {
        return (letter, rest.trim().to_string());
    }
    (None, t.to_string())
}

/// Builds a rubric from the rubric sheet. Rows without a level name and a score are skipped. A criterion's maximum is the Max cell when
/// there is one, or else its highest level score; with sub-rows, each sub-row gets its own maximum and the criterion adds them up.
pub fn rubric_from(table: &Table, m: &RubricMapping, name: &str) -> Result<Rubric> {
    let (Some(ci), Some(li), Some(si)) = (m.criterion, m.level, m.score) else {
        return Err("Choose the columns for Criterion, Level and Score.".into());
    };
    let cell = |r: &Vec<String>, i: Option<usize>| i.and_then(|i| r.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
    let mut criteria: Vec<Criterion> = Vec::new();
    // Explicit maximums, by (criterion index, sub-row index).
    let mut maxes: Vec<(usize, Option<usize>, Milli)> = Vec::new();
    let (mut cur_c, mut cur_s) = (String::new(), String::new());
    for (n, r) in table.iter().enumerate().skip(1) {
        let c = cell(r, Some(ci));
        if !c.is_empty() && c != cur_c {
            cur_c = c;
            cur_s.clear();
        }
        let s = cell(r, m.subrow);
        if !s.is_empty() {
            cur_s = s;
        }
        let label = cell(r, Some(li));
        let score_text = cell(r, Some(si));
        if cur_c.is_empty() || (label.is_empty() && score_text.is_empty()) {
            continue;
        }
        let score = cell_milli(&score_text).ok_or_else(|| format!("Row {}: \"{score_text}\" is not a score. Scores are numbers, such as 4 or 3.5.", n + 1))?;
        let ci_now = match criteria.iter().position(|x| x.title == cur_c) {
            Some(i) => i,
            None => {
                criteria.push(Criterion { id: None, title: cur_c.clone(), description: String::new(), max: 0, weight: None, levels: vec![], subrows: vec![] });
                criteria.len() - 1
            }
        };
        let level = Level { id: None, label: if label.is_empty() { score_text.clone() } else { label }, score, description: cell(r, m.description) };
        let crit = &mut criteria[ci_now];
        let si_now = if cur_s.is_empty() {
            crit.levels.push(level);
            None
        } else {
            let (letter, title) = split_letter(&cur_s);
            let key_title = if title.is_empty() { cur_s.clone() } else { title };
            let i = match crit.subrows.iter().position(|x| x.title == key_title) {
                Some(i) => i,
                None => {
                    let letter = letter.unwrap_or_else(|| ((b'A' + (crit.subrows.len() % 26) as u8) as char).to_string());
                    crit.subrows.push(Subrow { id: None, letter, title: key_title, max: 0, levels: vec![] });
                    crit.subrows.len() - 1
                }
            };
            crit.subrows[i].levels.push(level);
            Some(i)
        };
        if let Some(mx) = cell_milli(&cell(r, m.max)) {
            maxes.push((ci_now, si_now, mx));
        }
        let cd = cell(r, m.criterion_description);
        if !cd.is_empty() && criteria[ci_now].description.is_empty() {
            criteria[ci_now].description = cd;
        }
        if let Some(w) = cell_milli(&cell(r, m.weight)) {
            criteria[ci_now].weight.get_or_insert(w);
        }
    }
    if criteria.is_empty() {
        return Err("No rubric rows were found. Check that the columns are mapped to the right headings.".into());
    }
    for (i, c) in criteria.iter_mut().enumerate() {
        let explicit = |s: Option<usize>| maxes.iter().filter(|x| x.0 == i && x.1 == s).map(|x| x.2).max();
        let top = |ls: &[Level]| ls.iter().map(|l| l.score).max().unwrap_or(0);
        if c.subrows.is_empty() {
            c.max = explicit(None).unwrap_or_else(|| top(&c.levels));
        } else {
            for (j, s) in c.subrows.iter_mut().enumerate() {
                s.max = explicit(Some(j)).unwrap_or_else(|| top(&s.levels));
            }
            // Levels typed on the criterion's own lines (no sub-row) are kept only if there are no sub-rows; the builder shows them.
            c.max = 0;
        }
        // Highest level first, as the builder lists them.
        c.levels.sort_by(|a, b| b.score.cmp(&a.score));
        for s in &mut c.subrows {
            s.levels.sort_by(|a, b| b.score.cmp(&a.score));
        }
    }
    let weighted = criteria.iter().any(|c| c.weight.is_some());
    if weighted {
        criteria.iter_mut().for_each(|c| { c.weight.get_or_insert(0); });
    }
    Ok(Rubric { id: None, name: name.trim().to_string(), weighted, criteria })
}

/// A rubric as a table the import reads back: one row per level, with the criterion's description, maximum and weight on its first
/// row. Saved as an Excel file, it is how a rubric travels to another course or another instructor.
pub fn rubric_to_table(r: &Rubric) -> Table {
    let fmt = crate::score::format_milli;
    let mut t: Table = vec![["Criterion", "Criterion description", "Weight (%)", "Sub-row", "Max", "Level", "Score", "Description"].iter().map(|s| s.to_string()).collect()];
    for c in &r.criteria {
        let weight = if r.weighted { c.weight.map(fmt).unwrap_or_default() } else { String::new() };
        let mut first = true;
        let mut push = |sub: String, max: String, l: &Level, first: &mut bool| {
            t.push(vec![
                c.title.clone(),
                if *first { c.description.clone() } else { String::new() },
                if *first { weight.clone() } else { String::new() },
                sub,
                max,
                l.label.clone(),
                fmt(l.score),
                l.description.clone(),
            ]);
            *first = false;
        };
        if c.subrows.is_empty() {
            for (i, l) in c.levels.iter().enumerate() {
                push(String::new(), if i == 0 { fmt(c.max) } else { String::new() }, l, &mut first);
            }
        } else {
            for s in &c.subrows {
                for (i, l) in s.levels.iter().enumerate() {
                    push(format!("{}. {}", s.letter, s.title), if i == 0 { fmt(s.max) } else { String::new() }, l, &mut first);
                }
            }
        }
    }
    t
}

/// The rubric sheet as the import reads it (blank rows and any title lines above the headings dropped), so column numbers match
/// `SheetInfo::headers`.
pub fn rubric_table(path: &Path, sheet: &str) -> Result<Table> {
    Ok(trimmed(office::read_xlsx_sheet(path, sheet)?))
}

/// The comments sheet with its headings, cells untouched.
pub fn comment_table(path: &Path, sheet: &str) -> Result<Table> {
    let t = office::read_xlsx_sheet(path, sheet)?;
    Ok(t.into_iter().filter(|r| r.iter().any(|c| !c.is_empty())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(rows: &[&[&str]]) -> Table {
        rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect()
    }

    #[test]
    fn guesses_headings() {
        let h: Vec<String> = ["Criterion", "Part", "Max Pts", "Rating", "Points", "Descriptor"].iter().map(|s| s.to_string()).collect();
        let m = guess_mapping(&h);
        assert_eq!(m, RubricMapping { criterion: Some(0), subrow: Some(1), max: Some(2), level: Some(3), score: Some(4), description: Some(5), ..Default::default() });
    }

    #[test]
    fn a_rubric_saved_as_a_table_reads_back_the_same() {
        let table = t(&[
            &["Criterion", "Sub-row", "Max", "Level", "Score", "Description"],
            &["Introduction", "A. Attention getter", "5", "Strong", "5", "Vivid."],
            &["", "", "", "Weak", "2.5", "Generic."],
            &["", "B. Thesis", "5", "Strong", "5", ""],
            &["Delivery", "", "15", "Excellent", "15", "Polished."],
            &["", "", "", "Good", "12", "Steady."],
        ]);
        let mut r = rubric_from(&table, &guess_mapping(&table[0]), "Speech").unwrap();
        r.criteria[1].description = "Voice, pace and eye contact.".into();
        let back_table = rubric_to_table(&r);
        let back = rubric_from(&back_table, &guess_mapping(&back_table[0]), "Speech").unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), serde_json::to_string(&r).unwrap());
        // Weighted rubrics keep their weights.
        r.weighted = true;
        r.criteria[0].weight = Some(40_000);
        r.criteria[1].weight = Some(60_000);
        let wt = rubric_to_table(&r);
        let back = rubric_from(&wt, &guess_mapping(&wt[0]), "Speech").unwrap();
        assert!(back.weighted);
        assert_eq!(back.criteria.iter().map(|c| c.weight).collect::<Vec<_>>(), vec![Some(40_000), Some(60_000)]);
    }

    #[test]
    fn builds_rubric_with_subrows_and_merged_cells() {
        let table = t(&[
            &["Criterion", "Sub-row", "Max", "Level", "Score", "Description"],
            &["Introduction", "A. Attention getter", "5", "Strong", "5", "Vivid."],
            &["", "", "", "Weak", "2.5", "Generic."],
            &["", "B. Thesis", "5", "Strong", "5", ""],
            &["", "", "", "Weak", "2.2999999999999998", ""],
            &["Delivery", "", "", "Good", "12", "Steady."],
            &["", "", "", "Excellent", "15", "Polished."],
            &["", "", "", "", "", ""],
        ]);
        let m = guess_mapping(&table[0]);
        let r = rubric_from(&table, &m, " Speech ").unwrap();
        assert_eq!(r.name, "Speech");
        assert_eq!(r.criteria.len(), 2);
        let intro = &r.criteria[0];
        assert_eq!(intro.subrows.len(), 2);
        assert_eq!((intro.subrows[0].letter.as_str(), intro.subrows[0].title.as_str(), intro.subrows[0].max), ("A", "Attention getter", 5_000));
        assert_eq!(intro.subrows[1].levels[1].score, 2_300);
        let del = &r.criteria[1];
        assert_eq!(del.max, 15_000);
        assert_eq!(del.levels[0].label, "Excellent");
        assert_eq!(del.levels[1].description, "Steady.");
    }

    #[test]
    fn bad_score_names_the_row() {
        let table = t(&[&["Criterion", "Level", "Score"], &["Body", "Good", "lots"]]);
        let e = rubric_from(&table, &guess_mapping(&table[0]), "R").unwrap_err();
        assert!(e.contains("Row 2"));
    }

    #[test]
    fn reads_named_sheets() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("grading.xlsx");
        let rubric = t(&[&["My grading workbook"], &["Criterion", "Level", "Score"], &["Body", "Good", "4"]]);
        let comments = t(&[&["Code", "Text", "Criterion", "Level"], &["body", "  Support each point.  ", "Body", "Good"]]);
        office::write_xlsx_sheets(&p, &[("Rubric", &rubric), ("Canned comments", &comments)]).unwrap();
        let s = sheets(&p).unwrap();
        assert_eq!(s.iter().map(|x| (x.name.as_str(), x.kind.as_str())).collect::<Vec<_>>(), [("Rubric", "rubric"), ("Canned comments", "comments")]);
        assert_eq!(s[0].rows, 1);
        assert_eq!(comment_table(&p, "Canned comments").unwrap()[1][1], "  Support each point.  ");
        assert!(office::read_xlsx_sheet(&p, "Nope").is_err());
    }
}
