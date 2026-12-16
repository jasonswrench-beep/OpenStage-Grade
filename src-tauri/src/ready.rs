// SPDX-License-Identifier: Apache-2.0
//! Ready to return: what is unfinished in an assignment, student by student, so it is seen before anything is handed back. This only reads
//! the course; the window puts it into words and looks for a classmate's name in the feedback.

use crate::project::{Project, Result};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Paper {
    pub work_id: i64,
    /// Comments and edits on the paper. None for a kind of file that cannot carry them, such as a recording.
    pub marks: Option<usize>,
    /// Style comments put on with the whole class's, where the paper has not been opened since.
    pub unread: usize,
}

/// Something written for the student, and where it stands.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Said {
    pub place: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyRow {
    pub student_id: i64,
    /// Whether anything is scored.
    pub scored: bool,
    /// The rows of the read that goes to the gradebook that have no score. Empty when a final score was typed instead.
    pub unscored: Vec<String>,
    /// The student's total is to be a final score typed by hand, and none is typed.
    pub no_final: bool,
    pub papers: Vec<Paper>,
    pub said: Vec<Said>,
}

impl Project {
    pub fn ready_check(&self, assignment_id: i64) -> Result<Vec<ReadyRow>> {
        let a = self.assignment_get(assignment_id)?;
        let rubric = a.rubric_id.map(|r| self.rubric_get(r)).transpose()?;
        // Each row of the rubric: its criterion, its part (0 for none) and what to call it.
        let mut rows: Vec<(i64, i64, String)> = Vec::new();
        for c in rubric.iter().flat_map(|r| &r.criteria) {
            let cid = c.id.unwrap_or_default();
            if c.subrows.is_empty() {
                rows.push((cid, 0, c.title.clone()));
            }
            rows.extend(c.subrows.iter().map(|s| (cid, s.id.unwrap_or_default(), format!("{} {}. {}", c.title, s.letter, s.title))));
        }
        let files = self.work_list(assignment_id)?;
        let mut out = Vec::new();
        for s in self.student_list()? {
            let student_id = s.id.unwrap_or_default();
            let sheet = self.grade_get(assignment_id, student_id)?;
            let typed = sheet.dual.as_ref().filter(|d| d.use_read == "final");
            let no_final = typed.is_some_and(|d| d.final_score.is_none());
            let sheet_out = sheet.recorded();
            let row = |c: i64, r: i64| sheet_out.rows.iter().find(|x| x.criterion_id == c && x.subrow_id == r);
            let unscored = if typed.is_some() { vec![] } else { rows.iter().filter(|(c, r, _)| row(*c, *r).and_then(|x| x.score).is_none()).map(|x| x.2.clone()).collect() };

            let mut said = Vec::new();
            let mut say = |place: String, text: &str| {
                if !text.trim().is_empty() {
                    said.push(Said { place, text: text.to_string() });
                }
            };
            for (c, r, label) in &rows {
                say(format!("the comment for {label}"), row(*c, *r).map_or("", |x| &x.comment));
            }
            say("the note to the student".into(), &sheet.additional);
            let mut papers = Vec::new();
            for w in files.iter().filter(|w| w.student_id == student_id) {
                let marks = self.mark_list(w.id)?;
                for m in &marks {
                    say("a comment on the paper".into(), &m.note);
                }
                let kind = crate::work::kind_of(std::path::Path::new(&w.original_name));
                let takes = ["docx", "pdf", "txt", "md"].contains(&kind.as_str());
                papers.push(Paper { work_id: w.id, marks: takes.then_some(marks.len()), unread: self.marks_unread(w.id)? });
            }
            out.push(ReadyRow { student_id, scored: sheet.any_scored(), unscored, no_final, papers, said });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use crate::project::{Criterion, Mark, Project, Rubric, Student, Subrow};

    #[test]
    fn lists_what_is_unfinished_and_forgets_comments_once_read() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Project::create(&d.path().join("c"), "C").unwrap();
        let sub = |letter: &str, title: &str| Subrow { id: None, letter: letter.into(), title: title.into(), max: 5000, levels: vec![] };
        let r = p
            .rubric_save(&Rubric {
                id: None,
                name: "R".into(),
                weighted: false,
                criteria: vec![
                    Criterion { id: None, title: "Thesis".into(), description: String::new(), max: 10000, weight: None, levels: vec![], subrows: vec![] },
                    Criterion { id: None, title: "Style".into(), description: String::new(), max: 0, weight: None, levels: vec![], subrows: vec![sub("A", "Citations"), sub("B", "References")] },
                ],
            })
            .unwrap();
        let mut a = p.assignment_create("Paper 1", r.id).unwrap();
        let ada = p.student_save(&Student { name: "Ada Lovelace".into(), ..Default::default() }).unwrap();
        let bo = p.student_save(&Student { name: "Bo Chen".into(), ..Default::default() }).unwrap();
        let w = p.work_add_bytes(a.id, ada, "ada.txt", b"Some words here.").unwrap().id;
        p.work_add_bytes(a.id, ada, "ada.mp3", b"not really sound").unwrap();
        let (thesis, style) = (r.criteria[0].id.unwrap(), r.criteria[1].id.unwrap());
        let part = r.criteria[1].subrows[0].id.unwrap();
        p.grade_set_score(a.id, ada, thesis, 0, None, Some(9000)).unwrap();
        p.grade_set_score(a.id, ada, style, part, None, Some(4000)).unwrap();
        p.grade_set_comment(a.id, ada, thesis, 0, "Clear.").unwrap();
        p.grade_set_additional(a.id, ada, "Well done, Bo.").unwrap();
        let find = |p: &Project, s: i64| p.ready_check(a.id).unwrap().into_iter().find(|x| x.student_id == s).unwrap();
        let now = find(&p, ada);
        assert!(now.scored && !now.no_final);
        assert_eq!(now.unscored, ["Style B. References"]);
        assert_eq!(now.papers.iter().map(|x| x.marks).collect::<Vec<_>>(), [Some(0), None], "a recording cannot carry comments");
        assert_eq!(now.said.iter().map(|x| (x.place.as_str(), x.text.as_str())).collect::<Vec<_>>(), [("the comment for Thesis", "Clear."), ("the note to the student", "Well done, Bo.")]);
        let other = find(&p, bo);
        assert!(!other.scored && other.papers.is_empty() && other.unscored.len() == 3);

        // Comments put on with the class's are unread until the paper is opened. One made by hand never is.
        let mark = |note: &str| Mark { id: None, work_file_id: w, paragraph: 0, start: 0, end: 4, quote: "Some".into(), note: note.into(), replacement: None, comment_id: None };
        p.mark_save(&mark("By hand.")).unwrap();
        assert_eq!(find(&p, ada).papers[0].unread, 0);
        p.marks_save_all(&[mark("One."), mark("Two.")]).unwrap();
        assert_eq!((find(&p, ada).papers[0].marks, find(&p, ada).papers[0].unread), (Some(3), 2));
        p.marks_seen(w).unwrap();
        assert_eq!(find(&p, ada).papers[0].unread, 0);

        // Dual scoring: the read that goes to the gradebook is the one that counts, and a typed final score stands for every row.
        a.dual = true;
        a.dual_use = "liberal".into();
        p.assignment_update(&a).unwrap();
        let refs = r.criteria[1].subrows[1].id.unwrap();
        p.grade_set_liberal(a.id, ada, style, refs, None, Some(5000)).unwrap();
        assert!(find(&p, ada).unscored.is_empty());
        p.grade_set_read(a.id, ada, Some("strict"), None).unwrap();
        assert_eq!(find(&p, ada).unscored.len(), 1);
        p.grade_set_read(a.id, ada, Some("final"), None).unwrap();
        assert!(find(&p, ada).no_final && find(&p, ada).unscored.is_empty());
        p.grade_set_read(a.id, ada, Some("final"), Some(12000)).unwrap();
        assert!(!find(&p, ada).no_final);

        // A locked course is read the same way.
        p.lock("a long synthetic passphrase").unwrap();
        assert_eq!(find(&p, ada).said.len(), 5);
    }
}
