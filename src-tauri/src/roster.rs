// SPDX-License-Identifier: Apache-2.0
//! Roster import from CSV. The file's columns are shown with a guessed mapping (name, first, last, ID, email, username, LMS ID, section),
//! which the instructor confirms or changes. Gradebook exports from learning management systems work the same way: their columns are just
//! mapped. Rows that are clearly not students (a "Points Possible" row, test students) are skipped.

use crate::project::{err, Result, Student};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mapping {
    pub name: Option<usize>,
    pub first_name: Option<usize>,
    pub last_name: Option<usize>,
    pub sis_id: Option<usize>,
    pub email: Option<usize>,
    pub username: Option<usize>,
    pub lms_id: Option<usize>,
    pub section: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub headers: Vec<String>,
    pub sample: Vec<Vec<String>>,
    pub rows: usize,
    pub mapping: Mapping,
}

pub fn read_csv(path: &Path) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let bytes = std::fs::read(path).map_err(err)?;
    let text = decode(&bytes);
    let delim = if text.lines().next().map(|l| l.matches('\t').count() > l.matches(',').count()).unwrap_or(false) { b'\t' } else { b',' };
    let mut rdr = csv::ReaderBuilder::new().delimiter(delim).flexible(true).has_headers(true).from_reader(text.as_bytes());
    let headers: Vec<String> = rdr.headers().map_err(err)?.iter().map(|h| h.trim().to_string()).collect();
    let mut rows = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(err)?;
        let row: Vec<String> = rec.iter().map(|v| v.trim().to_string()).collect();
        if row.iter().all(|v| v.is_empty()) {
            continue;
        }
        rows.push(row);
    }
    Ok((headers, rows))
}

/// UTF-8 (with or without a byte-order mark), UTF-16 with a mark, or else Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        return String::from_utf16_lossy(&units);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| cp1252(b)).collect(),
    }
}

fn cp1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019,
        0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    if (0x80..0xA0).contains(&b) {
        char::from_u32(HIGH[(b - 0x80) as usize] as u32).unwrap_or('?')
    } else {
        b as char
    }
}

fn norm(h: &str) -> String {
    h.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

pub fn guess(headers: &[String]) -> Mapping {
    let find = |names: &[&str]| headers.iter().position(|h| names.contains(&norm(h).as_str()));
    let mut m = Mapping {
        name: find(&["student", "name", "studentname", "fullname", "displayname"]),
        first_name: find(&["first", "firstname", "givenname", "preferredname"]),
        last_name: find(&["last", "lastname", "surname", "familyname"]),
        sis_id: find(&["sisuserid", "studentid", "id", "idnumber", "orgdefinedid", "studentnumber", "sisid", "schoolid"]),
        email: find(&["email", "emailaddress", "sisloginid", "mail"]),
        username: find(&["username", "loginid", "user", "netid"]),
        lms_id: None,
        section: find(&["section", "sections", "group"]),
    };
    // Canvas exports have both "ID" (the LMS's own number) and "SIS User ID"; keep them apart.
    let canvas_id = headers.iter().position(|h| norm(h) == "id");
    let sis = headers.iter().position(|h| norm(h) == "sisuserid");
    if let (Some(c), Some(s)) = (canvas_id, sis) {
        m.lms_id = Some(c);
        m.sis_id = Some(s);
    }
    if m.email == m.username {
        m.username = None;
    }
    m
}

pub fn preview(path: &Path) -> Result<Preview> {
    let (headers, rows) = read_csv(path)?;
    let mapping = guess(&headers);
    Ok(Preview { sample: rows.iter().take(5).cloned().collect(), rows: rows.len(), headers, mapping })
}

fn skip_row(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    n.is_empty() || n.contains("points possible") || n == "test student" || n.starts_with("student, test") || n.starts_with("muted")
}

/// Turns CSV rows into students with the confirmed mapping. "Last, First" in a single name column is split for sorting.
pub fn to_students(rows: &[Vec<String>], m: &Mapping) -> Vec<Student> {
    let get = |row: &Vec<String>, i: Option<usize>| i.and_then(|i| row.get(i)).cloned().unwrap_or_default();
    let mut out = Vec::new();
    for row in rows {
        let mut s = Student {
            name: get(row, m.name),
            first_name: get(row, m.first_name),
            last_name: get(row, m.last_name),
            sis_id: get(row, m.sis_id),
            email: get(row, m.email),
            username: get(row, m.username),
            lms_id: get(row, m.lms_id),
            section: get(row, m.section),
            ..Default::default()
        };
        if let Some((last, first)) = s.name.split_once(',') {
            if s.first_name.is_empty() && s.last_name.is_empty() {
                s.last_name = last.trim().to_string();
                s.first_name = first.trim().to_string();
            }
            s.sort_name = s.name.clone();
            s.name = format!("{} {}", first.trim(), last.trim());
        }
        if s.name.is_empty() {
            s.name = format!("{} {}", s.first_name, s.last_name).trim().to_string();
        }
        if s.sort_name.is_empty() && !s.last_name.is_empty() {
            s.sort_name = format!("{}, {}", s.last_name, s.first_name);
        }
        if skip_row(&s.name) {
            continue;
        }
        out.push(s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_export_maps_and_skips_points_row() {
        let headers: Vec<String> = ["Student", "ID", "SIS User ID", "SIS Login ID", "Section", "Essay 1 (123)"].iter().map(|s| s.to_string()).collect();
        let m = guess(&headers);
        assert_eq!((m.name, m.lms_id, m.sis_id, m.email, m.section), (Some(0), Some(1), Some(2), Some(3), Some(4)));
        let rows = vec![
            vec!["    Points Possible".into(), "".into(), "".into(), "".into(), "".into(), "100".into()],
            vec!["Quill, Ada".into(), "555".into(), "A1001".into(), "aquill@example.edu".into(), "01".into(), "".into()],
            vec!["Student, Test".into(), "999".into(), "".into(), "".into(), "".into(), "".into()],
        ];
        let s = to_students(&rows, &m);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].name, "Ada Quill");
        assert_eq!(s[0].sort_name, "Quill, Ada");
        assert_eq!(s[0].lms_id, "555");
        assert_eq!(s[0].sis_id, "A1001");
    }

    #[test]
    fn simple_roster_and_encodings() {
        let headers: Vec<String> = ["First Name", "Last Name", "Student ID", "Email"].iter().map(|s| s.to_string()).collect();
        let m = guess(&headers);
        assert_eq!((m.first_name, m.last_name, m.sis_id, m.email), (Some(0), Some(1), Some(2), Some(3)));
        let s = to_students(&[vec!["Bo".into(), "Reyes".into(), "7".into(), "b@example.edu".into()]], &m);
        assert_eq!(s[0].name, "Bo Reyes");
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, b'a']), "a");
        assert_eq!(decode(&[b'J', 0xF6, b'r', b'g']), "J\u{f6}rg");
        assert_eq!(decode(&[0x93, b'q', 0x94]), "\u{201c}q\u{201d}");
    }

    #[test]
    fn reads_file_with_tabs() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("r.csv");
        std::fs::write(&p, "Name\tEmail\nAda Quill\ta@example.edu\n\n").unwrap();
        let pr = preview(&p).unwrap();
        assert_eq!(pr.headers, vec!["Name", "Email"]);
        assert_eq!(pr.rows, 1);
    }
}
