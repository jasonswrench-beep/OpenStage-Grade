// SPDX-License-Identifier: Apache-2.0
//! Answer-sheet scores from OpenAssess. OpenAssess writes a results workbook (a "Scores" sheet) and the same sheet as a CSV: one row to a
//! scanned sheet, with its number, its version, a Name column the instructor fills in (OpenAssess never reads names), one column per
//! question, then Earned, Possible, Percent and Settled. Grade reads the sheet number, the name, Earned, Possible and Settled, matches each
//! row to a student by the name or ID typed in the Name column, and scales Earned of Possible to the maximum of one rubric row.
//!
//! Nothing here writes: matching proposes, and the instructor confirms in a review before any score is saved.

use std::path::Path;

use serde::Serialize;

use crate::project::{Result, Student};
use crate::score::{parse_milli, Milli};

/// One row of the Scores sheet.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SheetRow {
    /// The sheet number OpenAssess gave the scan, as written.
    pub sheet: String,
    /// What the instructor typed in the Name column (a name or a student ID), trimmed.
    pub name: String,
    pub earned: Milli,
    pub possible: Milli,
    /// False when OpenAssess left questions on the sheet unsettled; its note says which.
    pub settled: bool,
    pub note: String,
}

/// A row and the students it may belong to.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    #[serde(flatten)]
    pub row: SheetRow,
    /// The student the row matches, when exactly one does.
    pub student_id: Option<i64>,
    /// Every student the name matched, when more than one did.
    pub candidates: Vec<i64>,
}

fn norm(h: &str) -> String {
    h.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Reads the Scores sheet of an OpenAssess results workbook (.xlsx) or its CSV.
pub fn read_scores(path: &Path) -> Result<Vec<SheetRow>> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let table: Vec<Vec<String>> = match ext.as_str() {
        "xlsx" => {
            let sheets = crate::office::xlsx_sheets(path)?;
            let name = sheets.iter().find(|s| norm(&s.0) == "scores").or(sheets.first()).map(|s| s.0.clone()).ok_or("The workbook has no sheets.")?;
            crate::office::read_xlsx_sheet(path, &name)?
        }
        "csv" | "txt" => {
            let (headers, rows) = crate::roster::read_csv(path)?;
            std::iter::once(headers).chain(rows).collect()
        }
        _ => return Err("Choose the OpenAssess results workbook (.xlsx) or its scores CSV.".into()),
    };
    rows_from(&table)
}

pub fn rows_from(table: &[Vec<String>]) -> Result<Vec<SheetRow>> {
    let Some(header) = table.first() else {
        return Err("The file is empty.".into());
    };
    let col = |want: &str| header.iter().position(|h| norm(h) == want);
    let (Some(earned), Some(possible)) = (col("earned"), col("possible")) else {
        return Err("This does not look like OpenAssess scores: it needs Earned and Possible columns. Use the Scores sheet of the results workbook, or the scores CSV.".into());
    };
    let (sheet, name, settled) = (col("sheet"), col("name"), col("settled"));
    let cell = |r: &Vec<String>, i: Option<usize>| i.and_then(|i| r.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
    let mut out = Vec::new();
    for (n, r) in table.iter().enumerate().skip(1) {
        if r.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let sheet_no = cell(r, sheet);
        let label = if sheet_no.is_empty() { format!("row {}", n + 1) } else { format!("sheet {sheet_no}") };
        let e = parse_milli(&cell(r, Some(earned))).ok_or_else(|| format!("The Earned score on {label} is not a number."))?;
        let p = parse_milli(&cell(r, Some(possible))).ok_or_else(|| format!("The Possible score on {label} is not a number."))?;
        if p <= 0 {
            return Err(format!("The Possible score on {label} is zero, so it cannot be scaled."));
        }
        let s = cell(r, settled);
        let is_settled = s.is_empty() || norm(&s) == "yes";
        out.push(SheetRow {
            sheet: if sheet_no.is_empty() { (n + 1).to_string() } else { sheet_no },
            name: cell(r, name).split_whitespace().collect::<Vec<_>>().join(" "),
            earned: e,
            possible: p,
            settled: is_settled,
            note: if is_settled { String::new() } else { s },
        });
    }
    if out.is_empty() {
        return Err("The file has no score rows.".into());
    }
    Ok(out)
}

/// Earned of Possible, scaled to `max` and rounded to the nearest thousandth (halves away from zero). Never above `max` unless the
/// sheet itself is above its possible (extra credit), which is kept.
pub fn scale(earned: Milli, possible: Milli, max: Milli) -> Milli {
    let num = earned as i128 * max as i128;
    let den = possible.max(1) as i128;
    let r = ((2 * num.abs() + den) / (2 * den)) as Milli;
    if num < 0 { -r } else { r }
}

/// The ways a student can be named in the Name column, normalised.
fn keys(s: &Student) -> Vec<String> {
    let mut k = vec![
        s.name.clone(),
        s.sort_name.clone(),
        format!("{} {}", s.first_name, s.last_name),
        format!("{} {}", s.last_name, s.first_name),
        s.sis_id.clone(),
        s.username.clone(),
        s.email.clone(),
        s.lms_id.clone(),
    ];
    if let Some((user, _)) = s.email.split_once('@') {
        k.push(user.to_string());
    }
    let mut k: Vec<String> = k.iter().map(|x| norm(x)).filter(|x| !x.is_empty()).collect();
    k.sort();
    k.dedup();
    k
}

/// Proposes a student for each row. A row matches when its Name cell equals one of a student's names or IDs (ignoring case, spaces and
/// punctuation). A row that matches no one, or more than one student, is left for the instructor to settle. When two rows match the same
/// student, both are left to settle, since one of them is wrong.
pub fn propose(rows: Vec<SheetRow>, students: &[Student]) -> Vec<Proposal> {
    let index: Vec<(i64, Vec<String>)> = students.iter().filter_map(|s| s.id.map(|id| (id, keys(s)))).collect();
    let mut out: Vec<Proposal> = rows
        .into_iter()
        .map(|row| {
            let want = norm(&row.name);
            let hits: Vec<i64> = if want.is_empty() { Vec::new() } else { index.iter().filter(|(_, k)| k.contains(&want)).map(|(id, _)| *id).collect() };
            match hits.as_slice() {
                [one] => Proposal { row, student_id: Some(*one), candidates: Vec::new() },
                _ => Proposal { row, student_id: None, candidates: if hits.len() > 1 { hits } else { Vec::new() } },
            }
        })
        .collect();
    let mut seen = std::collections::HashMap::<i64, usize>::new();
    for p in &out {
        if let Some(id) = p.student_id {
            *seen.entry(id).or_default() += 1;
        }
    }
    for p in &mut out {
        if let Some(id) = p.student_id {
            if seen[&id] > 1 {
                p.candidates = vec![id];
                p.student_id = None;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(id: i64, first: &str, last: &str, sis: &str, email: &str) -> Student {
        Student {
            id: Some(id),
            name: format!("{first} {last}"),
            sort_name: format!("{last}, {first}"),
            first_name: first.into(),
            last_name: last.into(),
            sis_id: sis.into(),
            email: email.into(),
            username: String::new(),
            lms_id: String::new(),
            section: String::new(),
        }
    }

    fn t(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect()
    }

    #[test]
    fn reads_the_openassess_scores_sheet() {
        let table = t(&[
            &["Sheet", "Version", "Name", "1", "2", "Earned", "Possible", "Percent", "Settled"],
            &["1", "A", "Ada Park", "B", "C", "17.5", "20", "87.5", "Yes"],
            &["2", "B", "", "A", "?", "9", "20", "45", "No: 1 question not settled"],
            &["", "", "", "", "", "", "", "", ""],
        ]);
        let rows = rows_from(&table).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], SheetRow { sheet: "1".into(), name: "Ada Park".into(), earned: 17_500, possible: 20_000, settled: true, note: String::new() });
        assert!(!rows[1].settled);
        assert_eq!(rows[1].note, "No: 1 question not settled");
        assert!(rows_from(&t(&[&["Sheet", "Name", "Score"], &["1", "x", "3"]])).unwrap_err().contains("Earned and Possible"));
        assert!(rows_from(&t(&[&["Earned", "Possible"], &["3", "0"]])).unwrap_err().contains("zero"));
    }

    #[test]
    fn scaling_rounds_to_the_nearest_thousandth() {
        assert_eq!(scale(18_000, 20_000, 30_000), 27_000);
        assert_eq!(scale(17_500, 20_000, 30_000), 26_250);
        assert_eq!(scale(1_000, 3_000, 10_000), 3_333);
        assert_eq!(scale(2_000, 3_000, 10_000), 6_667);
        assert_eq!(scale(0, 20_000, 30_000), 0);
        assert_eq!(scale(21_000, 20_000, 10_000), 10_500);
        assert_eq!(scale(-1_000, 3_000, 10_000), -3_333);
        assert_eq!(scale(1, 2_000, 1_000), 1); // 0.5 thousandth rounds away from zero
    }

    #[test]
    fn matching_by_name_or_id_and_ambiguity_left_to_settle() {
        let students = vec![
            st(1, "Ada", "Park", "S-0418", "apark@school.edu"),
            st(2, "Ben", "Ortiz", "S-5561", "bortiz@school.edu"),
            st(3, "Ben", "Ortiz", "S-7302", "bortiz2@school.edu"),
        ];
        let row = |name: &str| SheetRow { sheet: "1".into(), name: name.into(), earned: 1, possible: 1, settled: true, note: String::new() };
        let p = propose(vec![row("park, ada"), row("S-5561"), row("Ben Ortiz"), row(""), row("Cy Wu"), row("apark")], &students);
        assert_eq!(p[0].student_id, None, "Ada appears twice (by name and by e-mail name), so both are left to settle");
        assert_eq!(p[0].candidates, vec![1]);
        assert_eq!(p[5].candidates, vec![1]);
        assert_eq!(p[1].student_id, Some(2));
        assert_eq!(p[2].student_id, None);
        assert_eq!(p[2].candidates, vec![2, 3]);
        assert_eq!((p[3].student_id, p[3].candidates.len()), (None, 0));
        assert_eq!((p[4].student_id, p[4].candidates.len()), (None, 0));
        let p = propose(vec![row("Ada  Park")], &students);
        assert_eq!(p[0].student_id, Some(1));
    }
}
