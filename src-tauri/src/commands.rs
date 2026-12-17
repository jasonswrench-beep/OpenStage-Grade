// SPDX-License-Identifier: Apache-2.0
//! The commands the window calls. Each one works on the open course and returns plain data or a message the instructor can read.

use crate::answers;
use crate::export::{self, Profile};
use crate::incoming::{self, Incoming};
use crate::pdf::{self, Form, FormRow, Template};
use crate::privacy::{self, SyncWarning};
use crate::project::{self, Assignment, Comment, CommentVersion, GradeSheet, Mark, OverviewRow, Project, Result, Rubric, RubricSummary, Student, WorkFile};
use crate::roster::{self, Mapping, Preview};
use crate::score::{format_fixed, format_milli, Milli};
use crate::rubric_import;
use crate::work::{self, View};
use crate::workbook;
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
        rubric_other_course,
        comment_catalog,
        mark_list,
        mark_save,
        mark_delete,
        style_comments,
        marks_put,
        marks_seen,
        ready_check,
        marks_take_back,
        hidden_words,
        hidden_words_add,
        hidden_words_undo,
        save_without_names,
        comment_palette_map,
        comment_catalog_restore,
        comment_catalog_keep,
        sample_file,
        rubric_copy_from,
        rubric_export_xlsx,
        rubric_file_tables,
        rubric_file_read,
        assignment_list,
        assignment_create,
        assignment_update,
        assignment_delete,
        assignment_other_course,
        assignment_copy_from,
        assignment_comments,
        assignment_comments_copy,
        comment_move,
        student_list,
        student_save,
        student_delete,
        roster_preview,
        roster_import,
        work_list,
        work_add,
        work_match,
        work_add_incoming,
        work_move,
        quick_grade,
        work_add_as_students,
        work_remove,
        work_view,
        work_text,
        work_sources,
        grade_get,
        grade_set_score,
        grade_set_comment,
        grade_set_additional,
        grade_set_liberal,
        grade_set_read,
        feedback_paragraph,
        workbook_sheets,
        workbook_import,
        answer_sheet_preview,
        answer_sheet_existing,
        answer_sheet_apply,
        overview,
        comment_list,
        comment_save,
        comment_delete,
        comment_use,
        comment_history,
        comment_restore,
        comment_duplicates,
        comment_import,
        comment_export,
        profile_list,
        export_grades,
        export_summary,
        export_graded,
        export_graded_class,
        work_pages,
        work_pages_ready,
        export_forms,
        export_annotated,
        privacy_status,
        apa_review,
        grammar_check,
        patterns_check,
        mla_review,
        chicago_review,
        turabian_review,
        pattern_list,
        pattern_save,
        pattern_delete,
        check_list,
        check_save,
        check_delete,
        grammar_dismiss,
        apa_palette,
        blind_codes,
        course_purge,
        course_backup,
        course_last_backup,
        sync_service,
        course_lock,
        course_change_passphrase,
        course_remove_lock,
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
    /// The course is locked with a passphrase (encryption at rest).
    locked: bool,
    /// Files the lock could not remove, which are still readable.
    left_behind: Vec<String>,
}

fn info(p: &Project) -> Result<CourseInfo> {
    Ok(CourseInfo { name: p.course_name()?, dir: p.dir.to_string_lossy().into_owned(), sync_warning: privacy::sync_warning(&p.dir), locked: p.is_locked(), left_behind: if p.is_locked() { p.left_behind()? } else { vec![] } })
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
    *state.media.lock().map_err(project::err)? = None;
    *state.course.lock().map_err(project::err)? = Some(p);
    Ok(i)
}

#[tauri::command]
/// Opens a course. A locked course without `passphrase` fails with `crypto::NEEDS_PASSPHRASE`, which the window answers by asking for it.
fn course_open(app: AppHandle, state: State<AppState>, dir: String, passphrase: Option<String>) -> Result<CourseInfo> {
    let mut path = PathBuf::from(&dir);
    // Picking the database file itself is fine too.
    if path.is_file() {
        path = path.parent().map(Path::to_path_buf).unwrap_or(path);
    }
    let p = Project::open_with(&path, passphrase.as_deref())?;
    // A locked course's files are sealed; the window gets them in memory, so the folder is not opened to it.
    if !p.is_locked() {
        allow_originals(&app, &p.dir);
    }
    let i = info(&p)?;
    *state.media.lock().map_err(project::err)? = None;
    *state.course.lock().map_err(project::err)? = Some(p);
    Ok(i)
}

#[tauri::command]
fn course_close(state: State<AppState>) -> Result<()> {
    *state.media.lock().map_err(project::err)? = None;
    *state.course.lock().map_err(project::err)? = None;
    crate::pages::forget();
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherCourse {
    course: String,
    dir: String,
    rubrics: Vec<RubricSummary>,
}

/// The rubrics of another course, read without opening it (and without its passphrase, as rubrics are not sealed).
#[tauri::command]
fn rubric_other_course(state: State<AppState>, path: String) -> Result<OtherCourse> {
    let other = Project::open_for_rubrics(Path::new(&path))?;
    with(&state, |p| {
        if other.dir == p.dir {
            return Err("That is the course already open. Its rubrics are on the Rubrics page; use Duplicate to make a copy.".into());
        }
        Ok(())
    })?;
    let course = other.course_name().unwrap_or_default();
    Ok(OtherCourse { course, dir: other.dir.display().to_string(), rubrics: other.rubric_list()? })
}

/// Another course to copy from, read without opening it (and without its passphrase: rubrics, assignments and their comments are not
/// sealed), or this course when `path` is None.
fn read_from<T>(state: &State<AppState>, path: Option<&str>, f: impl FnOnce(&Project) -> Result<T>) -> Result<T> {
    match path {
        Some(path) => {
            let other = Project::open_for_rubrics(Path::new(path))?;
            with(state, |p| if other.dir == p.dir { Err("That is the course already open. Pick the folder of another course.".into()) } else { Ok(()) })?;
            f(&other)
        }
        None => with(state, |p| f(p)),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherAssignments {
    course: String,
    dir: String,
    assignments: Vec<OtherAssignment>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherAssignment {
    id: i64,
    name: String,
    rubric: Option<String>,
    comments: usize,
}

/// The assignments of another course (or of this one, without a path), with their rubrics' names and how many comments each keeps.
#[tauri::command]
fn assignment_other_course(state: State<AppState>, path: Option<String>) -> Result<OtherAssignments> {
    read_from(&state, path.as_deref(), |p| {
        let rubrics = p.rubric_list()?;
        let assignments = p.assignment_list()?.into_iter().map(|a| {
            let comments = p.assignment_comments(a.id)?.len();
            Ok(OtherAssignment { id: a.id, rubric: rubrics.iter().find(|r| Some(r.id) == a.rubric_id).map(|r| r.name.clone()), name: a.name, comments })
        });
        Ok(OtherAssignments { course: p.course_name()?, dir: p.dir.display().to_string(), assignments: assignments.collect::<Result<_>>()? })
    })
}

/// Copies assignments from another course: settings, rubric and the comments kept with each. Students, papers, scores and feedback are
/// not read.
#[tauri::command]
fn assignment_copy_from(state: State<AppState>, path: String, ids: Vec<i64>) -> Result<Vec<Assignment>> {
    let items = read_from(&state, Some(&path), |p| ids.iter().map(|id| p.assignment_for_copy(*id)).collect::<Result<Vec<_>>>())?;
    with(&state, |p| p.assignments_paste(&items))
}

#[tauri::command]
fn assignment_comments(state: State<AppState>, assignment_id: i64) -> Result<Vec<Comment>> {
    with(&state, |p| p.assignment_comments(assignment_id))
}

/// Copies the comments of one assignment (`from`, in the course at `path` or in this one) to another assignment in this course.
#[tauri::command]
fn assignment_comments_copy(state: State<AppState>, path: Option<String>, from: i64, to: i64) -> Result<project::CommentsCopied> {
    let item = read_from(&state, path.as_deref(), |p| p.assignment_for_copy(from))?;
    with(&state, |p| p.comments_paste(to, &item.comments, item.rubric.as_ref(), true))
}

#[tauri::command]
fn comment_move(state: State<AppState>, id: i64, up: bool) -> Result<()> {
    with(&state, |p| p.comment_move(id, up))
}

/// Copies rubrics from another course into this one, as new rubrics. Returns the copies.
#[tauri::command]
fn rubric_copy_from(state: State<AppState>, path: String, ids: Vec<i64>) -> Result<Vec<Rubric>> {
    let other = Project::open_for_rubrics(Path::new(&path))?;
    let rubrics = ids.iter().map(|id| other.rubric_get(*id).map(Rubric::as_new)).collect::<Result<Vec<_>>>()?;
    with(&state, |p| rubrics.iter().map(|r| p.rubric_save(r)).collect())
}

/// Saves a rubric as an Excel file in the layout the import reads, to reuse it elsewhere or share it.
#[tauri::command]
fn rubric_export_xlsx(state: State<AppState>, id: i64, path: String) -> Result<()> {
    let rubric = with(&state, |p| p.rubric_get(id))?;
    crate::office::write_xlsx(Path::new(&path), "Rubric", &workbook::rubric_to_table(&rubric))
}

/// The tables in a rubric file (Excel sheets, Word tables, a PDF's text in columns).
#[tauri::command]
fn rubric_file_tables(path: String) -> Result<Vec<rubric_import::Source>> {
    Ok(rubric_import::tables_in(Path::new(&path))?.into_iter().map(|(s, _)| s).collect())
}

/// Reads one table of a rubric file as a rubric, for the instructor to check before it is created. Nothing is saved.
#[tauri::command]
fn rubric_file_read(path: String, index: usize, transpose: bool, name: String) -> Result<rubric_import::Reading> {
    let tables = rubric_import::tables_in(Path::new(&path))?;
    let (_, table) = tables.get(index).ok_or("That table is no longer in the file.")?;
    rubric_import::interpret(table, &name, transpose)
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
    /// Papers whose names point to no student or to several; the window asks who each one belongs to.
    unmatched: Vec<Incoming>,
    /// For each unmatched paper, the name its file or folder gives, offered when the paper is from a student not on the roster.
    names: Vec<String>,
    /// What was left out and why (files the app cannot show, for instance).
    skipped: Vec<String>,
}

/// Adds many papers at once (files, folders, or a learning management system's .zip download), matching each to a student by ID,
/// username, email name or name, in the file's name or the folder it sits in.
#[tauri::command]
fn work_match(state: State<AppState>, assignment_id: i64, paths: Vec<String>) -> Result<MatchResult> {
    let mut skipped = Vec::new();
    let found = incoming::expand(&paths, &mut skipped)?;
    with(&state, |p| {
        let students = p.student_list()?;
        let mut matched = Vec::new();
        let mut unmatched = Vec::new();
        for inc in found {
            match match_student(&inc.match_text(), &students) {
                Some(id) => matched.push(add_incoming(p, assignment_id, id, &inc)?),
                None => unmatched.push(inc),
            }
        }
        let names = unmatched.iter().map(incoming::student_label).collect();
        Ok(MatchResult { matched, unmatched, names, skipped })
    })
}

fn add_incoming(p: &Project, assignment_id: i64, student_id: i64, inc: &Incoming) -> Result<WorkFile> {
    match inc.entry {
        None => p.work_add(assignment_id, student_id, Path::new(&inc.path)),
        Some(_) => p.work_add_bytes(assignment_id, student_id, &inc.file_name(), &inc.read()?),
    }
}

/// Adds papers the window was given back from `work_match` to the student the instructor chose for them.
#[tauri::command]
fn work_add_incoming(state: State<AppState>, assignment_id: i64, student_id: i64, items: Vec<Incoming>) -> Result<Vec<WorkFile>> {
    with(&state, |p| items.iter().map(|i| add_incoming(p, assignment_id, student_id, i)).collect())
}

#[tauri::command]
fn work_move(state: State<AppState>, id: i64, student_id: i64) -> Result<WorkFile> {
    with(&state, |p| p.work_move(id, student_id))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickResult {
    course: CourseInfo,
    assignment_id: i64,
    papers: usize,
    students: usize,
    skipped: Vec<String>,
}

/// Quick grade: a course with no name to think of and no roster. It is made in Documents/OpenStage Grade, with one assignment, and
/// every paper becomes a student labelled from its file name (or the folder or name a learning management system gave it). Papers
/// that carry the same label (one student's several files) go to the same student.
#[tauri::command]
fn quick_grade(app: AppHandle, state: State<AppState>, paths: Vec<String>) -> Result<QuickResult> {
    let mut skipped = Vec::new();
    let found = incoming::expand(&paths, &mut skipped)?;
    if found.is_empty() {
        return Err("No papers were found in what you picked. The app takes Word, PDF, text, image, audio and video files, folders of them, or a .zip.".into());
    }
    let stamp: String = rusqlite::Connection::open_in_memory()
        .and_then(|c| c.query_row("SELECT strftime('%Y-%m-%d %H%M', 'now', 'localtime')", [], |r| r.get(0)))
        .map_err(project::err)?;
    let base = app.path().document_dir().map_err(|e| format!("Your Documents folder could not be found: {e}"))?.join("OpenStage Grade");
    let mut dir = base.join(format!("Quick grade {stamp}"));
    let mut n = 2;
    while dir.exists() {
        dir = base.join(format!("Quick grade {stamp} ({n})"));
        n += 1;
    }
    let p = Project::create(&dir, &format!("Quick grade {stamp}"))?;
    let a = p.assignment_create("Papers", None)?;
    let (papers, students) = papers_as_students(&p, a.id, &found, &mut skipped)?;
    allow_originals(&app, &p.dir);
    let course = info(&p)?;
    *state.media.lock().map_err(project::err)? = None;
    *state.course.lock().map_err(project::err)? = Some(p);
    Ok(QuickResult { course, assignment_id: a.id, papers, students, skipped })
}

/// Makes a student for each paper, labelled from its name, and adds the paper. A label that is already a student's name (another
/// file of the same student, or a student added before) goes to that student. Returns the papers added and the students made.
fn papers_as_students(p: &Project, assignment_id: i64, found: &[Incoming], skipped: &mut Vec<String>) -> Result<(usize, usize)> {
    let mut ids: Vec<(String, i64)> = p.student_list()?.into_iter().filter_map(|s| s.id.map(|id| (s.name, id))).collect();
    let before = ids.len();
    let mut papers = 0;
    for inc in found {
        let label = incoming::student_label(inc);
        let sid = match ids.iter().find(|(l, _)| l.eq_ignore_ascii_case(&label)) {
            Some((_, id)) => *id,
            None => {
                let id = p.student_save(&Student::named(&label))?;
                ids.push((label, id));
                id
            }
        };
        match add_incoming(p, assignment_id, sid, inc) {
            Ok(_) => papers += 1,
            Err(e) => skipped.push(format!("{} ({e})", inc.label)),
        }
    }
    Ok((papers, ids.len() - before))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AsStudentsResult {
    papers: usize,
    students: usize,
    skipped: Vec<String>,
}

/// For a course with no roster: each paper picked becomes a student, labelled from its name.
#[tauri::command]
fn work_add_as_students(state: State<AppState>, assignment_id: i64, paths: Vec<String>) -> Result<AsStudentsResult> {
    let mut skipped = Vec::new();
    let found = incoming::expand(&paths, &mut skipped)?;
    let (papers, students) = with(&state, |p| papers_as_students(p, assignment_id, &found, &mut skipped))?;
    Ok(AsStudentsResult { papers, students, skipped })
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
    // Any media held for the last file shown is let go first.
    *state.media.lock().map_err(project::err)? = None;
    let (view, held) = with(&state, |p| {
        let w = p.work_get(id)?;
        let ext = work::kind_of(Path::new(&w.original_name));
        match crate::media::mime_of(&ext) {
            // Audio and video are not read here when the course is unlocked: the window plays the course folder's copy.
            Some(mime) if !p.is_locked() => Ok((View::File { path: w.path.clone(), mime: mime.into() }, None)),
            Some(mime) => {
                let token = crate::media::token();
                let bytes = std::sync::Arc::new(p.work_bytes(&w)?);
                Ok((View::Stream { token: token.clone(), mime: mime.into() }, Some(crate::media::Held { token, mime: mime.into(), bytes })))
            }
            None => Ok((work_view_of(p, id)?, None)),
        }
    })?;
    *state.media.lock().map_err(project::err)? = held;
    Ok(view)
}

#[tauri::command]
fn mark_list(state: State<AppState>, work_id: i64) -> Result<Vec<Mark>> {
    with(&state, |p| {
        // A scan has no words to read, and no marks to find in them.
        if p.mark_list(work_id)?.is_empty() {
            return Ok(vec![]);
        }
        marks_on(p, work_id, &work_paragraphs(p, work_id)?)
    })
}

/// Every place in a paper that holds `quote`, whatever spaces stand in either: paragraph, start, end, in characters. An earlier version of
/// Grade lost some of a PDF's spaces, and marks made then quote the words without them.
fn places_of(paras: &[work::Para], quote: &str) -> Vec<(usize, usize, usize)> {
    let bare: String = quote.chars().filter(|c| !c.is_whitespace()).collect();
    if bare.is_empty() {
        return vec![];
    }
    let length = bare.chars().count();
    let mut out = Vec::new();
    for (i, x) in paras.iter().enumerate() {
        let (at, text): (Vec<usize>, String) = x.text.chars().enumerate().filter(|(_, c)| !c.is_whitespace()).unzip();
        out.extend(text.match_indices(&bare).map(|(b, _)| text[..b].chars().count()).map(|k| (i, at[k], at[k + length - 1] + 1)));
    }
    out
}

/// The comments and edits on a paper, each on the words it was put on. A later version of Grade may break a PDF's text into paragraphs or
/// words differently, so a mark whose words are no longer where they were is moved to where those words are now.
fn marks_on(p: &Project, work_id: i64, paras: &[work::Para]) -> Result<Vec<Mark>> {
    let mut marks = p.mark_list(work_id)?;
    let says = |paras: &[work::Para], m: &Mark| paras.get(m.paragraph).is_some_and(|x| x.text.chars().skip(m.start).take(m.end - m.start).eq(m.quote.chars()));
    if marks.iter().all(|m| says(paras, m)) {
        return Ok(marks);
    }
    let w = p.work_get(work_id)?;
    let before = match work::kind_of(Path::new(&w.original_name)).as_str() {
        "pdf" => crate::pdf_text::read_before_widths(&p.work_bytes(&w)?).unwrap_or_default(),
        _ => vec![],
    };
    for m in marks.iter_mut().filter(|m| !says(paras, m)) {
        let near = |c: &(usize, usize, usize)| (c.0.abs_diff(m.paragraph), c.1.abs_diff(m.start));
        // The words around a mark tell a short one from the others like it.
        let around = says(&before, m).then(|| {
            let cs: Vec<char> = before[m.paragraph].text.chars().collect();
            let from = m.start.saturating_sub(30);
            let lead = cs[from..m.start].iter().filter(|c| !c.is_whitespace()).count();
            (cs[from..cs.len().min(m.end + 30)].iter().collect::<String>(), lead)
        });
        let exact = around.and_then(|(words, lead)| {
            let (i, start, _) = places_of(paras, &words).into_iter().min_by_key(near)?;
            let length = m.quote.chars().filter(|c| !c.is_whitespace()).count();
            let mut at = paras[i].text.chars().enumerate().skip(start).filter(|(_, c)| !c.is_whitespace()).map(|(k, _)| k).skip(lead);
            let first = at.next()?;
            let last = if length > 1 { at.nth(length - 2)? } else { first };
            Some((i, first, if length == 0 { first } else { last + 1 }))
        });
        if let Some((i, start, end)) = exact.or_else(|| places_of(paras, &m.quote).into_iter().min_by_key(near)) {
            (m.paragraph, m.start, m.end) = (i, start, end);
            m.quote = paras[i].text.chars().skip(start).take(end - start).collect();
        }
    }
    Ok(marks)
}

/// Saves a comment or edit on the paper after checking it against the file: the span must still hold the text it quotes, and an edit
/// must be one the annotated Word copy can carry as a tracked change.
#[tauri::command]
fn mark_save(state: State<AppState>, mark: Mark) -> Result<Mark> {
    with(&state, |p| mark_check_and_save(p, &mark))
}

pub fn mark_check_and_save(p: &Project, mark: &Mark) -> Result<Mark> {
    let w = p.work_get(mark.work_file_id)?;
    let kind = work::kind_of(Path::new(&w.original_name));
    if !["docx", "pdf", "txt", "md"].contains(&kind.as_str()) {
        return Err("Comments and edits on the paper work with Word, PDF and text files. For this file, use the note to the student.".into());
    }
    let bytes = p.work_bytes(&w)?;
    let paras = work::paragraphs_of(&kind, &bytes)?;
    let text = &paras.get(mark.paragraph).ok_or("That paragraph is not in the paper.")?.text;
    let chars: Vec<char> = text.chars().collect();
    if mark.start > mark.end || mark.end > chars.len() {
        return Err("That selection is outside the paragraph.".into());
    }
    let quote: String = chars[mark.start..mark.end].iter().collect();
    if quote != mark.quote {
        return Err("The selection did not match the paper. Select the text again.".into());
    }
    if mark.replacement.is_some() && kind == "docx" {
        crate::annotate::edit_fits(&bytes, mark.paragraph, mark.start, mark.end)?;
    }
    p.mark_save(mark)
}

#[tauri::command]
fn mark_delete(state: State<AppState>, id: i64) -> Result<()> {
    with(&state, |p| p.mark_delete(id))
}

/// The style check's comments for one paper: each on its words, ready to put on.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleComments {
    marks: Vec<Mark>,
    /// How many are on the paper already, word for word in the same place.
    already: usize,
    /// How many findings have no passage, or no comment for students yet.
    rest: usize,
}

/// Checks one paper's style and gives the comments that could go on it. Nothing is changed.
#[tauri::command]
async fn style_comments(app: AppHandle, work_id: i64) -> Result<StyleComments> {
    with(&app.state::<AppState>(), |p| style_comments_for(p, work_id))
}

pub fn style_comments_for(p: &Project, work_id: i64) -> Result<StyleComments> {
    let w = p.work_get(work_id)?;
    let a = p.assignment_get(w.assignment_id)?;
    let kind = work::kind_of(Path::new(&w.original_name));
    if !["docx", "pdf", "txt", "md"].contains(&kind.as_str()) {
        return Err("The style check reads Word, PDF, text and Markdown files. This file is another kind.".into());
    }
    let bytes = p.work_bytes(&w)?;
    let paras = work::paragraphs_of(&kind, &bytes)?;
    // Where each finding is, and the built-in comment it goes with.
    let found: Vec<(Option<usize>, Option<usize>, Option<usize>, Option<String>)> = if let Some(paper) = a.apa_paper() {
        let code = |c: Option<&str>| c.and_then(|c| crate::catalog::palette_map().get(c)).cloned();
        work::apa_findings(&kind, &bytes, &paper, &a.checks())?.into_iter().map(|f| (f.paragraph, f.start, f.end, code(f.palette_code.as_deref()))).collect()
    } else if work::has_style_review(&a.style) {
        work::style_findings(&a.style, &kind, &bytes, &a.checks())?.into_iter().map(|f| (f.paragraph, f.start, f.end, f.palette_code.map(String::from))).collect()
    } else {
        return Err("This assignment's style has no automatic check.".into());
    };
    let on = marks_on(p, work_id, &paras)?;
    let mut out = StyleComments { marks: vec![], already: 0, rest: 0 };
    for (paragraph, start, end, code) in found {
        let comment = code.map(|c| p.catalog_comment(&c)).transpose()?.flatten();
        let (Some(comment), Some(paragraph)) = (comment, paragraph) else {
            out.rest += 1;
            continue;
        };
        let start = start.unwrap_or(0);
        let end = end.unwrap_or(start);
        let Some(text) = paras.get(paragraph).map(|x| &x.text) else {
            out.rest += 1;
            continue;
        };
        let same = |m: &Mark| m.paragraph == paragraph && m.start == start && m.end == end && m.note == comment.text;
        if on.iter().any(same) {
            out.already += 1;
        } else if !out.marks.iter().any(same) {
            let quote = text.chars().skip(start).take(end.saturating_sub(start)).collect();
            out.marks.push(Mark { id: None, work_file_id: work_id, paragraph, start, end, quote, note: comment.text, replacement: None, comment_id: comment.id });
        }
    }
    Ok(out)
}

/// Puts several comments on one paper, all or none. Each must still quote the paper. Returns them as saved.
#[tauri::command]
async fn marks_put(app: AppHandle, work_id: i64, marks: Vec<Mark>) -> Result<Vec<Mark>> {
    with(&app.state::<AppState>(), |p| put_marks(p, work_id, &marks))
}

pub fn put_marks(p: &Project, work_id: i64, marks: &[Mark]) -> Result<Vec<Mark>> {
    let paras = work_paragraphs(p, work_id)?;
    let on = marks_on(p, work_id, &paras)?;
    let mut fresh = Vec::new();
    for m in marks {
        let quoted = paras.get(m.paragraph).is_some_and(|x| m.start <= m.end && m.end <= x.text.chars().count() && x.text.chars().skip(m.start).take(m.end - m.start).eq(m.quote.chars()));
        if m.id.is_some() || m.work_file_id != work_id || m.replacement.is_some() || !quoted {
            return Err("A comment did not match the paper, so none were put on it.".into());
        }
        if !on.iter().any(|o| o.paragraph == m.paragraph && o.start == m.start && o.end == m.end && o.note == m.note) {
            fresh.push(m.clone());
        }
    }
    p.marks_save_all(&fresh)
}

/// Takes back comments put on together. One that was changed or deleted since is left as it is. Returns how many were taken back.
#[tauri::command]
fn marks_take_back(state: State<AppState>, marks: Vec<Mark>) -> Result<usize> {
    with(&state, |p| p.marks_take_back(&marks))
}

/// The grading page has shown this paper with its comments on it.
#[tauri::command]
fn marks_seen(state: State<AppState>, work_id: i64) -> Result<()> {
    with(&state, |p| p.marks_seen(work_id))
}

/// What is unfinished, student by student. Reads the course and changes nothing.
#[tauri::command]
async fn ready_check(app: AppHandle, assignment_id: i64) -> Result<Vec<crate::ready::ReadyRow>> {
    with(&app.state::<AppState>(), |p| p.ready_check(assignment_id))
}

#[tauri::command]
fn hidden_words(state: State<AppState>, work_id: i64) -> Result<Vec<String>> {
    with(&state, |p| p.hidden_words(work_id))
}

#[tauri::command]
fn hidden_words_add(state: State<AppState>, work_id: i64, words: String) -> Result<Vec<String>> {
    with(&state, |p| p.hidden_words_add(work_id, &words))
}

#[tauri::command]
fn hidden_words_undo(state: State<AppState>, work_id: i64) -> Result<Vec<String>> {
    with(&state, |p| p.hidden_words_undo(work_id))
}

/// The view of one work file, read through the course's lock if it has one.
fn work_view_of(p: &Project, id: i64) -> Result<View> {
    let w = p.work_get(id)?;
    let ext = work::kind_of(Path::new(&w.original_name));
    let bytes = p.work_bytes(&w)?;
    work::view_bytes(&ext, &bytes, if p.is_locked() { None } else { Some(Path::new(&w.path)) })
}

/// The text of one work file as the checks read it, through the course's lock if it has one.
fn work_paragraphs(p: &Project, id: i64) -> Result<Vec<work::Para>> {
    let w = p.work_get(id)?;
    work::paragraphs_of(&work::kind_of(Path::new(&w.original_name)), &p.work_bytes(&w)?)
}

/// A PDF's text, so the window can show where a suggestion is. The PDF page itself cannot be marked.
#[tauri::command]
fn work_text(state: State<AppState>, work_id: i64) -> Result<Vec<work::Para>> {
    with(&state, |p| work_paragraphs(p, work_id))
}

/// A paper's own pages as a PDF, for the window to show exactly as they were handed in. Word makes the pages of a Word paper.
#[tauri::command]
async fn work_pages(app: AppHandle, work_id: i64) -> Result<tauri::ipc::Response> {
    Ok(tauri::ipc::Response::new(own_pages(&app, work_id).await?))
}

/// Gets a paper's pages ready ahead of time, so they show at once when it is opened.
#[tauri::command]
async fn work_pages_ready(app: AppHandle, work_id: i64) -> Result<()> {
    own_pages(&app, work_id).await.map(|_| ())
}

async fn own_pages(app: &AppHandle, work_id: i64) -> Result<Vec<u8>> {
    let state = app.state::<AppState>();
    let (kind, bytes, locked) = with(&state, |p| {
        let w = p.work_get(work_id)?;
        Ok((work::kind_of(Path::new(&w.original_name)), p.work_bytes(&w)?, p.is_locked()))
    })?;
    match kind.as_str() {
        "pdf" => Ok(bytes),
        // Word needs a file to open, and a locked course's papers are never written out unsealed.
        "docx" if locked => Err("This course is locked, so its Word papers are not given to Word.".into()),
        "docx" => tauri::async_runtime::spawn_blocking(move || crate::pages::of_word(&bytes).map(|p| p.to_vec())).await.map_err(|_| "The paper's pages could not be made.".to_string())?,
        _ => Err("This file has no pages of its own.".into()),
    }
}

/// How many sources were found in a paper of an annotated bibliography assignment.
#[tauri::command]
fn work_sources(state: State<AppState>, work_id: i64) -> Result<usize> {
    with(&state, |p| {
        let w = p.work_get(work_id)?;
        work::source_count(&work::kind_of(Path::new(&w.original_name)), &p.work_bytes(&w)?)
    })
}

/// A rubric row an answer-sheet score can go into: a criterion with no sub-rows, or one sub-row.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreTarget {
    criterion_id: i64,
    subrow_id: i64,
    label: String,
    max: Milli,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerPreview {
    rows: Vec<answers::Proposal>,
    targets: Vec<ScoreTarget>,
}

pub fn score_targets(rubric: &Rubric) -> Vec<ScoreTarget> {
    let mut out = Vec::new();
    for c in &rubric.criteria {
        let Some(cid) = c.id else { continue };
        if c.subrows.is_empty() {
            out.push(ScoreTarget { criterion_id: cid, subrow_id: 0, label: c.title.clone(), max: c.max });
        }
        for s in &c.subrows {
            if let Some(sid) = s.id {
                out.push(ScoreTarget { criterion_id: cid, subrow_id: sid, label: format!("{}: {}. {}", c.title, s.letter, s.title), max: s.max });
            }
        }
    }
    out
}

/// Reads an OpenAssess scores file and proposes a student for each row. Nothing is saved.
#[tauri::command]
fn answer_sheet_preview(state: State<AppState>, assignment_id: i64, path: String) -> Result<AnswerPreview> {
    with(&state, |p| {
        let a = p.assignment_get(assignment_id)?;
        let rubric = p.rubric_get(a.rubric_id.ok_or("This assignment has no rubric yet. Choose one first.")?)?;
        let targets = score_targets(&rubric);
        if targets.is_empty() {
            return Err("The rubric has no rows to put a score in.".into());
        }
        let rows = answers::read_scores(Path::new(&path))?;
        Ok(AnswerPreview { rows: answers::propose(rows, &p.student_list()?), targets })
    })
}

/// Students who already have a score in the chosen row, so the review can say which scores an import would replace.
#[tauri::command]
fn answer_sheet_existing(state: State<AppState>, assignment_id: i64, criterion_id: i64, subrow_id: i64) -> Result<Vec<i64>> {
    with(&state, |p| p.scored_in_row(assignment_id, criterion_id, subrow_id))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerPick {
    student_id: i64,
    earned: Milli,
    possible: Milli,
}

/// Saves the confirmed rows: each Earned of Possible scaled to the row's maximum. Returns how many were saved.
#[tauri::command]
fn answer_sheet_apply(state: State<AppState>, assignment_id: i64, criterion_id: i64, subrow_id: i64, picks: Vec<AnswerPick>) -> Result<usize> {
    with(&state, |p| apply_answer_sheet(p, assignment_id, criterion_id, subrow_id, &picks))
}

pub fn apply_answer_sheet(p: &mut Project, assignment_id: i64, criterion_id: i64, subrow_id: i64, picks: &[AnswerPick]) -> Result<usize> {
    let a = p.assignment_get(assignment_id)?;
    let rubric = p.rubric_get(a.rubric_id.ok_or("This assignment has no rubric yet.")?)?;
    let target = score_targets(&rubric)
        .into_iter()
        .find(|t| t.criterion_id == criterion_id && t.subrow_id == subrow_id)
        .ok_or("That rubric row is not in this assignment's rubric.")?;
    let mut seen = std::collections::HashSet::new();
    for pk in picks {
        if !seen.insert(pk.student_id) {
            return Err("Two rows are given to the same student. Settle them in the review first.".into());
        }
        if pk.possible <= 0 {
            return Err("A row has no possible score, so it cannot be scaled.".into());
        }
    }
    let scores: Vec<(i64, Milli)> = picks.iter().map(|pk| (pk.student_id, answers::scale(pk.earned, pk.possible, target.max))).collect();
    p.grade_set_row_scores(assignment_id, criterion_id, subrow_id, &scores)?;
    Ok(scores.len())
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
fn grade_set_liberal(
    state: State<AppState>,
    assignment_id: i64,
    student_id: i64,
    criterion_id: i64,
    subrow_id: i64,
    level_id: Option<i64>,
    score: Option<Milli>,
) -> Result<GradeSheet> {
    with(&state, |p| p.grade_set_liberal(assignment_id, student_id, criterion_id, subrow_id, level_id, score))
}

/// `use_read` is "strict", "liberal", "final" or null (follow the assignment). `final_score` is used with "final".
#[tauri::command]
fn grade_set_read(state: State<AppState>, assignment_id: i64, student_id: i64, use_read: Option<String>, final_score: Option<Milli>) -> Result<GradeSheet> {
    with(&state, |p| p.grade_set_read(assignment_id, student_id, use_read.as_deref(), final_score))
}

#[tauri::command]
fn feedback_paragraph(state: State<AppState>, assignment_id: i64, student_id: i64) -> Result<String> {
    with(&state, |p| p.feedback_paragraph(assignment_id, student_id))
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
    with(&state, |p| {
        let list = p.comment_list()?;
        // Two built-in comments are distinct catalog entries by design; only pairs involving the instructor's own comments are flagged.
        let built_in = |id: i64| list.iter().any(|c| c.id == Some(id) && c.catalog_id.is_some());
        Ok(project::near_duplicates(&list).into_iter().filter(|(a, b, _)| !(built_in(*a) && built_in(*b))).map(|(a, b, similarity)| DuplicatePair { a, b, similarity }).collect())
    })
}

/// Imports comments from a CSV, Excel (.xlsx) or Word (.docx) file with a Text column (and optionally Code, Title, Tags, Section); a Word
/// file without such a table gives one comment per paragraph. Every sheet of a workbook is read, and the heading row may sit below notes.
/// Text is kept exactly as it is in the file. Comments already in the library are skipped. A problem found in the file stops the import
/// before anything is added.
#[derive(Serialize, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportCount {
    comments: usize,
    /// Checks for the grammar check, from Look for and Words columns.
    checks: usize,
}

/// With `assignment_id`, the comments are kept with that assignment instead, and Criterion, Part and Level columns tie them to its rubric.
#[tauri::command]
fn comment_import(state: State<AppState>, path: String, assignment_id: Option<i64>) -> Result<ImportCount> {
    let tables = comment_tables(Path::new(&path))?;
    with(&state, |p| {
        let rubric = match assignment_id {
            Some(a) => p.assignment_get(a)?.rubric_id.map(|r| p.rubric_get(r)).transpose()?,
            None => None,
        };
        let tx = p.conn.unchecked_transaction().map_err(project::err)?;
        let mut n = ImportCount::default();
        let many = tables.len() > 1;
        for (sheet, table) in &tables {
            let got = import_with_checks(p, table, rubric.as_ref(), if many { Some(sheet.as_str()) } else { None }, assignment_id)?;
            n.comments += got.comments;
            n.checks += got.checks;
        }
        tx.commit().map_err(project::err)?;
        Ok(n)
    })
}

/// The tables of a comments file, each with a name (the sheet, or the file kind). Workbook sheets without a comment heading row are left
/// out; a workbook with none at all is an error.
fn comment_tables(path: &Path) -> Result<Vec<(String, crate::office::Table)>> {
    Ok(match work::kind_of(path).as_str() {
        "xlsx" => {
            let mut out = Vec::new();
            for (name, _) in crate::office::xlsx_sheets(path)? {
                let t = crate::office::read_xlsx_sheet(path, &name)?;
                if heading_row(&t).is_some() {
                    out.push((name, t));
                }
            }
            if out.is_empty() {
                return Err("No sheet of this workbook has a column headed Text, Comment or Student comment.".into());
            }
            out
        }
        "docx" => vec![("Word".into(), crate::office::comments_from_docx(path)?)],
        _ => {
            let (h, mut rows) = read_csv_raw(path)?;
            rows.insert(0, h);
            vec![("CSV".into(), rows)]
        }
    })
}

const TEXT_HEADINGS: &[&str] = &["student comment", "student comments", "text", "comment", "comments", "feedback"];

fn norm_heading(h: &str) -> String {
    h.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The row holding the headings: the first of the first 30 rows with a comment-text heading.
fn heading_row(table: &[Vec<String>]) -> Option<usize> {
    table.iter().take(30).position(|r| r.iter().any(|h| TEXT_HEADINGS.contains(&norm_heading(h).as_str())))
}

/// Adds the comments in `table` (first row headings) to the library, skipping exact repeats. With `rubric`, Criterion and Level columns
/// tie each comment to that rubric's criterion and level, matched by name. Comment text is stored exactly as it is in the table.
fn import_comments(p: &Project, table: &[Vec<String>], rubric: Option<&Rubric>) -> Result<usize> {
    import_comments_from(p, table, rubric, None)
}

fn slug(s: &str) -> String {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-")
}

/// As `import_comments`, for a table whose heading row may sit below notes. `sheet` names the source in messages and, for a workbook of
/// several sheets, becomes a subject tag. Duplicate codes in the file are reported (with sheet and rows) before anything is written.
fn import_comments_from(p: &Project, table: &[Vec<String>], rubric: Option<&Rubric>, sheet: Option<&str>) -> Result<usize> {
    Ok(import_with_checks(p, table, rubric, sheet, None)?.comments)
}

/// As `import_comments_from`, also adding a grammar check for each row with Look for and Words filled in (tied to that row's comment,
/// which may already be in the library). With `assignment`, the comments are kept with that assignment and no checks are added, since
/// checks belong to the whole course.
fn import_with_checks(p: &Project, table: &[Vec<String>], rubric: Option<&Rubric>, sheet: Option<&str>, assignment: Option<i64>) -> Result<ImportCount> {
    let where_ = sheet.map(|s| format!(" on sheet {s}")).unwrap_or_default();
    let head = heading_row(table).ok_or_else(|| format!("The comments need a column headed Text, Comment or Student comment{where_}."))?;
    let headers: Vec<String> = table[head].iter().map(|h| norm_heading(h)).collect();
    let rows = &table[head + 1..];
    // Names in order of preference: "Student comment" wins over a plain "Comment" column.
    let col = |names: &[&str]| names.iter().find_map(|n| headers.iter().position(|h| h == n));
    let text_col = col(TEXT_HEADINGS).expect("the heading row has a text column");
    let (code_col, title_col, tags_col) = (col(&["code", "shortcut", "id"]), col(&["title", "issue", "name"]), col(&["tags", "tag"]));
    let (section_col, subject_col) = (col(&["section"]), col(&["subject"]));
    let (crit_col, level_col) = (col(&["criterion", "criteria"]), col(&["level", "rating"]));
    let part_col = col(&["part", "sub-row", "subrow"]);
    let (look_col, words_col) = (col(&["look for", "check"]), col(&["words", "words to look for"]));
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    // Check the whole file first.
    let mut codes: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        let line = head + i + 2;
        let code = code_col.and_then(|c| r.get(c)).map(|c| c.trim().trim_start_matches('/').to_lowercase()).unwrap_or_default();
        if r.get(text_col).is_none_or(|t| t.trim().is_empty()) {
            continue;
        }
        let look = look_col.and_then(|c| r.get(c)).map(|s| s.trim().to_string()).unwrap_or_default();
        let words = words_col.and_then(|c| r.get(c)).map(|s| s.trim().to_string()).unwrap_or_default();
        if !look.is_empty() && crate::grammar::kind_from_label(&look).is_none() {
            let kinds: Vec<&str> = crate::grammar::KINDS.iter().map(|k| k.1).collect();
            return Err(format!("Row {line}{where_}: Look for says \"{look}\". Use one of: {}. Nothing was imported.", kinds.join("; ")));
        }
        if look.is_empty() != crate::grammar::phrases(&words).is_empty() {
            return Err(format!("Row {line}{where_}: fill in both Look for and Words, or leave both empty. Nothing was imported."));
        }
        if code.is_empty() {
            continue;
        }
        if let Some(first) = codes.insert(code.clone(), line) {
            return Err(format!("Rows {first} and {line}{where_} both use the code {code}. Nothing was imported."));
        }
    }
    let there = match assignment {
        Some(a) => p.assignment_comments(a)?,
        None => p.comment_list()?,
    };
    let mut existing: Vec<(String, i64)> = there.into_iter().filter_map(|c| Some((c.text, c.id?))).collect();
    let mut checks = p.check_list()?;
    let mut n = ImportCount::default();
    for r in rows {
        let get = |i: Option<usize>| i.and_then(|i| r.get(i)).cloned().unwrap_or_default();
        let text = get(Some(text_col));
        if text.trim().is_empty() {
            continue;
        }
        // A check for a comment the library has: tie it to that comment.
        let mut add_check = |comment_id: i64| -> Result<()> {
            if assignment.is_some() {
                return Ok(());
            }
            let Some(kind) = crate::grammar::kind_from_label(&get(look_col)) else { return Ok(()) };
            let words = get(words_col).trim().to_string();
            if checks.iter().any(|c| c.kind == kind && c.words.eq_ignore_ascii_case(&words) && c.comment_id == Some(comment_id)) {
                return Ok(());
            }
            checks.push(p.check_save(&crate::grammar::Check { kind: kind.into(), words, comment_id: Some(comment_id), enabled: true, ..Default::default() })?);
            n.checks += 1;
            Ok(())
        };
        if let Some((_, id)) = existing.iter().find(|e| e.0 == text) {
            add_check(*id)?;
            continue;
        }
        let mut tags: Vec<String> = get(tags_col).split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        let subject = match subject_col {
            Some(_) => get(subject_col),
            None => sheet.map(str::to_string).unwrap_or_default(),
        };
        for t in [slug(&subject), if get(section_col).trim().is_empty() { String::new() } else { format!("section-{}", slug(&get(section_col))) }] {
            if !t.is_empty() && !tags.contains(&t) {
                tags.push(t);
            }
        }
        let tags = if tags_col.is_some() && tags.join(",") == get(tags_col) { get(tags_col) } else { tags.join(",") };
        let mut c = Comment { text: text.clone(), code: get(code_col).trim().to_string(), title: get(title_col), tags, assignment_id: assignment, ..Default::default() };
        if let Some(rb) = rubric {
            let crit_name = get(crit_col);
            if let Some(cr) = rb.criteria.iter().find(|x| !crit_name.trim().is_empty() && same(&x.title, &crit_name)) {
                c.criterion_id = cr.id;
                let level_name = get(level_col);
                if assignment.is_some() {
                    // Levels of different parts often share a name, so a level counts only with its part named.
                    let part = get(part_col);
                    let sub = cr.subrows.iter().find(|s| !part.trim().is_empty() && (same(&s.letter, &part) || same(&s.title, &part)));
                    c.subrow_id = sub.and_then(|s| s.id);
                    let levels = sub.map_or(&cr.levels, |s| &s.levels);
                    c.level_id = levels.iter().find(|l| !level_name.trim().is_empty() && same(&l.label, &level_name)).and_then(|l| l.id);
                } else if !level_name.trim().is_empty() {
                    c.level_id = cr.levels.iter().chain(cr.subrows.iter().flat_map(|s| s.levels.iter())).find(|l| same(&l.label, &level_name)).and_then(|l| l.id);
                }
            }
        }
        let saved = match p.comment_save(&c) {
            Ok(s) => s,
            Err(_) => {
                // A code already in use (or one with spaces): keep the comment, drop the code.
                c.code.clear();
                p.comment_save(&c)?
            }
        };
        let id = saved.id.ok_or("The comment was not saved.")?;
        add_check(id)?;
        existing.push((text, id));
        n.comments += 1;
    }
    Ok(n)
}

#[tauri::command]
fn workbook_sheets(path: String) -> Result<Vec<workbook::SheetInfo>> {
    workbook::sheets(Path::new(&path))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbookReport {
    rubric_id: Option<i64>,
    criteria: usize,
    levels: usize,
    comments: usize,
}

/// Imports a grading workbook: a new rubric from `rubric_sheet` (with the column mapping the instructor confirmed) and comments from
/// `comment_sheet`. Either sheet may be left out.
#[tauri::command]
fn workbook_import(
    state: State<AppState>,
    path: String,
    rubric_sheet: Option<String>,
    mapping: Option<workbook::RubricMapping>,
    rubric_name: String,
    comment_sheet: Option<String>,
) -> Result<WorkbookReport> {
    let path = Path::new(&path);
    let rubric = match &rubric_sheet {
        Some(sheet) => {
            let table = workbook::rubric_table(path, sheet)?;
            let name = if rubric_name.trim().is_empty() { sheet.clone() } else { rubric_name };
            Some(workbook::rubric_from(&table, &mapping.unwrap_or_default(), &name)?)
        }
        None => None,
    };
    let comments = match &comment_sheet {
        Some(sheet) => Some(workbook::comment_table(path, sheet)?),
        None => None,
    };
    with(&state, |p| {
        let saved = match &rubric {
            Some(r) => Some(p.rubric_save(r)?),
            None => None,
        };
        let n = match &comments {
            Some(t) => import_comments(p, t, saved.as_ref())?,
            None => 0,
        };
        Ok(WorkbookReport {
            rubric_id: saved.as_ref().and_then(|r| r.id),
            criteria: saved.as_ref().map_or(0, |r| r.criteria.len()),
            levels: saved.as_ref().map_or(0, |r| r.criteria.iter().map(|c| c.levels.len() + c.subrows.iter().map(|s| s.levels.len()).sum::<usize>()).sum()),
            comments: n,
        })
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

/// A sample of the file layout an import reads: "comments" (a comment library) or "rubric" (a rubric grid), as CSV, Excel or Word by
/// the file's extension. The instructor fills it in and imports it.
#[tauri::command]
fn sample_file(kind: String, path: String) -> Result<()> {
    let t = |rows: &[&[&str]]| -> crate::office::Table { rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect() };
    let (sheet, note, table) = match kind.as_str() {
        "comments" => (
            "Comment library",
            "One comment per row. Text is needed; Code (a short word to find it by), Title and Tags are optional. Text is kept exactly as typed. To have the grammar check suggest a comment, fill in Look for (Sentence starts with; Sentence starts with, then a verb; Sentence ends with; Word or phrase) and Words (separate several with semicolons). Delete these sample rows and add your own, then import the file.",
            t(&[
                &["Code", "Title", "Text", "Tags", "Look for", "Words"],
                &["thesis", "Thesis is vague", "Your thesis names a topic but not a claim. Finish the sentence \"In this paper I argue that...\"", "thesis", "", ""],
                &["cite", "Cite sources", "Add an in-text citation (author, year) for every idea that comes from a source.", "apa,sources", "", ""],
                &["reading", "Uses the reading", "Your examples from this week's reading show close, careful engagement with the material.", "praise", "", ""],
                &["utilize", "Plain words", "Use \"use\" here. \"Utilize\" adds length without adding meaning.", "word choice", "Word or phrase", "utilize; utilization"],
            ]),
        ),
        "rubric" => (
            "Rubric",
            "Criteria down the left, levels across the top with their points in brackets, a description in each cell. Put a criterion's description on a second line of its cell. Points can also go in the cells (for example, 18-20 pts). Replace the samples with your own rubric, then import the file.",
            t(&[
                &["Criteria", "Exemplary (4)", "Proficient (3)", "Developing (2)", "Beginning (1)"],
                &["Thesis
States the paper's main claim", "Clear, specific and arguable.", "Clear but broad.", "A topic, not a claim.", "Missing."],
                &["Evidence
Supports each claim with sources", "Strong, varied and explained.", "Adequate and mostly explained.", "Thin or not explained.", "None."],
                &["Organization", "Logical, with clear transitions.", "Mostly logical.", "Hard to follow in places.", "No clear order."],
            ]),
        ),
        _ => return Err("Unknown sample.".into()),
    };
    write_table(Path::new(&path), sheet, note, &table)
}

/// Writes a table as CSV (with a byte-order mark, so Excel reads it as UTF-8), Excel or Word, by the file's extension.
fn write_table(p: &Path, sheet: &str, note: &str, table: &crate::office::Table) -> Result<()> {
    match work::kind_of(p).as_str() {
        "xlsx" => crate::office::write_xlsx(p, sheet, table),
        "docx" => crate::office::write_docx(p, sheet, note, table),
        _ => {
            let mut buf = vec![0xEF, 0xBB, 0xBF];
            {
                let mut w = csv::WriterBuilder::new().terminator(csv::Terminator::CRLF).from_writer(&mut buf);
                for row in table {
                    w.write_record(row).map_err(project::err)?;
                }
                w.flush().map_err(project::err)?;
            }
            std::fs::write(p, buf).map_err(project::err)
        }
    }
}

/// Exports the library as CSV, Excel or Word, by the file's extension.
#[tauri::command]
fn comment_export(state: State<AppState>, path: String) -> Result<usize> {
    let (comments, checks) = with(&state, |p| Ok((p.comment_list()?, p.check_list()?)))?;
    let mut table: crate::office::Table = vec![["Code", "Title", "Text", "Tags", "Uses", "Look for", "Words"].iter().map(|s| s.to_string()).collect()];
    // A comment with several checks is written once for each; importing the file brings the comment in once, with every check.
    for c in &comments {
        let row = || vec![c.code.clone(), c.title.clone(), c.text.clone(), c.tags.clone(), c.uses.to_string()];
        let mine: Vec<_> = checks.iter().filter(|k| k.comment_id.is_some() && k.comment_id == c.id && k.enabled).collect();
        if mine.is_empty() {
            table.push([row(), vec![String::new(), String::new()]].concat());
        }
        for k in mine {
            table.push([row(), vec![crate::grammar::kind_label(&k.kind).into(), k.words.clone()]].concat());
        }
    }
    let p = Path::new(&path);
    match work::kind_of(p).as_str() {
        "xlsx" => crate::office::write_xlsx(p, "Comment library", &table)?,
        "docx" => crate::office::write_docx(p, "Comment library", "Exported from OpenStage Grade. Import this file to bring the comments into another course.", &table)?,
        _ => {
            let mut buf = vec![0xEF, 0xBB, 0xBF];
            {
                let mut w = csv::WriterBuilder::new().terminator(csv::Terminator::CRLF).from_writer(&mut buf);
                for row in &table {
                    w.write_record(row).map_err(project::err)?;
                }
                w.flush().map_err(project::err)?;
            }
            std::fs::write(p, buf).map_err(project::err)?;
        }
    }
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

/// The class summary as CSV, or as a tagged PDF (criterion averages in the form's table, the distribution on the last page).
#[tauri::command]
fn export_summary(app: AppHandle, state: State<AppState>, assignment_id: i64, path: String) -> Result<()> {
    if work::kind_of(Path::new(&path)) != "pdf" {
        return with(&state, |p| export::summary_csv(p, &p.assignment_get(assignment_id)?, Path::new(&path)));
    }
    let template_path = app.path().app_config_dir().ok().map(|d| d.join("grading-form.json"));
    let template = Template::load(template_path.as_deref())?;
    let (a, form) = with(&state, |p| {
        let a = p.assignment_get(assignment_id)?;
        let (rubric, res) = export::results(p, &a)?;
        Ok((a.clone(), summary_form(p, &a, &rubric, &res)?))
    })?;
    std::fs::write(&path, pdf::render(&template, &[form], &format!("{}: class summary", a.name))?).map_err(project::err)
}

fn summary_form(p: &Project, a: &Assignment, rubric: &Rubric, res: &[export::StudentResult]) -> Result<Form> {
    let scored: Vec<&export::StudentResult> = res.iter().filter(|r| r.score.is_some()).collect();
    let avg = |vals: Vec<Milli>| -> (String, usize) {
        if vals.is_empty() {
            (String::new(), 0)
        } else {
            (format_fixed((vals.iter().map(|v| *v as i128).sum::<i128>() / vals.len() as i128) as Milli, 2), vals.len())
        }
    };
    let row_avg = |cid: i64, sid: i64| avg(scored.iter().filter_map(|r| r.sheet.rows.iter().find(|x| x.criterion_id == cid && x.subrow_id == sid).and_then(|x| x.score)).collect());
    let mut rows = Vec::new();
    for (i, c) in rubric.criteria.iter().enumerate() {
        let cid = c.id.unwrap_or_default();
        let label = format!("{}. {}", i + 1, c.title);
        if c.subrows.is_empty() {
            let (v, n) = row_avg(cid, 0);
            rows.push(FormRow { sub: false, label, description: String::new(), max: format_milli(c.max), score: v, level: String::new(), comment: format!("Average of {n} scored students.") });
        } else {
            rows.push(FormRow { sub: false, label, description: String::new(), max: String::new(), score: String::new(), level: String::new(), comment: String::new() });
            for s in &c.subrows {
                let (v, n) = row_avg(cid, s.id.unwrap_or_default());
                rows.push(FormRow { sub: true, label: format!("{}. {}", s.letter, s.title), description: String::new(), max: format_milli(s.max), score: v, level: String::new(), comment: format!("Average of {n} scored students.") });
            }
        }
    }
    let totals: Vec<(Milli, Milli)> = scored.iter().map(|r| (r.score.unwrap_or(0), r.possible)).collect();
    let (total, _) = avg(totals.iter().map(|t| t.0).collect());
    let possible = res.first().map(|r| format_milli(r.possible)).unwrap_or_default();
    let mut lines = vec![format!("{} of {} students have scores; {} are fully scored.", scored.len(), res.len(), scored.iter().filter(|r| r.complete).count())];
    lines.push(String::new());
    lines.push("Score distribution (percent of points possible):".into());
    for (band, n) in export::distribution(&totals) {
        lines.push(format!("{band}: {n} student{}", if n == 1 { "" } else { "s" }));
    }
    let mut sorted: Vec<Milli> = totals.iter().map(|t| t.0).collect();
    sorted.sort();
    if let (Some(lo), Some(hi)) = (sorted.first(), sorted.last()) {
        let median = if sorted.len() % 2 == 1 { sorted[sorted.len() / 2] } else { (sorted[sorted.len() / 2 - 1] + sorted[sorted.len() / 2]) / 2 };
        lines.push(String::new());
        lines.push(format!("Lowest {}, median {}, highest {}.", format_milli(*lo), format_fixed(median, 2), format_milli(*hi)));
    }
    Ok(Form {
        assignment: format!("{}: class summary", a.name),
        course: p.course_name()?,
        student: "Whole class (averages)".into(),
        date: pdf::today(),
        rows,
        total,
        possible,
        additional: lines.join("\n"),
    })
}

fn safe_file_name(s: &str) -> String {
    let cleaned: String = s.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    cleaned.trim().trim_end_matches('.').to_string()
}

/// The rubric feedback for one student, as the comments placed at the start of an annotated Word copy: the total, then one comment per
/// scored or commented row (the row's comment exactly as written), then the additional comments.
fn rubric_notes(a: &Assignment, rubric: &Rubric, sheet: &GradeSheet) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(t) = sheet.total.as_ref().filter(|_| sheet.any_scored()) {
        let pct = if t.weighted { "%" } else { "" };
        notes.push(format!("{}: {}{pct} of {}{pct}{}", a.name, format_fixed(t.value, a.decimals as u32), format_milli(t.possible), if t.complete { "." } else { " (not every row scored yet)." }));
    }
    for c in &rubric.criteria {
        let cid = c.id.unwrap_or_default();
        let mut rows: Vec<(String, Milli, i64)> = Vec::new();
        if c.subrows.is_empty() {
            rows.push((c.title.clone(), c.max, 0));
        } else {
            for s in &c.subrows {
                rows.push((format!("{} {}. {}", c.title, s.letter, s.title), s.max, s.id.unwrap_or_default()));
            }
        }
        for (label, max, sid) in rows {
            let Some(r) = sheet.rows.iter().find(|r| r.criterion_id == cid && r.subrow_id == sid) else { continue };
            if r.score.is_none() && r.comment.is_empty() {
                continue;
            }
            let mut n = match r.score {
                Some(v) => format!("{label}: {} of {}.", format_milli(v), format_milli(max)),
                None => format!("{label}:"),
            };
            if !r.comment.is_empty() {
                n.push('\n');
                n.push_str(&r.comment);
            }
            notes.push(n);
        }
    }
    if !sheet.additional.is_empty() {
        notes.push(sheet.additional.clone());
    }
    notes
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AnnotatedReport {
    files: Vec<String>,
    /// Students or files left out, with the reason.
    skipped: Vec<String>,
    comments: usize,
    changes: usize,
    fixes_skipped: usize,
    /// Style check findings (APA 7 or MLA 9) kept out of the students' copies because no reviewed catalog comment matches them yet.
    apa_held: usize,
}

/// Writes an annotated copy of each student's Word file into `folder`: the rubric feedback as comments at the start, and with `include_apa`
/// the Style check findings (APA 7 or MLA 9, as the assignment follows) as comments on the text they concern and the certain fixes as tracked changes, all under `author`. The copies in the
/// course, and the students' own files, are not changed. A locked course's files are unsealed in memory only.
#[tauri::command]
fn export_annotated(state: State<AppState>, assignment_id: i64, folder: String, author: String, include_apa: bool, student_ids: Option<Vec<i64>>) -> Result<AnnotatedReport> {
    with(&state, |p| write_annotated(p, assignment_id, Path::new(&folder), &author, include_apa, student_ids.as_deref()))
}

/// The student-facing text for an APA 7 review finding: the course's copy of the reviewed catalog comment its palette code maps to.
fn apa_student_text(p: &Project, palette_code: Option<&str>) -> Result<Option<String>> {
    let Some(id) = palette_code.and_then(|c| crate::catalog::palette_map().get(c)) else { return Ok(None) };
    Ok(p.catalog_comment(id)?.map(|c| c.text))
}

#[tauri::command]
fn comment_catalog() -> Vec<crate::catalog::Subject> {
    crate::catalog::subjects()
}

/// APA 7 review palette codes and the catalog IDs they resolve to.
#[tauri::command]
fn comment_palette_map() -> std::collections::HashMap<String, String> {
    crate::catalog::palette_map().clone()
}

#[tauri::command]
fn comment_catalog_restore(state: State<AppState>, id: i64) -> Result<Comment> {
    with(&state, |p| p.catalog_restore(id))
}

#[tauri::command]
fn comment_catalog_keep(state: State<AppState>, id: i64) -> Result<Comment> {
    with(&state, |p| p.catalog_keep(id))
}

pub fn write_annotated(p: &Project, assignment_id: i64, folder: &Path, author: &str, include_apa: bool, student_ids: Option<&[i64]>) -> Result<AnnotatedReport> {
    let author = author.trim().to_string();
    if author.is_empty() {
        return Err("Set your name in Settings and privacy first. It is shown on each comment and change.".into());
    }
    let date = crate::annotate::now_iso();
    {
        let a = p.assignment_get(assignment_id)?;
        // The APA 7 review never reaches a paper written in another style.
        let apa_paper = a.apa_paper().filter(|_| include_apa);
        // The MLA, Chicago and Turabian reviews, for an assignment in one of those styles.
        let other = (include_apa && work::has_style_review(&a.style)).then(|| a.style.clone());
        let rubric = p.rubric_get(a.rubric_id.ok_or("This assignment has no rubric yet.")?)?;
        let files = p.work_list(a.id)?;
        let mut rep = AnnotatedReport::default();
        for s in p.student_list()? {
            let sid = s.id.unwrap_or_default();
            if student_ids.as_ref().is_some_and(|ids| !ids.contains(&sid)) {
                continue;
            }
            let mine: Vec<&WorkFile> = files.iter().filter(|w| w.student_id == sid).collect();
            let words: Vec<&&WorkFile> = mine.iter().filter(|w| work::kind_of(Path::new(&w.original_name)) == "docx").collect();
            if words.is_empty() {
                if !mine.is_empty() || student_ids.is_some() {
                    rep.skipped.push(format!("{}: no Word (.docx) file", s.name));
                }
                continue;
            }
            let sheet = p.grade_get(a.id, sid)?.recorded();
            let marked = words.iter().any(|w| p.mark_list(w.id).is_ok_and(|v| !v.is_empty()));
            if !sheet.any_scored() && apa_paper.is_none() && other.is_none() && !marked {
                rep.skipped.push(format!("{}: nothing scored yet", s.name));
                continue;
            }
            let start_notes = rubric_notes(&a, &rubric, &sheet);
            for w in words {
                let bytes = p.work_bytes(w)?;
                let mut plan = crate::annotate::Plan { author: author.clone(), date: date.clone(), start_notes: start_notes.clone(), span_notes: vec![] };
                // Comments and edits made on the paper, as they were typed or chosen.
                let marks = p.mark_list(w.id)?;
                // A style suggestion already put on the paper is not added a second time.
                let on_paper = |para: usize, start: Option<usize>, end: Option<usize>, text: &str| marks.iter().any(|m| m.paragraph == para && Some(m.start) == start && Some(m.end) == end && m.note == text);
                for m in marks.iter().cloned() {
                    plan.span_notes.push(crate::annotate::SpanNote { paragraph: m.paragraph, start: Some(m.start), end: Some(m.end), text: m.note, fix: m.replacement });
                }
                if let Some(paper) = &apa_paper {
                    for f in work::apa_findings("docx", &bytes, paper, &a.checks())? {
                        // Students receive only reviewed catalog text (the course's copy); a finding without one stays for the instructor.
                        let Some(text) = apa_student_text(p, f.palette_code.as_deref())? else {
                            rep.apa_held += 1;
                            continue;
                        };
                        match f.paragraph {
                            Some(para) if on_paper(para, f.start, f.end, &text) => {}
                            Some(para) => plan.span_notes.push(crate::annotate::SpanNote { paragraph: para, start: f.start, end: f.end, text, fix: f.fix }),
                            None => plan.start_notes.push(text),
                        }
                    }
                }
                if let Some(style) = &other {
                    for f in work::style_findings(style, "docx", &bytes, &a.checks())? {
                        // Every MLA, Chicago and Turabian rule names its catalog comment; the student gets the course's copy of it.
                        let Some(text) = f.palette_code.map(|id| p.catalog_comment(id)).transpose()?.flatten().map(|c| c.text) else {
                            rep.apa_held += 1;
                            continue;
                        };
                        match f.paragraph {
                            Some(para) if on_paper(para, f.start, f.end, &text) => {}
                            Some(para) => plan.span_notes.push(crate::annotate::SpanNote { paragraph: para, start: f.start, end: f.end, text, fix: f.fix }),
                            None => plan.start_notes.push(text),
                        }
                    }
                }
                let (out, r) = match crate::annotate::annotate(&bytes, &plan) {
                    Ok(x) => x,
                    Err(e) => {
                        rep.skipped.push(format!("{} ({}): {e}", s.name, w.original_name));
                        continue;
                    }
                };
                let stem = Path::new(&w.original_name).file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
                let target = project::free_name(folder, &format!("{} - {} (annotated).docx", safe_file_name(&s.name), safe_file_name(&stem)));
                std::fs::write(&target, out).map_err(project::err)?;
                rep.files.push(target.to_string_lossy().into_owned());
                rep.comments += r.comments;
                rep.changes += r.changes;
                rep.fixes_skipped += r.fixes_skipped;
            }
        }
        if rep.files.is_empty() && rep.skipped.is_empty() {
            return Err("No student has a Word file for this assignment.".into());
        }
        Ok(rep)
    }
}

/// Builds the form data for one student.
pub fn form_for(p: &Project, a: &Assignment, rubric: &Rubric, student: &Student) -> Result<Form> {
    let sheet = p.grade_get(a.id, student.id.unwrap_or_default())?.recorded();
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
    let any = sheet.any_scored();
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
        let names = file_names(p)?;
        let mut forms = Vec::new();
        for s in p.student_list()? {
            let sid = s.id.unwrap_or_default();
            if let Some(ids) = &student_ids {
                if !ids.contains(&sid) {
                    continue;
                }
            } else if !p.grade_get(a.id, sid)?.any_scored() {
                continue;
            }
            forms.push((names[&sid].clone(), form_for(p, &a, &rubric, &s)?));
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
        let forms: Vec<Form> = forms.into_iter().map(|f| f.1).collect();
        std::fs::write(&path, pdf::render(&template, &forms, &format!("{} grading forms", a.name))?).map_err(project::err)?;
        files.push(path.to_string_lossy().into_owned());
    } else {
        for (name, f) in &forms {
            let path = folder.join(format!("{name} - {}.pdf", safe_file_name(&a.name)));
            std::fs::write(&path, pdf::render(&template, std::slice::from_ref(f), &format!("{}: {}", a.name, f.student))?).map_err(project::err)?;
            files.push(path.to_string_lossy().into_owned());
        }
    }
    Ok(FormsReport { files })
}

/// One student's graded paper as one PDF, written where the instructor chose: the paper with its comments and edits, the grading form,
/// and the note to the student. Nothing in the course changes.
#[tauri::command]
async fn export_graded(app: AppHandle, work_id: i64, path: String, places: Option<Vec<pdf::Place>>) -> Result<()> {
    let state = app.state::<AppState>();
    let template_path = app.path().app_config_dir().ok().map(|d| d.join("grading-form.json"));
    let template = Template::load(template_path.as_deref())?;
    // With the marks' places on the paper's own pages, those pages are used; without them, the paper's words are laid out instead.
    let own = match places {
        Some(places) => Some((own_pages(&app, work_id).await?, places)),
        None => None,
    };
    let bytes = with(&state, |p| graded_pdf(p, &template, work_id, own.as_ref().map(|(b, l)| (b.as_slice(), l.as_slice())), false))?;
    std::fs::write(&path, bytes).map_err(|e| format!("The PDF could not be saved. If it is open in another program, close it there and try again. ({e})"))
}

/// The same PDF, for one paper of a class being handed back: it goes in `folder`, named for the student, and has the student's real name
/// on it even while names are hidden. Returns the file's name. One saved earlier under that name is replaced.
#[tauri::command]
async fn export_graded_class(app: AppHandle, work_id: i64, folder: String, places: Option<Vec<pdf::Place>>) -> Result<String> {
    let state = app.state::<AppState>();
    let template_path = app.path().app_config_dir().ok().map(|d| d.join("grading-form.json"));
    let template = Template::load(template_path.as_deref())?;
    let own = match places {
        Some(places) => Some((own_pages(&app, work_id).await?, places)),
        None => None,
    };
    with(&state, |p| write_graded(p, &template, work_id, Path::new(&folder), own.as_ref().map(|(b, l)| (b.as_slice(), l.as_slice()))))
}

fn write_graded(p: &Project, template: &Template, work_id: i64, folder: &Path, own: Option<(&[u8], &[pdf::Place])>) -> Result<String> {
    let w = p.work_get(work_id)?;
    let a = p.assignment_get(w.assignment_id)?;
    let bytes = graded_pdf(p, template, work_id, own, true)?;
    let name = file_names(p)?.remove(&w.student_id).ok_or("That student is no longer in the course.")?;
    let file = format!("{name} - {}{} (graded).pdf", safe_file_name(&a.name), which_file(p, &w)?);
    std::fs::write(folder.join(&file), bytes).map_err(|e| format!("The PDF could not be saved. If it is open in another program, close it there and try again. ({e})"))?;
    Ok(file)
}

/// The name each student's files are given. Two students with the same name get their student IDs, or a number, as well, so one student's
/// file never replaces another's.
fn file_names(p: &Project) -> Result<std::collections::HashMap<i64, String>> {
    let all: Vec<(i64, String, String)> = p.student_list()?.into_iter().map(|s| (s.id.unwrap_or_default(), safe_file_name(&s.name), safe_file_name(&s.sis_id))).collect();
    let mut used = std::collections::HashSet::new();
    let mut out = std::collections::HashMap::new();
    for (id, name, sis) in &all {
        // File names that differ only in capitals are the same file on Windows and on most Macs.
        let shared = all.iter().filter(|x| x.1.to_lowercase() == name.to_lowercase()).count() > 1;
        let base = if shared && !sis.is_empty() { format!("{name} ({sis})") } else { name.clone() };
        let mut file = base.clone();
        let mut n = 2;
        while !used.insert(file.to_lowercase()) {
            file = format!("{base} {n}");
            n += 1;
        }
        out.insert(*id, file);
    }
    Ok(out)
}

/// " 2" for a student's second file for an assignment; nothing when there is only one.
fn which_file(p: &Project, w: &WorkFile) -> Result<String> {
    let mine: Vec<i64> = p.work_list(w.assignment_id)?.into_iter().filter(|x| x.student_id == w.student_id).map(|x| x.id).collect();
    let number = mine.iter().position(|id| *id == w.id).unwrap_or(0) + 1;
    Ok(if mine.len() > 1 { format!(" {number}") } else { String::new() })
}

/// `hand_back`: the copy goes to the student, so it has their name on it even while names are hidden.
pub fn graded_pdf(p: &Project, template: &Template, work_id: i64, own: Option<(&[u8], &[pdf::Place])>, hand_back: bool) -> Result<Vec<u8>> {
    let w = p.work_get(work_id)?;
    let a = p.assignment_get(w.assignment_id)?;
    let rubric = p.rubric_get(a.rubric_id.ok_or("This assignment has no rubric yet.")?)?;
    let student = p.student_list()?.into_iter().find(|s| s.id == Some(w.student_id)).ok_or("That student is no longer in the course.")?;
    let mut form = form_for(p, &a, &rubric, &student)?;
    if a.blind && !hand_back {
        // Saving a copy to look at must not show whose paper it is.
        form.student = p.blind_codes(a.id)?.into_iter().find(|c| c.0 == w.student_id).map(|c| c.1).unwrap_or_default();
    }
    let kind = work::kind_of(Path::new(&w.original_name));
    let paragraphs = match work::paragraphs_of(&kind, &p.work_bytes(&w)?) {
        // A scan has no words to read, but its pages can still be handed back with the rubric. Comments are never dropped to do it.
        Err(_) if own.is_some() && p.mark_list(work_id)?.is_empty() => vec![],
        read => read?,
    };
    let marks = marks_on(p, work_id, &paragraphs)?;
    if let Some((pages, places)) = own {
        return pdf::render_on_pages(template, pages, &marks, places, &form, &format!("{}: {}, graded", form.student, a.name));
    }
    let about = if kind == "pdf" { "The paper's words are shown here; its own layout and pictures are in the file the student handed in." } else { "" };
    let title = format!("{}: {}, graded", form.student, a.name);
    pdf::render_graded(template, &pdf::MarkedPaper { paragraphs, marks, about: about.into() }, &form, &title)
}

#[derive(Serialize)]
pub struct WithoutNames {
    code: String,
    file: String,
}

/// Writes a copy of one paper without names, made from what the window cleaned: its pages, or its words when it has no pages. The file is
/// named by the student's code, so its name gives no one away. Nothing in the course changes but the code, made the first time.
#[tauri::command]
fn save_without_names(app: AppHandle, state: State<AppState>, work_id: i64, folder: String, pages: Vec<pdf::CleanPage>, words: Vec<String>) -> Result<WithoutNames> {
    let template_path = app.path().app_config_dir().ok().map(|d| d.join("grading-form.json"));
    let template = Template::load(template_path.as_deref())?;
    with(&state, |p| write_without_names(p, &template, work_id, Path::new(&folder), &pages, &words))
}

fn write_without_names(p: &Project, template: &Template, work_id: i64, folder: &Path, pages: &[pdf::CleanPage], words: &[String]) -> Result<WithoutNames> {
    let w = p.work_get(work_id)?;
    let a = p.assignment_get(w.assignment_id)?;
    let code = p.blind_codes(a.id)?.into_iter().find(|c| c.0 == w.student_id).map(|c| c.1).ok_or("This student has no code, so a copy could not be named.")?;
    let which = which_file(p, &w)?;
    let title = format!("{code}: {}{which}", a.name);
    let bytes = if pages.is_empty() { pdf::render_words(template, words, &title)? } else { pdf::render_clean(template, pages, &title)? };
    let file = format!("{code} - {}{which}.pdf", safe_file_name(&a.name));
    std::fs::write(folder.join(&file), bytes).map_err(|e| format!("The copy could not be saved. If it is open in another program, close it there and try again. ({e})"))?;
    Ok(WithoutNames { code, file })
}

/// The APA 7 review of one work file (.docx, .pdf, .txt, .md). Findings are advice for the instructor; nothing is changed.
#[tauri::command]
fn apa_review(state: State<AppState>, work_id: i64) -> Result<Vec<apa7::Finding>> {
    with(&state, |p| {
        let w = p.work_get(work_id)?;
        let a = p.assignment_get(w.assignment_id)?;
        let paper = a.apa_paper().ok_or("This assignment does not follow APA 7.")?;
        work::apa_findings(&work::kind_of(Path::new(&w.original_name)), &p.work_bytes(&w)?, &paper, &a.checks())
    })
}

/// Grammar suggestions for one work file (.docx, .pdf, .txt, .md) that the instructor has not decided on yet. Nothing is changed.
#[tauri::command]
async fn grammar_check(app: AppHandle, work_id: i64) -> Result<Vec<crate::grammar::Suggested>> {
    let state = app.state::<AppState>();
    let (paragraphs, style, checks) = with(&state, |p| {
        let paragraphs = work_paragraphs(p, work_id)?;
        Ok((paragraphs, p.assignment_get(p.work_get(work_id)?.assignment_id)?.style, p.check_list()?))
    })?;
    let found = tauri::async_runtime::spawn_blocking(move || crate::grammar::check(&paragraphs, style != "none", &checks))
        .await
        .map_err(|_| "The grammar check could not finish reading this paper. Nothing was changed.".to_string())?;
    with(&state, |p| p.undecided(work_id, found))
}

/// Writing patterns commonly associated with AI writing and AI editing, for one work file the instructor has not decided on yet. This is
/// not an AI detector: a pattern can suggest possible AI use but never shows it, and there is no score. Nothing is changed.
#[tauri::command]
async fn patterns_check(app: AppHandle, work_id: i64) -> Result<Vec<crate::grammar::Suggested>> {
    let state = app.state::<AppState>();
    let (paragraphs, patterns) = with(&state, |p| {
        Ok((work_paragraphs(p, work_id)?, p.pattern_list()?))
    })?;
    let found = tauri::async_runtime::spawn_blocking(move || crate::patterns::check(&paragraphs, &patterns))
        .await
        .map_err(|_| "Writing patterns could not finish reading this paper. Nothing was changed.".to_string())?;
    with(&state, |p| p.undecided(work_id, found))
}

/// The writing patterns (the nine, then the course's own), and the opening Grade puts before the advice in every comment.
#[tauri::command]
fn pattern_list(state: State<AppState>) -> Result<(String, Vec<crate::patterns::Pattern>)> {
    with(&state, |p| Ok((crate::patterns::LEAD.to_string(), p.pattern_list()?)))
}

#[tauri::command]
fn pattern_save(state: State<AppState>, pattern: crate::patterns::Pattern) -> Result<crate::patterns::Pattern> {
    with(&state, |p| p.pattern_save(&pattern))
}

#[tauri::command]
fn pattern_delete(state: State<AppState>, id: i64) -> Result<()> {
    with(&state, |p| p.pattern_delete(id))
}

/// The Chicago 18 review of one work file, in the citation system the assignment names. Findings are suggestions; nothing is changed.
#[tauri::command]
fn chicago_review(state: State<AppState>, work_id: i64) -> Result<Vec<chicago18::Finding>> {
    with(&state, |p| {
        let w = p.work_get(work_id)?;
        let a = p.assignment_get(w.assignment_id)?;
        work::chicago_findings(&work::kind_of(Path::new(&w.original_name)), &p.work_bytes(&w)?, work::citation_system(&a.style), &a.checks())
    })
}

/// The Turabian 10 review of one work file, in the citation system the assignment names. Findings are suggestions; nothing is changed.
#[tauri::command]
fn turabian_review(state: State<AppState>, work_id: i64) -> Result<Vec<turabian10::Finding>> {
    with(&state, |p| {
        let w = p.work_get(work_id)?;
        let a = p.assignment_get(w.assignment_id)?;
        work::turabian_findings(&work::kind_of(Path::new(&w.original_name)), &p.work_bytes(&w)?, work::citation_system(&a.style), &a.checks())
    })
}

/// The MLA 9 review of one work file. Findings are suggestions; nothing is changed.
#[tauri::command]
fn mla_review(state: State<AppState>, work_id: i64) -> Result<Vec<mla9::Finding>> {
    with(&state, |p| {
        let w = p.work_get(work_id)?;
        let checks = p.assignment_get(w.assignment_id)?.checks();
        work::mla_findings(&work::kind_of(Path::new(&w.original_name)), &p.work_bytes(&w)?, &checks)
    })
}

#[tauri::command]
fn check_list(state: State<AppState>) -> Result<Vec<crate::grammar::Check>> {
    with(&state, |p| p.check_list())
}

#[tauri::command]
fn check_save(state: State<AppState>, check: crate::grammar::Check) -> Result<crate::grammar::Check> {
    with(&state, |p| p.check_save(&check))
}

#[tauri::command]
fn check_delete(state: State<AppState>, id: i64) -> Result<()> {
    with(&state, |p| p.check_delete(id))
}

#[tauri::command]
fn grammar_dismiss(state: State<AppState>, work_id: i64, rule: String, paragraph: usize, start: usize, end: usize, on: bool) -> Result<()> {
    with(&state, |p| p.dismiss(work_id, &rule, paragraph, start, end, on))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlindCode {
    student_id: i64,
    code: String,
}

/// The codes students are shown as in a blind-graded assignment (none when the assignment is not blind).
#[tauri::command]
fn blind_codes(state: State<AppState>, assignment_id: i64) -> Result<Vec<BlindCode>> {
    with(&state, |p| {
        if !p.assignment_get(assignment_id)?.blind {
            return Ok(Vec::new());
        }
        Ok(p.blind_codes(assignment_id)?.into_iter().map(|(student_id, code)| BlindCode { student_id, code }).collect())
    })
}

/// Removes all student data from the open course. The course name must be typed exactly, as a check.
#[tauri::command]
fn course_lock(state: State<AppState>, passphrase: String) -> Result<CourseInfo> {
    with(&state, |p| {
        p.lock(&passphrase)?;
        info(p)
    })
}

#[tauri::command]
fn course_change_passphrase(state: State<AppState>, old: String, new: String) -> Result<()> {
    with(&state, |p| p.change_passphrase(&old, &new))
}

#[tauri::command]
fn course_remove_lock(app: AppHandle, state: State<AppState>, passphrase: String) -> Result<CourseInfo> {
    with(&state, |p| {
        p.unlock_permanently(&passphrase)?;
        allow_originals(&app, &p.dir);
        info(p)
    })
}

#[tauri::command]
fn course_purge(state: State<AppState>, confirm_name: String) -> Result<usize> {
    with(&state, |p| {
        if confirm_name.trim() != p.course_name()?.trim() {
            return Err("The course name typed does not match, so nothing was removed.".into());
        }
        p.purge()
    })
}

/// Off the window's own thread, as a course with recordings can take a while to copy.
#[tauri::command(async)]
fn course_backup(state: State<AppState>, folder: String, stamp: String) -> Result<crate::backup::BackupMade> {
    with(&state, |p| p.backup(Path::new(&folder), &stamp))
}

#[tauri::command]
fn course_last_backup(state: State<AppState>) -> Result<crate::backup::LastBackup> {
    with(&state, |p| p.last_backup())
}

/// The cloud service that syncs a folder, if one does.
#[tauri::command]
fn sync_service(folder: String) -> Option<String> {
    privacy::sync_warning(Path::new(&folder)).map(|w| w.service)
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

    /// A workbook written with prefixed SpreadsheetML (x:row, x:c), notes above the headings, shared and inline strings, two sheets.
    fn prefixed_workbook(path: &Path, sheets: &[(&str, Vec<Vec<&str>>)]) {
        let ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let mut shared: Vec<String> = Vec::new();
        let mut parts: Vec<(String, String)> = Vec::new();
        let mut tabs = String::new();
        let mut rels = String::new();
        for (i, (name, rows)) in sheets.iter().enumerate() {
            let n = i + 1;
            tabs.push_str(&format!(r#"<x:sheet name="{name}" sheetId="{n}" rel:id="rId{n}"/>"#));
            rels.push_str(&format!(r#"<Relationship Id="rId{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{n}.xml"/>"#));
            let mut xml = String::new();
            for (ri, r) in rows.iter().enumerate() {
                xml.push_str(&format!(r#"<x:row r="{}">"#, ri + 1));
                for (ci, v) in r.iter().enumerate() {
                    let cell = format!("{}{}", (b'A' + ci as u8) as char, ri + 1);
                    let esc = v.replace('&', "&amp;").replace('<', "&lt;");
                    if ci % 2 == 0 {
                        shared.push(esc);
                        xml.push_str(&format!(r#"<x:c r="{cell}" t="s"><x:v>{}</x:v></x:c>"#, shared.len() - 1));
                    } else {
                        xml.push_str(&format!(r#"<x:c r="{cell}" t="inlineStr"><x:is><x:t xml:space="preserve">{esc}</x:t></x:is></x:c>"#));
                    }
                }
                xml.push_str("</x:row>");
            }
            parts.push((format!("xl/worksheets/sheet{n}.xml"), format!(r#"<?xml version="1.0"?><x:worksheet xmlns:x="{ns}"><x:sheetData>{xml}</x:sheetData></x:worksheet>"#)));
        }
        parts.push(("xl/workbook.xml".into(), format!(r#"<?xml version="1.0"?><x:workbook xmlns:x="{ns}" xmlns:rel="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><x:sheets>{tabs}</x:sheets></x:workbook>"#)));
        parts.push(("xl/_rels/workbook.xml.rels".into(), format!(r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#)));
        let si: String = shared.iter().map(|t| format!(r#"<x:si><x:t xml:space="preserve">{t}</x:t></x:si>"#)).collect();
        parts.push(("xl/sharedStrings.xml".into(), format!(r#"<?xml version="1.0"?><x:sst xmlns:x="{ns}">{si}</x:sst>"#)));
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, body) in parts {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, body.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn a_prefixed_workbook_with_notes_imports_every_sheet() {
        let d = tempfile::tempdir().unwrap();
        let p = Project::create(&d.path().join("c"), "C").unwrap();
        let before = p.comment_list().unwrap().len();
        let path = d.path().join("bank.xlsx");
        let head = vec!["Section", "ID", "Issue", "Student comment", "Manual section"];
        prefixed_workbook(&path, &[
            ("Grammar", vec![vec!["How to use this sheet"], vec![], head.clone(),
                vec!["Sentence boundaries", "XG-1", "Run-on", "Split this sentence.\nSee rule 5 (ch. 2).", "2.5"],
                vec!["Sentence boundaries", "XG-2", "Fragment", "  Keep this  spacing & these <marks>. ", "2.6"]]),
            ("APA Style", vec![vec!["Notes", "more notes"], head.clone(),
                vec!["Quotations and paraphrases", "XA-1", "Page", "Add the page. See APA Style Manual, section 8.25 (7th ed.).", "8.25"]]),
            ("Read me", vec![vec!["Nothing to import here"]]),
        ]);
        let tables = comment_tables(&path).unwrap();
        assert_eq!(tables.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), vec!["Grammar", "APA Style"]);
        let tx = p.conn.unchecked_transaction().unwrap();
        let n: usize = tables.iter().map(|(s, t)| import_comments_from(&p, t, None, Some(s)).unwrap()).sum();
        tx.commit().unwrap();
        assert_eq!(n, 3);
        let lib = p.comment_list().unwrap();
        assert_eq!(lib.len(), before + 3);
        let c = lib.iter().find(|c| c.code == "XG-2").unwrap();
        assert_eq!(c.text, "  Keep this  spacing & these <marks>. ", "text kept exactly");
        assert_eq!((c.title.as_str(), c.tags.as_str()), ("Fragment", "grammar,section-sentence-boundaries"));
        assert_eq!(lib.iter().find(|c| c.code == "XG-1").unwrap().text, "Split this sentence.\nSee rule 5 (ch. 2).");
        assert_eq!(lib.iter().find(|c| c.code == "XA-1").unwrap().tags, "apa-style,section-quotations-and-paraphrases");
        let again: usize = tables.iter().map(|(s, t)| import_comments_from(&p, t, None, Some(s)).unwrap()).sum();
        assert_eq!(again, 0, "a second import adds nothing");
    }

    #[test]
    fn comments_are_imported_into_an_assignment_beside_their_rubric_rows() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Project::create(&d.path().join("c"), "C").unwrap();
        let level = |label: &str| project::Level { id: None, label: label.into(), score: 1000, description: String::new() };
        let sub = |letter: &str, title: &str| project::Subrow { id: None, letter: letter.into(), title: title.into(), max: 1000, levels: vec![level("Weak")] };
        let crit = |title: &str, levels, subrows| project::Criterion { id: None, title: title.into(), description: String::new(), max: 1000, weight: None, levels, subrows };
        let r = p.rubric_save(&Rubric { id: None, name: "R".into(), weighted: false, criteria: vec![crit("Thesis", vec![level("Weak")], vec![]), crit("Evidence", vec![], vec![sub("A", "Quality"), sub("B", "Use")])] }).unwrap();
        let a = p.assignment_create("Essay", r.id).unwrap();
        let table: Vec<Vec<String>> = [
            ["Text", "Code", "Criterion", "Part", "Level", "Look for", "Words"],
            ["  State it.  ", "state", "thesis", "", "weak", "", ""],
            ["Explain it.", "", "Evidence", "B", "Weak", crate::grammar::KINDS[0].1, "in conclusion"],
            ["Which part?", "", "Evidence", "", "Weak", "", ""],
        ]
        .iter()
        .map(|r| r.iter().map(|s| s.to_string()).collect())
        .collect();
        let (before, checks) = (p.comment_list().unwrap().len(), p.check_list().unwrap().len());
        assert_eq!(import_with_checks(&p, &table, Some(&r), None, Some(a.id)).unwrap(), ImportCount { comments: 3, checks: 0 });
        assert_eq!(import_with_checks(&p, &table, Some(&r), None, Some(a.id)).unwrap().comments, 0, "repeats are skipped");
        assert_eq!((p.comment_list().unwrap().len(), p.check_list().unwrap().len()), (before, checks));
        let got = p.assignment_comments(a.id).unwrap();
        let (c0, c1) = (&r.criteria[0], &r.criteria[1]);
        assert_eq!((got[0].text.as_str(), got[0].criterion_id, got[0].level_id), ("  State it.  ", c0.id, c0.levels[0].id));
        assert_eq!((got[1].criterion_id, got[1].subrow_id, got[1].level_id), (c1.id, c1.subrows[1].id, c1.subrows[1].levels[0].id));
        assert_eq!((got[2].criterion_id, got[2].subrow_id, got[2].level_id), (c1.id, None, None));
    }

    #[test]
    fn duplicate_codes_stop_the_import_before_anything_is_added() {
        let d = tempfile::tempdir().unwrap();
        let p = Project::create(&d.path().join("c"), "C").unwrap();
        let before = p.comment_list().unwrap().len();
        let t: crate::office::Table = vec![
            vec!["Note".into()],
            vec!["ID".into(), "Student comment".into()],
            vec!["D-1".into(), "First.".into()],
            vec!["d-1".into(), "Second.".into()],
        ];
        let e = import_comments_from(&p, &t, None, Some("Grammar")).unwrap_err();
        assert!(e.contains("Rows 3 and 4 on sheet Grammar"), "{e}");
        assert_eq!(p.comment_list().unwrap().len(), before);
    }

    #[test]
    fn the_flat_catalog_file_adds_nothing_to_a_new_course() {
        let d = tempfile::tempdir().unwrap();
        let p = Project::create(&d.path().join("c"), "C").unwrap();
        let mut t: crate::office::Table = vec![vec!["Code".into(), "Title".into(), "Text".into(), "Tags".into()]];
        t.extend(crate::catalog::entries().iter().map(|e| vec![e.id.to_lowercase(), e.issue.clone(), e.text.clone(), String::new()]));
        assert_eq!(import_comments(&p, &t, None).unwrap(), 0);
    }

    #[test]
    fn sample_files_import_back() {
        let d = tempfile::tempdir().unwrap();
        for ext in ["csv", "xlsx", "docx"] {
            let path = d.path().join(format!("rubric.{ext}"));
            sample_file("rubric".into(), path.display().to_string()).unwrap();
            let tables = rubric_import::tables_in(&path).unwrap();
            let r = rubric_import::interpret(&tables[0].1, "Sample", false).unwrap();
            assert_eq!(r.rubric.criteria.len(), 3, "{ext}");
            assert_eq!(r.rubric.criteria[0].description, "States the paper's main claim", "{ext}");
            assert_eq!(r.rubric.criteria[0].max, 4_000, "{ext}");
            assert!(r.notes.is_empty(), "{ext}: {:?}", r.notes);

            let cpath = d.path().join(format!("comments.{ext}"));
            sample_file("comments".into(), cpath.display().to_string()).unwrap();
            let p = Project::create(&d.path().join(format!("c-{ext}")), "C").unwrap();
            let table = match ext {
                "xlsx" => crate::office::read_xlsx(&cpath).unwrap(),
                "docx" => crate::office::comments_from_docx(&cpath).unwrap(),
                _ => {
                    let (h, mut rows) = read_csv_raw(&cpath).unwrap();
                    rows.insert(0, h);
                    rows
                }
            };
            assert_eq!(import_with_checks(&p, &table, None, None, None).unwrap(), ImportCount { comments: 4, checks: 1 }, "{ext}");
            let mine = p.check_list().unwrap().into_iter().find(|c| c.builtin.is_none()).unwrap();
            assert_eq!((mine.kind.as_str(), mine.words.as_str()), ("phrase", "utilize; utilization"), "{ext}");
            // Importing again adds nothing.
            assert_eq!(import_with_checks(&p, &table, None, None, None).unwrap(), ImportCount::default(), "{ext}");
        }
    }

    #[test]
    fn annotated_copy_from_a_locked_course() {
        use crate::annotate::tests::{package, part};
        let d = tempfile::tempdir().unwrap();
        let mut p = Project::create(&d.path().join("c"), "C").unwrap();
        let r = p
            .rubric_save(&Rubric {
                id: None,
                name: "Paper".into(),
                weighted: false,
                criteria: vec![project::Criterion { id: None, title: "Sources".into(), description: String::new(), max: 10_000, weight: None, levels: vec![], subrows: vec![] }],
            })
            .unwrap();
        let a = p.assignment_create("Paper 1", r.id).unwrap();
        let s = p.student_save(&Student { name: "Rin Okafor".into(), ..Default::default() }).unwrap();
        let body = r#"<w:p><w:r><w:t>Sleep and Memory</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Sleep helps recall (Lark and Oduya, 2021).</w:t></w:r></w:p>"#;
        let src = d.path().join("okafor.docx");
        std::fs::write(&src, package(body)).unwrap();
        let before = std::fs::read(&src).unwrap();
        p.lock("a long enough passphrase").unwrap();
        p.work_add(a.id, s, &src).unwrap();
        let comment = "  Cite two more sources \u{2014} \u{201c}peer reviewed\u{201d}.\tThanks!  ";
        p.grade_set_score(a.id, s, r.criteria[0].id.unwrap(), 0, None, Some(7_500)).unwrap();
        p.grade_set_comment(a.id, s, r.criteria[0].id.unwrap(), 0, comment).unwrap();
        let out = d.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        assert!(write_annotated(&p, a.id, &out, "  ", true, None).is_err());
        let rep = write_annotated(&p, a.id, &out, "Pat Grader", true, None).unwrap();
        assert_eq!(rep.files.len(), 1, "{:?}", rep.skipped);
        assert!(rep.files[0].ends_with("Rin Okafor - okafor (annotated).docx"));
        assert!(rep.changes >= 1);
        let bytes = std::fs::read(&rep.files[0]).unwrap();
        let comments = part(&bytes, "word/comments.xml");
        assert!(comments.contains("Paper 1: 7.50 of 10."));
        assert!(comments.contains("Sources: 7.5 of 10."));
        // The library-style comment keeps its spacing and characters (the tab becomes Word's tab mark).
        assert!(comments.contains("<w:t xml:space=\"preserve\">  Cite two more sources \u{2014} \u{201c}peer reviewed\u{201d}.</w:t><w:tab/><w:t xml:space=\"preserve\">Thanks!  </w:t>"));
        let doc = part(&bytes, "word/document.xml");
        assert!(doc.contains("<w:delText xml:space=\"preserve\">and</w:delText>") && doc.contains("<w:t xml:space=\"preserve\">&amp;</w:t></w:r></w:ins>"));
        assert!(doc.contains(r#"w:author="Pat Grader""#));
        // The student's own file is untouched.
        assert_eq!(std::fs::read(&src).unwrap(), before);
    }

    #[test]
    fn comments_and_edits_on_the_paper_reach_the_annotated_copy() {
        use crate::annotate::tests::{package, part};
        let d = tempfile::tempdir().unwrap();
        let mut p = Project::create(&d.path().join("c"), "C").unwrap();
        let r = p
            .rubric_save(&Rubric {
                id: None,
                name: "Paper".into(),
                weighted: false,
                criteria: vec![project::Criterion { id: None, title: "Sources".into(), description: String::new(), max: 10_000, weight: None, levels: vec![], subrows: vec![] }],
            })
            .unwrap();
        let a = p.assignment_create("Paper 1", r.id).unwrap();
        let s = p.student_save(&Student { name: "Rin Okafor".into(), ..Default::default() }).unwrap();
        let body = r#"<w:p><w:r><w:t xml:space="preserve">It shows that </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>sleep</w:t></w:r><w:r><w:t xml:space="preserve"> helps recall</w:t></w:r></w:p><w:p><w:hyperlink><w:r><w:t>https://example.org</w:t></w:r></w:hyperlink></w:p>"#;
        let src = d.path().join("okafor.docx");
        std::fs::write(&src, package(body)).unwrap();
        let w = p.work_add(a.id, s, &src).unwrap();
        let mark = |paragraph, start, end, quote: &str, note: &str, replacement: Option<&str>| Mark {
            id: None,
            work_file_id: w.id,
            paragraph,
            start,
            end,
            quote: quote.into(),
            note: note.into(),
            replacement: replacement.map(String::from),
            comment_id: None,
        };
        let lib = "Avoid starting a sentence with the word \u{201c}it.\u{201d}  ";
        // A wrong quote, an edit in a link, an empty comment and an overlapping edit are refused before anything is stored.
        assert!(mark_check_and_save(&p, &mark(0, 0, 2, "Is", lib, None)).unwrap_err().contains("did not match"));
        assert!(mark_check_and_save(&p, &mark(1, 0, 5, "https", "", Some("http"))).unwrap_err().contains("link"));
        assert!(mark_check_and_save(&p, &mark(0, 0, 2, "It", " ", None)).is_err());
        let c = mark_check_and_save(&p, &mark(0, 0, 2, "It", lib, None)).unwrap();
        let e = mark_check_and_save(&p, &mark(0, 0, 18, "It shows that slee", "", Some("Lark (2021) showed that slee"))).unwrap();
        assert!(mark_check_and_save(&p, &mark(0, 10, 13, "hat", "", Some("is"))).unwrap_err().contains("overlaps"));
        let ins = mark_check_and_save(&p, &mark(0, 32, 32, "", "", Some("."))).unwrap();
        assert_eq!(p.mark_list(w.id).unwrap().len(), 3);
        // Nothing scored, but the marks alone make a copy.
        let out = d.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        p.lock("a long enough passphrase").unwrap();
        let listed = p.mark_list(w.id).unwrap();
        assert_eq!(listed.iter().map(|m| m.id).collect::<Vec<_>>(), vec![c.id, e.id, ins.id]);
        assert_eq!(listed[0].note, lib);
        let rep = write_annotated(&p, a.id, &out, "Pat Grader", false, None).unwrap();
        assert_eq!((rep.files.len(), rep.changes, rep.fixes_skipped), (1, 2, 0), "{:?}", rep.skipped);
        let bytes = std::fs::read(&rep.files[0]).unwrap();
        // The library comment goes in byte for byte; the edit carries no comment of its own.
        let comments = part(&bytes, "word/comments.xml");
        assert_eq!(comments.matches("<w:comment ").count(), 1);
        assert!(comments.contains("Avoid starting a sentence with the word \u{201c}it.\u{201d}  </w:t>"));
        let accepted: Vec<String> = work::read_docx_bytes(&bytes).unwrap().into_iter().map(|p| p.text).collect();
        assert_eq!(accepted[0], "Lark (2021) showed that sleep helps recall.");
        p.mark_delete(ins.id.unwrap()).unwrap();
        assert_eq!(p.mark_list(w.id).unwrap().len(), 2);
    }

    #[test]
    fn graded_papers_are_handed_back_under_real_and_separate_names() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Project::create(&d.path().join("c"), "C").unwrap();
        let level = |label: &str, score| project::Level { id: None, label: label.into(), score, description: String::new() };
        let rubric = p
            .rubric_save(&Rubric {
                id: None,
                name: "R".into(),
                weighted: false,
                criteria: vec![project::Criterion { id: None, title: "Thesis".into(), description: String::new(), max: 10_000, weight: None, subrows: vec![], levels: vec![level("Full", 10_000)] }],
            })
            .unwrap();
        let mut a = p.assignment_create("Paper: 1", rubric.id).unwrap();
        a.blind = true;
        p.assignment_update(&a).unwrap();
        let add = |name: &str, sis: &str| p.student_save(&Student { name: name.into(), sis_id: sis.into(), ..Default::default() }).unwrap();
        let (one, two, three, four) = (add("Rin Okafor", "77"), add("rin okafor", ""), add("Rin Okafor", "78"), add("Bo Chen", "79"));
        let names = file_names(&p).unwrap();
        assert_eq!((names[&one].as_str(), names[&three].as_str(), names[&four].as_str()), ("Rin Okafor (77)", "Rin Okafor (78)", "Bo Chen"));
        assert_eq!(names[&two], "rin okafor");
        let paper = d.path().join("paper.txt");
        std::fs::write(&paper, "A paper about sleep.").unwrap();
        let template = Template::load(None).unwrap();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let (x, y) = (p.work_add(a.id, one, &paper).unwrap(), p.work_add(a.id, three, &paper).unwrap());
        let file = write_graded(&p, &template, x.id, &out, None).unwrap();
        assert_eq!(file, "Rin Okafor (77) - Paper_ 1 (graded).pdf");
        write_graded(&p, &template, y.id, &out, None).unwrap();
        write_graded(&p, &template, x.id, &out, None).unwrap();
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 2, "saving again replaces, and only that student's");
        // Names are hidden on this assignment, but the student's own copy has the name; the one kept to look at has the code.
        let title = |b: &[u8]| {
            let d = lopdf::Document::load_mem(b).unwrap();
            let pages: Vec<u32> = d.get_pages().into_keys().collect();
            d.extract_text(&pages).unwrap()
        };
        assert!(title(&std::fs::read(out.join(&file)).unwrap()).contains("Okafor"));
        assert!(!title(&graded_pdf(&p, &template, x.id, None, false).unwrap()).contains("Okafor"));
        // A scan has no words, but is handed back on its pages; without them there is nothing to show.
        let scan = d.path().join("scan.pdf");
        std::fs::write(&scan, crate::pdf_text::tests::google_pdf(&[vec![]])).unwrap();
        let z = p.work_add(a.id, four, &scan).unwrap();
        assert!(write_graded(&p, &template, z.id, &out, None).is_err());
        let pages = p.work_bytes(&z).unwrap();
        assert_eq!(write_graded(&p, &template, z.id, &out, Some((&pages, &[]))).unwrap(), "Bo Chen - Paper_ 1 (graded).pdf");
    }

    #[test]
    fn marks_made_while_spaces_were_lost_stay_on_their_words() {
        let d = tempfile::tempdir().unwrap();
        let p = Project::create(&d.path().join("c"), "C").unwrap();
        let a = p.assignment_create("Paper 1", None).unwrap();
        let s = p.student_save(&Student { name: "Rin Okafor".into(), ..Default::default() }).unwrap();
        let src = d.path().join("okafor.pdf");
        std::fs::write(&src, crate::pdf_text::tests::google_pdf(&[vec![(72.0, 72.0, 12.0, "Adams et al. (2016) saw how sleep helps students sleep more.")]])).unwrap();
        let w = p.work_add(a.id, s, &src).unwrap();
        let before = crate::pdf_text::read_before_widths(&p.work_bytes(&w).unwrap()).unwrap()[0].text.clone();
        let at = |words: &str, nth: usize| before.match_indices(words).nth(nth).unwrap().0;
        let mark = |start: usize, n: usize| Mark { id: None, work_file_id: w.id, paragraph: 0, start, end: start + n, quote: before[start..start + n].into(), note: "See this.".into(), replacement: None, comment_id: None };
        // Words that were run together, one letter among many like it, and the second of two.
        p.mark_save(&mark(0, at("(2016)", 0) + 6)).unwrap();
        p.mark_save(&mark(at("helps", 0) + 4, 1)).unwrap();
        p.mark_save(&mark(at("sleep", 1), 5)).unwrap();
        let paras = work_paragraphs(&p, w.id).unwrap();
        let now = marks_on(&p, w.id, &paras).unwrap();
        let text = &paras[0].text;
        let want = [("Adams et al. (2016)", 0), ("s", text.find("helps").unwrap() + 4), ("sleep", text.rfind("sleep").unwrap())];
        assert_eq!(now.iter().map(|m| (m.quote.as_str(), m.start)).collect::<Vec<_>>(), want, "{before}");
        assert!(now.iter().all(|m| mark_check_and_save(&p, m).is_ok()), "each can still be changed and saved");
    }

    #[test]
    fn style_comments_go_on_and_come_off_together() {
        let d = tempfile::tempdir().unwrap();
        let p = Project::create(&d.path().join("c"), "C").unwrap();
        let a = p.assignment_create("Paper 1", None).unwrap();
        let s = p.student_save(&Student { name: "Rin Okafor".into(), ..Default::default() }).unwrap();
        let src = d.path().join("okafor.md");
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../crates/apa7/tests/fixtures/planted_errors.md"), &src).unwrap();
        let w = p.work_add(a.id, s, &src).unwrap().id;
        let ready = style_comments_for(&p, w).unwrap();
        assert!(ready.marks.len() > 5 && ready.already == 0);
        assert!(p.mark_list(w).unwrap().is_empty(), "checking changes nothing");
        // Every comment is the course's own copy, byte for byte.
        for m in &ready.marks {
            assert_eq!(m.note, p.comment_list().unwrap().into_iter().find(|c| c.id == m.comment_id).unwrap().text);
        }
        // One that does not match stops them all.
        let mut wrong = ready.marks.clone();
        wrong.last_mut().unwrap().quote = "not there".into();
        assert!(put_marks(&p, w, &wrong).is_err());
        assert!(p.mark_list(w).unwrap().is_empty());
        let put = put_marks(&p, w, &ready.marks).unwrap();
        assert_eq!(put.len(), ready.marks.len());
        assert!(put_marks(&p, w, &ready.marks).unwrap().is_empty(), "never put on twice");
        let again = style_comments_for(&p, w).unwrap();
        assert!(again.marks.is_empty() && again.already >= put.len());
        // Taking them back leaves one changed since, and a comment made by hand that has taken over a deleted one's number.
        let mut changed = put[0].clone();
        changed.note = "In my own words.".into();
        p.mark_save(&changed).unwrap();
        let last = put.last().unwrap();
        p.mark_delete(last.id.unwrap()).unwrap();
        let mine = p.mark_save(&Mark { id: None, note: "By hand.".into(), ..last.clone() }).unwrap();
        assert_eq!(p.marks_take_back(&put).unwrap(), put.len() - 2);
        let left: Vec<String> = p.mark_list(w).unwrap().into_iter().map(|m| m.note).collect();
        assert_eq!(left.len(), 2);
        assert!(left.contains(&changed.note) && left.contains(&mine.note));
        // A style with no check says so.
        let mut b = p.assignment_get(a.id).unwrap();
        b.style = "none".into();
        p.assignment_update(&b).unwrap();
        assert!(style_comments_for(&p, w).is_err());
    }

    #[test]
    fn answer_sheet_scores_scale_into_one_row_in_a_locked_dual_course() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Project::create(&d.path().join("c"), "C").unwrap();
        let sub = |letter: &str, max: Milli| project::Subrow { id: None, letter: letter.into(), title: format!("Part {letter}"), max, levels: vec![] };
        let r = p
            .rubric_save(&Rubric {
                id: None,
                name: "Unit test".into(),
                weighted: false,
                criteria: vec![
                    project::Criterion { id: None, title: "Exam".into(), description: String::new(), max: 30_000, weight: None, levels: vec![], subrows: vec![] },
                    project::Criterion { id: None, title: "Lab".into(), description: String::new(), max: 10_000, weight: None, levels: vec![], subrows: vec![sub("A", 4_000), sub("B", 6_000)] },
                ],
            })
            .unwrap();
        let targets = score_targets(&r);
        assert_eq!(targets.iter().map(|t| (t.label.as_str(), t.max)).collect::<Vec<_>>(), vec![("Exam", 30_000), ("Lab: A. Part A", 4_000), ("Lab: B. Part B", 6_000)]);
        let mut a = p.assignment_create("Unit 1", r.id).unwrap();
        a.dual = true;
        p.assignment_update(&a).unwrap();
        let ada = p.student_save(&Student { name: "Ada Park".into(), sis_id: "S-0418".into(), ..Default::default() }).unwrap();
        let ben = p.student_save(&Student { name: "Ben Ortiz".into(), ..Default::default() }).unwrap();
        p.lock("a long enough passphrase").unwrap();

        let csv = d.path().join("scores.csv");
        std::fs::write(&csv, "\u{feff}Sheet,Version,Name,1,2,Earned,Possible,Percent,Settled\r\n1,A,s-0418,B,C,17.5,20,87.5,Yes\r\n2,B,ben ortiz,A,?,9,20,45,No: 1 question not settled\r\n3,A,,A,A,20,20,100,Yes\r\n").unwrap();
        let rows = answers::read_scores(&csv).unwrap();
        let prop = answers::propose(rows, &p.student_list().unwrap());
        assert_eq!(prop.iter().map(|x| x.student_id).collect::<Vec<_>>(), vec![Some(ada), Some(ben), None]);
        assert!(!prop[1].row.settled);

        let exam = &targets[0];
        p.grade_set_score(a.id, ben, exam.criterion_id, 0, None, Some(1_000)).unwrap();
        assert_eq!(p.scored_in_row(a.id, exam.criterion_id, 0).unwrap(), vec![ben]);
        let picks = vec![AnswerPick { student_id: ada, earned: 17_500, possible: 20_000 }, AnswerPick { student_id: ben, earned: 9_000, possible: 20_000 }];
        assert_eq!(apply_answer_sheet(&mut p, a.id, exam.criterion_id, 0, &picks).unwrap(), 2);
        let g = p.grade_get(a.id, ada).unwrap();
        let row = g.rows.iter().find(|x| x.criterion_id == exam.criterion_id).unwrap();
        assert_eq!((row.level_id, row.score), (None, Some(26_250)));
        assert_eq!(row.liberal_score, Some(26_250));
        // Ben's hand-entered 1 point was replaced by 9 of 20 scaled to 30.
        assert_eq!(p.grade_get(a.id, ben).unwrap().total.unwrap().value, 13_500);

        // Into a sub-row, and refusals.
        let part_b = &targets[2];
        apply_answer_sheet(&mut p, a.id, part_b.criterion_id, part_b.subrow_id, &picks[..1]).unwrap();
        let g = p.grade_get(a.id, ada).unwrap();
        assert_eq!(g.rows.iter().find(|x| x.subrow_id == part_b.subrow_id).unwrap().score, Some(5_250));
        let twice = vec![AnswerPick { student_id: ada, earned: 1, possible: 2 }, AnswerPick { student_id: ada, earned: 1, possible: 2 }];
        assert!(apply_answer_sheet(&mut p, a.id, exam.criterion_id, 0, &twice).unwrap_err().contains("same student"));
        let lab = targets[1].criterion_id;
        assert!(apply_answer_sheet(&mut p, a.id, lab, 0, &picks).is_err(), "a criterion with sub-rows is not a target itself");
    }

    #[test]
    fn workbook_comments_link_to_the_new_rubric() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Project::create(&d.path().join("c"), "C").unwrap();
        let book = d.path().join("grading.xlsx");
        let t = |rows: &[&[&str]]| -> Vec<Vec<String>> { rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect() };
        let rubric = t(&[&["Criterion", "Level", "Score"], &["Body", "Good", "4"], &["", "Weak", "2"]]);
        let text = "  Support each point \u{2014} with a source.\n";
        let comments = t(&[&["Code", "Text", "Criterion", "Level"], &["body", text, "body", "weak"], &["x", "Unlinked.", "Nope", ""]]);
        crate::office::write_xlsx_sheets(&book, &[("Rubric", &rubric), ("Comments", &comments)]).unwrap();
        let info = workbook::sheets(&book).unwrap();
        let r = workbook::rubric_from(&workbook::rubric_table(&book, "Rubric").unwrap(), &info[0].mapping, "Essay").unwrap();
        let saved = p.rubric_save(&r).unwrap();
        let n = import_comments(&p, &workbook::comment_table(&book, "Comments").unwrap(), Some(&saved)).unwrap();
        assert_eq!(n, 2);
        let lib = p.comment_list().unwrap();
        let linked = lib.iter().find(|c| c.code == "body").unwrap();
        assert_eq!(linked.text.as_bytes(), text.as_bytes());
        assert_eq!(linked.criterion_id, saved.criteria[0].id);
        assert_eq!(linked.level_id, saved.criteria[0].levels[1].id);
        assert_eq!(lib.iter().find(|c| c.code == "x").unwrap().criterion_id, None);
    }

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

    #[test]
    fn class_summary_form() {
        let (_d, p, a) = crate::export::tests::setup();
        let (rubric, res) = export::results(&p, &a).unwrap();
        let f = summary_form(&p, &a, &rubric, &res).unwrap();
        assert_eq!(f.total, "15.75");
        assert_eq!(f.possible, "20");
        assert_eq!(f.rows[0].score, "7.50");
        assert!(f.additional.contains("1 of 2 students have scores"));
        assert!(f.additional.contains("70 to 79.99: 1 student
"));
        let t = Template::load(None).unwrap();
        if !t.fonts.regular.is_empty() && pdf::render(&t, &[f], "Summary").is_err() {
            eprintln!("no system font; render skipped");
        }
    }
}
