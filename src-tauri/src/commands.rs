// SPDX-License-Identifier: Apache-2.0
//! The commands the window calls. Each one works on the open course and returns plain data or a message the instructor can read.

use crate::export::{self, Profile};
use crate::pdf::{self, Form, FormRow, Template};
use crate::privacy::{self, SyncWarning};
use crate::project::{self, Assignment, Comment, CommentVersion, GradeSheet, OverviewRow, Project, Result, Rubric, RubricSummary, Student, WorkFile};
use crate::roster::{self, Mapping, Preview};
use crate::score::{format_fixed, format_milli, Milli};
use crate::work::{self, View};
use crate::AppState;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        course_create,
        course_open,
        course_close,
        course_info,
        course_rename,
        rubric_list,
        rubric_get,
        rubric_save,
        rubric_duplicate,
        rubric_delete,
        assignment_list,
        assignment_create,
        assignment_update,
        assignment_delete,
        student_list,
        student_save,
        student_delete,
        roster_preview,
        roster_import,
        work_list,
        work_add,
        work_match,
        work_remove,
        work_view,
        grade_get,
        grade_set_score,
        grade_set_comment,
        grade_set_additional,
        overview,
        comment_list,
        comment_save,
        comment_delete,
        comment_use,
        comment_history,
        comment_restore,
        comment_duplicates,
        comment_import_csv,
        comment_export_csv,
        profile_list,
        export_grades,
        export_summary,
        export_forms,
        privacy_status,
        apa_review,
        apa_palette,
    ]
}

fn with<T>(state: &State<AppState>, f: impl FnOnce(&mut Project) -> Result<T>) -> Result<T> {
    let mut guard = state.course.lock().map_err(|_| "The app is busy; try again.".to_string())?;
    let p = guard.as_mut().ok_or("No course is open.")?;
    f(p)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseInfo {
    name: String,
    dir: String,
    sync_warning: Option<SyncWarning>,
}

fn info(p: &Project) -> Result<CourseInfo> {
    Ok(CourseInfo { name: p.course_name()?, dir: p.dir.to_string_lossy().into_owned(), sync_warning: privacy::sync_warning(&p.dir) })
}

/// Lets the window show the course's own student files (PDFs, images) and nothing else.
fn allow_originals(app: &AppHandle, dir: &Path) {
    let _ = app.asset_protocol_scope().allow_directory(dir.join(project::ORIGINALS), true);
}

#[tauri::command]
fn course_create(app: AppHandle, state: State<AppState>, dir: String, name: String) -> Result<CourseInfo> {
    let p = Project::create(Path::new(&dir), name.trim())?;
    allow_originals(&app, &p.dir);
    let i = info(&p)?;
    *state.course.lock().map_err(project::err)? = Some(p);
    Ok(i)
}

#[tauri::command]
fn course_open(app: AppHandle, state: State<AppState>, dir: String) -> Result<CourseInfo> {
    let mut path = PathBuf::from(&dir);
    // Picking the database file itself is fine too.
    if path.is_file() {
        path = path.parent().map(Path::to_path_buf).unwrap_or(path);
    }
    let p = Project::open(&path)?;
    allow_originals(&app, &p.dir);
    let i = info(&p)?;
    *state.course.lock().map_err(project::err)? = Some(p);
    Ok(i)
}

#[tauri::command]
fn course_close(state: State<AppState>) -> Result<()> {
    *state.course.lock().map_err(project::err)? = None;
    Ok(())
}

#[tauri::command]
fn course_info(state: State<AppState>) -> Result<Option<CourseInfo>> {
    let guard = state.course.lock().map_err(project::err)?;
    guard.as_ref().map(info).transpose()
}

#[tauri::command]
fn course_rename(state: State<AppState>, name: String) -> Result<()> {
    with(&state, |p| p.set_course_name(name.trim()))
}

#[tauri::command]
fn rubric_list(state: State<AppState>) -> Result<Vec<RubricSummary>> {
    with(&state, |p| p.rubric_list())
}
#[tauri::command]
fn rubric_get(state: State<AppState>, id: i64) -> Result<Rubric> {
    with(&state, |p| p.rubric_get(id))
}
#[tauri::command]
fn rubric_save(state: State<AppState>, rubric: Rubric) -> Result<Rubric> {
    with(&state, |p| p.rubric_save(&rubric))
}
#[tauri::command]
fn rubric_duplicate(state: State<AppState>, id: i64, name: String) -> Result<Rubric> {
    with(&state, |p| p.rubric_duplicate(id, &name))
}
#[tauri::command]
fn rubric_delete(state: State<AppState>, id: i64) -> Result<()> {
    with(&state, |p| p.rubric_delete(id))
}

#[tauri::command]
fn assignment_list(state: State<AppState>) -> Result<Vec<Assignment>> {
    with(&state, |p| p.assignment_list())
}
#[tauri::command]
fn assignment_create(state: State<AppState>, name: String, rubric_id: Option<i64>) -> Result<Assignment> {
    with(&state, |p| p.assignment_create(name.trim(), rubric_id))
}
#[tauri::command]
fn assignment_update(state: State<AppState>, assignment: Assignment) -> Result<Assignment> {
    with(&state, |p| p.assignment_update(&assignment))
}
#[tauri::command]
fn assignment_delete(state: State<AppState>, id: i64) -> Result<()> {
    with(&state, |p| p.assignment_delete(id))
}

#[tauri::command]
fn student_list(state: State<AppState>) -> Result<Vec<Student>> {
    with(&state, |p| p.student_list())
}
#[tauri::command]
fn student_save(state: State<AppState>, student: Student) -> Result<i64> {
    with(&state, |p| p.student_save(&student))
}
#[tauri::command]
fn student_delete(state: State<AppState>, id: i64) -> Result<()> {
    with(&state, |p| p.student_delete(id))
}

#[tauri::command]
fn roster_preview(path: String) -> Result<Preview> {
    roster::preview(Path::new(&path))
}

#[tauri::command]
fn roster_import(state: State<AppState>, path: String, mapping: Mapping) -> Result<usize> {
    let (_h, rows) = roster::read_csv(Path::new(&path))?;
    let students = roster::to_students(&rows, &mapping);
    with(&state, |p| {
        p.conn.execute_batch("BEGIN").map_err(project::err)?;
        for s in &students {
            if let Err(e) = p.student_save(s) {
                let _ = p.conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        }
        p.conn.execute_batch("COMMIT").map_err(project::err)?;
        Ok(students.len())
    })
}

#[tauri::command]
fn work_list(state: State<AppState>, assignment_id: i64) -> Result<Vec<WorkFile>> {
    with(&state, |p| p.work_list(assignment_id))
}
#[tauri::command]
fn work_add(state: State<AppState>, assignment_id: i64, student_id: i64, paths: Vec<String>) -> Result<Vec<WorkFile>> {
    with(&state, |p| paths.iter().map(|f| p.work_add(assignment_id, student_id, Path::new(f))).collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchResult {
    matched: Vec<WorkFile>,
    unmatched: Vec<String>,
}

/// Adds many files at once, matching each file name to a student by ID, username, email name or name.
#[tauri::command]
fn work_match(state: State<AppState>, assignment_id: i64, paths: Vec<String>) -> Result<MatchResult> {
    with(&state, |p| {
        let students = p.student_list()?;
        let mut matched = Vec::new();
        let mut unmatched = Vec::new();
        for f in &paths {
            let name = Path::new(f).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            match match_student(&name, &students) {
                Some(id) => matched.push(p.work_add(assignment_id, id, Path::new(f))?),
                None => unmatched.push(f.clone()),
            }
        }
        Ok(MatchResult { matched, unmatched })
    })
}

fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).map(str::to_string).collect()
}

/// The one student a file name points to, or None when it points to none or to several.
pub fn match_student(file_stem: &str, students: &[Student]) -> Option<i64> {
    let ft = tokens(file_stem);
    let has = |t: &str| !t.is_empty() && ft.iter().any(|x| x == t);
    let pick = |f: &dyn Fn(&Student) -> bool| {
        let hits: Vec<i64> = students.iter().filter(|s| f(s)).filter_map(|s| s.id).collect();
        (hits.len() == 1).then(|| hits[0])
    };
    let lower = |s: &str| s.to_lowercase();
    pick(&|s| has(&lower(&s.sis_id)) || has(&lower(&s.lms_id)))
        .or_else(|| pick(&|s| has(&lower(&s.username)) || has(&lower(s.email.split('@').next().unwrap_or("")))))
        .or_else(|| {
            pick(&|s| {
                let n = tokens(&format!("{} {}", s.first_name, s.last_name));
                let n = if n.is_empty() { tokens(&s.name) } else { n };
                n.len() >= 2 && n.iter().all(|t| has(t))
            })
        })
        .or_else(|| {
            // Learning management system downloads often run the name together: "quillada_12345_essay".
            let joined = file_stem.to_lowercase();
            pick(&|s| {
                let last = lower(&s.last_name);
                let first = lower(&s.first_name);
                !last.is_empty() && !first.is_empty() && (joined.contains(&format!("{last}{first}")) || joined.contains(&format!("{first}{last}")))
            })
        })
}

#[tauri::command]
fn work_remove(state: State<AppState>, id: i64) -> Result<()> {
    with(&state, |p| p.work_remove(id))
}

#[tauri::command]
fn work_view(state: State<AppState>, id: i64) -> Result<View> {
    let path = with(&state, |p| p.work_get(id))?.path;
    work::view(Path::new(&path))
}

#[tauri::command]
fn grade_get(state: State<AppState>, assignment_id: i64, student_id: i64) -> Result<GradeSheet> {
    with(&state, |p| p.grade_get(assignment_id, student_id))
}
#[tauri::command]
fn grade_set_score(
    state: State<AppState>,
    assignment_id: i64,
    student_id: i64,
    criterion_id: i64,
    subrow_id: i64,
    level_id: Option<i64>,
    score: Option<Milli>,
) -> Result<GradeSheet> {
    with(&state, |p| p.grade_set_score(assignment_id, student_id, criterion_id, subrow_id, level_id, score))
}
#[tauri::command]
fn grade_set_comment(state: State<AppState>, assignment_id: i64, student_id: i64, criterion_id: i64, subrow_id: i64, text: String) -> Result<()> {
    with(&state, |p| p.grade_set_comment(assignment_id, student_id, criterion_id, subrow_id, &text))
}
#[tauri::command]
fn grade_set_additional(state: State<AppState>, assignment_id: i64, student_id: i64, text: String) -> Result<()> {
    with(&state, |p| p.grade_set_additional(assignment_id, student_id, &text))
}
#[tauri::command]
fn overview(state: State<AppState>, assignment_id: i64) -> Result<Vec<OverviewRow>> {
    with(&state, |p| p.overview(assignment_id))
}

#[tauri::command]
fn comment_list(state: State<AppState>) -> Result<Vec<Comment>> {
    with(&state, |p| p.comment_list())
}
#[tauri::command]
fn comment_save(state: State<AppState>, comment: Comment) -> Result<Comment> {
    with(&state, |p| p.comment_save(&comment))
}
#[tauri::command]
fn comment_delete(state: State<AppState>, id: i64) -> Result<()> {
    with(&state, |p| p.comment_delete(id))
}
#[tauri::command]
fn comment_use(state: State<AppState>, id: i64) -> Result<String> {
    with(&state, |p| p.comment_use(id))
}
#[tauri::command]
fn comment_history(state: State<AppState>, id: i64) -> Result<Vec<CommentVersion>> {
    with(&state, |p| p.comment_history(id))
}
#[tauri::command]
fn comment_restore(state: State<AppState>, id: i64, version_id: i64) -> Result<Comment> {
    with(&state, |p| p.comment_restore(id, version_id))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatePair {
    a: i64,
    b: i64,
    similarity: u32,
}

#[tauri::command]
fn comment_duplicates(state: State<AppState>) -> Result<Vec<DuplicatePair>> {
    with(&state, |p| Ok(project::near_duplicates(&p.comment_list()?).into_iter().map(|(a, b, similarity)| DuplicatePair { a, b, similarity }).collect()))
}

/// Imports comments from a CSV with columns text (required), and optionally code, title, tags. Text is kept exactly as it is in the file.
#[tauri::command]
fn comment_import_csv(state: State<AppState>, path: String) -> Result<usize> {
    let (headers, rows) = read_csv_raw(Path::new(&path))?;
    let col = |names: &[&str]| headers.iter().position(|h| names.contains(&h.trim().to_lowercase().as_str()));
    let text_col = col(&["text", "comment", "comments", "feedback"]).ok_or("The file needs a column named Text or Comment.")?;
    let (code_col, title_col, tags_col) = (col(&["code", "shortcut"]), col(&["title", "name"]), col(&["tags", "tag"]));
    with(&state, |p| {
        let existing: Vec<String> = p.comment_list()?.into_iter().map(|c| c.text).collect();
        let mut n = 0;
        for r in &rows {
            let get = |i: Option<usize>| i.and_then(|i| r.get(i)).cloned().unwrap_or_default();
            let text = get(Some(text_col));
            if text.is_empty() || existing.contains(&text) {
                continue;
            }
            let mut c = Comment { text, code: get(code_col), title: get(title_col), tags: get(tags_col), ..Default::default() };
            if p.comment_save(&c).is_err() {
                // A code already in use: keep the comment, drop the code.
                c.code.clear();
                p.comment_save(&c)?;
            }
            n += 1;
        }
        Ok(n)
    })
}

/// CSV rows with cell text untouched (no trimming), for comment import.
fn read_csv_raw(path: &Path) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let text = roster::decode(&std::fs::read(path).map_err(project::err)?);
    let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(text.as_bytes());
    let headers = rdr.headers().map_err(project::err)?.iter().map(str::to_string).collect();
    let rows = rdr.records().filter_map(|r| r.ok()).map(|r| r.iter().map(str::to_string).collect()).collect();
    Ok((headers, rows))
}

#[tauri::command]
fn comment_export_csv(state: State<AppState>, path: String) -> Result<usize> {
    let comments = with(&state, |p| p.comment_list())?;
    let mut buf = vec![0xEF, 0xBB, 0xBF];
    {
        let mut w = csv::WriterBuilder::new().terminator(csv::Terminator::CRLF).from_writer(&mut buf);
        w.write_record(["Code", "Title", "Text", "Tags", "Uses"]).map_err(project::err)?;
        for c in &comments {
            w.write_record([c.code.as_str(), c.title.as_str(), c.text.as_str(), c.tags.as_str(), &c.uses.to_string()]).map_err(project::err)?;
        }
        w.flush().map_err(project::err)?;
    }
    std::fs::write(&path, buf).map_err(project::err)?;
    Ok(comments.len())
}

fn user_profiles_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("profiles"))
}

#[tauri::command]
fn profile_list(app: AppHandle) -> Vec<Profile> {
    export::profiles(user_profiles_dir(&app).as_deref())
}

#[tauri::command]
fn export_grades(app: AppHandle, state: State<AppState>, assignment_id: i64, profile_id: String, column: String, path: String) -> Result<export::ExportReport> {
    let profile = export::profiles(user_profiles_dir(&app).as_deref()).into_iter().find(|p| p.id == profile_id).ok_or("That export profile was not found.")?;
    with(&state, |p| {
        let a = p.assignment_get(assignment_id)?;
        if !column.trim().is_empty() && column != a.lms_column {
            let mut a2 = a.clone();
            a2.lms_column = column.clone();
            p.assignment_update(&a2)?;
        }
        export::grade_csv(p, &a, &profile, &column, Path::new(&path))
    })
}

#[tauri::command]
fn export_summary(state: State<AppState>, assignment_id: i64, path: String) -> Result<()> {
    with(&state, |p| export::summary_csv(p, &p.assignment_get(assignment_id)?, Path::new(&path)))
}

fn safe_file_name(s: &str) -> String {
    let cleaned: String = s.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    cleaned.trim().trim_end_matches('.').to_string()
}

/// Builds the form data for one student.
pub fn form_for(p: &Project, a: &Assignment, rubric: &Rubric, student: &Student) -> Result<Form> {
    let sheet = p.grade_get(a.id, student.id.unwrap_or_default())?;
    let decimals = a.decimals.clamp(0, 3) as u32;
    let level_label = |c: &project::Criterion, level: Option<i64>| -> String {
        let all = c.levels.iter().chain(c.subrows.iter().flat_map(|s| s.levels.iter()));
        level.and_then(|l| all.into_iter().find(|x| x.id == Some(l))).map(|l| l.label.clone()).unwrap_or_default()
    };
    let mut rows = Vec::new();
    for (i, c) in rubric.criteria.iter().enumerate() {
        let cid = c.id.unwrap_or_default();
        let get = |sid: i64| sheet.rows.iter().find(|r| r.criterion_id == cid && r.subrow_id == sid);
        let label = format!("{}. {}", i + 1, c.title);
        if c.subrows.is_empty() {
            let r = get(0);
            rows.push(FormRow {
                sub: false,
                label,
                description: c.description.clone(),
                max: format_milli(c.max),
                score: r.and_then(|r| r.score).map(format_milli).unwrap_or_default(),
                level: level_label(c, r.and_then(|r| r.level_id)),
                comment: r.map(|r| r.comment.clone()).unwrap_or_default(),
            });
        } else {
            rows.push(FormRow { sub: false, label, description: c.description.clone(), max: String::new(), score: String::new(), level: String::new(), comment: String::new() });
            for s in &c.subrows {
                let r = get(s.id.unwrap_or_default());
                rows.push(FormRow {
                    sub: true,
                    label: format!("{}. {}", s.letter, s.title),
                    description: String::new(),
                    max: format_milli(s.max),
                    score: r.and_then(|r| r.score).map(format_milli).unwrap_or_default(),
                    level: level_label(c, r.and_then(|r| r.level_id)),
                    comment: r.map(|r| r.comment.clone()).unwrap_or_default(),
                });
            }
        }
    }
    let t = sheet.total.clone();
    let any = sheet.rows.iter().any(|r| r.score.is_some());
    let (total, possible) = match t {
        Some(t) if any => (format_fixed(t.value, decimals) + if t.weighted { "%" } else { "" }, format_milli(t.possible) + if t.weighted { "%" } else { "" }),
        Some(t) => (String::new(), format_milli(t.possible)),
        None => (String::new(), String::new()),
    };
    Ok(Form { assignment: a.name.clone(), course: p.course_name()?, student: student.name.clone(), date: pdf::today(), rows, total, possible, additional: sheet.additional })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormsReport {
    files: Vec<String>,
}

/// Writes PDF grading forms into `folder`: one file per student, or one combined file. Students with nothing scored are left out.
#[tauri::command]
fn export_forms(app: AppHandle, state: State<AppState>, assignment_id: i64, folder: String, combined: bool, student_ids: Option<Vec<i64>>) -> Result<FormsReport> {
    let template_path = app.path().app_config_dir().ok().map(|d| d.join("grading-form.json"));
    let template = Template::load(template_path.as_deref())?;
    let (a, forms) = with(&state, |p| {
        let a = p.assignment_get(assignment_id)?;
        let rubric = p.rubric_get(a.rubric_id.ok_or("This assignment has no rubric yet.")?)?;
        let mut forms = Vec::new();
        for s in p.student_list()? {
            let sid = s.id.unwrap_or_default();
            if let Some(ids) = &student_ids {
                if !ids.contains(&sid) {
                    continue;
                }
            } else if !p.grade_get(a.id, sid)?.rows.iter().any(|r| r.score.is_some()) {
                continue;
            }
            forms.push(form_for(p, &a, &rubric, &s)?);
        }
        Ok((a, forms))
    })?;
    if forms.is_empty() {
        return Err("No student has a score yet, so there are no forms to write.".into());
    }
    let folder = PathBuf::from(folder);
    let mut files = Vec::new();
    if combined {
        let path = folder.join(format!("{} - grading forms.pdf", safe_file_name(&a.name)));
        std::fs::write(&path, pdf::render(&template, &forms, &format!("{} grading forms", a.name))?).map_err(project::err)?;
        files.push(path.to_string_lossy().into_owned());
    } else {
        for f in &forms {
            let path = folder.join(format!("{} - {}.pdf", safe_file_name(&f.student), safe_file_name(&a.name)));
            std::fs::write(&path, pdf::render(&template, std::slice::from_ref(f), &format!("{}: {}", a.name, f.student))?).map_err(project::err)?;
            files.push(path.to_string_lossy().into_owned());
        }
    }
    Ok(FormsReport { files })
}

/// The APA 7 review of one work file (.docx, .txt, .md). Findings are advice for the instructor; nothing is changed.
#[tauri::command]
fn apa_review(state: State<AppState>, work_id: i64) -> Result<Vec<apa7::Finding>> {
    let path = with(&state, |p| p.work_get(work_id))?.path;
    match work::view(Path::new(&path))? {
        View::Text { paragraphs, .. } => Ok(apa7::review(&work::to_apa(&paragraphs))),
        _ => Err("APA review reads .docx, .txt and .md files.".into()),
    }
}

#[tauri::command]
fn apa_palette() -> Vec<apa7::PaletteComment> {
    apa7::palette()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyStatus {
    local_only: bool,
    sync_warning: Option<SyncWarning>,
}

#[tauri::command]
fn privacy_status(state: State<AppState>) -> Result<PrivacyStatus> {
    let guard = state.course.lock().map_err(project::err)?;
    Ok(PrivacyStatus { local_only: true, sync_warning: guard.as_ref().and_then(|p| privacy::sync_warning(&p.dir)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_match_students() {
        let s = |id: i64, first: &str, last: &str, sis: &str, email: &str| Student {
            id: Some(id),
            name: format!("{first} {last}"),
            first_name: first.into(),
            last_name: last.into(),
            sis_id: sis.into(),
            email: email.into(),
            ..Default::default()
        };
        let roster = vec![s(1, "Ada", "Quill", "10042", "aquill@example.edu"), s(2, "Bo", "Reyes", "10043", "breyes@example.edu"), s(3, "Ada", "Reyes", "", "")];
        assert_eq!(match_student("10042_essay1", &roster), Some(1));
        assert_eq!(match_student("breyes-outline", &roster), Some(2));
        assert_eq!(match_student("Quill Ada Essay", &roster), Some(1));
        assert_eq!(match_student("quillada_55123_9911_Essay", &roster), Some(1));
        assert_eq!(match_student("Ada essay", &roster), None);
        assert_eq!(match_student("reyes", &roster), None);
        assert_eq!(safe_file_name("A/B: C?"), "A_B_ C_");
    }
}
