// SPDX-License-Identifier: Apache-2.0
//! The built-in comment catalog: reviewed feedback comments shipped with the app, in subjects (Grammar, Argument, APA Style, MLA Style,
//! Chicago Style, Turabian, General) and sections. Jason's file, `templates/comment-catalog.csv` (columns ID, Subject, Section, Issue, Student comment).
//! General holds the shorter all-purpose comments (praise, next steps, course policy, speeches and common problems) that once shipped as
//! a separate starter file.
//!
//! Each course holds its own copy of every catalog comment (see `Project::catalog_sync`), so uses, ties to rubric levels and the
//! instructor's own edits live with the course. The text a student receives is always the course copy, byte for byte.

use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;

const CATALOG_CSV: &str = include_str!("../../templates/comment-catalog.csv");
const PALETTE_MAP_CSV: &str = include_str!("../../templates/apa-palette-map.csv");

/// The subjects in menu order, with the note shown for a subject whose comments cannot be used yet.
const SUBJECTS: &[(&str, Option<&str>)] = &[
    ("Grammar", None),
    ("Argument", None),
    ("APA Style", None),
    ("MLA Style", None),
    ("Chicago Style", None),
    ("Turabian", None),
    ("General", None),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Stable catalog identity, such as APA-104. The shortcut is the same in lower case (/apa-104).
    pub id: String,
    pub subject: String,
    pub section: String,
    /// Short label shown in menus and lists.
    pub issue: String,
    /// The complete student-facing comment, with its reading pointer.
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub name: String,
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subject {
    pub name: String,
    /// Set while the subject's comments cannot be inserted, for example "Awaiting new edition".
    pub pending: Option<String>,
    pub sections: Vec<Section>,
}

fn parse() -> Vec<Entry> {
    let mut rdr = csv::ReaderBuilder::new().from_reader(CATALOG_CSV.as_bytes());
    rdr.records()
        .map(|r| {
            let r = r.expect("templates/comment-catalog.csv is valid CSV");
            Entry { id: r[0].to_string(), subject: r[1].to_string(), section: r[2].to_string(), issue: r[3].to_string(), text: r[4].to_string() }
        })
        .collect()
}

/// Every catalog comment, in file order. A subject marked pending contributes none.
pub fn entries() -> &'static [Entry] {
    static E: OnceLock<Vec<Entry>> = OnceLock::new();
    E.get_or_init(|| {
        let pending: Vec<&str> = SUBJECTS.iter().filter(|s| s.1.is_some()).map(|s| s.0).collect();
        parse().into_iter().filter(|e| !pending.contains(&e.subject.as_str())).collect()
    })
}

pub fn get(id: &str) -> Option<&'static Entry> {
    static BY_ID: OnceLock<HashMap<String, usize>> = OnceLock::new();
    let m = BY_ID.get_or_init(|| entries().iter().enumerate().map(|(i, e)| (e.id.to_uppercase(), i)).collect());
    m.get(&id.to_uppercase()).map(|&i| &entries()[i])
}

/// The subjects in menu order, each with its sections in file order. Built from the records, so a new section needs no code change.
pub fn subjects() -> Vec<Subject> {
    SUBJECTS
        .iter()
        .map(|(name, pending)| {
            let mut sections: Vec<Section> = Vec::new();
            for e in entries().iter().filter(|e| e.subject == *name) {
                match sections.iter_mut().find(|s| s.name == e.section) {
                    Some(s) => s.ids.push(e.id.clone()),
                    None => sections.push(Section { name: e.section.clone(), ids: vec![e.id.clone()] }),
                }
            }
            Subject { name: name.to_string(), pending: pending.map(str::to_string), sections }
        })
        .collect()
}

/// A short fingerprint of the shipped catalog, so a course is brought up to date only when the catalog changed.
pub fn fingerprint() -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in CATALOG_CSV.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// The reviewed catalog comment for each APA 7 review finding (by its palette code). A finding with no entry here has no student-facing
/// text: it is shown to the instructor for review and is never inserted or written into a student's copy.
pub fn palette_map() -> &'static HashMap<String, String> {
    static M: OnceLock<HashMap<String, String>> = OnceLock::new();
    M.get_or_init(|| {
        let mut rdr = csv::ReaderBuilder::new().from_reader(PALETTE_MAP_CSV.as_bytes());
        rdr.records()
            .filter_map(|r| r.ok())
            .filter(|r| r.len() >= 2 && !r[1].trim().is_empty())
            .map(|r| (r[0].trim().to_string(), r[1].trim().to_uppercase()))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_catalog_has_every_subject_and_unique_ids() {
        let e = entries();
        assert_eq!(e.len(), 710);
        let count = |s: &str| e.iter().filter(|x| x.subject == s).count();
        assert_eq!(
            (count("Grammar"), count("Argument"), count("APA Style"), count("MLA Style"), count("Chicago Style"), count("Turabian"), count("General")),
            (156, 89, 176, 41, 123, 63, 62)
        );
        let ids: HashSet<String> = e.iter().map(|x| x.id.to_uppercase()).collect();
        assert_eq!(ids.len(), e.len(), "catalog IDs are unique");
        let subs = subjects();
        assert_eq!(subs.iter().map(|s| s.sections.len()).collect::<Vec<_>>(), vec![8, 8, 11, 4, 12, 4, 13]);
        assert!(subs.iter().all(|s| s.pending.is_none()), "every subject has its comments");
        for x in e {
            assert!(!x.id.is_empty() && !x.issue.is_empty() && !x.text.is_empty() && !x.section.is_empty(), "{} is complete", x.id);
            assert!(!x.text.contains(&x.id) && !x.text.to_lowercase().contains(&x.id.to_lowercase()), "{} keeps its ID out of the student text", x.id);
            assert!(SUBJECTS.iter().any(|s| s.0 == x.subject), "{} has a known subject", x.id);
            assert!(!x.text.contains('\u{2014}'), "{} has no em dash", x.id);
        }
        assert!(get("apa-104").unwrap().text.ends_with("See APA Style Manual, sections 8.25\u{2013}8.26 (7th ed.)."));
        assert_eq!(get("ARG-001").unwrap().section, "Thesis and scope");
        assert_eq!(get("gen-001").map(|e| (e.section.as_str(), e.issue.as_str())), Some(("Thesis", "Strong thesis")));
        assert_eq!(get("GEN-062").unwrap().section, "Speeches");
        assert_eq!(get("chi-001").map(|e| (e.subject.as_str(), e.section.as_str())), Some(("Chicago Style", "Choosing and tracing sources")));
        assert_eq!(get("TUR-031").unwrap().subject, "Turabian");
    }

    #[test]
    fn style_comments_point_to_their_manual() {
        for x in entries() {
            match x.subject.as_str() {
                "APA Style" => assert!(x.text.contains("APA Style Manual, section"), "{} names the APA Style Manual and a section", x.id),
                "MLA Style" => assert!(x.text.contains("MLA Handbook, section") && x.text.contains("9th ed."), "{} names the MLA Handbook", x.id),
                "Chicago Style" => assert!(x.text.contains("See Chicago Manual of Style, 18th edition, section"), "{} names the Chicago Manual, 18th edition", x.id),
                "Turabian" => assert!(x.text.contains("See Turabian Manual, 10th edition, section"), "{} names Turabian, 10th edition", x.id),
                "Grammar" => assert!(x.text.contains("The Blue Book") || x.text.contains("The Elements of Style"), "{} keeps a reading pointer", x.id),
                _ => {}
            }
        }
        // The workbook's final round adds Oxford grammar pointers after the Blue Book and Strunk and White ones.
        let oxford = entries().iter().filter(|x| x.text.contains("Also see Oxford Modern English Grammar")).count();
        assert_eq!(oxford, 83);
        assert!(get("GR-001").unwrap().text.ends_with("Also see Oxford Modern English Grammar, section 7.1."));
    }

    #[test]
    fn every_chicago_and_turabian_rule_reaches_a_comment_of_its_manual() {
        for r in chicago18::RULES {
            assert_eq!(get(r.comment).map(|e| e.subject.as_str()), Some("Chicago Style"), "{} names {}", r.id, r.comment);
        }
        for r in turabian10::RULES {
            assert_eq!(get(r.comment).map(|e| e.subject.as_str()), Some("Turabian"), "{} names {}", r.id, r.comment);
        }
    }

    #[test]
    fn every_mapped_apa_finding_reaches_an_apa_comment() {
        let codes: HashSet<String> = apa7::palette().into_iter().map(|p| p.code).collect();
        for (code, id) in palette_map() {
            assert!(codes.contains(code), "{code} is an APA review code");
            assert!(matches!(get(id).map(|e| e.subject.as_str()), Some("APA Style" | "Grammar")), "{code} maps to an APA Style or Grammar comment");
        }
        assert_eq!(palette_map().get("apa-missing-ref").map(String::as_str), Some("APA-115"));
        assert_eq!(palette_map().get("apa-uncited-ref").map(String::as_str), Some("APA-116"));
        // APA-135 is about title case and italics in general, not the italic comma, so that finding suggests no comment (2026-12-17).
        assert_eq!(palette_map().get("apa-journal-comma"), None);
    }
}
