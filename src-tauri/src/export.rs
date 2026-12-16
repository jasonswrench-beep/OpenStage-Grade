// SPDX-License-Identifier: Apache-2.0
//! Grade files. A grade CSV is shaped by a profile file for one learning management system (see profiles/README.md); a class summary gives
//! each student's criterion scores and total, the criterion averages and the score distribution. Files are written only to the place the
//! instructor picks.

use crate::project::{err, Assignment, GradeSheet, Project, Result, Rubric, Student};
use crate::score::{self, format_milli, Milli};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub header: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub column_hint: String,
    pub delimiter: String,
    pub bom: bool,
    pub needs: Vec<String>,
    pub columns: Vec<Column>,
    #[serde(default)]
    pub pre_rows: Vec<Vec<String>>,
    #[serde(default)]
    pub end_row: Option<Vec<String>>,
}

const BUILT_IN: &[&str] = &[
    include_str!("../../profiles/canvas.json"),
    include_str!("../../profiles/d2l-brightspace.json"),
    include_str!("../../profiles/blackboard.json"),
    include_str!("../../profiles/moodle.json"),
];

/// The built-in profiles, then any in `extra_dir` (an instructor's own), which replace a built-in with the same id.
pub fn profiles(extra_dir: Option<&Path>) -> Vec<Profile> {
    let mut out: Vec<Profile> = BUILT_IN.iter().filter_map(|s| serde_json::from_str(s).ok()).collect();
    if let Some(dir) = extra_dir {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                if e.path().extension().is_some_and(|x| x == "json") {
                    if let Some(p) = std::fs::read_to_string(e.path()).ok().and_then(|s| serde_json::from_str::<Profile>(&s).ok()) {
                        out.retain(|q| q.id != p.id);
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

/// One student's result, ready for any export.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudentResult {
    pub student: Student,
    pub sheet: GradeSheet,
    /// The total after the assignment's rounding rule, or None if nothing is scored.
    pub score: Option<Milli>,
    pub possible: Milli,
    pub complete: bool,
    pub feedback: String,
}

/// Feedback text built from the rubric rows' comments and the additional comments, in rubric order.
pub fn feedback_text(rubric: &Rubric, sheet: &GradeSheet) -> String {
    let mut parts = Vec::new();
    for c in &rubric.criteria {
        let cid = c.id.unwrap_or_default();
        let row = |sid: i64| sheet.rows.iter().find(|r| r.criterion_id == cid && r.subrow_id == sid);
        if c.subrows.is_empty() {
            if let Some(r) = row(0) {
                let score = r.score.map(format_milli).unwrap_or_else(|| "not scored".into());
                let mut line = format!("{}: {} of {}.", c.title, score, format_milli(c.max));
                if !r.comment.is_empty() {
                    line.push(' ');
                    line.push_str(&crate::rich::plain(&r.comment));
                }
                parts.push(line);
            }
        } else {
            for s in &c.subrows {
                if let Some(r) = row(s.id.unwrap_or_default()) {
                    let score = r.score.map(format_milli).unwrap_or_else(|| "not scored".into());
                    let mut line = format!("{} {}. {}: {} of {}.", c.title, s.letter, s.title, score, format_milli(s.max));
                    if !r.comment.is_empty() {
                        line.push(' ');
                        line.push_str(&crate::rich::plain(&r.comment));
                    }
                    parts.push(line);
                }
            }
        }
    }
    if !sheet.additional.is_empty() {
        parts.push(crate::rich::plain(&sheet.additional));
    }
    parts.join("\n")
}

pub fn results(p: &Project, assignment: &Assignment) -> Result<(Rubric, Vec<StudentResult>)> {
    let rid = assignment.rubric_id.ok_or("This assignment has no rubric yet.")?;
    let rubric = p.rubric_get(rid)?;
    let mut out = Vec::new();
    for s in p.student_list()? {
        let sheet = p.grade_get(assignment.id, s.id.unwrap_or_default())?.recorded();
        let t = sheet.total.clone().unwrap_or_else(|| score::total(&[], rubric.weighted, score::Rounding::None));
        let any = sheet.any_scored();
        out.push(StudentResult {
            feedback: feedback_text(&rubric, &sheet),
            score: any.then_some(t.value),
            possible: t.possible,
            complete: t.complete && any,
            student: s,
            sheet,
        });
    }
    Ok((rubric, out))
}

fn fill(template: &str, s: &StudentResult, column: &str) -> String {
    let st = &s.student;
    let percent = match (s.score, s.possible) {
        (Some(v), p) if p > 0 => format_milli(((v as i128 * 100_000) / p as i128) as Milli),
        _ => String::new(),
    };
    let fields: [(&str, String); 14] = [
        ("{name}", st.name.clone()),
        ("{sortName}", if st.sort_name.is_empty() { st.name.clone() } else { st.sort_name.clone() }),
        ("{firstName}", st.first_name.clone()),
        ("{lastName}", st.last_name.clone()),
        ("{sisId}", st.sis_id.clone()),
        ("{email}", st.email.clone()),
        ("{username}", st.username.clone()),
        ("{lmsId}", st.lms_id.clone()),
        ("{section}", st.section.clone()),
        ("{score}", s.score.map(format_milli).unwrap_or_default()),
        ("{possible}", format_milli(s.possible)),
        ("{percent}", percent),
        ("{feedback}", s.feedback.clone()),
        ("{column}", column.to_string()),
    ];
    let mut out = template.to_string();
    for (k, v) in &fields {
        if out.contains(k) {
            if v.is_empty() && *k != "{column}" {
                return String::new();
            }
            out = out.replace(k, v);
        }
    }
    out
}

fn fill_plain(template: &str, column: &str, possible: Milli) -> String {
    template.replace("{column}", column).replace("{possible}", &format_milli(possible))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReport {
    pub path: String,
    pub rows: usize,
    pub unscored: Vec<String>,
    pub incomplete: Vec<String>,
    pub missing_ids: Vec<String>,
}

pub fn grade_csv(p: &Project, assignment: &Assignment, profile: &Profile, column: &str, out: &Path) -> Result<ExportReport> {
    let column = if column.trim().is_empty() { assignment.name.as_str() } else { column.trim() };
    let (_rubric, res) = results(p, assignment)?;
    let possible = res.first().map(|r| r.possible).unwrap_or(0);
    let delim = if profile.delimiter == "\t" { b'\t' } else { b',' };
    let mut buf: Vec<u8> = Vec::new();
    if profile.bom {
        buf.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    let mut report = ExportReport { path: out.to_string_lossy().into_owned(), rows: 0, unscored: vec![], incomplete: vec![], missing_ids: vec![] };
    {
        let mut w = csv::WriterBuilder::new().delimiter(delim).terminator(csv::Terminator::CRLF).from_writer(&mut buf);
        w.write_record(profile.columns.iter().map(|c| fill_plain(&c.header, column, possible))).map_err(err)?;
        for row in &profile.pre_rows {
            w.write_record(row.iter().map(|v| fill_plain(v, column, possible))).map_err(err)?;
        }
        for r in &res {
            let st = &r.student;
            let has = |f: &str| match f {
                "lmsId" => !st.lms_id.is_empty(),
                "sisId" => !st.sis_id.is_empty(),
                "email" => !st.email.is_empty(),
                "username" => !st.username.is_empty(),
                _ => true,
            };
            if !profile.needs.is_empty() && !profile.needs.iter().any(|f| has(f)) {
                report.missing_ids.push(st.name.clone());
            }
            if r.score.is_none() {
                report.unscored.push(st.name.clone());
            } else if !r.complete {
                report.incomplete.push(st.name.clone());
            }
            w.write_record(profile.columns.iter().map(|c| fill(&c.value, r, column))).map_err(err)?;
            report.rows += 1;
        }
        if let Some(row) = &profile.end_row {
            w.write_record(row.iter().map(|v| fill_plain(v, column, possible))).map_err(err)?;
        }
        w.flush().map_err(err)?;
    }
    std::fs::write(out, buf).map_err(err)?;
    Ok(report)
}

/// The class summary as CSV: one row per student with every scored row and the total, then criterion averages and a distribution.
pub fn summary_csv(p: &Project, assignment: &Assignment, out: &Path) -> Result<()> {
    let (rubric, res) = results(p, assignment)?;
    let mut cols: Vec<(String, i64, i64, Milli)> = Vec::new(); // header, criterion, subrow, max
    for c in &rubric.criteria {
        let cid = c.id.unwrap_or_default();
        if c.subrows.is_empty() {
            cols.push((c.title.clone(), cid, 0, c.max));
        } else {
            for s in &c.subrows {
                cols.push((format!("{} {}. {}", c.title, s.letter, s.title), cid, s.id.unwrap_or_default(), s.max));
            }
        }
    }
    let mut buf = vec![0xEF, 0xBB, 0xBF];
    {
        let mut w = csv::WriterBuilder::new().flexible(true).terminator(csv::Terminator::CRLF).from_writer(&mut buf);
        let mut header = vec!["Student".to_string(), "Student ID".to_string()];
        header.extend(cols.iter().map(|c| format!("{} ({})", c.0, format_milli(c.3))));
        header.push(if rubric.weighted { "Total (%)".into() } else { format!("Total ({})", format_milli(res.first().map(|r| r.possible).unwrap_or(0))) });
        w.write_record(&header).map_err(err)?;
        let mut sums: Vec<(i128, i64)> = vec![(0, 0); cols.len() + 1];
        let mut totals: Vec<(Milli, Milli)> = Vec::new();
        for r in &res {
            let mut rec = vec![r.student.name.clone(), r.student.sis_id.clone()];
            for (i, c) in cols.iter().enumerate() {
                let v = r.sheet.rows.iter().find(|x| x.criterion_id == c.1 && x.subrow_id == c.2).and_then(|x| x.score);
                if let Some(v) = v {
                    sums[i].0 += v as i128;
                    sums[i].1 += 1;
                }
                rec.push(v.map(format_milli).unwrap_or_default());
            }
            if let Some(v) = r.score {
                sums[cols.len()].0 += v as i128;
                sums[cols.len()].1 += 1;
                totals.push((v, r.possible));
            }
            rec.push(r.score.map(format_milli).unwrap_or_default());
            w.write_record(&rec).map_err(err)?;
        }
        let mut avg = vec!["Average".to_string(), String::new()];
        avg.extend(sums.iter().map(|(s, n)| if *n == 0 { String::new() } else { score::format_fixed((*s / *n as i128) as Milli, 2) }));
        w.write_record(&avg).map_err(err)?;
        w.write_record([""]).map_err(err)?;
        w.write_record(["Score band (percent of possible)", "Students"]).map_err(err)?;
        for (label, n) in distribution(&totals) {
            w.write_record([label, n.to_string()]).map_err(err)?;
        }
        w.flush().map_err(err)?;
    }
    std::fs::write(out, buf).map_err(err)
}

/// Counts of totals in bands of ten percentage points, from "90 to 100" down to "below 60".
pub fn distribution(totals: &[(Milli, Milli)]) -> Vec<(String, usize)> {
    let bands = [(90, "90 to 100"), (80, "80 to 89.99"), (70, "70 to 79.99"), (60, "60 to 69.99"), (0, "below 60")];
    let mut counts = [0usize; 5];
    for &(v, p) in totals {
        if p <= 0 {
            continue;
        }
        let pct = v as f64 * 100.0 / p as f64;
        let i = bands.iter().position(|(lo, _)| pct >= *lo as f64).unwrap_or(4);
        counts[i] += 1;
    }
    bands.iter().zip(counts).map(|((_, l), n)| (l.to_string(), n)).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::project::{Criterion, Level, Subrow};

    pub(crate) fn setup() -> (tempfile::TempDir, Project, Assignment) {
        let d = tempfile::tempdir().unwrap();
        let mut p = Project::create(&d.path().join("c"), "Course").unwrap();
        let lv = |s: Milli| Level { id: None, label: format_milli(s), score: s, description: String::new() };
        let r = p
            .rubric_save(&Rubric {
                id: None,
                name: "R".into(),
                weighted: false,
                criteria: vec![
                    Criterion { id: None, title: "Content".into(), description: String::new(), max: 10_000, weight: None, levels: vec![lv(10_000), lv(7_500)], subrows: vec![] },
                    Criterion {
                        id: None,
                        title: "Style".into(),
                        description: String::new(),
                        max: 10_000,
                        weight: None,
                        levels: vec![],
                        subrows: vec![
                            Subrow { id: None, letter: "A".into(), title: "Clarity".into(), max: 5_000, levels: vec![] },
                            Subrow { id: None, letter: "B".into(), title: "Mechanics".into(), max: 5_000, levels: vec![] },
                        ],
                    },
                ],
            })
            .unwrap();
        let a = p.assignment_create("Essay 1", r.id).unwrap();
        let s1 = p.student_save(&Student { first_name: "Ada".into(), last_name: "Quill".into(), sis_id: "1".into(), lms_id: "501".into(), email: "a@example.edu".into(), username: "aquill".into(), ..Default::default() }).unwrap();
        p.student_save(&Student { first_name: "Bo".into(), last_name: "Reyes".into(), email: "b@example.edu".into(), ..Default::default() }).unwrap();
        let c = &r.criteria;
        p.grade_set_score(a.id, s1, c[0].id.unwrap(), 0, c[0].levels[1].id, None).unwrap();
        p.grade_set_comment(a.id, s1, c[0].id.unwrap(), 0, "Good, \"clear\" points").unwrap();
        p.grade_set_score(a.id, s1, c[1].id.unwrap(), c[1].subrows[0].id.unwrap(), None, Some(4_000)).unwrap();
        p.grade_set_score(a.id, s1, c[1].id.unwrap(), c[1].subrows[1].id.unwrap(), None, Some(4_250)).unwrap();
        p.grade_set_additional(a.id, s1, "Nice work overall.").unwrap();
        (d, p, a)
    }

    #[test]
    fn every_profile_writes() {
        let (d, p, a) = setup();
        let ps = profiles(None);
        assert_eq!(ps.len(), 4);
        for prof in &ps {
            let out = d.path().join(format!("{}.csv", prof.id));
            let rep = grade_csv(&p, &a, prof, "Essay 1 (77)", &out).unwrap();
            assert_eq!(rep.rows, 2);
            assert_eq!(rep.unscored, vec!["Bo Reyes"]);
            let text = String::from_utf8(std::fs::read(&out).unwrap()).unwrap();
            assert!(text.contains("15.75"), "{}: {text}", prof.id);
        }
        let canvas = String::from_utf8(std::fs::read(d.path().join("canvas.csv")).unwrap()).unwrap();
        let lines: Vec<&str> = canvas.trim_start_matches('\u{feff}').lines().collect();
        assert_eq!(lines[0], "Student,ID,SIS User ID,SIS Login ID,Section,Essay 1 (77)");
        assert_eq!(lines[1], "    Points Possible,,,,,20");
        assert_eq!(lines[2], "\"Quill, Ada\",501,1,a@example.edu,,15.75");
        let d2l = String::from_utf8(std::fs::read(d.path().join("d2l-brightspace.csv")).unwrap()).unwrap();
        assert!(d2l.starts_with("OrgDefinedId,Username,Essay 1 (77) Points Grade,End-of-Line Indicator\r\n1,#aquill,15.75,#\r\n,,,#"));
        let moodle = String::from_utf8(std::fs::read(d.path().join("moodle.csv")).unwrap()).unwrap();
        assert!(moodle.contains("Content: 7.5 of 10. Good, \"\"clear\"\" points"));
        assert!(moodle.contains("Style A. Clarity: 4 of 5."));
        assert!(moodle.contains("Nice work overall."));
    }

    #[test]
    fn summary_and_distribution() {
        let (d, p, a) = setup();
        let out = d.path().join("s.csv");
        summary_csv(&p, &a, &out).unwrap();
        let text = String::from_utf8(std::fs::read(&out).unwrap()).unwrap();
        assert!(text.contains("Content (10),Style A. Clarity (5),Style B. Mechanics (5),Total (20)"));
        assert!(text.contains("Ada Quill,1,7.5,4,4.25,15.75"));
        let dist = distribution(&[(19_000, 20_000), (15_750, 20_000), (10_000, 20_000)]);
        assert_eq!(dist[0].1, 1);
        assert_eq!(dist[2].1, 1);
        assert_eq!(dist[4].1, 1);
    }
}
