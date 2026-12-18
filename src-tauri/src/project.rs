// SPDX-License-Identifier: Apache-2.0
//! The project file. Each course is a folder holding one SQLite database (`course.osgrade`) and an `originals` folder with the students'
//! files, which are copied in and never edited. Every change is written at once in its own transaction with full synchronous writes, so a
//! crash or a force-quit loses nothing that was entered. The database carries a format version (`PRAGMA user_version`) so later releases can
//! migrate it.

use crate::crypto::{self, Cipher, KeyBox};
use crate::score::{self, CriterionInput, Milli, Rounding, RowInput, Total};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DB_NAME: &str = "course.osgrade";
pub const ORIGINALS: &str = "originals";
/// The project format this release writes. Older files are migrated forward on open; newer ones are refused.
pub const FORMAT_VERSION: i32 = 15;

pub type Result<T> = std::result::Result<T, String>;

pub fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

const SCHEMA: &str = r#"
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE rubrics (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, weighted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE criteria (
  id INTEGER PRIMARY KEY, rubric_id INTEGER NOT NULL REFERENCES rubrics(id) ON DELETE CASCADE,
  position INTEGER NOT NULL, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  max_milli INTEGER NOT NULL DEFAULT 0, weight_milli INTEGER
);
CREATE TABLE subrows (
  id INTEGER PRIMARY KEY, criterion_id INTEGER NOT NULL REFERENCES criteria(id) ON DELETE CASCADE,
  position INTEGER NOT NULL, letter TEXT NOT NULL, title TEXT NOT NULL, max_milli INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE levels (
  id INTEGER PRIMARY KEY, criterion_id INTEGER NOT NULL REFERENCES criteria(id) ON DELETE CASCADE,
  subrow_id INTEGER REFERENCES subrows(id) ON DELETE CASCADE,
  position INTEGER NOT NULL, label TEXT NOT NULL, score_milli INTEGER NOT NULL, description TEXT NOT NULL DEFAULT ''
);
CREATE TABLE assignments (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, rubric_id INTEGER REFERENCES rubrics(id) ON DELETE SET NULL,
  rounding TEXT NOT NULL DEFAULT 'none', decimals INTEGER NOT NULL DEFAULT 2, position INTEGER NOT NULL DEFAULT 0,
  lms_column TEXT NOT NULL DEFAULT '', created TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE students (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, sort_name TEXT NOT NULL DEFAULT '', first_name TEXT NOT NULL DEFAULT '',
  last_name TEXT NOT NULL DEFAULT '', sis_id TEXT NOT NULL DEFAULT '', email TEXT NOT NULL DEFAULT '', username TEXT NOT NULL DEFAULT '',
  lms_id TEXT NOT NULL DEFAULT '', section TEXT NOT NULL DEFAULT '', position INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE work_files (
  id INTEGER PRIMARY KEY, assignment_id INTEGER NOT NULL REFERENCES assignments(id) ON DELETE CASCADE,
  student_id INTEGER NOT NULL REFERENCES students(id) ON DELETE CASCADE,
  rel_path TEXT NOT NULL, original_name TEXT NOT NULL, added TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE scores (
  assignment_id INTEGER NOT NULL REFERENCES assignments(id) ON DELETE CASCADE,
  student_id INTEGER NOT NULL REFERENCES students(id) ON DELETE CASCADE,
  criterion_id INTEGER NOT NULL REFERENCES criteria(id) ON DELETE CASCADE,
  subrow_id INTEGER NOT NULL DEFAULT 0,
  level_id INTEGER, score_milli INTEGER, comment TEXT NOT NULL DEFAULT '', auto_text TEXT NOT NULL DEFAULT '',
  updated TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (assignment_id, student_id, criterion_id, subrow_id)
);
CREATE TABLE student_notes (
  assignment_id INTEGER NOT NULL REFERENCES assignments(id) ON DELETE CASCADE,
  student_id INTEGER NOT NULL REFERENCES students(id) ON DELETE CASCADE,
  additional TEXT NOT NULL DEFAULT '', final_override INTEGER,
  updated TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (assignment_id, student_id)
);
CREATE TABLE comments (
  id INTEGER PRIMARY KEY, code TEXT, title TEXT NOT NULL DEFAULT '', text TEXT NOT NULL,
  criterion_id INTEGER REFERENCES criteria(id) ON DELETE SET NULL, level_id INTEGER REFERENCES levels(id) ON DELETE SET NULL,
  tags TEXT NOT NULL DEFAULT '', uses INTEGER NOT NULL DEFAULT 0,
  created TEXT NOT NULL DEFAULT (datetime('now')), updated TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE UNIQUE INDEX comments_code ON comments(code) WHERE code IS NOT NULL AND code <> '';
CREATE TABLE comment_versions (
  id INTEGER PRIMARY KEY, comment_id INTEGER NOT NULL REFERENCES comments(id) ON DELETE CASCADE,
  text TEXT NOT NULL, saved TEXT NOT NULL DEFAULT (datetime('now'))
);
"#;

/// Format 2: blind grading (a flag per assignment and the code each student is shown as, kept in its own table).
const MIGRATE_2: &str = r#"
ALTER TABLE assignments ADD COLUMN blind INTEGER NOT NULL DEFAULT 0;
CREATE TABLE blind_codes (
  assignment_id INTEGER NOT NULL REFERENCES assignments(id) ON DELETE CASCADE,
  student_id INTEGER NOT NULL REFERENCES students(id) ON DELETE CASCADE,
  code TEXT NOT NULL,
  PRIMARY KEY (assignment_id, student_id),
  UNIQUE (assignment_id, code)
);
"#;

/// Format 3: dual scoring. The existing score columns hold the strict read; the liberal read sits beside it. Each student's note says which
/// read goes to the gradebook (NULL means the assignment's default), and final_override (already present) holds a hand-entered final score.
const MIGRATE_3: &str = r#"
ALTER TABLE assignments ADD COLUMN dual INTEGER NOT NULL DEFAULT 0;
ALTER TABLE assignments ADD COLUMN dual_use TEXT NOT NULL DEFAULT 'strict';
ALTER TABLE scores ADD COLUMN liberal_level_id INTEGER;
ALTER TABLE scores ADD COLUMN liberal_milli INTEGER;
ALTER TABLE student_notes ADD COLUMN use_read TEXT;
"#;

/// Format 4: a course may be locked (encryption at rest). The tables do not change; locked values are marked in place, and the lock
/// record sits in the meta table. The step exists so earlier releases, which cannot read locked values, refuse the file.
const MIGRATE_4: &str = "";

/// Format 5: the built-in comment catalog. A course's copy of a catalog comment carries the catalog ID and the shipped text it was last
/// brought up to date from, so the course can tell its own edits from the shipped defaults and offer a newer shipped text.
const MIGRATE_5: &str = r#"
ALTER TABLE comments ADD COLUMN catalog_id TEXT;
ALTER TABLE comments ADD COLUMN catalog_text TEXT;
CREATE UNIQUE INDEX comments_catalog ON comments(catalog_id) WHERE catalog_id IS NOT NULL;
"#;

/// Format 6: comments and edits on the paper itself. Each sits on a span of one paragraph of a work file, counted in characters as the
/// file is read for the viewer; the text it covers is kept so a mark can be checked against the file. `replacement` is NULL for a comment
/// alone and holds the new text for an edit (empty deletes). The quote, note and replacement are student data, sealed when locked.
const MIGRATE_6: &str = r#"
CREATE TABLE marks (
  id INTEGER PRIMARY KEY,
  work_file_id INTEGER NOT NULL REFERENCES work_files(id) ON DELETE CASCADE,
  paragraph INTEGER NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL,
  quote TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '', replacement TEXT,
  comment_id INTEGER REFERENCES comments(id) ON DELETE SET NULL,
  created TEXT NOT NULL DEFAULT (datetime('now')), updated TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX marks_work ON marks(work_file_id);
"#;

/// Format 7: the style manual an assignment's papers follow. Assignments made before this were reviewed as APA 7, so they stay that way.
const MIGRATE_7: &str = "ALTER TABLE assignments ADD COLUMN style TEXT NOT NULL DEFAULT 'apa7';";

/// Format 8: what an instructor may ask of an APA 7 student paper beyond the usual.
const MIGRATE_8: &str = "ALTER TABLE assignments ADD COLUMN apa_abstract INTEGER NOT NULL DEFAULT 0; ALTER TABLE assignments ADD COLUMN apa_running_head INTEGER NOT NULL DEFAULT 0;";

/// Format 9: grammar suggestions the instructor dismissed, so they do not come back. Places only, none of the paper's words.
const MIGRATE_9: &str = "CREATE TABLE dismissed (work_file_id INTEGER NOT NULL REFERENCES work_files(id) ON DELETE CASCADE, rule TEXT NOT NULL, paragraph INTEGER NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL, PRIMARY KEY (work_file_id, rule, paragraph, start, end));";

/// Format 10: the grammar check's checks: the built-in ones (named in `builtin`) and the course's own.
const MIGRATE_10: &str = "CREATE TABLE checks (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, words TEXT NOT NULL, comment_id INTEGER REFERENCES comments(id) ON DELETE SET NULL, builtin TEXT UNIQUE, enabled INTEGER NOT NULL DEFAULT 1);";

/// Format 11: Writing patterns: which of the nine are switched off (named in `builtin`), and the course's own, each with its advice.
const MIGRATE_11: &str = "CREATE TABLE patterns (id INTEGER PRIMARY KEY, builtin TEXT UNIQUE, words TEXT NOT NULL DEFAULT '', advice TEXT NOT NULL DEFAULT '', enabled INTEGER NOT NULL DEFAULT 1);";

/// Format 12: comments kept with an assignment. They share the comments table with the library, which is the rows with no assignment. Each may
/// go with a rubric row (a criterion, or one part of it) or a level, and they keep the order the instructor gave them. A shortcut is taken
/// within the library or within one assignment, so two assignments can use the same one.
const MIGRATE_12: &str = r#"
ALTER TABLE comments ADD COLUMN assignment_id INTEGER REFERENCES assignments(id) ON DELETE CASCADE;
ALTER TABLE comments ADD COLUMN subrow_id INTEGER REFERENCES subrows(id) ON DELETE SET NULL;
ALTER TABLE comments ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
DROP INDEX comments_code;
CREATE UNIQUE INDEX comments_code ON comments(IFNULL(assignment_id, 0), code) WHERE code IS NOT NULL AND code <> '';
CREATE INDEX comments_assignment ON comments(assignment_id) WHERE assignment_id IS NOT NULL;
"#;

/// Format 13: a style followed in part. The parts not checked (names from checks::PARTS, with commas between), and whether the papers
/// are annotated bibliographies.
const MIGRATE_13: &str = "ALTER TABLE assignments ADD COLUMN checks_off TEXT NOT NULL DEFAULT ''; ALTER TABLE assignments ADD COLUMN annotated INTEGER NOT NULL DEFAULT 0;";

/// Format 14: words the instructor chose to cover on a paper while names are hidden. They are usually names, so a locked course seals them.
const MIGRATE_14: &str = "CREATE TABLE hidden_words (id INTEGER PRIMARY KEY, work_file_id INTEGER NOT NULL REFERENCES work_files(id) ON DELETE CASCADE, words TEXT NOT NULL); CREATE INDEX hidden_words_work ON hidden_words(work_file_id);";

/// Format 15: comments put on with the whole class's, until the paper they are on is opened.
const MIGRATE_15: &str = "ALTER TABLE marks ADD COLUMN unread INTEGER NOT NULL DEFAULT 0;";

/// The styles an assignment can have: APA 7 for a student paper ("apa7") or a professional one ("apa7pro"), and the rest. Only APA 7 has
/// an automatic review so far; "none" is for work that follows no manual.
/// Chicago and Turabian each have two citation systems: notes and bibliography ("chicago18", "turabian10") and author-date ("…ad").
pub const STYLES: [&str; 8] = ["apa7", "apa7pro", "mla9", "chicago18", "chicago18ad", "turabian10", "turabian10ad", "none"];

/// Brings a project file from format `from` up to FORMAT_VERSION, one step at a time, each step in its own transaction.
fn migrate(conn: &Connection, from: i32) -> Result<()> {
    let steps: &[(i32, &str)] = &[(2, MIGRATE_2), (3, MIGRATE_3), (4, MIGRATE_4), (5, MIGRATE_5), (6, MIGRATE_6), (7, MIGRATE_7), (8, MIGRATE_8), (9, MIGRATE_9), (10, MIGRATE_10), (11, MIGRATE_11), (12, MIGRATE_12), (13, MIGRATE_13), (14, MIGRATE_14), (15, MIGRATE_15)];
    for (to, sql) in steps {
        if from < *to {
            conn.execute_batch(&format!("BEGIN; {sql} PRAGMA user_version = {to}; COMMIT;")).map_err(|e| {
                let _ = conn.execute_batch("ROLLBACK");
                format!("This course could not be updated to the current format: {e}")
            })?;
        }
    }
    Ok(())
}

pub struct Project {
    pub dir: PathBuf,
    pub conn: Connection,
    /// Present while a locked course is open.
    pub cipher: Option<Cipher>,
}

/// Opens a course file to read and write. Every course file is opened here or by `open_db_to_read`. It may have been made by someone else,
/// so the views, triggers and defaults written in it may not use functions or tables that can do more than work out a value.
pub(crate) fn open_db(path: &Path) -> Result<Connection> {
    distrust(Connection::open(path).map_err(err)?)
}

/// The same, for a file that is only read.
fn open_db_to_read(path: &Path) -> Result<Connection> {
    distrust(Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(err)?)
}

fn distrust(conn: Connection) -> Result<Connection> {
    conn.execute_batch("PRAGMA trusted_schema = OFF;").map_err(err)?;
    Ok(conn)
}

fn configure(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA secure_delete = ON;").map_err(err)
}

/// One row of "What was lacking": its title, and the level's description without its own closing stop, so the list does not read
/// "…format.;" or "…the way..".
fn lacking_item(title: &str, description: &str) -> String {
    let d = description.trim().trim_end_matches(['.', ';', ',']).trim_end();
    if d.is_empty() {
        title.to_string()
    } else {
        format!("{title}: {d}")
    }
}

/// "What worked: a; b." A list that already ends in "?" or "!" gets no stop after it.
fn feedback_line(head: &str, items: &[String]) -> String {
    let body = items.join("; ");
    let stop = if body.ends_with(['.', '?', '!']) { "" } else { "." };
    format!("{head}: {body}{stop}")
}

impl Project {
    /// Makes a new course folder (or uses an empty one) and its database.
    pub fn create(dir: &Path, course_name: &str) -> Result<Project> {
        std::fs::create_dir_all(dir.join(ORIGINALS)).map_err(err)?;
        let db = dir.join(DB_NAME);
        if db.exists() {
            return Err("This folder already holds a course. Open it instead.".into());
        }
        let conn = open_db(&db)?;
        configure(&conn)?;
        conn.execute_batch(SCHEMA).map_err(err)?;
        conn.pragma_update(None, "user_version", 1).map_err(err)?;
        migrate(&conn, 1)?;
        conn.execute("INSERT INTO meta(key, value) VALUES ('course_name', ?1), ('app', 'OpenStage Grade')", params![course_name]).map_err(err)?;
        let p = Project { dir: dir.to_path_buf(), conn, cipher: None };
        p.catalog_sync()?;
        p.checks_seed()?;
        p.patterns_seed()?;
        Ok(p)
    }

    /// Opens a course that is not locked. A locked one gives `crypto::NEEDS_PASSPHRASE`.
    pub fn open(dir: &Path) -> Result<Project> {
        Self::open_with(dir, None)
    }

    /// Opens a course, unlocking it with `passphrase` if it is locked.
    pub fn open_with(dir: &Path, passphrase: Option<&str>) -> Result<Project> {
        let db = dir.join(DB_NAME);
        if !db.is_file() {
            return Err(format!("No course was found in {}. Pick the course folder (the one that holds {DB_NAME}).", dir.display()));
        }
        no_links(dir)?;
        let conn = open_db(&db)?;
        configure(&conn)?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(err)?;
        if version > FORMAT_VERSION {
            return Err(format!("This course was saved by a newer OpenStage Grade (format {version}). Update the app to open it."));
        }
        if version < FORMAT_VERSION {
            crate::backup::before_update(&conn, dir, version)?;
        }
        migrate(&conn, version)?;
        let cipher = match key_box(&conn)? {
            Some(kb) => match passphrase {
                Some(pass) => Some(Cipher::unlock(&kb, pass)?.0),
                None => return Err(crypto::NEEDS_PASSPHRASE.into()),
            },
            None => None,
        };
        std::fs::create_dir_all(dir.join(ORIGINALS)).map_err(err)?;
        let p = Project { dir: dir.to_path_buf(), conn, cipher };
        if p.is_locked() {
            p.clear_left_behind()?;
        }
        p.catalog_sync()?;
        p.checks_seed()?;
        p.patterns_seed()?;
        Ok(p)
    }

    /// Another course, opened read-only to borrow its rubrics, or its assignments with their comments. None of these are student data and
    /// they are stored unsealed, so a locked course's can be read without its passphrase; nothing that is sealed is read through this.
    pub fn open_for_rubrics(dir: &Path) -> Result<Project> {
        let dir = if dir.file_name().is_some_and(|n| n == DB_NAME) { dir.parent().unwrap_or(dir) } else { dir };
        let db = dir.join(DB_NAME);
        if !db.is_file() {
            return Err(format!("No course was found in {}. Pick the course folder (the one that holds {DB_NAME}).", dir.display()));
        }
        let conn = open_db_to_read(&db)?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(err)?;
        if version > FORMAT_VERSION {
            return Err(format!("That course was saved by a newer OpenStage Grade (format {version}). Update the app to read it."));
        }
        if version < FORMAT_VERSION {
            return Err("That course was saved by an older OpenStage Grade. Open it once in this version (it is updated as it opens), then copy from it.".into());
        }
        Ok(Project { dir: dir.to_path_buf(), conn, cipher: None })
    }

    /// True when the course folder holds a locked course (read without opening it).
    pub fn is_locked_at(dir: &Path) -> Result<bool> {
        let conn = open_db_to_read(&dir.join(DB_NAME))?;
        let has_meta: bool = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'meta'", [], |r| r.get::<_, i64>(0)).map_err(err)? > 0;
        Ok(has_meta && key_box(&conn)?.is_some())
    }

    pub fn is_locked(&self) -> bool {
        self.cipher.is_some()
    }

    /// A student-data value as stored: sealed when the course is locked.
    fn put(&self, field: &str, s: &str) -> Result<String> {
        match &self.cipher {
            Some(c) => c.seal_text(field, s),
            None => Ok(s.to_string()),
        }
    }

    /// A stored student-data value as text.
    fn get(&self, field: &str, s: String) -> Result<String> {
        match &self.cipher {
            Some(c) => c.open_text(field, &s),
            None if s.starts_with(crypto::TEXT_PREFIX) => Err(crypto::NEEDS_PASSPHRASE.into()),
            None => Ok(s),
        }
    }

    pub fn course_name(&self) -> Result<String> {
        self.conn.query_row("SELECT value FROM meta WHERE key = 'course_name'", [], |r| r.get(0)).map_err(err)
    }

    pub fn set_course_name(&self, name: &str) -> Result<()> {
        self.conn.execute("UPDATE meta SET value = ?1 WHERE key = 'course_name'", params![name]).map_err(err)?;
        Ok(())
    }
}

fn key_box(conn: &Connection) -> Result<Option<KeyBox>> {
    let v: Option<String> = conn.query_row("SELECT value FROM meta WHERE key = 'encryption'", [], |r| r.get(0)).optional().map_err(err)?;
    match v {
        Some(v) => Ok(Some(serde_json::from_str(&v).map_err(|_| "The course's lock record is damaged.".to_string())?)),
        None => Ok(None),
    }
}

/// A file name with nothing in it that could lead to another folder: what follows the last slash, with the characters Windows keeps for
/// itself replaced. Names come from .zip files and from course files made by others, so none is trusted as it is.
pub(crate) fn bare_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let clean: String = last.chars().map(|c| if ":*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    if clean.trim().is_empty() {
        return "paper".into();
    }
    // Windows gives these names to devices, whatever their extension.
    let stem = clean.split('.').next().unwrap_or("").trim().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.chars().count() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    if device { format!("_{clean}") } else { clean.to_string() }
}

/// The place of a stored path in the course folder. A course file can be made by anyone, so a path that leads out of `tops` (the folders
/// it may be in) is refused: a full path, another computer's, or one that climbs with "..".
fn inside(dir: &Path, rel: &str, tops: &[&str]) -> Result<PathBuf> {
    let parts: Vec<&str> = rel.split(['/', '\\']).collect();
    let plain = |p: &&str| !p.trim_matches([' ', '.']).is_empty() && !(cfg!(windows) && p.contains(':')) && !p.contains('\0');
    if parts.len() < 2 || !tops.contains(&parts[0]) || !parts.iter().all(plain) {
        return Err("This course names a student file outside its own folder, so the file was not opened or changed. Use this course only if you trust who made it.".into());
    }
    Ok(parts.iter().fold(dir.to_path_buf(), |d, p| d.join(p)))
}

/// Refuses a course whose own files or folders are links to somewhere else (a Windows junction, a Mac or Linux symbolic link). What Grade
/// writes or deletes in the course would happen there instead.
fn no_links(dir: &Path) -> Result<()> {
    fn look(folder: &Path, ours: &dyn Fn(&str) -> bool) -> Result<()> {
        for e in std::fs::read_dir(folder).map_err(err)? {
            let e = e.map_err(err)?;
            if !ours(&e.file_name().to_string_lossy().to_lowercase()) {
                continue;
            }
            let kind = e.file_type().map_err(err)?;
            if kind.is_symlink() {
                return Err(format!("This course was not opened, because \"{}\" in its folder is a link to another place, and Grade could change or delete files there. Use this course only if you trust who made it.", e.file_name().to_string_lossy()));
            }
            if kind.is_dir() {
                look(&e.path(), &|_| true)?;
            }
        }
        Ok(())
    }
    look(dir, &|name| name.starts_with(DB_NAME) || name == ORIGINALS || name == crate::backup::BEFORE_UPDATE)
}

/// A file name in `folder` that is not taken: `name`, or "stem (2).ext" and so on.
pub(crate) fn free_name(folder: &Path, name: &str) -> PathBuf {
    let mut target = folder.join(name);
    let mut n = 2;
    while target.exists() {
        let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = Path::new(name).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        target = folder.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    target
}

/// A random name for a sealed file, which says nothing about the student or the original file.
fn sealed_name() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h = RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let a = h.finish();
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(a);
    format!("{:016x}{:016x}.osgenc", a, h2.finish())
}

/// Overwrites a file's bytes with zeros before removing it. On solid-state drives the old blocks may survive; the lock is the protection.
/// False when the file is still there, as when another program has it open.
pub(crate) fn wipe(path: &Path) -> bool {
    if let Ok(meta) = std::fs::metadata(path) {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(path) {
            use std::io::Write;
            let zeros = vec![0u8; 64 * 1024];
            let mut left = meta.len();
            while left > 0 {
                let n = left.min(zeros.len() as u64) as usize;
                if f.write_all(&zeros[..n]).is_err() {
                    break;
                }
                left -= n as u64;
            }
            let _ = f.sync_all();
        }
    }
    let _ = std::fs::remove_file(path);
    std::fs::symlink_metadata(path).is_err()
}

/// Where a course keeps the list of files a lock still has to remove.
const LEFT_BEHIND: &str = "left_behind";

const STUDENT_FIELDS: [&str; 9] = [
    "students.name",
    "students.sort_name",
    "students.first_name",
    "students.last_name",
    "students.sis_id",
    "students.email",
    "students.username",
    "students.lms_id",
    "students.section",
];

// ---------------------------------------------------------------------------------------------------------------------------------
// Locking (encryption at rest)

impl Project {
    /// Locks the course with a passphrase: every piece of student data in the project file and every student file is sealed, the plain
    /// copies are overwritten and removed, and the project file is rebuilt so no plain text is left in it.
    pub fn lock(&mut self, passphrase: &str) -> Result<()> {
        if self.cipher.is_some() {
            return Err("This course is already locked.".into());
        }
        let (c, kb) = Cipher::create(passphrase)?;
        self.rewrite(Some(c), Some(&kb))
    }

    /// Removes the lock: the student data and files are stored plainly again. The passphrase must be given.
    pub fn unlock_permanently(&mut self, passphrase: &str) -> Result<()> {
        let kb = key_box(&self.conn)?.ok_or("This course is not locked.")?;
        Cipher::unlock(&kb, passphrase)?;
        self.clear_left_behind()?;
        self.rewrite(None, None)
    }

    /// Changes the passphrase. The data stays sealed with the same course key; only the key's own seal changes.
    pub fn change_passphrase(&self, old: &str, new: &str) -> Result<()> {
        let kb = key_box(&self.conn)?.ok_or("This course is not locked.")?;
        let kb2 = Cipher::rekey(&kb, old, new)?;
        self.conn
            .execute("UPDATE meta SET value = ?1 WHERE key = 'encryption'", params![serde_json::to_string(&kb2).map_err(err)?])
            .map_err(err)?;
        self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").map_err(err)?;
        self.forget_before_update();
        Ok(())
    }

    /// The readable files a lock could not remove, by their stored paths.
    fn left_behind_paths(&self) -> Result<Vec<String>> {
        let v: Option<String> = self.conn.query_row("SELECT value FROM meta WHERE key = ?1", params![LEFT_BEHIND], |r| r.get(0)).optional().map_err(err)?;
        match v {
            Some(v) => serde_json::from_str(&self.get("meta.left_behind", v)?).map_err(err),
            None => Ok(vec![]),
        }
    }

    /// The names of readable files still in a locked course because another program had them open.
    pub fn left_behind(&self) -> Result<Vec<String>> {
        Ok(self.left_behind_paths()?.iter().map(|p| bare_name(p)).collect())
    }

    /// Removes the readable files a lock left, as far as it can, and keeps the list of those still there.
    pub(crate) fn clear_left_behind(&self) -> Result<()> {
        let before = self.left_behind_paths()?;
        if before.is_empty() {
            return Ok(());
        }
        let in_use: Vec<PathBuf> = self.work_query("SELECT id, assignment_id, student_id, original_name, rel_path FROM work_files", [])?.into_iter().map(|w| PathBuf::from(w.path)).collect();
        let still: Vec<&String> = before
            .iter()
            .filter(|rel| inside(&self.dir, rel, &[ORIGINALS, crate::backup::BEFORE_UPDATE]).is_ok_and(|p| !in_use.contains(&p) && !wipe(&p)))
            .collect();
        if still.is_empty() {
            self.conn.execute("DELETE FROM meta WHERE key = ?1", params![LEFT_BEHIND]).map_err(err)?;
        } else {
            let list = self.put("meta.left_behind", &serde_json::to_string(&still).map_err(err)?)?;
            self.conn.execute("UPDATE meta SET value = ?1 WHERE key = ?2", params![list, LEFT_BEHIND]).map_err(err)?;
        }
        Ok(())
    }

    /// Reads every piece of student data with the current key and writes it back with `to` (None stores it plainly).
    fn rewrite(&mut self, to: Option<Cipher>, kb: Option<&KeyBox>) -> Result<()> {
        // Everything, read under the current key.
        let students = self.student_list()?;
        let files = self.work_query("SELECT id, assignment_id, student_id, original_name, rel_path FROM work_files", [])?;
        let mut contents = Vec::with_capacity(files.len());
        for w in &files {
            contents.push(self.work_bytes(w)?);
        }
        let texts = |sql: &str| -> Result<Vec<(i64, String, String)>> {
            let mut st = self.conn.prepare(sql).map_err(err)?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?.collect::<std::result::Result<_, _>>().map_err(err)?;
            Ok(v)
        };
        let mut scores = Vec::new();
        for (id, c, a) in texts("SELECT rowid, comment, auto_text FROM scores")? {
            scores.push((id, self.get("scores.comment", c)?, self.get("scores.auto_text", a)?));
        }
        let mut notes = Vec::new();
        for (id, a, _) in texts("SELECT rowid, additional, '' FROM student_notes")? {
            notes.push((id, self.get("student_notes.additional", a)?));
        }
        let mut marks = Vec::new();
        for (id, q, n) in texts("SELECT id, quote, note FROM marks")? {
            let rep: Option<String> = self.conn.query_row("SELECT replacement FROM marks WHERE id = ?1", params![id], |r| r.get(0)).map_err(err)?;
            let rep = match rep {
                Some(r) => Some(self.get("marks.replacement", r)?),
                None => None,
            };
            marks.push((id, self.get("marks.quote", q)?, self.get("marks.note", n)?, rep));
        }
        let mut hidden = Vec::new();
        for (id, w, _) in texts("SELECT id, words, '' FROM hidden_words")? {
            hidden.push((id, self.get("hidden_words.words", w)?));
        }

        // New copies of the files first, so a failure part-way leaves the course as it was.
        let old_cipher = std::mem::replace(&mut self.cipher, to);
        let mut new_paths = Vec::with_capacity(files.len());
        let written: Result<()> = (|| {
            for (w, bytes) in files.iter().zip(&contents) {
                let folder = Path::new(&w.path).parent().map(Path::to_path_buf).unwrap_or_else(|| self.dir.join(ORIGINALS));
                let target = match &self.cipher {
                    Some(c) => {
                        let t = free_name(&folder, &sealed_name());
                        std::fs::write(&t, c.seal_file(bytes)?).map_err(err)?;
                        t
                    }
                    None => {
                        let t = free_name(&folder, &w.original_name);
                        std::fs::write(&t, bytes).map_err(err)?;
                        t
                    }
                };
                new_paths.push(target);
            }
            Ok(())
        })();
        let db: Result<()> = written.and_then(|_| {
            self.conn.execute_batch("BEGIN").map_err(err)?;
            let r: Result<()> = (|| {
                for s in &students {
                    let vals = [&s.name, &s.sort_name, &s.first_name, &s.last_name, &s.sis_id, &s.email, &s.username, &s.lms_id, &s.section];
                    let mut v: Vec<String> = Vec::with_capacity(9);
                    for (f, x) in STUDENT_FIELDS.iter().zip(vals) {
                        v.push(self.put(f, x)?);
                    }
                    self.conn
                        .execute(
                            "UPDATE students SET name=?1, sort_name=?2, first_name=?3, last_name=?4, sis_id=?5, email=?6, username=?7, lms_id=?8, section=?9 WHERE id=?10",
                            params![v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], s.id],
                        )
                        .map_err(err)?;
                }
                for (w, t) in files.iter().zip(&new_paths) {
                    let rel = t.strip_prefix(&self.dir).map_err(err)?.to_string_lossy().replace('\\', "/");
                    self.conn
                        .execute(
                            "UPDATE work_files SET rel_path = ?1, original_name = ?2 WHERE id = ?3",
                            params![self.put("work_files.rel_path", &rel)?, self.put("work_files.original_name", &w.original_name)?, w.id],
                        )
                        .map_err(err)?;
                }
                for (id, c, a) in &scores {
                    self.conn
                        .execute("UPDATE scores SET comment = ?1, auto_text = ?2 WHERE rowid = ?3", params![self.put("scores.comment", c)?, self.put("scores.auto_text", a)?, id])
                        .map_err(err)?;
                }
                for (id, a) in &notes {
                    self.conn.execute("UPDATE student_notes SET additional = ?1 WHERE rowid = ?2", params![self.put("student_notes.additional", a)?, id]).map_err(err)?;
                }
                for (id, q, n, rep) in &marks {
                    let rep = match rep {
                        Some(r) => Some(self.put("marks.replacement", r)?),
                        None => None,
                    };
                    self.conn
                        .execute("UPDATE marks SET quote = ?1, note = ?2, replacement = ?3 WHERE id = ?4", params![self.put("marks.quote", q)?, self.put("marks.note", n)?, rep, id])
                        .map_err(err)?;
                }
                for (id, w) in &hidden {
                    self.conn.execute("UPDATE hidden_words SET words = ?1 WHERE id = ?2", params![self.put("hidden_words.words", w)?, id]).map_err(err)?;
                }
                match kb {
                    Some(kb) => self
                        .conn
                        .execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('encryption', ?1)", params![serde_json::to_string(kb).map_err(err)?])
                        .map_err(err)?,
                    None => self.conn.execute("DELETE FROM meta WHERE key = 'encryption'", []).map_err(err)?,
                };
                // Listed with the lock itself, so a readable file is not forgotten if the app stops before it is removed.
                self.conn.execute("DELETE FROM meta WHERE key = ?1", params![LEFT_BEHIND]).map_err(err)?;
                if self.cipher.is_some() {
                    let plain: Vec<String> = files
                        .iter()
                        .map(|w| PathBuf::from(&w.path))
                        .chain(crate::backup::kept_before_update(&self.dir))
                        .filter_map(|p| p.strip_prefix(&self.dir).ok().map(|r| r.to_string_lossy().replace('\\', "/")))
                        .collect();
                    let list = self.put("meta.left_behind", &serde_json::to_string(&plain).map_err(err)?)?;
                    self.conn.execute("INSERT INTO meta(key, value) VALUES (?1, ?2)", params![LEFT_BEHIND, list]).map_err(err)?;
                }
                Ok(())
            })();
            match r {
                Ok(()) => self.conn.execute_batch("COMMIT").map_err(err),
                Err(e) => {
                    let _ = self.conn.execute_batch("ROLLBACK");
                    Err(e)
                }
            }
        });
        if let Err(e) = db {
            self.cipher = old_cipher;
            for t in &new_paths {
                let _ = std::fs::remove_file(t);
            }
            return Err(e);
        }
        if self.cipher.is_some() {
            self.clear_left_behind()?;
        } else {
            for w in &files {
                wipe(Path::new(&w.path));
            }
        }
        // Rebuild the project file so no earlier (plain or sealed) copy of a value is left in free pages or the log.
        self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA wal_checkpoint(TRUNCATE);").map_err(err)?;
        self.forget_before_update();
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Rubrics

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Level {
    pub id: Option<i64>,
    pub label: String,
    pub score: Milli,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subrow {
    pub id: Option<i64>,
    pub letter: String,
    pub title: String,
    pub max: Milli,
    pub levels: Vec<Level>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Criterion {
    pub id: Option<i64>,
    pub title: String,
    pub description: String,
    pub max: Milli,
    pub weight: Option<Milli>,
    pub levels: Vec<Level>,
    pub subrows: Vec<Subrow>,
}

impl Rubric {
    /// The same rubric with no database ids, to be saved as a new one (in this course or another).
    pub fn as_new(mut self) -> Rubric {
        self.id = None;
        for c in &mut self.criteria {
            c.id = None;
            c.levels.iter_mut().for_each(|l| l.id = None);
            for s in &mut c.subrows {
                s.id = None;
                s.levels.iter_mut().for_each(|l| l.id = None);
            }
        }
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rubric {
    pub id: Option<i64>,
    pub name: String,
    pub weighted: bool,
    pub criteria: Vec<Criterion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RubricSummary {
    pub id: i64,
    pub name: String,
    pub criteria: i64,
    pub max: Milli,
    pub weighted: bool,
}

fn levels_of(conn: &Connection, criterion: i64, subrow: Option<i64>) -> Result<Vec<Level>> {
    let mut st = conn
        .prepare("SELECT id, label, score_milli, description FROM levels WHERE criterion_id = ?1 AND subrow_id IS ?2 ORDER BY position, id")
        .map_err(err)?;
    let rows = st
        .query_map(params![criterion, subrow], |r| Ok(Level { id: Some(r.get(0)?), label: r.get(1)?, score: r.get(2)?, description: r.get(3)? }))
        .map_err(err)?;
    rows.collect::<std::result::Result<_, _>>().map_err(err)
}

impl Project {
    pub fn rubric_list(&self) -> Result<Vec<RubricSummary>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT r.id, r.name, r.weighted, COUNT(c.id), COALESCE(SUM(c.max_milli), 0) FROM rubrics r LEFT JOIN criteria c ON c.rubric_id = r.id
                 GROUP BY r.id ORDER BY r.name COLLATE NOCASE",
            )
            .map_err(err)?;
        let rows = st
            .query_map([], |r| Ok(RubricSummary { id: r.get(0)?, name: r.get(1)?, weighted: r.get::<_, i64>(2)? != 0, criteria: r.get(3)?, max: r.get(4)? }))
            .map_err(err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(err)
    }

    pub fn rubric_get(&self, id: i64) -> Result<Rubric> {
        let (name, weighted): (String, i64) =
            self.conn.query_row("SELECT name, weighted FROM rubrics WHERE id = ?1", params![id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        let mut st = self
            .conn
            .prepare("SELECT id, title, description, max_milli, weight_milli FROM criteria WHERE rubric_id = ?1 ORDER BY position, id")
            .map_err(err)?;
        let crits: Vec<(i64, String, String, Milli, Option<Milli>)> = st
            .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .map_err(err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(err)?;
        let mut criteria = Vec::new();
        for (cid, title, description, max, weight) in crits {
            let mut sst = self
                .conn
                .prepare("SELECT id, letter, title, max_milli FROM subrows WHERE criterion_id = ?1 ORDER BY position, id")
                .map_err(err)?;
            let subs: Vec<(i64, String, String, Milli)> = sst
                .query_map(params![cid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(err)?
                .collect::<std::result::Result<_, _>>()
                .map_err(err)?;
            let mut subrows = Vec::new();
            for (sid, letter, stitle, smax) in subs {
                subrows.push(Subrow { id: Some(sid), letter, title: stitle, max: smax, levels: levels_of(&self.conn, cid, Some(sid))? });
            }
            criteria.push(Criterion { id: Some(cid), title, description, max, weight, levels: levels_of(&self.conn, cid, None)?, subrows });
        }
        Ok(Rubric { id: Some(id), name, weighted: weighted != 0, criteria })
    }

    /// Saves a whole rubric. Rows that keep their id keep their scores; rows left out are deleted with their scores.
    pub fn rubric_save(&mut self, rubric: &Rubric) -> Result<Rubric> {
        let tx = self.conn.transaction().map_err(err)?;
        let rid = match rubric.id {
            Some(id) => {
                tx.execute("UPDATE rubrics SET name = ?1, weighted = ?2 WHERE id = ?3", params![rubric.name, rubric.weighted as i64, id]).map_err(err)?;
                id
            }
            None => {
                tx.execute("INSERT INTO rubrics(name, weighted) VALUES (?1, ?2)", params![rubric.name, rubric.weighted as i64]).map_err(err)?;
                tx.last_insert_rowid()
            }
        };
        let mut keep_c = Vec::new();
        for (pos, c) in rubric.criteria.iter().enumerate() {
            let cid = upsert(
                &tx,
                c.id,
                "UPDATE criteria SET position = ?1, title = ?2, description = ?3, max_milli = ?4, weight_milli = ?5 WHERE id = ?6 AND rubric_id = ?7",
                "INSERT INTO criteria(position, title, description, max_milli, weight_milli, rubric_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![pos as i64, c.title, c.description, c.max, c.weight],
                rid,
            )?;
            keep_c.push(cid);
            let mut keep_s = Vec::new();
            let mut keep_l = Vec::new();
            for (spos, s) in c.subrows.iter().enumerate() {
                let sid = upsert(
                    &tx,
                    s.id,
                    "UPDATE subrows SET position = ?1, letter = ?2, title = ?3, max_milli = ?4 WHERE id = ?5 AND criterion_id = ?6",
                    "INSERT INTO subrows(position, letter, title, max_milli, criterion_id) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![spos as i64, s.letter, s.title, s.max],
                    cid,
                )?;
                keep_s.push(sid);
                for (lpos, l) in s.levels.iter().enumerate() {
                    keep_l.push(save_level(&tx, l, lpos, cid, Some(sid))?);
                }
            }
            for (lpos, l) in c.levels.iter().enumerate() {
                keep_l.push(save_level(&tx, l, lpos, cid, None)?);
            }
            delete_missing(&tx, "subrows", "criterion_id", cid, &keep_s)?;
            delete_missing(&tx, "levels", "criterion_id", cid, &keep_l)?;
            // Scores of sub-rows that were removed, and criterion-level scores when sub-rows now exist (or the reverse).
            tx.execute(
                "DELETE FROM scores WHERE criterion_id = ?1 AND subrow_id <> 0 AND subrow_id NOT IN (SELECT id FROM subrows WHERE criterion_id = ?1)",
                params![cid],
            )
            .map_err(err)?;
            if c.subrows.is_empty() {
                tx.execute("DELETE FROM scores WHERE criterion_id = ?1 AND subrow_id <> 0", params![cid]).map_err(err)?;
            } else {
                tx.execute("DELETE FROM scores WHERE criterion_id = ?1 AND subrow_id = 0", params![cid]).map_err(err)?;
            }
        }
        delete_missing(&tx, "criteria", "rubric_id", rid, &keep_c)?;
        tx.commit().map_err(err)?;
        self.rubric_get(rid)
    }

    pub fn rubric_duplicate(&mut self, id: i64, name: &str) -> Result<Rubric> {
        let mut r = self.rubric_get(id)?;
        r.id = None;
        r.name = name.to_string();
        for c in &mut r.criteria {
            c.id = None;
            c.levels.iter_mut().for_each(|l| l.id = None);
            for s in &mut c.subrows {
                s.id = None;
                s.levels.iter_mut().for_each(|l| l.id = None);
            }
        }
        self.rubric_save(&r)
    }

    pub fn rubric_delete(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM rubrics WHERE id = ?1", params![id]).map_err(err)?;
        Ok(())
    }
}

fn upsert(tx: &Transaction, id: Option<i64>, update: &str, insert: &str, p: &[&dyn rusqlite::ToSql], parent: i64) -> Result<i64> {
    if let Some(id) = id {
        let mut args: Vec<&dyn rusqlite::ToSql> = p.to_vec();
        args.push(&id);
        args.push(&parent);
        if tx.execute(update, args.as_slice()).map_err(err)? == 1 {
            return Ok(id);
        }
    }
    let mut args: Vec<&dyn rusqlite::ToSql> = p.to_vec();
    args.push(&parent);
    tx.execute(insert, args.as_slice()).map_err(err)?;
    Ok(tx.last_insert_rowid())
}

fn save_level(tx: &Transaction, l: &Level, pos: usize, cid: i64, sid: Option<i64>) -> Result<i64> {
    if let Some(id) = l.id {
        let n = tx
            .execute(
                "UPDATE levels SET position = ?1, label = ?2, score_milli = ?3, description = ?4, subrow_id = ?5 WHERE id = ?6 AND criterion_id = ?7",
                params![pos as i64, l.label, l.score, l.description, sid, id, cid],
            )
            .map_err(err)?;
        if n == 1 {
            return Ok(id);
        }
    }
    tx.execute(
        "INSERT INTO levels(position, label, score_milli, description, subrow_id, criterion_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![pos as i64, l.label, l.score, l.description, sid, cid],
    )
    .map_err(err)?;
    Ok(tx.last_insert_rowid())
}

fn delete_missing(tx: &Transaction, table: &str, parent_col: &str, parent: i64, keep: &[i64]) -> Result<()> {
    let list = keep.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    let sql = if keep.is_empty() {
        format!("DELETE FROM {table} WHERE {parent_col} = ?1")
    } else {
        format!("DELETE FROM {table} WHERE {parent_col} = ?1 AND id NOT IN ({list})")
    };
    tx.execute(&sql, params![parent]).map_err(err)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Assignments

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub id: i64,
    pub name: String,
    pub rubric_id: Option<i64>,
    pub rounding: String,
    pub decimals: i64,
    pub lms_column: String,
    #[serde(default)]
    pub blind: bool,
    /// Dual scoring: a strict and a liberal read of every row.
    #[serde(default)]
    pub dual: bool,
    /// Which read goes to the gradebook unless a student's sheet says otherwise: "strict" or "liberal".
    #[serde(default = "strict")]
    pub dual_use: String,
    /// One of STYLES.
    #[serde(default = "apa7")]
    pub style: String,
    /// An APA 7 student paper needs an abstract; needs a running head.
    #[serde(default)]
    pub apa_abstract: bool,
    #[serde(default)]
    pub apa_running_head: bool,
    /// The parts of the style not checked, from checks::PARTS.
    #[serde(default)]
    pub checks_off: Vec<String>,
    /// The papers are annotated bibliographies: each source is followed by the student's notes on it.
    #[serde(default)]
    pub annotated: bool,
}

impl Assignment {
    /// What the style review looks at in this assignment's papers.
    pub fn checks(&self) -> crate::checks::Checks {
        crate::checks::Checks { off: self.checks_off.clone(), annotated: self.annotated }
    }

    /// The kind of APA 7 paper the assignment asks for; None when it follows another style.
    pub fn apa_paper(&self) -> Option<apa7::PaperType> {
        let professional = self.style == "apa7pro";
        (professional || self.style == "apa7").then_some(apa7::PaperType { professional, abstract_required: self.apa_abstract, running_head: self.apa_running_head })
    }
}

fn apa7() -> String {
    "apa7".into()
}

fn strict() -> String {
    "strict".into()
}

/// "liberal" stays liberal, "final" stays final where allowed; anything else is strict.
fn read_name(s: &str, allow_final: bool) -> &'static str {
    match s {
        "liberal" => "liberal",
        "final" if allow_final => "final",
        _ => "strict",
    }
}

impl Project {
    pub fn assignment_list(&self) -> Result<Vec<Assignment>> {
        let mut st = self
            .conn
            .prepare("SELECT id, name, rubric_id, rounding, decimals, lms_column, blind, dual, dual_use, style, apa_abstract, apa_running_head, checks_off, annotated FROM assignments ORDER BY position, id")
            .map_err(err)?;
        let rows = st
            .query_map([], |r| {
                Ok(Assignment { id: r.get(0)?, name: r.get(1)?, rubric_id: r.get(2)?, rounding: r.get(3)?, decimals: r.get(4)?, lms_column: r.get(5)?, blind: r.get::<_, i64>(6)? != 0,
                    dual: r.get::<_, i64>(7)? != 0,
                    dual_use: r.get(8)?,
                    style: r.get(9)?,
                    apa_abstract: r.get::<_, i64>(10)? != 0,
                    apa_running_head: r.get::<_, i64>(11)? != 0,
                    checks_off: r.get::<_, String>(12)?.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect(),
                    annotated: r.get::<_, i64>(13)? != 0,
                })
            })
            .map_err(err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(err)
    }

    pub fn assignment_get(&self, id: i64) -> Result<Assignment> {
        self.assignment_list()?.into_iter().find(|a| a.id == id).ok_or_else(|| "That assignment no longer exists.".to_string())
    }

    pub fn assignment_create(&self, name: &str, rubric_id: Option<i64>) -> Result<Assignment> {
        let pos: i64 = self.conn.query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM assignments", [], |r| r.get(0)).map_err(err)?;
        self.conn
            .execute("INSERT INTO assignments(name, rubric_id, position) VALUES (?1, ?2, ?3)", params![name, rubric_id, pos])
            .map_err(err)?;
        self.assignment_get(self.conn.last_insert_rowid())
    }

    pub fn assignment_update(&self, a: &Assignment) -> Result<Assignment> {
        if !STYLES.contains(&a.style.as_str()) {
            return Err("That style is not one Grade knows.".into());
        }
        if a.checks_off.iter().any(|c| !crate::checks::PARTS.contains(&c.as_str())) {
            return Err("That part of the style is not one Grade knows.".into());
        }
        let rounding = Rounding::parse(&a.rounding).as_str();
        self.conn
            .execute(
                "UPDATE assignments SET name = ?1, rubric_id = ?2, rounding = ?3, decimals = ?4, lms_column = ?5, blind = ?6, dual = ?7, dual_use = ?8, style = ?9, apa_abstract = ?10, apa_running_head = ?11, checks_off = ?12, annotated = ?13 WHERE id = ?14",
                params![a.name, a.rubric_id, rounding, a.decimals.clamp(0, 3), a.lms_column, a.blind as i64, a.dual as i64, read_name(&a.dual_use, false), a.style, a.apa_abstract as i64, a.apa_running_head as i64, a.checks_off.join(","), a.annotated as i64, a.id],
            )
            .map_err(err)?;
        self.assignment_get(a.id)
    }

    /// Deletes the assignment with its scores, comments typed for it, and its copies of student files.
    pub fn assignment_delete(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM assignments WHERE id = ?1", params![id]).map_err(err)?;
        let folder = self.dir.join(ORIGINALS).join(id.to_string());
        if folder.exists() {
            std::fs::remove_dir_all(folder).map_err(err)?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Students

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Student {
    pub id: Option<i64>,
    pub name: String,
    pub sort_name: String,
    pub first_name: String,
    pub last_name: String,
    pub sis_id: String,
    pub email: String,
    pub username: String,
    pub lms_id: String,
    pub section: String,
}

impl Student {
    /// A student known only by a label (quick grade, where papers come in without a roster).
    pub fn named(label: &str) -> Student {
        Student { name: label.to_string(), sort_name: label.to_string(), ..Student::default() }
    }
}

impl Project {
    pub fn student_list(&self) -> Result<Vec<Student>> {
        let mut st = self
            .conn
            .prepare("SELECT id, name, sort_name, first_name, last_name, sis_id, email, username, lms_id, section FROM students")
            .map_err(err)?;
        let raw: Vec<(i64, [String; 9])> = st
            .query_map([], |r| {
                Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?]))
            })
            .map_err(err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(err)?;
        let mut out = Vec::with_capacity(raw.len());
        for (id, cells) in raw {
            let mut v = Vec::with_capacity(9);
            for (f, c) in STUDENT_FIELDS.iter().zip(cells) {
                v.push(self.get(f, c)?);
            }
            let mut it = v.into_iter();
            let mut n = || it.next().unwrap_or_default();
            out.push(Student { id: Some(id), name: n(), sort_name: n(), first_name: n(), last_name: n(), sis_id: n(), email: n(), username: n(), lms_id: n(), section: n() });
        }
        // Sorted here, not by the database, because locked names are not readable to it.
        let key = |s: &Student| (if s.sort_name.is_empty() { &s.name } else { &s.sort_name }).to_lowercase();
        out.sort_by(|a, b| key(a).cmp(&key(b)).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    /// Adds or updates a student. A student whose SIS ID, LMS ID or email matches an existing one updates that row instead of duplicating it.
    pub fn student_save(&self, s: &Student) -> Result<i64> {
        let mut s = s.clone();
        if s.name.trim().is_empty() {
            s.name = format!("{} {}", s.first_name.trim(), s.last_name.trim()).trim().to_string();
        }
        if s.sort_name.trim().is_empty() && !s.last_name.trim().is_empty() {
            s.sort_name = format!("{}, {}", s.last_name.trim(), s.first_name.trim());
        }
        if s.name.is_empty() {
            return Err("A student needs a name.".into());
        }
        let id = match s.id {
            Some(id) => Some(id),
            None => self.student_list()?.into_iter().find(|x| {
                (!s.sis_id.is_empty() && x.sis_id == s.sis_id)
                    || (!s.lms_id.is_empty() && x.lms_id == s.lms_id)
                    || (!s.email.is_empty() && x.email.to_lowercase() == s.email.to_lowercase())
            }).and_then(|x| x.id),
        };
        let vals = [&s.name, &s.sort_name, &s.first_name, &s.last_name, &s.sis_id, &s.email, &s.username, &s.lms_id, &s.section];
        let mut v: Vec<String> = Vec::with_capacity(9);
        for (f, x) in STUDENT_FIELDS.iter().zip(vals) {
            v.push(self.put(f, x)?);
        }
        match id {
            Some(id) => {
                self.conn
                    .execute(
                        "UPDATE students SET name=?1, sort_name=?2, first_name=?3, last_name=?4, sis_id=?5, email=?6, username=?7, lms_id=?8, section=?9 WHERE id=?10",
                        params![v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], id],
                    )
                    .map_err(err)?;
                Ok(id)
            }
            None => {
                self.conn
                    .execute(
                        "INSERT INTO students(name, sort_name, first_name, last_name, sis_id, email, username, lms_id, section) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                        params![v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8]],
                    )
                    .map_err(err)?;
                Ok(self.conn.last_insert_rowid())
            }
        }
    }

    pub fn student_delete(&self, id: i64) -> Result<()> {
        let files = self.work_paths_for_student(id)?;
        self.conn.execute("DELETE FROM students WHERE id = ?1", params![id]).map_err(err)?;
        for f in files {
            let _ = std::fs::remove_file(f);
        }
        self.forget_before_update();
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Student work files

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    pub id: Option<i64>,
    pub work_file_id: i64,
    /// Paragraph, and the span within it in characters, as the file is read for the viewer.
    pub paragraph: usize,
    pub start: usize,
    pub end: usize,
    /// The student's text in the span when the mark was made.
    pub quote: String,
    /// The comment shown to the student; may be empty on an edit.
    pub note: String,
    /// For an edit, the text that replaces the span (empty deletes it). None for a comment alone.
    pub replacement: Option<String>,
    /// The library comment the note came from, if any.
    pub comment_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkFile {
    pub id: i64,
    pub assignment_id: i64,
    pub student_id: i64,
    pub original_name: String,
    pub path: String,
}

impl Project {
    /// Copies a file into originals/<assignment>/<student>/ and records it. The source file is only read. In a locked course the copy is
    /// sealed and given a random name, since file names often hold the student's name.
    pub fn work_add(&self, assignment_id: i64, student_id: i64, source: &Path) -> Result<WorkFile> {
        let name = source.file_name().ok_or("That is not a file.")?.to_string_lossy().into_owned();
        if self.cipher.is_some() {
            let bytes = std::fs::read(source).map_err(|e| format!("{name} could not be read: {e}"))?;
            return self.work_add_bytes(assignment_id, student_id, &name, &bytes);
        }
        // Unlocked: copy the file as it is, without holding a large video in memory.
        let target = free_name(&self.work_folder(assignment_id, student_id)?, &name);
        std::fs::copy(source, &target).map_err(|e| format!("{name} could not be copied: {e}"))?;
        self.work_record(assignment_id, student_id, name, target)
    }

    /// Adds a paper from its contents (one read from inside a .zip, for instance) under the file name `name`.
    pub fn work_add_bytes(&self, assignment_id: i64, student_id: i64, name: &str, bytes: &[u8]) -> Result<WorkFile> {
        let name = bare_name(name);
        let folder = self.work_folder(assignment_id, student_id)?;
        let target = match &self.cipher {
            Some(c) => {
                let t = free_name(&folder, &sealed_name());
                std::fs::write(&t, c.seal_file(bytes)?).map_err(err)?;
                t
            }
            None => {
                let t = free_name(&folder, &name);
                std::fs::write(&t, bytes).map_err(err)?;
                t
            }
        };
        self.work_record(assignment_id, student_id, name, target)
    }

    fn work_folder(&self, assignment_id: i64, student_id: i64) -> Result<PathBuf> {
        let folder = self.dir.join(ORIGINALS).join(assignment_id.to_string()).join(student_id.to_string());
        std::fs::create_dir_all(&folder).map_err(err)?;
        Ok(folder)
    }

    fn work_record(&self, assignment_id: i64, student_id: i64, name: String, target: PathBuf) -> Result<WorkFile> {
        let rel = target.strip_prefix(&self.dir).map_err(err)?.to_string_lossy().replace('\\', "/");
        self.conn
            .execute(
                "INSERT INTO work_files(assignment_id, student_id, rel_path, original_name) VALUES (?1, ?2, ?3, ?4)",
                params![assignment_id, student_id, self.put("work_files.rel_path", &rel)?, self.put("work_files.original_name", &name)?],
            )
            .map_err(err)?;
        Ok(WorkFile { id: self.conn.last_insert_rowid(), assignment_id, student_id, original_name: name, path: target.to_string_lossy().into_owned() })
    }

    fn work_query(&self, sql: &str, p: impl rusqlite::Params) -> Result<Vec<WorkFile>> {
        let mut st = self.conn.prepare(sql).map_err(err)?;
        let raw: Vec<(i64, i64, i64, String, String)> = st
            .query_map(p, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .map_err(err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(err)?;
        raw.into_iter()
            .map(|(id, assignment_id, student_id, name, rel)| {
                Ok(WorkFile {
                    id,
                    assignment_id,
                    student_id,
                    original_name: bare_name(&self.get("work_files.original_name", name)?),
                    path: inside(&self.dir, &self.get("work_files.rel_path", rel)?, &[ORIGINALS])?.to_string_lossy().into_owned(),
                })
            })
            .collect()
    }

    pub fn work_list(&self, assignment_id: i64) -> Result<Vec<WorkFile>> {
        self.work_query("SELECT id, assignment_id, student_id, original_name, rel_path FROM work_files WHERE assignment_id = ?1 ORDER BY student_id, id", params![assignment_id])
    }

    pub fn work_get(&self, id: i64) -> Result<WorkFile> {
        self.work_query("SELECT id, assignment_id, student_id, original_name, rel_path FROM work_files WHERE id = ?1", params![id])?
            .pop()
            .ok_or_else(|| "That file is no longer in the course.".to_string())
    }

    /// The contents of a student's file, unsealed if the course is locked.
    pub fn work_bytes(&self, w: &WorkFile) -> Result<Vec<u8>> {
        let bytes = std::fs::read(&w.path).map_err(|e| format!("The copy of {} could not be read: {e}", w.original_name))?;
        match &self.cipher {
            Some(c) => c.open_file(&bytes),
            None if bytes.starts_with(crypto::FILE_MAGIC) => Err(crypto::NEEDS_PASSPHRASE.into()),
            None => Ok(bytes),
        }
    }

    /// The comments and edits on a work file, in reading order.
    pub fn mark_list(&self, work_file_id: i64) -> Result<Vec<Mark>> {
        let mut st = self
            .conn
            .prepare("SELECT id, work_file_id, paragraph, start, end, quote, note, replacement, comment_id FROM marks WHERE work_file_id = ?1 ORDER BY paragraph, start, end, id")
            .map_err(err)?;
        let raw: Vec<(i64, i64, i64, i64, i64, String, String, Option<String>, Option<i64>)> = st
            .query_map(params![work_file_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)))
            .map_err(err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(err)?;
        raw.into_iter()
            .map(|(id, work_file_id, paragraph, start, end, quote, note, replacement, comment_id)| {
                Ok(Mark {
                    id: Some(id),
                    work_file_id,
                    paragraph: paragraph as usize,
                    start: start as usize,
                    end: end as usize,
                    quote: self.get("marks.quote", quote)?,
                    note: self.get("marks.note", note)?,
                    replacement: match replacement {
                        Some(r) => Some(self.get("marks.replacement", r)?),
                        None => None,
                    },
                    comment_id,
                })
            })
            .collect()
    }

    /// Adds or updates a comment or edit on the paper. A mark must say or change something. Edits may not overlap one another: two
    /// tracked changes over the same words cannot both be written.
    pub fn mark_save(&self, m: &Mark) -> Result<Mark> {
        if m.start > m.end {
            return Err("That selection runs backwards.".into());
        }
        let is_edit = m.replacement.is_some();
        if m.note.trim().is_empty() && !is_edit {
            return Err("Type a comment first.".into());
        }
        if is_edit && m.start == m.end && m.replacement.as_deref() == Some("") {
            return Err("Type the text to insert.".into());
        }
        if is_edit && m.replacement.as_deref() == Some(m.quote.as_str()) {
            return Err("The new text is the same as the old.".into());
        }
        if is_edit {
            for o in self.mark_list(m.work_file_id)? {
                if o.id == m.id || o.replacement.is_none() || o.paragraph != m.paragraph {
                    continue;
                }
                let clash = if m.end > m.start && o.end > o.start {
                    o.start < m.end && m.start < o.end
                } else if m.end > m.start {
                    m.start < o.start && o.start < m.end
                } else if o.end > o.start {
                    o.start < m.start && m.start < o.end
                } else {
                    o.start == m.start
                };
                if clash {
                    return Err("This overlaps an edit already made. Change that edit instead.".into());
                }
            }
        }
        let rep = match &m.replacement {
            Some(r) => Some(self.put("marks.replacement", r)?),
            None => None,
        };
        let (q, n) = (self.put("marks.quote", &m.quote)?, self.put("marks.note", &m.note)?);
        let id = match m.id {
            Some(id) => {
                let changed = self
                    .conn
                    .execute(
                        "UPDATE marks SET paragraph = ?1, start = ?2, end = ?3, quote = ?4, note = ?5, replacement = ?6, comment_id = ?7, updated = datetime('now') WHERE id = ?8 AND work_file_id = ?9",
                        params![m.paragraph as i64, m.start as i64, m.end as i64, q, n, rep, m.comment_id, id, m.work_file_id],
                    )
                    .map_err(err)?;
                if changed == 0 {
                    return Err("That comment is no longer on the paper.".into());
                }
                id
            }
            None => {
                self.conn
                    .execute(
                        "INSERT INTO marks(work_file_id, paragraph, start, end, quote, note, replacement, comment_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![m.work_file_id, m.paragraph as i64, m.start as i64, m.end as i64, q, n, rep, m.comment_id],
                    )
                    .map_err(err)?;
                self.conn.last_insert_rowid()
            }
        };
        if m.id.is_none() {
            if let Some(cid) = m.comment_id {
                self.conn.execute("UPDATE comments SET uses = uses + 1 WHERE id = ?1", params![cid]).map_err(err)?;
            }
        }
        Ok(Mark { id: Some(id), ..m.clone() })
    }

    /// Adds any built-in check the course does not have yet, tied to the course's copy of its Grammar comment.
    pub fn checks_seed(&self) -> Result<()> {
        for b in crate::grammar::BUILTIN {
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO checks(kind, words, comment_id, builtin) VALUES (?1, ?2, (SELECT id FROM comments WHERE catalog_id = ?3), ?4)",
                    params![b.1, b.2, b.3, b.0],
                )
                .map_err(err)?;
        }
        Ok(())
    }

    /// The grammar check's checks, the built-in ones first.
    pub fn check_list(&self) -> Result<Vec<crate::grammar::Check>> {
        let mut q = self.conn.prepare("SELECT id, kind, words, comment_id, builtin, enabled FROM checks ORDER BY builtin IS NULL, id").map_err(err)?;
        let rows = q
            .query_map([], |r| {
                Ok(crate::grammar::Check { id: r.get(0)?, kind: r.get(1)?, words: r.get(2)?, comment_id: r.get(3)?, builtin: r.get(4)?, enabled: r.get::<_, i64>(5)? != 0 })
            })
            .map_err(err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(err)
    }

    pub fn check_save(&self, c: &crate::grammar::Check) -> Result<crate::grammar::Check> {
        if crate::grammar::kind_label(&c.kind).is_empty() {
            return Err("Choose what the check looks for.".into());
        }
        if crate::grammar::phrases(&c.words).is_empty() {
            return Err("Type the words to look for. Separate several with semicolons.".into());
        }
        if let Some(cid) = c.comment_id {
            let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM comments WHERE id = ?1", params![cid], |r| r.get(0)).map_err(err)?;
            if n == 0 {
                return Err("That comment is no longer in the library.".into());
            }
        }
        let words = c.words.trim();
        let id = match c.id {
            Some(id) => {
                let n = self
                    .conn
                    .execute("UPDATE checks SET kind = ?1, words = ?2, comment_id = ?3, enabled = ?4 WHERE id = ?5", params![c.kind, words, c.comment_id, c.enabled, id])
                    .map_err(err)?;
                if n == 0 {
                    return Err("That check is no longer in the course.".into());
                }
                id
            }
            None => {
                self.conn.execute("INSERT INTO checks(kind, words, comment_id, enabled) VALUES (?1, ?2, ?3, ?4)", params![c.kind, words, c.comment_id, c.enabled]).map_err(err)?;
                self.conn.last_insert_rowid()
            }
        };
        self.check_list()?.into_iter().find(|x| x.id == Some(id)).ok_or_else(|| "The check was not saved.".into())
    }

    pub fn check_delete(&self, id: i64) -> Result<()> {
        let builtin: Option<String> = self.conn.query_row("SELECT builtin FROM checks WHERE id = ?1", params![id], |r| r.get(0)).optional().map_err(err)?.flatten();
        if builtin.is_some() {
            return Err("A check that comes with Grade can be switched off, not deleted.".into());
        }
        self.conn.execute("DELETE FROM checks WHERE id = ?1", params![id]).map_err(err)?;
        Ok(())
    }

    /// Adds any of the nine writing patterns the course does not have yet, switched on.
    pub fn patterns_seed(&self) -> Result<()> {
        for p in crate::patterns::PATTERNS {
            self.conn.execute("INSERT OR IGNORE INTO patterns(builtin) VALUES (?1)", params![p.0]).map_err(err)?;
        }
        Ok(())
    }

    /// The writing patterns: the nine first, in their order, with their label and advice filled in, then the course's own.
    pub fn pattern_list(&self) -> Result<Vec<crate::patterns::Pattern>> {
        let mut q = self.conn.prepare("SELECT id, builtin, words, advice, enabled FROM patterns").map_err(err)?;
        let rows = q
            .query_map([], |r| {
                Ok(crate::patterns::Pattern { id: r.get(0)?, builtin: r.get(1)?, words: r.get(2)?, advice: r.get(3)?, enabled: r.get::<_, i64>(4)? != 0 })
            })
            .map_err(err)?;
        let mut all = rows.collect::<std::result::Result<Vec<_>, _>>().map_err(err)?;
        let place = |p: &crate::patterns::Pattern| {
            p.builtin.as_deref().and_then(|b| crate::patterns::PATTERNS.iter().position(|x| x.0 == b)).unwrap_or(usize::MAX)
        };
        all.retain(|p| p.builtin.is_none() || place(p) != usize::MAX);
        all.sort_by_key(|p| (place(p), p.id));
        for p in all.iter_mut() {
            if let Some(b) = crate::patterns::PATTERNS.iter().find(|x| Some(x.0) == p.builtin.as_deref()) {
                p.words = b.1.into();
                p.advice = b.2.into();
            }
        }
        Ok(all)
    }

    /// Saves a pattern. One of the nine can only be switched on or off.
    pub fn pattern_save(&self, p: &crate::patterns::Pattern) -> Result<crate::patterns::Pattern> {
        let builtin: Option<String> = match p.id {
            Some(id) => self
                .conn
                .query_row("SELECT builtin FROM patterns WHERE id = ?1", params![id], |r| r.get(0))
                .optional()
                .map_err(err)?
                .ok_or("That pattern is no longer in the course.")?,
            None => None,
        };
        let id = if let (Some(id), Some(_)) = (p.id, &builtin) {
            self.conn.execute("UPDATE patterns SET enabled = ?1 WHERE id = ?2", params![p.enabled, id]).map_err(err)?;
            id
        } else {
            if crate::patterns::own_phrases(&p.words).is_empty() {
                return Err("Type the words to look for. Separate several with semicolons.".into());
            }
            if p.advice.trim().is_empty() {
                return Err("Type the advice for the student. Grade puts it after its opening sentences.".into());
            }
            let (words, advice) = (p.words.trim(), p.advice.trim());
            match p.id {
                Some(id) => {
                    self.conn.execute("UPDATE patterns SET words = ?1, advice = ?2, enabled = ?3 WHERE id = ?4", params![words, advice, p.enabled, id]).map_err(err)?;
                    id
                }
                None => {
                    self.conn.execute("INSERT INTO patterns(words, advice, enabled) VALUES (?1, ?2, ?3)", params![words, advice, p.enabled]).map_err(err)?;
                    self.conn.last_insert_rowid()
                }
            }
        };
        self.pattern_list()?.into_iter().find(|x| x.id == Some(id)).ok_or_else(|| "The pattern was not saved.".into())
    }

    pub fn pattern_delete(&self, id: i64) -> Result<()> {
        let builtin: Option<String> = self.conn.query_row("SELECT builtin FROM patterns WHERE id = ?1", params![id], |r| r.get(0)).optional().map_err(err)?.flatten();
        if builtin.is_some() {
            return Err("A pattern that comes with Grade can be switched off, not deleted.".into());
        }
        self.conn.execute("DELETE FROM patterns WHERE id = ?1", params![id]).map_err(err)?;
        Ok(())
    }

    /// Remembers (or, with `on` false, forgets) that a grammar suggestion was dismissed.
    pub fn dismiss(&self, work: i64, rule: &str, paragraph: usize, start: usize, end: usize, on: bool) -> Result<()> {
        let sql = if on {
            "INSERT OR IGNORE INTO dismissed(work_file_id, rule, paragraph, start, end) VALUES (?1, ?2, ?3, ?4, ?5)"
        } else {
            "DELETE FROM dismissed WHERE work_file_id = ?1 AND rule = ?2 AND paragraph = ?3 AND start = ?4 AND end = ?5"
        };
        self.conn.execute(sql, params![work, rule, paragraph as i64, start as i64, end as i64]).map_err(err)?;
        Ok(())
    }

    /// The grammar suggestions still to decide on: not dismissed, and not already marked on the paper.
    pub fn undecided(&self, work: i64, found: Vec<crate::grammar::Suggested>) -> Result<Vec<crate::grammar::Suggested>> {
        let mut q = self.conn.prepare("SELECT rule, paragraph, start, end FROM dismissed WHERE work_file_id = ?1").map_err(err)?;
        let gone = q
            .query_map(params![work], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize, r.get::<_, i64>(2)? as usize, r.get::<_, i64>(3)? as usize)))
            .map_err(err)?
            .collect::<std::result::Result<std::collections::HashSet<_>, _>>()
            .map_err(err)?;
        let marks = self.mark_list(work)?;
        Ok(found
            .into_iter()
            .filter(|s| !gone.contains(&(s.rule.clone(), s.paragraph, s.start, s.end)))
            .filter(|s| {
                !marks.iter().filter(|m| m.paragraph == s.paragraph).any(|m| {
                    let same = m.start == s.start && m.end == s.end;
                    let touches = m.start < s.end && s.start < m.end;
                    let fixed = s.fix.as_ref().is_some_and(|f| m.replacement.is_some() && m.start == f.start && m.end == f.end);
                    // A comment on a whole sentence or paragraph does not settle a slip inside it; an edit to the words does.
                    same || fixed || (touches && m.replacement.is_some() && s.rule != crate::grammar::LONG_SENTENCE)
                })
            })
            .collect())
    }

    pub fn mark_delete(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM marks WHERE id = ?1", params![id]).map_err(err)?;
        Ok(())
    }

    /// Saves several marks, all or none.
    pub fn marks_save_all(&self, marks: &[Mark]) -> Result<Vec<Mark>> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let out = marks.iter().map(|m| self.mark_save(m)).collect::<Result<Vec<_>>>()?;
        for m in &out {
            self.conn.execute("UPDATE marks SET unread = 1 WHERE id = ?1", params![m.id]).map_err(err)?;
        }
        tx.commit().map_err(err)?;
        Ok(out)
    }

    /// How many comments were put on a paper with the whole class's and not seen since.
    pub fn marks_unread(&self, work_file_id: i64) -> Result<usize> {
        self.conn.query_row("SELECT COUNT(*) FROM marks WHERE work_file_id = ?1 AND unread = 1", params![work_file_id], |r| r.get::<_, i64>(0)).map(|n| n as usize).map_err(err)
    }

    /// The paper was opened, with its comments on it.
    pub fn marks_seen(&self, work_file_id: i64) -> Result<()> {
        self.conn.execute("UPDATE marks SET unread = 0 WHERE work_file_id = ?1 AND unread = 1", params![work_file_id]).map(|_| ()).map_err(err)
    }

    /// Deletes those of `marks` that are still exactly as given. Compared whole, since the number of a deleted mark can be used again.
    pub fn marks_take_back(&self, marks: &[Mark]) -> Result<usize> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let mut now = std::collections::HashMap::new();
        let mut n = 0;
        for m in marks {
            if !now.contains_key(&m.work_file_id) {
                now.insert(m.work_file_id, self.mark_list(m.work_file_id)?);
            }
            let same = |o: &Mark| (o.id, o.paragraph, o.start, o.end, &o.quote, &o.note, &o.replacement) == (m.id, m.paragraph, m.start, m.end, &m.quote, &m.note, &m.replacement);
            if let (Some(id), true) = (m.id, now[&m.work_file_id].iter().any(same)) {
                self.mark_delete(id)?;
                n += 1;
            }
        }
        tx.commit().map_err(err)?;
        Ok(n)
    }

    /// The words the instructor chose to cover on a paper while names are hidden, oldest first.
    pub fn hidden_words(&self, work_file_id: i64) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT words FROM hidden_words WHERE work_file_id = ?1 ORDER BY id").map_err(err)?;
        let raw: Vec<String> = st.query_map(params![work_file_id], |r| r.get(0)).map_err(err)?.collect::<std::result::Result<_, _>>().map_err(err)?;
        raw.into_iter().map(|w| self.get("hidden_words.words", w)).collect()
    }

    pub fn hidden_words_add(&self, work_file_id: i64, words: &str) -> Result<Vec<String>> {
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        if !words.chars().any(char::is_alphanumeric) {
            return Err("Select or type the words to hide first.".into());
        }
        if words.chars().count() > 200 {
            return Err("That is too long to hide. Select just the name.".into());
        }
        self.conn
            .execute("INSERT INTO hidden_words(work_file_id, words) VALUES (?1, ?2)", params![work_file_id, self.put("hidden_words.words", &words)?])
            .map_err(err)?;
        self.hidden_words(work_file_id)
    }

    /// Takes back the words hidden last.
    pub fn hidden_words_undo(&self, work_file_id: i64) -> Result<Vec<String>> {
        self.conn.execute("DELETE FROM hidden_words WHERE id = (SELECT MAX(id) FROM hidden_words WHERE work_file_id = ?1)", params![work_file_id]).map_err(err)?;
        self.hidden_words(work_file_id)
    }

    pub fn work_remove(&self, id: i64) -> Result<()> {
        let w = self.work_get(id)?;
        self.conn.execute("DELETE FROM work_files WHERE id = ?1", params![id]).map_err(err)?;
        let _ = std::fs::remove_file(&w.path);
        Ok(())
    }

    /// Gives a paper to another student of the same assignment (it was matched to the wrong one). The copy moves to that student's
    /// folder; scores and comments already entered stay with the student they were given to.
    pub fn work_move(&self, id: i64, student_id: i64) -> Result<WorkFile> {
        let w = self.work_get(id)?;
        if w.student_id == student_id {
            return Ok(w);
        }
        self.conn.query_row("SELECT id FROM students WHERE id = ?1", params![student_id], |r| r.get::<_, i64>(0)).map_err(|_| "That student is no longer in the course.".to_string())?;
        let from = PathBuf::from(&w.path);
        let folder = self.dir.join(ORIGINALS).join(w.assignment_id.to_string()).join(student_id.to_string());
        std::fs::create_dir_all(&folder).map_err(err)?;
        let file = from.file_name().ok_or("That file is no longer in the course.")?.to_string_lossy().into_owned();
        let target = free_name(&folder, &file);
        std::fs::rename(&from, &target).map_err(|e| format!("The copy of {} could not be moved: {e}", w.original_name))?;
        let rel = target.strip_prefix(&self.dir).map_err(err)?.to_string_lossy().replace('\\', "/");
        if let Err(e) = self.conn.execute(
            "UPDATE work_files SET student_id = ?1, rel_path = ?2 WHERE id = ?3",
            params![student_id, self.put("work_files.rel_path", &rel)?, id],
        ) {
            let _ = std::fs::rename(&target, &from);
            return Err(err(e));
        }
        self.work_get(id)
    }

    fn work_paths_for_student(&self, student_id: i64) -> Result<Vec<PathBuf>> {
        Ok(self
            .work_query("SELECT id, assignment_id, student_id, original_name, rel_path FROM work_files WHERE student_id = ?1", params![student_id])?
            .into_iter()
            .map(|w| PathBuf::from(w.path))
            .collect())
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Grading

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreRow {
    pub criterion_id: i64,
    pub subrow_id: i64,
    pub level_id: Option<i64>,
    pub score: Option<Milli>,
    pub comment: String,
    /// The liberal read (dual scoring). An empty liberal read counts as the strict one.
    #[serde(default)]
    pub liberal_level_id: Option<i64>,
    #[serde(default)]
    pub liberal_score: Option<Milli>,
}

impl ScoreRow {
    /// The liberal read, or the strict read where no liberal one is entered.
    pub fn liberal(&self) -> (Option<i64>, Option<Milli>) {
        if self.liberal_score.is_some() {
            (self.liberal_level_id, self.liberal_score)
        } else {
            (self.level_id, self.score)
        }
    }
}

/// Both reads of a dual-scored sheet and the choice of which goes to the gradebook.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DualTotals {
    pub strict: Total,
    pub liberal: Total,
    /// "strict", "liberal" or "final".
    pub use_read: String,
    /// True when the student's sheet follows the assignment's default choice.
    pub use_default: bool,
    /// The hand-entered final score, in the same units as a total's value.
    pub final_score: Option<Milli>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GradeSheet {
    pub assignment_id: i64,
    pub student_id: i64,
    pub rows: Vec<ScoreRow>,
    pub additional: String,
    /// The total that goes to the gradebook (for a dual-scored assignment, the chosen read or the final score).
    pub total: Option<Total>,
    #[serde(default)]
    pub dual: Option<DualTotals>,
}

impl GradeSheet {
    /// The sheet as it goes into exports: for a dual-scored sheet using the liberal read, each row carries the liberal level and score.
    pub fn recorded(&self) -> GradeSheet {
        let mut out = self.clone();
        if let Some(d) = &self.dual {
            if d.use_read == "liberal" {
                for r in &mut out.rows {
                    let (l, s) = r.liberal();
                    r.level_id = l;
                    r.score = s;
                }
            }
        }
        out
    }

    /// Whether anything is scored, counting a hand-entered final score.
    pub fn any_scored(&self) -> bool {
        self.rows.iter().any(|r| r.score.is_some() || r.liberal_score.is_some())
            || self.dual.as_ref().is_some_and(|d| d.use_read == "final" && d.final_score.is_some())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewRow {
    pub student_id: i64,
    pub name: String,
    pub files: i64,
    pub scored_rows: i64,
    pub total: Option<Total>,
}

impl Project {
    fn score_rows(&self, assignment_id: i64, student_id: i64) -> Result<Vec<ScoreRow>> {
        let mut st = self
            .conn
            .prepare("SELECT criterion_id, subrow_id, level_id, score_milli, comment, liberal_level_id, liberal_milli FROM scores WHERE assignment_id = ?1 AND student_id = ?2")
            .map_err(err)?;
        let rows: Vec<ScoreRow> = st
            .query_map(params![assignment_id, student_id], |r| {
                Ok(ScoreRow {
                    criterion_id: r.get(0)?,
                    subrow_id: r.get(1)?,
                    level_id: r.get(2)?,
                    score: r.get(3)?,
                    comment: r.get(4)?,
                    liberal_level_id: r.get(5)?,
                    liberal_score: r.get(6)?,
                })
            })
            .map_err(err)?
            .collect::<std::result::Result<_, _>>()
            .map_err(err)?;
        rows.into_iter().map(|r| Ok(ScoreRow { comment: self.get("scores.comment", r.comment.clone())?, ..r })).collect()
    }

    /// The total for one student, from the rubric the assignment uses.
    pub fn total_for(&self, assignment: &Assignment, rubric: &Rubric, rows: &[ScoreRow]) -> Total {
        let find = |c: i64, s: i64| rows.iter().find(|r| r.criterion_id == c && r.subrow_id == s).and_then(|r| r.score);
        let inputs: Vec<CriterionInput> = rubric
            .criteria
            .iter()
            .map(|c| {
                let cid = c.id.unwrap_or_default();
                CriterionInput {
                    max: c.max,
                    weight: c.weight,
                    score: find(cid, 0),
                    subrows: c.subrows.iter().map(|s| RowInput { max: s.max, score: find(cid, s.id.unwrap_or_default()) }).collect(),
                }
            })
            .collect();
        score::total(&inputs, rubric.weighted, Rounding::parse(&assignment.rounding))
    }

    /// The gradebook total and, for a dual-scored assignment, both reads.
    fn totals(&self, a: &Assignment, rubric: &Rubric, rows: &[ScoreRow], note: &Note) -> (Total, Option<DualTotals>) {
        let strict_total = self.total_for(a, rubric, rows);
        if !a.dual {
            return (strict_total, None);
        }
        let lib_rows: Vec<ScoreRow> = rows
            .iter()
            .map(|r| {
                let (l, s) = r.liberal();
                ScoreRow { level_id: l, score: s, ..r.clone() }
            })
            .collect();
        let liberal_total = self.total_for(a, rubric, &lib_rows);
        let use_read = read_name(note.use_read.as_deref().unwrap_or(&a.dual_use), true).to_string();
        let chosen = match use_read.as_str() {
            "liberal" => liberal_total.clone(),
            "final" => match note.final_override {
                Some(v) => Total { value: v, complete: true, ..strict_total.clone() },
                None => Total { complete: false, ..strict_total.clone() },
            },
            _ => strict_total.clone(),
        };
        let dual = DualTotals { strict: strict_total, liberal: liberal_total, use_read, use_default: note.use_read.is_none(), final_score: note.final_override };
        (chosen, Some(dual))
    }

    fn note(&self, assignment_id: i64, student_id: i64) -> Result<Note> {
        let n: Note = self
            .conn
            .query_row(
                "SELECT additional, final_override, use_read FROM student_notes WHERE assignment_id = ?1 AND student_id = ?2",
                params![assignment_id, student_id],
                |r| Ok(Note { additional: r.get(0)?, final_override: r.get(1)?, use_read: r.get(2)? }),
            )
            .optional()
            .map_err(err)?
            .unwrap_or_default();
        Ok(Note { additional: self.get("student_notes.additional", n.additional)?, ..n })
    }

    pub fn grade_get(&self, assignment_id: i64, student_id: i64) -> Result<GradeSheet> {
        let a = self.assignment_get(assignment_id)?;
        let rows = self.score_rows(assignment_id, student_id)?;
        let note = self.note(assignment_id, student_id)?;
        let (total, dual) = match a.rubric_id {
            Some(rid) => {
                let (t, d) = self.totals(&a, &self.rubric_get(rid)?, &rows, &note);
                (Some(t), d)
            }
            None => (None, None),
        };
        Ok(GradeSheet { assignment_id, student_id, rows, additional: note.additional, total, dual })
    }

    /// Sets the liberal read of one row (dual scoring). The liberal read never changes the row's comment.
    pub fn grade_set_liberal(
        &self,
        assignment_id: i64,
        student_id: i64,
        criterion_id: i64,
        subrow_id: i64,
        level_id: Option<i64>,
        score: Option<Milli>,
    ) -> Result<GradeSheet> {
        let score = match (level_id, score) {
            (Some(l), None) => Some(self.conn.query_row("SELECT score_milli FROM levels WHERE id = ?1", params![l], |r| r.get(0)).map_err(err)?),
            (_, s) => s,
        };
        self.conn
            .execute(
                "INSERT INTO scores(assignment_id, student_id, criterion_id, subrow_id, liberal_level_id, liberal_milli, updated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'))
                 ON CONFLICT(assignment_id, student_id, criterion_id, subrow_id) DO UPDATE SET
                   liberal_level_id = excluded.liberal_level_id, liberal_milli = excluded.liberal_milli, updated = excluded.updated",
                params![assignment_id, student_id, criterion_id, subrow_id, level_id, score],
            )
            .map_err(err)?;
        self.grade_get(assignment_id, student_id)
    }

    /// Chooses which read goes to the gradebook for one student: "strict", "liberal", "final" (the hand-entered `final_score`), or None to
    /// follow the assignment's default.
    pub fn grade_set_read(&self, assignment_id: i64, student_id: i64, use_read: Option<&str>, final_score: Option<Milli>) -> Result<GradeSheet> {
        let use_read = use_read.map(|u| read_name(u, true));
        self.conn
            .execute(
                "INSERT INTO student_notes(assignment_id, student_id, use_read, final_override, updated) VALUES (?1, ?2, ?3, ?4, datetime('now'))
                 ON CONFLICT(assignment_id, student_id) DO UPDATE SET use_read = excluded.use_read, final_override = excluded.final_override,
                   updated = excluded.updated",
                params![assignment_id, student_id, use_read, final_score],
            )
            .map_err(err)?;
        self.grade_get(assignment_id, student_id)
    }

    /// A short feedback paragraph from the levels chosen in the read that goes to the gradebook: what worked (rows at 80 percent of their
    /// maximum or more) and what was lacking (the rest, with the level's description). Unscored rows are left out. The instructor edits it.
    pub fn feedback_paragraph(&self, assignment_id: i64, student_id: i64) -> Result<String> {
        let a = self.assignment_get(assignment_id)?;
        let rubric = self.rubric_get(a.rubric_id.ok_or("This assignment has no rubric yet.")?)?;
        let sheet = self.grade_get(assignment_id, student_id)?.recorded();
        let mut worked = Vec::new();
        let mut lacked = Vec::new();
        for c in &rubric.criteria {
            let cid = c.id.unwrap_or_default();
            let mut rows: Vec<(String, Milli, i64, &[Level])> = Vec::new();
            if c.subrows.is_empty() {
                rows.push((c.title.clone(), c.max, 0, &c.levels));
            } else {
                for s in &c.subrows {
                    rows.push((format!("{} ({})", c.title, s.title), s.max, s.id.unwrap_or_default(), &s.levels));
                }
            }
            for (title, max, sid, levels) in rows {
                let Some(r) = sheet.rows.iter().find(|r| r.criterion_id == cid && r.subrow_id == sid) else { continue };
                let Some(score) = r.score else { continue };
                let level = r.level_id.and_then(|l| levels.iter().find(|x| x.id == Some(l)));
                if max > 0 && score as i128 * 5 >= max as i128 * 4 {
                    worked.push(title);
                } else {
                    lacked.push(lacking_item(&title, level.map_or("", |l| l.description.as_str())));
                }
            }
        }
        let mut out = Vec::new();
        if !worked.is_empty() {
            out.push(feedback_line("What worked", &worked));
        }
        if !lacked.is_empty() {
            out.push(feedback_line("What was lacking", &lacked));
        }
        Ok(out.join("\n"))
    }

    /// Sets the level and score of one row. When a level is picked and the row's comment is empty or still holds the text filled in for the
    /// previous level, the most-used library comment tied to the new level fills it, verbatim. An assignment's comments never fill a box
    /// by themselves: the instructor chooses each one.
    pub fn grade_set_score(
        &self,
        assignment_id: i64,
        student_id: i64,
        criterion_id: i64,
        subrow_id: i64,
        level_id: Option<i64>,
        score: Option<Milli>,
    ) -> Result<GradeSheet> {
        let score = match (level_id, score) {
            (Some(l), None) => Some(self.conn.query_row("SELECT score_milli FROM levels WHERE id = ?1", params![l], |r| r.get(0)).map_err(err)?),
            (_, s) => s,
        };
        let existing: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT comment, auto_text FROM scores WHERE assignment_id=?1 AND student_id=?2 AND criterion_id=?3 AND subrow_id=?4",
                params![assignment_id, student_id, criterion_id, subrow_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(err)?;
        let (mut comment, mut auto) = existing.unwrap_or_default();
        comment = self.get("scores.comment", comment)?;
        auto = self.get("scores.auto_text", auto)?;
        if let Some(l) = level_id {
            let fill: Option<(i64, String)> = self
                .conn
                .query_row("SELECT id, text FROM comments WHERE level_id = ?1 AND assignment_id IS NULL ORDER BY uses DESC, id LIMIT 1", params![l], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()
                .map_err(err)?;
            if comment.is_empty() || comment == auto {
                match fill {
                    Some((cid, text)) => {
                        comment = text.clone();
                        auto = text;
                        self.conn.execute("UPDATE comments SET uses = uses + 1 WHERE id = ?1", params![cid]).map_err(err)?;
                    }
                    None => {
                        if comment == auto {
                            comment.clear();
                        }
                        auto.clear();
                    }
                }
            }
        }
        self.conn
            .execute(
                "INSERT INTO scores(assignment_id, student_id, criterion_id, subrow_id, level_id, score_milli, comment, auto_text, updated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, datetime('now'))
                 ON CONFLICT(assignment_id, student_id, criterion_id, subrow_id) DO UPDATE SET
                   level_id = excluded.level_id, score_milli = excluded.score_milli, comment = excluded.comment, auto_text = excluded.auto_text,
                   updated = excluded.updated",
                params![assignment_id, student_id, criterion_id, subrow_id, level_id, score, self.put("scores.comment", &comment)?, self.put("scores.auto_text", &auto)?],
            )
            .map_err(err)?;
        self.grade_get(assignment_id, student_id)
    }

    /// Students who already have a score in one rubric row of an assignment.
    pub fn scored_in_row(&self, assignment_id: i64, criterion_id: i64, subrow_id: i64) -> Result<Vec<i64>> {
        let mut st = self
            .conn
            .prepare("SELECT student_id FROM scores WHERE assignment_id = ?1 AND criterion_id = ?2 AND subrow_id = ?3 AND score_milli IS NOT NULL ORDER BY student_id")
            .map_err(err)?;
        let ids = st.query_map(params![assignment_id, criterion_id, subrow_id], |r| r.get(0)).map_err(err)?.collect::<std::result::Result<_, _>>().map_err(err)?;
        Ok(ids)
    }

    /// Sets one rubric row's score for many students at once, with no level chosen, in one transaction: all are saved or none. With dual
    /// scoring the same score is set as the liberal read too, since an answer key has only one reading.
    pub fn grade_set_row_scores(&mut self, assignment_id: i64, criterion_id: i64, subrow_id: i64, scores: &[(i64, Milli)]) -> Result<()> {
        let dual = self.assignment_get(assignment_id)?.dual;
        let tx = self.conn.transaction().map_err(err)?;
        for &(student_id, score) in scores {
            tx.execute(
                "INSERT INTO scores(assignment_id, student_id, criterion_id, subrow_id, level_id, score_milli, updated) VALUES (?1, ?2, ?3, ?4, NULL, ?5, datetime('now'))
                 ON CONFLICT(assignment_id, student_id, criterion_id, subrow_id) DO UPDATE SET level_id = NULL, score_milli = excluded.score_milli, updated = excluded.updated",
                params![assignment_id, student_id, criterion_id, subrow_id, score],
            )
            .map_err(err)?;
            if dual {
                tx.execute(
                    "UPDATE scores SET liberal_level_id = NULL, liberal_milli = ?5 WHERE assignment_id = ?1 AND student_id = ?2 AND criterion_id = ?3 AND subrow_id = ?4",
                    params![assignment_id, student_id, criterion_id, subrow_id, score],
                )
                .map_err(err)?;
            }
        }
        tx.commit().map_err(err)
    }

    pub fn grade_set_comment(&self, assignment_id: i64, student_id: i64, criterion_id: i64, subrow_id: i64, text: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO scores(assignment_id, student_id, criterion_id, subrow_id, comment, updated) VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))
                 ON CONFLICT(assignment_id, student_id, criterion_id, subrow_id) DO UPDATE SET comment = excluded.comment, updated = excluded.updated",
                params![assignment_id, student_id, criterion_id, subrow_id, self.put("scores.comment", text)?],
            )
            .map_err(err)?;
        Ok(())
    }

    pub fn grade_set_additional(&self, assignment_id: i64, student_id: i64, text: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO student_notes(assignment_id, student_id, additional, updated) VALUES (?1, ?2, ?3, datetime('now'))
                 ON CONFLICT(assignment_id, student_id) DO UPDATE SET additional = excluded.additional, updated = excluded.updated",
                params![assignment_id, student_id, self.put("student_notes.additional", text)?],
            )
            .map_err(err)?;
        Ok(())
    }

    pub fn overview(&self, assignment_id: i64) -> Result<Vec<OverviewRow>> {
        let a = self.assignment_get(assignment_id)?;
        let rubric = match a.rubric_id {
            Some(r) => Some(self.rubric_get(r)?),
            None => None,
        };
        let files = self.work_list(assignment_id)?;
        let mut out = Vec::new();
        for s in self.student_list()? {
            let sid = s.id.unwrap_or_default();
            let rows = self.score_rows(assignment_id, sid)?;
            let note = self.note(assignment_id, sid)?;
            out.push(OverviewRow {
                student_id: sid,
                name: s.name.clone(),
                files: files.iter().filter(|f| f.student_id == sid).count() as i64,
                scored_rows: rows.iter().filter(|r| r.score.is_some()).count() as i64,
                total: rubric.as_ref().map(|r| self.totals(&a, r, &rows, &note).0),
            });
        }
        Ok(out)
    }
}

#[derive(Default)]
struct Note {
    additional: String,
    final_override: Option<Milli>,
    use_read: Option<String>,
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Blind grading and Purge

/// A hard-to-guess number from the system's own randomness source (the standard library's hasher keys), for blind codes.
fn random_u32() -> u32 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h = RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    (h.finish() >> 16) as u32
}

impl Project {
    /// The code each student is shown as in a blind-graded assignment, made the first time it is asked for. Codes are four random digits,
    /// unique within the assignment, and say nothing about the student or the roster order.
    pub fn blind_codes(&self, assignment_id: i64) -> Result<Vec<(i64, String)>> {
        let students = self.student_list()?;
        for s in &students {
            let sid = s.id.unwrap_or_default();
            let has: Option<String> = self
                .conn
                .query_row("SELECT code FROM blind_codes WHERE assignment_id = ?1 AND student_id = ?2", params![assignment_id, sid], |r| r.get(0))
                .optional()
                .map_err(err)?;
            if has.is_none() {
                for _ in 0..1000 {
                    let code = format!("S-{:04}", random_u32() % 10_000);
                    if self
                        .conn
                        .execute("INSERT OR IGNORE INTO blind_codes(assignment_id, student_id, code) VALUES (?1, ?2, ?3)", params![assignment_id, sid, code])
                        .map_err(err)?
                        == 1
                    {
                        break;
                    }
                }
            }
        }
        let mut st = self.conn.prepare("SELECT student_id, code FROM blind_codes WHERE assignment_id = ?1 ORDER BY code").map_err(err)?;
        let rows = st.query_map(params![assignment_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(err)
    }

    /// Removes every student's data from the course: the roster, all work files, scores, comments written for students, and blind codes.
    /// Rubrics, assignments with their own comments, and the comment library stay. Deleted rows are overwritten in the database file, the file is rebuilt and its
    /// write-ahead log emptied, so no student names remain on disk. Returns the number of students removed.
    pub fn purge(&self) -> Result<usize> {
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM students", [], |r| r.get(0)).map_err(err)?;
        self.conn
            .execute_batch(
                "PRAGMA secure_delete = ON;
                 BEGIN;
                 DELETE FROM scores; DELETE FROM student_notes; DELETE FROM blind_codes; DELETE FROM work_files; DELETE FROM students;
                 COMMIT;",
            )
            .map_err(err)?;
        let originals = self.dir.join(ORIGINALS);
        if originals.exists() {
            std::fs::remove_dir_all(&originals).map_err(err)?;
        }
        std::fs::create_dir_all(&originals).map_err(err)?;
        self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA wal_checkpoint(TRUNCATE);").map_err(err)?;
        self.forget_before_update();
        Ok(n as usize)
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Comment library

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: Option<i64>,
    pub code: String,
    pub title: String,
    pub text: String,
    pub criterion_id: Option<i64>,
    pub level_id: Option<i64>,
    pub tags: String,
    pub uses: i64,
    /// The assignment a comment is kept with; None for the library. Set when the comment is made and never changed.
    #[serde(default)]
    pub assignment_id: Option<i64>,
    /// With `criterion_id`: the part of the criterion an assignment's comment goes with.
    #[serde(default)]
    pub subrow_id: Option<i64>,
    /// For a course's copy of a built-in catalog comment: its catalog ID, such as APA-104. Never part of student feedback.
    #[serde(default)]
    pub catalog_id: Option<String>,
    /// Catalog subject and section (empty for the instructor's own comments). Filled in when read; ignored when saved.
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub section: String,
    /// The course copy differs from the shipped text.
    #[serde(default)]
    pub edited: bool,
    /// The shipped text changed since this course copy was edited: the instructor chooses which to keep.
    #[serde(default)]
    pub update_waiting: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentVersion {
    pub id: i64,
    pub text: String,
    pub saved: String,
}

const COMMENT_COLS: &str = "id, COALESCE(code, ''), title, text, criterion_id, level_id, tags, uses, catalog_id, catalog_text, assignment_id, subrow_id";

fn comment_row(r: &rusqlite::Row) -> rusqlite::Result<Comment> {
    let catalog_id: Option<String> = r.get(8)?;
    let catalog_text: Option<String> = r.get(9)?;
    let text: String = r.get(3)?;
    let shipped = catalog_id.as_deref().and_then(crate::catalog::get);
    Ok(Comment {
        id: Some(r.get(0)?),
        code: r.get(1)?,
        title: r.get(2)?,
        criterion_id: r.get(4)?,
        level_id: r.get(5)?,
        tags: r.get(6)?,
        uses: r.get(7)?,
        assignment_id: r.get(10)?,
        subrow_id: r.get(11)?,
        subject: shipped.map(|e| e.subject.clone()).unwrap_or_default(),
        section: shipped.map(|e| e.section.clone()).unwrap_or_default(),
        edited: shipped.is_some_and(|e| e.text != text),
        update_waiting: shipped.is_some_and(|e| e.text != text && catalog_text.as_deref() != Some(e.text.as_str())),
        catalog_id,
        text,
    })
}

impl Project {
    /// The library: the built-in comments and the instructor's own, without those kept with an assignment.
    pub fn comment_list(&self) -> Result<Vec<Comment>> {
        let mut st = self.conn.prepare(&format!("SELECT {COMMENT_COLS} FROM comments WHERE assignment_id IS NULL ORDER BY uses DESC, title COLLATE NOCASE, id")).map_err(err)?;
        let rows = st.query_map([], comment_row).map_err(err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(err)
    }

    /// The comments kept with an assignment, in the instructor's order.
    pub fn assignment_comments(&self, assignment_id: i64) -> Result<Vec<Comment>> {
        let mut st = self.conn.prepare(&format!("SELECT {COMMENT_COLS} FROM comments WHERE assignment_id = ?1 ORDER BY position, id")).map_err(err)?;
        let rows = st.query_map(params![assignment_id], comment_row).map_err(err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(err)
    }

    /// Moves an assignment's comment one place up or down its list.
    pub fn comment_move(&self, id: i64, up: bool) -> Result<()> {
        let Some(a) = self.comment_get(id)?.assignment_id else { return Err("Only an assignment's comments have an order.".into()) };
        let mut ids: Vec<i64> = self.assignment_comments(a)?.into_iter().filter_map(|c| c.id).collect();
        let at = ids.iter().position(|x| *x == id).ok_or("That comment no longer exists.")?;
        let to = if up { at.checked_sub(1) } else { Some(at + 1).filter(|t| *t < ids.len()) };
        let Some(to) = to else { return Ok(()) };
        ids.swap(at, to);
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        for (pos, id) in ids.iter().enumerate() {
            tx.execute("UPDATE comments SET position = ?1 WHERE id = ?2", params![pos as i64 + 1, id]).map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    pub fn comment_get(&self, id: i64) -> Result<Comment> {
        self.conn.query_row(&format!("SELECT {COMMENT_COLS} FROM comments WHERE id = ?1"), params![id], comment_row).map_err(err)
    }

    /// Saves a comment exactly as written (no trimming or rewording). An edit keeps the earlier text in the version history.
    pub fn comment_save(&self, c: &Comment) -> Result<Comment> {
        if c.text.is_empty() {
            return Err("A comment needs some text.".into());
        }
        let code = c.code.trim().trim_start_matches('/').to_string();
        if code.chars().any(char::is_whitespace) {
            return Err("A shortcut code cannot contain spaces.".into());
        }
        let code: Option<String> = if code.is_empty() { None } else { Some(code) };
        let old = c.id.map(|id| self.comment_get(id)).transpose()?;
        let assignment = old.as_ref().map_or(c.assignment_id, |o| o.assignment_id);
        if let Some(code) = &code {
            let clash: Option<i64> = self
                .conn
                .query_row("SELECT id FROM comments WHERE code = ?1 AND id IS NOT ?2 AND assignment_id IS ?3", params![code, c.id, assignment], |r| r.get(0))
                .optional()
                .map_err(err)?;
            if clash.is_some() {
                return Err(format!("Another comment already uses the code /{code}."));
            }
        }
        let id = match c.id.zip(old) {
            Some((id, old)) => {
                if old.text != c.text {
                    self.conn.execute("INSERT INTO comment_versions(comment_id, text) VALUES (?1, ?2)", params![id, old.text]).map_err(err)?;
                }
                self.conn
                    .execute(
                        "UPDATE comments SET code=?1, title=?2, text=?3, criterion_id=?4, level_id=?5, tags=?6, subrow_id=?7, updated=datetime('now') WHERE id=?8",
                        params![code, c.title, c.text, c.criterion_id, c.level_id, c.tags, c.subrow_id, id],
                    )
                    .map_err(err)?;
                id
            }
            None => {
                self.conn
                    .execute(
                        "INSERT INTO comments(code, title, text, criterion_id, level_id, tags, subrow_id, assignment_id, position)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, (SELECT COALESCE(MAX(position), 0) + 1 FROM comments WHERE assignment_id = ?8))",
                        params![code, c.title, c.text, c.criterion_id, c.level_id, c.tags, c.subrow_id, assignment],
                    )
                    .map_err(err)?;
                self.conn.last_insert_rowid()
            }
        };
        self.comment_get(id)
    }

    pub fn comment_delete(&self, id: i64) -> Result<()> {
        if self.comment_get(id)?.catalog_id.is_some() {
            return Err("Built-in comments stay in the library. To change one for this course, edit it; Restore the built-in text undoes that.".into());
        }
        self.conn.execute("DELETE FROM comments WHERE id = ?1", params![id]).map_err(err)?;
        Ok(())
    }

    /// Counts one use and returns the stored text, byte for byte.
    pub fn comment_use(&self, id: i64) -> Result<String> {
        self.conn.execute("UPDATE comments SET uses = uses + 1 WHERE id = ?1", params![id]).map_err(err)?;
        self.conn.query_row("SELECT text FROM comments WHERE id = ?1", params![id], |r| r.get(0)).map_err(err)
    }

    pub fn comment_history(&self, id: i64) -> Result<Vec<CommentVersion>> {
        let mut st = self.conn.prepare("SELECT id, text, saved FROM comment_versions WHERE comment_id = ?1 ORDER BY id DESC").map_err(err)?;
        let rows = st.query_map(params![id], |r| Ok(CommentVersion { id: r.get(0)?, text: r.get(1)?, saved: r.get(2)? })).map_err(err)?;
        rows.collect::<std::result::Result<_, _>>().map_err(err)
    }

    pub fn comment_restore(&self, id: i64, version_id: i64) -> Result<Comment> {
        let text: String = self
            .conn
            .query_row("SELECT text FROM comment_versions WHERE id = ?1 AND comment_id = ?2", params![version_id, id], |r| r.get(0))
            .map_err(err)?;
        let mut c = self.comment_get(id)?;
        c.text = text;
        self.comment_save(&c)
    }
}

impl Project {
    /// Brings the course's copies of the built-in catalog up to date with the catalog shipped in this app. A comment new to the catalog is
    /// added (or, when the course already has a comment with exactly its text, that comment becomes its copy). A copy the instructor has
    /// not edited takes the new shipped text, keeping the old one in its history. An edited copy is left alone and is shown with the newer
    /// shipped text waiting. Nothing is ever deleted, and no shortcut the instructor already uses is taken: the copy goes without one.
    pub fn catalog_sync(&self) -> Result<()> {
        let print = crate::catalog::fingerprint();
        let done: Option<String> = self.conn.query_row("SELECT value FROM meta WHERE key = 'catalog'", [], |r| r.get(0)).optional().map_err(err)?;
        if done.as_deref() == Some(print.as_str()) {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        for e in crate::catalog::entries() {
            let row: Option<(i64, String, Option<String>)> = tx
                .query_row("SELECT id, text, catalog_text FROM comments WHERE catalog_id = ?1", params![e.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()
                .map_err(err)?;
            match row {
                None => {
                    let same: Option<i64> = tx
                        .query_row("SELECT id FROM comments WHERE catalog_id IS NULL AND assignment_id IS NULL AND text = ?1 ORDER BY id LIMIT 1", params![e.text], |r| r.get(0))
                        .optional()
                        .map_err(err)?;
                    match same {
                        Some(id) => {
                            tx.execute("UPDATE comments SET catalog_id = ?1, catalog_text = ?2 WHERE id = ?3", params![e.id, e.text, id]).map_err(err)?;
                        }
                        None => {
                            let code = e.id.to_lowercase();
                            let taken: bool = tx.query_row("SELECT COUNT(*) FROM comments WHERE code = ?1 AND assignment_id IS NULL", params![code], |r| r.get::<_, i64>(0)).map_err(err)? > 0;
                            tx.execute(
                                "INSERT INTO comments(code, title, text, tags, catalog_id, catalog_text) VALUES (?1, ?2, ?3, '', ?4, ?3)",
                                params![if taken { None } else { Some(code) }, e.issue, e.text, e.id],
                            )
                            .map_err(err)?;
                        }
                    }
                }
                Some((id, text, shipped_before)) if shipped_before.as_deref() != Some(e.text.as_str()) => {
                    if shipped_before.as_deref() == Some(text.as_str()) {
                        tx.execute("INSERT INTO comment_versions(comment_id, text) VALUES (?1, ?2)", params![id, text]).map_err(err)?;
                        tx.execute("UPDATE comments SET text = ?1, catalog_text = ?1, updated = datetime('now') WHERE id = ?2", params![e.text, id]).map_err(err)?;
                    } else if text == e.text {
                        tx.execute("UPDATE comments SET catalog_text = ?1 WHERE id = ?2", params![e.text, id]).map_err(err)?;
                    }
                }
                Some(_) => {}
            }
        }
        tx.execute("INSERT INTO meta(key, value) VALUES ('catalog', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![print]).map_err(err)?;
        tx.commit().map_err(err)
    }

    /// The built-in catalog comment with this ID, as the course holds it.
    pub fn catalog_comment(&self, catalog_id: &str) -> Result<Option<Comment>> {
        self.conn
            .query_row(&format!("SELECT {COMMENT_COLS} FROM comments WHERE catalog_id = ?1 COLLATE NOCASE"), params![catalog_id], comment_row)
            .optional()
            .map_err(err)
    }

    /// Puts the shipped text back into a course copy of a catalog comment (the course text is kept in the history).
    pub fn catalog_restore(&self, id: i64) -> Result<Comment> {
        let mut c = self.comment_get(id)?;
        let e = c.catalog_id.as_deref().and_then(crate::catalog::get).ok_or("This is not a built-in comment.")?;
        c.text = e.text.clone();
        let c = self.comment_save(&c)?;
        self.conn.execute("UPDATE comments SET catalog_text = text WHERE id = ?1", params![id]).map_err(err)?;
        self.comment_get(c.id.unwrap_or(id))
    }

    /// Keeps the course's own text of a catalog comment and stops offering the newer shipped text.
    pub fn catalog_keep(&self, id: i64) -> Result<Comment> {
        let c = self.comment_get(id)?;
        let e = c.catalog_id.as_deref().and_then(crate::catalog::get).ok_or("This is not a built-in comment.")?;
        self.conn.execute("UPDATE comments SET catalog_text = ?1 WHERE id = ?2", params![e.text, id]).map_err(err)?;
        self.comment_get(id)
    }
}

/// An assignment read from a course to be copied: its settings, its rubric and the comments kept with it. Nothing about students.
pub struct AssignmentCopy {
    pub assignment: Assignment,
    pub rubric: Option<Rubric>,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentsCopied {
    pub copied: usize,
    /// Already there, word for word.
    pub skipped: usize,
    /// Copied without their rubric row, because the rubric here has no such row.
    pub untied: usize,
    /// Copied without their shortcut, because a comment here already uses it.
    pub no_code: usize,
}

/// Where a comment tied to `from` goes in `to`: the criterion with the same title (the one at the same place, if titles repeat), then the
/// same part and the same level within it. What has no match is left out.
fn same_row(c: &Comment, from: &Rubric, to: &Rubric) -> (Option<i64>, Option<i64>, Option<i64>) {
    fn find<'a, T>(at: usize, list: &'a [T], same: impl Fn(&T) -> bool) -> Option<&'a T> {
        list.get(at).filter(|x| same(x)).or_else(|| list.iter().find(|x| same(x)))
    }
    let is = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    let Some(ci) = from.criteria.iter().position(|x| x.id.is_some() && x.id == c.criterion_id) else { return (None, None, None) };
    let fc = &from.criteria[ci];
    let Some(tc) = find(ci, &to.criteria, |x| is(&x.title, &fc.title)) else { return (None, None, None) };
    // A level inside a part says which part, even when the comment itself does not.
    let si = fc.subrows.iter().position(|s| (s.id.is_some() && s.id == c.subrow_id) || s.levels.iter().any(|l| l.id.is_some() && l.id == c.level_id));
    let (levels, ts) = match si {
        Some(i) => {
            let fs = &fc.subrows[i];
            let Some(ts) = find(i, &tc.subrows, |x| is(&x.title, &fs.title)) else { return (tc.id, None, None) };
            ((&fs.levels, &ts.levels), ts.id)
        }
        None => ((&fc.levels, &tc.levels), None),
    };
    let level = levels.0.iter().position(|l| l.id.is_some() && l.id == c.level_id).and_then(|i| find(i, levels.1, |x| is(&x.label, &levels.0[i].label))).and_then(|l| l.id);
    (tc.id, ts, level)
}

impl Project {
    /// Reads what a copy of an assignment needs. Works on a course opened with `open_for_rubrics`.
    pub fn assignment_for_copy(&self, id: i64) -> Result<AssignmentCopy> {
        let assignment = self.assignment_get(id)?;
        let rubric = assignment.rubric_id.map(|r| self.rubric_get(r)).transpose()?;
        Ok(AssignmentCopy { rubric, comments: self.assignment_comments(id)?, assignment })
    }

    /// Makes new assignments here from copies: settings, rubric and comments. A rubric several of them share is copied once and stays
    /// shared. The gradebook column is left empty, as it belongs to the other course's gradebook. If anything fails, nothing is left behind.
    pub fn assignments_paste(&mut self, items: &[AssignmentCopy]) -> Result<Vec<Assignment>> {
        let mut rubrics: Vec<(Option<i64>, Rubric)> = Vec::new();
        let mut made: Vec<Assignment> = Vec::new();
        if let Err(e) = self.paste_each(items, &mut rubrics, &mut made) {
            for a in &made {
                let _ = self.assignment_delete(a.id);
            }
            for r in rubrics.iter().filter_map(|r| r.1.id) {
                let _ = self.rubric_delete(r);
            }
            return Err(e);
        }
        Ok(made)
    }

    fn paste_each(&mut self, items: &[AssignmentCopy], rubrics: &mut Vec<(Option<i64>, Rubric)>, made: &mut Vec<Assignment>) -> Result<()> {
        for item in items {
            let rubric_id = match &item.rubric {
                Some(r) => {
                    if !rubrics.iter().any(|x| x.0 == r.id) {
                        let new = self.rubric_save(&r.clone().as_new())?;
                        rubrics.push((r.id, new));
                    }
                    rubrics.iter().find(|x| x.0 == r.id).and_then(|x| x.1.id)
                }
                None => None,
            };
            let new = self.assignment_create(&item.assignment.name, rubric_id)?;
            let id = new.id;
            made.push(new);
            let a = self.assignment_update(&Assignment { id, rubric_id, lms_column: String::new(), ..item.assignment.clone() })?;
            *made.last_mut().expect("just added") = a;
            self.comments_paste(id, &item.comments, item.rubric.as_ref(), false)?;
        }
        Ok(())
    }

    /// Adds copies of another assignment's comments to this one, each with the same rubric row where the rubrics agree. Text already here
    /// word for word is skipped (`skip_repeats`); a shortcut already used here is dropped from the copy.
    pub fn comments_paste(&self, to: i64, comments: &[Comment], from: Option<&Rubric>, skip_repeats: bool) -> Result<CommentsCopied> {
        let rubric = self.assignment_get(to)?.rubric_id.map(|r| self.rubric_get(r)).transpose()?;
        let (mut codes, here): (Vec<String>, Vec<String>) = self.assignment_comments(to)?.into_iter().map(|c| (c.code, c.text)).unzip();
        let mut n = CommentsCopied::default();
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        for c in comments {
            if skip_repeats && here.contains(&c.text) {
                n.skipped += 1;
                continue;
            }
            let tied = from.is_some_and(|r| c.criterion_id.is_some() && r.criteria.iter().any(|x| x.id == c.criterion_id));
            let (criterion_id, subrow_id, level_id) = match (from, &rubric) {
                (Some(f), Some(t)) => same_row(c, f, t),
                _ => (None, None, None),
            };
            n.untied += usize::from(tied && criterion_id.is_none());
            let taken = !c.code.is_empty() && codes.contains(&c.code);
            n.no_code += usize::from(taken);
            let code = if taken { String::new() } else { c.code.clone() };
            codes.push(code.clone());
            self.comment_save(&Comment { code, title: c.title.clone(), text: c.text.clone(), tags: c.tags.clone(), criterion_id, subrow_id, level_id, assignment_id: Some(to), ..Default::default() })?;
            n.copied += 1;
        }
        tx.commit().map_err(err)?;
        Ok(n)
    }
}

/// Words of a comment for comparing, lower case, punctuation removed.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect()
}

/// Pairs of comments whose wording is nearly the same (80 percent or more of their distinct words shared), most similar first.
pub fn near_duplicates(comments: &[Comment]) -> Vec<(i64, i64, u32)> {
    use std::collections::HashSet;
    let sets: Vec<(i64, HashSet<String>)> = comments.iter().map(|c| (c.id.unwrap_or_default(), words(&c.text).into_iter().collect())).collect();
    let mut out = Vec::new();
    for i in 0..sets.len() {
        for j in i + 1..sets.len() {
            let (a, b) = (&sets[i].1, &sets[j].1);
            if a.is_empty() || b.is_empty() {
                continue;
            }
            let inter = a.intersection(b).count() as f64;
            let union = a.union(b).count() as f64;
            let sim = inter / union;
            if sim >= 0.8 {
                out.push((sets[i].0, sets[j].0, (sim * 100.0).round() as u32));
            }
        }
    }
    out.sort_by(|x, y| y.2.cmp(&x.2));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_course_holds_the_catalog_and_keeps_edits_through_updates() {
        let (_d, p) = temp();
        let lib = p.comment_list().unwrap();
        assert_eq!(lib.iter().filter(|c| c.catalog_id.is_some()).count(), 710);
        let apa = p.catalog_comment("apa-104").unwrap().unwrap();
        assert_eq!((apa.code.as_str(), apa.subject.as_str(), apa.section.as_str()), ("apa-104", "APA Style", "Quotations and paraphrases"));
        assert_eq!(apa.text, crate::catalog::get("APA-104").unwrap().text);
        assert!(!apa.edited && !apa.update_waiting);
        assert!(p.comment_delete(apa.id.unwrap()).is_err(), "built-in comments are not deleted");
        assert_eq!(p.comment_use(apa.id.unwrap()).unwrap().as_bytes(), apa.text.as_bytes());

        // An older shipped text, never edited by the course, is brought up to date; its old text goes to the history.
        let g = p.catalog_comment("GR-001").unwrap().unwrap();
        p.conn.execute("UPDATE comments SET text = 'old', catalog_text = 'old' WHERE id = ?1", params![g.id]).unwrap();
        // A copy the course edited keeps the course text, with the newer shipped text waiting.
        let a = p.catalog_comment("ARG-001").unwrap().unwrap();
        p.conn.execute("UPDATE comments SET text = 'mine', catalog_text = 'old' WHERE id = ?1", params![a.id]).unwrap();
        // A shortcut the instructor already uses is not taken by a new catalog comment.
        let m = p.catalog_comment("MLA-001").unwrap().unwrap();
        p.conn.execute("DELETE FROM comments WHERE id = ?1", params![m.id]).unwrap();
        p.comment_save(&Comment { code: "mla-001".into(), text: "My own MLA note.".into(), ..Default::default() }).unwrap();
        p.conn.execute("DELETE FROM meta WHERE key = 'catalog'", []).unwrap();
        p.catalog_sync().unwrap();

        let g2 = p.catalog_comment("GR-001").unwrap().unwrap();
        assert_eq!(g2.text, crate::catalog::get("GR-001").unwrap().text);
        assert_eq!(p.comment_history(g2.id.unwrap()).unwrap()[0].text, "old");
        let a2 = p.catalog_comment("ARG-001").unwrap().unwrap();
        assert_eq!(a2.text, "mine");
        assert!(a2.edited && a2.update_waiting);
        let a3 = p.catalog_keep(a2.id.unwrap()).unwrap();
        assert!(a3.edited && !a3.update_waiting && a3.text == "mine");
        let a4 = p.catalog_restore(a3.id.unwrap()).unwrap();
        assert!(!a4.edited && a4.text == crate::catalog::get("ARG-001").unwrap().text);
        let m2 = p.catalog_comment("MLA-001").unwrap().unwrap();
        assert_eq!(m2.code, "", "the instructor's shortcut is kept");
        assert_eq!(p.comment_list().unwrap().iter().filter(|c| c.code == "mla-001").count(), 1);
        assert_eq!(p.comment_list().unwrap().iter().filter(|c| c.catalog_id.is_some()).count(), 710, "nothing duplicated or lost");
    }

    #[test]
    fn starter_comments_added_before_they_were_built_in_become_the_built_in_copies() {
        let (_d, p) = temp();
        let gen = crate::catalog::get("GEN-001").unwrap();
        // A course from before: no General copies, and the starter added as the instructor's own comment with its old shortcut.
        p.conn.execute("DELETE FROM comments WHERE catalog_id LIKE 'GEN-%'", []).unwrap();
        p.comment_save(&Comment { code: "th-strong".into(), title: "Strong thesis".into(), text: gen.text.clone(), ..Default::default() }).unwrap();
        p.conn.execute("DELETE FROM meta WHERE key = 'catalog'", []).unwrap();
        p.catalog_sync().unwrap();
        let lib = p.comment_list().unwrap();
        assert_eq!(lib.iter().filter(|c| c.text == gen.text).count(), 1, "no second copy");
        let c = p.catalog_comment("GEN-001").unwrap().unwrap();
        assert_eq!((c.code.as_str(), c.subject.as_str(), c.section.as_str()), ("th-strong", "General", "Thesis"));
        assert!(!c.edited);
        assert_eq!(lib.iter().filter(|c| c.catalog_id.is_some()).count(), 710);
    }

    fn temp() -> (tempfile::TempDir, Project) {
        let d = tempfile::tempdir().unwrap();
        let p = Project::create(&d.path().join("course"), "COMM 101").unwrap();
        (d, p)
    }

    fn sample_rubric() -> Rubric {
        let lv = |label: &str, score: Milli| Level { id: None, label: label.into(), score, description: format!("{label} work") };
        Rubric {
            id: None,
            name: "Speech".into(),
            weighted: false,
            criteria: vec![
                Criterion {
                    id: None,
                    title: "Introduction".into(),
                    description: String::new(),
                    max: 10_000,
                    weight: None,
                    levels: vec![],
                    subrows: vec![
                        Subrow { id: None, letter: "A".into(), title: "Attention".into(), max: 5_000, levels: vec![lv("Strong", 5_000), lv("Weak", 2_500)] },
                        Subrow { id: None, letter: "B".into(), title: "Thesis".into(), max: 5_000, levels: vec![lv("Strong", 5_000), lv("Weak", 2_000)] },
                    ],
                },
                Criterion {
                    id: None,
                    title: "Delivery".into(),
                    description: String::new(),
                    max: 15_000,
                    weight: None,
                    levels: vec![lv("Excellent", 15_000), lv("Good", 12_000), lv("Fair", 9_000)],
                    subrows: vec![],
                },
            ],
        }
    }

    #[test]
    fn create_open_and_version() {
        let (d, p) = temp();
        assert_eq!(p.course_name().unwrap(), "COMM 101");
        drop(p);
        let p = Project::open(&d.path().join("course")).unwrap();
        let v: i32 = p.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(v, FORMAT_VERSION);
        assert!(Project::create(&d.path().join("course"), "again").is_err());
    }

    #[test]
    fn rubric_round_trip_and_grading() {
        let (_d, mut p) = temp();
        let r = p.rubric_save(&sample_rubric()).unwrap();
        assert_eq!(r.criteria.len(), 2);
        assert_eq!(r.criteria[0].subrows[1].levels.len(), 2);
        let a = p.assignment_create("Speech 1", r.id).unwrap();
        let s = p.student_save(&Student { first_name: "Ada".into(), last_name: "Quill".into(), sis_id: "1001".into(), ..Default::default() }).unwrap();
        let c0 = &r.criteria[0];
        let c1 = &r.criteria[1];
        p.grade_set_score(a.id, s, c0.id.unwrap(), c0.subrows[0].id.unwrap(), c0.subrows[0].levels[1].id, None).unwrap();
        p.grade_set_score(a.id, s, c0.id.unwrap(), c0.subrows[1].id.unwrap(), None, Some(4_500)).unwrap();
        let g = p.grade_set_score(a.id, s, c1.id.unwrap(), 0, c1.levels[1].id, None).unwrap();
        let t = g.total.unwrap();
        // 2.5 + 4.5 + 12 = 19 of 25
        assert_eq!((t.value, t.possible, t.complete), (19_000, 25_000, true));
        // Removing sub-row B drops its score.
        let mut r2 = r.clone();
        r2.criteria[0].subrows.pop();
        let r2 = p.rubric_save(&r2).unwrap();
        let t = p.grade_get(a.id, s).unwrap().total.unwrap();
        assert_eq!(t.value, 14_500);
        assert_eq!(r2.criteria[0].subrows.len(), 1);
    }

    #[test]
    fn level_fills_library_comment_verbatim() {
        let (_d, mut p) = temp();
        let r = p.rubric_save(&sample_rubric()).unwrap();
        let a = p.assignment_create("Speech 1", r.id).unwrap();
        let s = p.student_save(&Student { name: "Bo Reyes".into(), ..Default::default() }).unwrap();
        let c1 = &r.criteria[1];
        // Odd spacing, curly quotes, a trailing newline and non-ASCII must survive byte for byte.
        let text = "  Great eye contact \u{2014} \u{201c}steady\u{201d} pace.\nKeep it up!  \n";
        let good = p.comment_save(&Comment { text: text.into(), level_id: c1.levels[1].id, criterion_id: c1.id, ..Default::default() }).unwrap();
        p.comment_save(&Comment { text: "Fair delivery.".into(), level_id: c1.levels[2].id, ..Default::default() }).unwrap();
        let g = p.grade_set_score(a.id, s, c1.id.unwrap(), 0, c1.levels[1].id, None).unwrap();
        assert_eq!(g.rows[0].comment.as_bytes(), text.as_bytes());
        // Picking another level replaces the auto-filled text.
        let g = p.grade_set_score(a.id, s, c1.id.unwrap(), 0, c1.levels[2].id, None).unwrap();
        assert_eq!(g.rows[0].comment, "Fair delivery.");
        // Once the instructor edits it, a new level no longer overwrites it.
        p.grade_set_comment(a.id, s, c1.id.unwrap(), 0, "My own words").unwrap();
        let g = p.grade_set_score(a.id, s, c1.id.unwrap(), 0, c1.levels[1].id, None).unwrap();
        assert_eq!(g.rows[0].comment, "My own words");
        assert_eq!(p.comment_use(good.id.unwrap()).unwrap().as_bytes(), text.as_bytes());
        assert_eq!(p.comment_get(good.id.unwrap()).unwrap().uses, 2);
    }

    #[test]
    fn an_assignments_comments_stay_with_it() {
        let (_d, mut p) = temp();
        let r = p.rubric_save(&sample_rubric()).unwrap();
        let a = p.assignment_create("Speech 1", r.id).unwrap();
        let b = p.assignment_create("Speech 2", r.id).unwrap();
        let s = p.student_save(&Student { name: "Bo Reyes".into(), ..Default::default() }).unwrap();
        let delivery = &r.criteria[1];
        let library = p.comment_list().unwrap().len();
        let text = "  Slow down \u{2014} breathe.  \n";
        let on = |a: i64, code: &str, text: &str| Comment { code: code.into(), text: text.into(), assignment_id: Some(a), ..Default::default() };
        let first = p.comment_save(&Comment { criterion_id: delivery.id, level_id: delivery.levels[2].id, ..on(a.id, "pace", text) }).unwrap();
        let second = p.comment_save(&on(a.id, "close", "End on your main point.")).unwrap();
        // The library, another assignment and this one can each have /pace; one of them cannot have it twice.
        p.comment_save(&on(b.id, "pace", "Pace was even.")).unwrap();
        p.comment_save(&Comment { code: "pace".into(), text: "Library pace.".into(), ..Default::default() }).unwrap();
        assert!(p.comment_save(&on(a.id, "pace", "Again")).is_err());
        assert_eq!(p.comment_list().unwrap().len(), library + 1);
        let texts = |p: &Project, a: i64| p.assignment_comments(a).unwrap().into_iter().map(|c| c.text).collect::<Vec<_>>();
        assert_eq!(texts(&p, a.id), [text, "End on your main point."]);
        assert_eq!(p.comment_use(first.id.unwrap()).unwrap().as_bytes(), text.as_bytes());
        // Order.
        p.comment_move(second.id.unwrap(), true).unwrap();
        p.comment_move(second.id.unwrap(), true).unwrap();
        assert_eq!(texts(&p, a.id), ["End on your main point.", text]);
        // Picking the level it goes with does not put it in front of the student.
        let g = p.grade_set_score(a.id, s, delivery.id.unwrap(), 0, delivery.levels[2].id, None).unwrap();
        assert_eq!(g.rows[0].comment, "");
        // An edit cannot move it to the library, and a deleted rubric row leaves it in the list.
        p.comment_save(&Comment { assignment_id: None, title: "Pace".into(), ..first.clone() }).unwrap();
        assert_eq!(p.comment_get(first.id.unwrap()).unwrap().assignment_id, Some(a.id));
        let mut shorter = r.clone();
        shorter.criteria.pop();
        p.rubric_save(&shorter).unwrap();
        let left = p.comment_get(first.id.unwrap()).unwrap();
        assert_eq!((left.criterion_id, left.level_id, left.text.as_str()), (None, None, text));
        // A catalog update does not take an assignment's comment for a built-in one, even with the same words.
        let gen = crate::catalog::get("GEN-001").unwrap().text.clone();
        let mine = p.comment_save(&on(b.id, "", &gen)).unwrap();
        p.conn.execute_batch("DELETE FROM comments WHERE catalog_id = 'GEN-001'; DELETE FROM meta WHERE key = 'catalog';").unwrap();
        p.catalog_sync().unwrap();
        assert_eq!(p.comment_get(mine.id.unwrap()).unwrap().catalog_id, None);
        assert!(p.catalog_comment("GEN-001").unwrap().is_some());
        // Deleting the assignment deletes its comments and no others.
        p.assignment_delete(a.id).unwrap();
        assert!(p.comment_get(first.id.unwrap()).is_err());
        assert_eq!(p.assignment_comments(b.id).unwrap().len(), 2);
        assert_eq!(p.comment_list().unwrap().len(), library + 1);
    }

    #[test]
    fn an_assignment_is_copied_from_a_locked_course_with_its_comments_and_no_students() {
        let d = tempfile::tempdir().unwrap();
        let other_dir = d.path().join("other");
        let mut other = Project::create(&other_dir, "Last term").unwrap();
        let r = other.rubric_save(&sample_rubric()).unwrap();
        let mut a = other.assignment_create("Speech 1", r.id).unwrap();
        (a.style, a.rounding, a.dual, a.lms_column) = ("mla9".into(), "whole".into(), true, "Speech 1 (4471)".into());
        (a.checks_off, a.annotated) = (vec!["layout".into()], true);
        other.assignment_update(&a).unwrap();
        let b = other.assignment_create("Speech 2", r.id).unwrap();
        let s = other.student_save(&Student::named("Secret Name")).unwrap();
        let (intro, delivery) = (&r.criteria[0], &r.criteria[1]);
        let thesis = &intro.subrows[1];
        let text = " Say it \u{201c}plainly\u{201d}.\n ";
        let save = |c: Comment| other.comment_save(&Comment { assignment_id: Some(a.id), ..c }).unwrap();
        save(Comment { code: "plain".into(), text: text.into(), criterion_id: intro.id, subrow_id: thesis.id, level_id: thesis.levels[1].id, ..Default::default() });
        save(Comment { text: "Look up.".into(), criterion_id: delivery.id, level_id: delivery.levels[0].id, ..Default::default() });
        save(Comment { text: "For anyone.".into(), ..Default::default() });
        other.grade_set_comment(a.id, s, delivery.id.unwrap(), 0, "Private feedback").unwrap();
        other.lock("a long passphrase").unwrap();
        drop(other);

        let borrowed = Project::open_for_rubrics(&other_dir).unwrap();
        let items: Vec<_> = [a.id, b.id].iter().map(|id| borrowed.assignment_for_copy(*id).unwrap()).collect();
        let (_d2, mut mine) = temp();
        // Rows already here, so ids cannot line up by luck.
        mine.rubric_save(&sample_rubric()).unwrap();
        let made = mine.assignments_paste(&items).unwrap();
        assert_eq!((made.len(), made[0].rubric_id), (2, made[1].rubric_id), "a shared rubric is copied once");
        assert_eq!(mine.rubric_list().unwrap().len(), 2);
        assert_eq!((made[0].style.as_str(), made[0].rounding.as_str(), made[0].dual, made[0].lms_column.as_str()), ("mla9", "whole", true, ""));
        assert_eq!((made[0].checks_off.join(","), made[0].annotated), ("layout".to_string(), true));
        assert!(mine.student_list().unwrap().is_empty() && mine.work_list(made[0].id).unwrap().is_empty());
        let nr = mine.rubric_get(made[0].rubric_id.unwrap()).unwrap();
        let got = mine.assignment_comments(made[0].id).unwrap();
        let nt = &nr.criteria[0].subrows[1];
        assert_eq!((got[0].text.as_bytes(), got[0].code.as_str(), got[0].uses), (text.as_bytes(), "plain", 0));
        assert_eq!((got[0].criterion_id, got[0].subrow_id, got[0].level_id), (nr.criteria[0].id, nt.id, nt.levels[1].id));
        assert_eq!((got[1].criterion_id, got[1].subrow_id, got[1].level_id), (nr.criteria[1].id, None, nr.criteria[1].levels[0].id));
        assert_eq!((got[2].criterion_id, got.len()), (None, 3));

        // Comments alone, again: what is here is skipped; new text whose shortcut is taken comes without it; a missing row is let go.
        let from = items[0].rubric.as_ref();
        assert_eq!(mine.comments_paste(made[0].id, &items[0].comments, from, true).unwrap(), CommentsCopied { skipped: 3, ..Default::default() });
        mine.comment_save(&Comment { text: "Reworded here.".into(), ..got[0].clone() }).unwrap();
        let mut cut = nr.clone();
        cut.criteria.remove(0);
        mine.rubric_save(&cut).unwrap();
        assert_eq!(mine.comments_paste(made[0].id, &items[0].comments, from, true).unwrap(), CommentsCopied { copied: 1, skipped: 2, untied: 1, no_code: 1 });
    }

    #[test]
    fn comment_history_codes_and_duplicates() {
        let (_d, p) = temp();
        let c = p.comment_save(&Comment { code: "/thesis".into(), text: "State your thesis clearly.".into(), ..Default::default() }).unwrap();
        assert_eq!(c.code, "thesis");
        assert!(p.comment_save(&Comment { code: "thesis".into(), text: "x".into(), ..Default::default() }).is_err());
        let mut c2 = c.clone();
        c2.text = "State your thesis clearly in the introduction.".into();
        p.comment_save(&c2).unwrap();
        let h = p.comment_history(c.id.unwrap()).unwrap();
        assert_eq!(h[0].text, "State your thesis clearly.");
        let back = p.comment_restore(c.id.unwrap(), h[0].id).unwrap();
        assert_eq!(back.text, "State your thesis clearly.");
        p.comment_save(&Comment { text: "State your thesis clearly!".into(), ..Default::default() }).unwrap();
        let d = near_duplicates(&p.comment_list().unwrap());
        assert_eq!(d.len(), 1);
    }

    #[test]
    fn students_dedupe_on_ids() {
        let (_d, p) = temp();
        let a = p.student_save(&Student { name: "A One".into(), sis_id: "9".into(), ..Default::default() }).unwrap();
        let b = p.student_save(&Student { name: "A One (renamed)".into(), sis_id: "9".into(), ..Default::default() }).unwrap();
        assert_eq!(a, b);
        assert_eq!(p.student_list().unwrap().len(), 1);
    }

    #[test]
    fn work_files_are_copies() {
        let (d, p) = temp();
        let src = d.path().join("paper.txt");
        std::fs::write(&src, "hello").unwrap();
        let s = p.student_save(&Student { name: "C".into(), ..Default::default() }).unwrap();
        let a = p.assignment_create("A", None).unwrap();
        let w1 = p.work_add(a.id, s, &src).unwrap();
        let w2 = p.work_add(a.id, s, &src).unwrap();
        assert_ne!(w1.path, w2.path);
        assert!(w2.path.ends_with("paper (2).txt"));
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "hello");
        p.work_remove(w1.id).unwrap();
        assert!(!Path::new(&w1.path).exists());
        assert!(src.exists());
    }

    #[test]
    fn a_paper_moves_to_another_student() {
        let (d, p) = temp();
        let src = d.path().join("essay.txt");
        std::fs::write(&src, "mine").unwrap();
        let wrong = p.student_save(&Student::named("Wrong")).unwrap();
        let right = p.student_save(&Student::named("Right")).unwrap();
        let a = p.assignment_create("A", None).unwrap();
        let w = p.work_add(a.id, wrong, &src).unwrap();
        let moved = p.work_move(w.id, right).unwrap();
        assert_eq!(moved.student_id, right);
        assert!(!Path::new(&w.path).exists());
        assert_eq!(std::fs::read_to_string(&moved.path).unwrap(), "mine");
        assert!(moved.path.replace('\\', "/").contains(&format!("/{}/{right}/", a.id)));
        assert!(p.work_move(w.id, 9999).is_err());
        let from_bytes = p.work_add_bytes(a.id, right, "zipped/folder/draft.docx", b"bytes").unwrap();
        assert_eq!(from_bytes.original_name, "draft.docx");
    }

    #[test]
    fn rubrics_are_borrowed_from_a_locked_course_without_its_passphrase() {
        let d = tempfile::tempdir().unwrap();
        let other_dir = d.path().join("other");
        let mut other = Project::create(&other_dir, "Last term").unwrap();
        let saved = other.rubric_save(&sample_rubric()).unwrap();
        other.student_save(&Student::named("Secret Name")).unwrap();
        other.lock("a long passphrase").unwrap();
        drop(other);
        let borrowed = Project::open_for_rubrics(&other_dir.join(DB_NAME)).unwrap();
        let list = borrowed.rubric_list().unwrap();
        assert_eq!(list.len(), 1);
        let copy = borrowed.rubric_get(saved.id.unwrap()).unwrap().as_new();
        assert!(copy.id.is_none() && copy.criteria.iter().all(|c| c.id.is_none() && c.levels.iter().all(|l| l.id.is_none())));
        // Student data stays sealed: reading it this way fails instead of showing it.
        assert!(borrowed.student_list().is_err() || borrowed.student_list().unwrap().iter().all(|s| s.name != "Secret Name"));
        let (_d2, mut mine) = temp();
        let made = mine.rubric_save(&copy).unwrap();
        assert_eq!(made.criteria.len(), saved.criteria.len());
        assert!(Project::open_for_rubrics(d.path()).is_err());
    }

    #[test]
    fn a_course_file_cannot_reach_past_itself() {
        // A view and a trigger as someone else's course file could hold them, using a table that tells of the files open on this computer.
        let plant = |p: &Project, sql: &str| p.conn.execute_batch(sql).unwrap();
        let refused = |p: &Project| {
            let e = p.conn.query_row("SELECT name FROM planted", [], |r| r.get::<_, String>(0)).unwrap_err().to_string();
            assert!(e.contains("unsafe use"), "{e}");
        };
        let (d, p) = temp();
        plant(&p, "CREATE VIEW planted AS SELECT file AS name FROM pragma_database_list;");
        refused(&p);
        drop(p);
        let dir = d.path().join("course");
        let p = Project::open(&dir).unwrap();
        refused(&p);
        refused(&Project::open_for_rubrics(&dir).unwrap());
        // Set off only by what a backup writes in its copy.
        plant(&p, "CREATE TRIGGER t AFTER UPDATE ON meta BEGIN INSERT INTO meta(key, value) SELECT 'planted', file FROM pragma_database_list; END;");
        let usb = d.path().join("usb");
        std::fs::create_dir(&usb).unwrap();
        assert!(p.backup(&usb, "2026-12-16 1015").unwrap_err().contains("unsafe use"));
        // Read before anything else is, to see whether the course is locked.
        drop(p);
        let outside = Connection::open(dir.join(DB_NAME)).unwrap();
        outside.execute_batch("ALTER TABLE meta RENAME TO kept; CREATE VIEW meta AS SELECT key, value FROM kept UNION ALL SELECT name, file FROM pragma_database_list;").unwrap();
        drop(outside);
        assert!(Project::is_locked_at(&dir).unwrap_err().contains("unsafe use"));
    }

    #[test]
    fn migrates_format_1_and_makes_blind_codes() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("old");
        std::fs::create_dir_all(&dir).unwrap();
        {
            let c = Connection::open(dir.join(DB_NAME)).unwrap();
            c.execute_batch(SCHEMA).unwrap();
            c.pragma_update(None, "user_version", 1).unwrap();
            c.execute("INSERT INTO meta(key, value) VALUES ('course_name', 'Old')", []).unwrap();
            c.execute("INSERT INTO assignments(name) VALUES ('A1')", []).unwrap();
        }
        let p = Project::open(&dir).unwrap();
        let v: i32 = p.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(v, FORMAT_VERSION);
        // The course as it was is kept beside it, still in the old format; opening again keeps nothing more.
        let kept = dir.join(crate::backup::BEFORE_UPDATE).join("course from before the update (format 1).osgrade");
        let old: i32 = Connection::open(&kept).unwrap().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(old, 1);
        std::fs::remove_file(&kept).unwrap();
        drop(Project::open(&dir).unwrap());
        assert!(!kept.exists());
        let mut a = p.assignment_list().unwrap().remove(0);
        assert!(!a.blind);
        a.blind = true;
        assert!(p.assignment_update(&a).unwrap().blind);
        // An assignment from before styles stays APA 7; a style is kept, and an unknown one is refused.
        assert_eq!(a.style, "apa7");
        assert_eq!(a.apa_paper(), Some(apa7::PaperType::default()));
        a.apa_abstract = true;
        assert!(p.assignment_update(&a).unwrap().apa_paper().unwrap().abstract_required);
        a.style = "apa7pro".into();
        assert!(p.assignment_update(&a).unwrap().apa_paper().unwrap().professional);
        a.style = "mla9".into();
        assert_eq!(a.apa_paper(), None);
        assert_eq!(p.assignment_update(&a).unwrap().style, "mla9");
        // All of the style is checked until the instructor leaves parts out.
        assert_eq!(a.checks(), Default::default());
        (a.checks_off, a.annotated) = (vec!["layout".into(), "title".into()], true);
        let b = p.assignment_update(&a).unwrap();
        assert_eq!((b.checks_off.len(), b.annotated, b.checks().wants("mla.format.margins"), b.checks().wants("mla.wc.order")), (2, true, false, true));
        a.checks_off = vec!["spelling".into()];
        assert!(p.assignment_update(&a).is_err());
        a.checks_off = vec![];
        a.style = "vancouver".into();
        assert!(p.assignment_update(&a).is_err());
        assert_eq!(p.assignment_get(a.id).unwrap().style, "mla9");
        for i in 0..30 {
            p.student_save(&Student { name: format!("Student {i}"), ..Default::default() }).unwrap();
        }
        let codes = p.blind_codes(a.id).unwrap();
        assert_eq!(codes.len(), 30);
        let mut uniq: Vec<&String> = codes.iter().map(|c| &c.1).collect();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), 30);
        assert!(codes.iter().all(|c| c.1.starts_with("S-") && c.1.len() == 6));
        // Asking again gives the same codes.
        assert_eq!(p.blind_codes(a.id).unwrap(), codes);
    }

    #[test]
    fn dual_scoring_reads_and_final_score() {
        let (_d, mut p) = temp();
        let r = p.rubric_save(&sample_rubric()).unwrap();
        let mut a = p.assignment_create("Case", r.id).unwrap();
        a.dual = true;
        let a = p.assignment_update(&a).unwrap();
        assert_eq!(a.dual_use, "strict");
        let s = p.student_save(&Student { name: "Di Park".into(), ..Default::default() }).unwrap();
        let (c0, c1) = (&r.criteria[0], &r.criteria[1]);
        let (sa, sb) = (c0.subrows[0].id.unwrap(), c0.subrows[1].id.unwrap());
        p.grade_set_score(a.id, s, c0.id.unwrap(), sa, c0.subrows[0].levels[1].id, None).unwrap(); // 2.5
        p.grade_set_score(a.id, s, c0.id.unwrap(), sb, c0.subrows[1].levels[0].id, None).unwrap(); // 5
        p.grade_set_score(a.id, s, c1.id.unwrap(), 0, c1.levels[2].id, None).unwrap(); // 9
        // The liberal read credits the weak attention-getter fully and delivery as good; sub-row B is not re-read and counts as strict.
        p.grade_set_liberal(a.id, s, c0.id.unwrap(), sa, c0.subrows[0].levels[0].id, None).unwrap();
        let g = p.grade_set_liberal(a.id, s, c1.id.unwrap(), 0, c1.levels[1].id, None).unwrap();
        let d = g.dual.clone().unwrap();
        assert_eq!((d.strict.value, d.liberal.value), (16_500, 22_000));
        assert_eq!(g.total.as_ref().unwrap().value, 16_500);
        // Exports follow the read chosen for the student.
        let g = p.grade_set_read(a.id, s, Some("liberal"), None).unwrap();
        assert_eq!(g.total.as_ref().unwrap().value, 22_000);
        let rec = g.recorded();
        assert_eq!(rec.rows.iter().find(|x| x.criterion_id == c1.id.unwrap()).unwrap().score, Some(12_000));
        let g = p.grade_set_read(a.id, s, Some("final"), Some(20_000)).unwrap();
        assert_eq!((g.total.as_ref().unwrap().value, g.total.as_ref().unwrap().complete), (20_000, true));
        let ov = p.overview(a.id).unwrap();
        assert_eq!(ov[0].total.as_ref().unwrap().value, 20_000);
        // Back to the assignment default, which the instructor switches to liberal.
        p.grade_set_read(a.id, s, None, None).unwrap();
        let mut a2 = a.clone();
        a2.dual_use = "liberal".into();
        p.assignment_update(&a2).unwrap();
        let g = p.grade_get(a.id, s).unwrap();
        assert!(g.dual.as_ref().unwrap().use_default);
        assert_eq!(g.total.unwrap().value, 22_000);
        // The paragraph uses the liberal levels: attention (5/5) and thesis (5/5) worked; delivery at 12/15 also reaches 80 percent.
        assert_eq!(p.feedback_paragraph(a.id, s).unwrap(), "What worked: Introduction (Attention); Introduction (Thesis); Delivery.");
        a2.dual_use = "strict".into();
        p.assignment_update(&a2).unwrap();
        assert_eq!(
            p.feedback_paragraph(a.id, s).unwrap(),
            "What worked: Introduction (Thesis).\nWhat was lacking: Introduction (Attention): Weak work; Delivery: Fair work."
        );
    }

    #[test]
    fn feedback_lines_do_not_double_their_stops() {
        let lacked = vec![
            lacking_item("Organization", "Ideas are not in order or format."),
            lacking_item("Style", "Errors get in the way. "),
            lacking_item("Sources", ""),
            lacking_item("Voice", "Is the voice the writer's own?"),
        ];
        assert_eq!(
            feedback_line("What was lacking", &lacked),
            "What was lacking: Organization: Ideas are not in order or format; Style: Errors get in the way; Sources; Voice: Is the voice the writer's own?"
        );
        assert_eq!(feedback_line("What worked", &["Thesis".into()]), "What worked: Thesis.");
        assert_eq!(feedback_line("What was lacking", &[lacking_item("Style", "Errors get in the way...")]), "What was lacking: Style: Errors get in the way.");
    }

    /// Fails if any file under `dir`, or any file name, holds one of `needles`.
    fn assert_absent(dir: &Path, needles: &[&str]) {
        let mut stack = vec![dir.to_path_buf()];
        while let Some(x) = stack.pop() {
            for e in std::fs::read_dir(&x).unwrap().flatten() {
                let path = e.path();
                for n in needles {
                    assert!(!path.to_string_lossy().contains(n), "{} is named after student data", path.display());
                }
                if path.is_dir() {
                    stack.push(path);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    let hay = String::from_utf8_lossy(&bytes);
                    for n in needles {
                        assert!(!hay.contains(n), "{} still holds \"{n}\"", path.display());
                    }
                }
            }
        }
    }

    /// A course whose one paper has the stored path or name given, beside a file of the instructor's own.
    fn made_by_someone_else(d: &Path, column: &str, value: &str) -> (Project, i64, i64) {
        let p = Project::create(&d.join("docs").join("course"), "C").unwrap();
        let a = p.assignment_create("A", None).unwrap().id;
        let s = p.student_save(&Student::named("Made Up")).unwrap();
        let w = p.work_add_bytes(a, s, "paper.txt", b"planted").unwrap().id;
        std::fs::write(d.join("mine.txt"), "mine").unwrap();
        p.conn.execute(&format!("UPDATE work_files SET {column} = ?1 WHERE id = ?2"), params![value, w]).unwrap();
        (p, s, w)
    }

    #[test]
    fn a_stored_path_outside_the_course_is_never_read_changed_or_deleted() {
        let full = |d: &Path| d.join("mine.txt").to_string_lossy().into_owned();
        let n = if cfg!(windows) { 7 } else { 4 };
        for i in 0..n {
            let d = tempfile::tempdir().unwrap();
            let path = [full(d.path()), "../../mine.txt".into(), "originals/../../../mine.txt".into(), "originals/.. /../../mine.txt".into(), r"\\localhost\none\mine.txt".into(), "C:mine.txt".into(), "originals/C:mine.txt".into()][i].clone();
            let (mut p, s, w) = made_by_someone_else(d.path(), "rel_path", &path);
            assert!(p.work_get(w).unwrap_err().contains("outside its own folder"), "{path}");
            assert!(p.work_remove(w).is_err() && p.student_delete(s).is_err() && p.work_move(w, s).is_err(), "{path}");
            assert!(p.lock("a long enough passphrase").is_err() && !p.is_locked(), "{path}");
            assert_eq!(std::fs::read_to_string(d.path().join("mine.txt")).unwrap(), "mine", "{path}");
        }
    }

    #[test]
    fn removing_a_lock_writes_only_inside_the_course() {
        for name in ["../../../../../planted.bat", r"..\..\..\..\..\planted.bat"] {
            let d = tempfile::tempdir().unwrap();
            let (mut p, _, w) = made_by_someone_else(d.path(), "original_name", name);
            p.lock("a long enough passphrase").unwrap();
            // As a course locked by someone else's program would hold it.
            let sealed = p.put("work_files.original_name", name).unwrap();
            p.conn.execute("UPDATE work_files SET original_name = ?1", params![sealed]).unwrap();
            p.unlock_permanently("a long enough passphrase").unwrap();
            let w = p.work_get(w).unwrap();
            assert_eq!(w.original_name, "planted.bat");
            assert!(Path::new(&w.path).starts_with(p.dir.join(ORIGINALS)), "{}", w.path);
            assert!(!d.path().join("planted.bat").exists());
        }
    }

    #[test]
    fn a_course_with_a_folder_that_is_a_link_is_not_opened() {
        let link = |at: &Path, to: &Path| {
            #[cfg(windows)]
            assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap().status.success());
            #[cfg(not(windows))]
            std::os::unix::fs::symlink(to, at).unwrap();
        };
        for place in [PathBuf::from(crate::backup::BEFORE_UPDATE), Path::new(ORIGINALS).join("9")] {
            let d = tempfile::tempdir().unwrap();
            let (p, _, _) = made_by_someone_else(d.path(), "original_name", "x.txt");
            // An older course, so that opening it would clear out the folder for earlier copies.
            p.conn.pragma_update(None, "user_version", FORMAT_VERSION - 1).unwrap();
            let dir = p.dir.clone();
            drop(p);
            let mine = d.path().join("mine");
            std::fs::create_dir(&mine).unwrap();
            std::fs::write(mine.join("notes.txt"), "mine").unwrap();
            link(&dir.join(&place), &mine);
            assert!(Project::open(&dir).err().unwrap().contains("link to another place"), "{place:?}");
            assert_eq!(std::fs::read_to_string(mine.join("notes.txt")).unwrap(), "mine", "{place:?}");
        }
    }

    #[test]
    fn file_names_are_made_bare() {
        for (given, kept) in [("essay one.docx", "essay one.docx"), ("a/b\\c.pdf", "c.pdf"), ("C:paper.docx", "C_paper.docx"), ("..", "paper"), ("x/", "paper"), ("nul.docx", "_nul.docx"), ("Łukasik – draft.docx", "Łukasik – draft.docx"), ("a.txt:b.docx", "a.txt_b.docx")] {
            assert_eq!(bare_name(given), kept);
        }
        let d = tempfile::tempdir().unwrap();
        let (p, s, w) = made_by_someone_else(d.path(), "original_name", "x.txt");
        let a = p.work_get(w).unwrap().assignment_id;
        let w = p.work_add_bytes(a, s, "C:paper.docx", b"x").unwrap();
        assert!(Path::new(&w.path).starts_with(p.dir.join(ORIGINALS)) && Path::new(&w.path).exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_paper_open_elsewhere_while_locking_is_reported_and_removed_later() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = tempfile::tempdir().unwrap();
        let (mut p, s, w) = made_by_someone_else(d.path(), "original_name", "quizzically.txt");
        let w = p.work_get(w).unwrap();
        // Held as Word holds a paper: others may read it, not change or delete it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&w.path).unwrap();
        p.lock("a long enough passphrase").unwrap();
        assert_eq!(p.left_behind().unwrap(), ["paper.txt"]);
        let usb = d.path().join("usb");
        std::fs::create_dir(&usb).unwrap();
        assert!(p.backup(&usb, "2026-12-16 1015").unwrap_err().contains("paper.txt"));
        let dir = p.dir.clone();
        drop(p);
        let p = Project::open_with(&dir, Some("a long enough passphrase")).unwrap();
        assert_eq!(p.left_behind().unwrap(), ["paper.txt"], "still open, so still listed");
        drop((p, held));
        let p = Project::open_with(&dir, Some("a long enough passphrase")).unwrap();
        assert!(p.left_behind().unwrap().is_empty() && !Path::new(&w.path).exists());
        assert_eq!(p.work_bytes(&p.work_list(w.assignment_id).unwrap()[0]).unwrap(), b"planted");
        assert_eq!(p.student_list().unwrap()[0].id, Some(s));
    }

    #[test]
    fn locked_course_keeps_no_plain_student_data() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("course");
        let mut p = Project::create(&dir, "C").unwrap();
        let r = p.rubric_save(&sample_rubric()).unwrap();
        let a = p.assignment_create("A", r.id).unwrap();
        let s = p.student_save(&Student { first_name: "Zebulon".into(), last_name: "Quizzically".into(), sis_id: "778899".into(), email: "zq@example.edu".into(), ..Default::default() }).unwrap();
        let src = d.path().join("quizzically-paper.txt");
        std::fs::write(&src, "Thesis: owls are underrated.").unwrap();
        let w1 = p.work_add(a.id, s, &src).unwrap();
        p.hidden_words_add(w1.id, " Zeb \n Quizzo ").unwrap();
        assert!(p.hidden_words_add(w1.id, " - ").is_err());
        let cid = r.criteria[1].id.unwrap();
        p.grade_set_comment(a.id, s, cid, 0, "Nice work, Zebulon.").unwrap();
        p.grade_set_additional(a.id, s, "See me, Quizzically.").unwrap();

        assert!(p.lock("short").is_err());
        p.lock("owls are underrated, truly").unwrap();
        assert!(p.lock("owls are underrated, truly").is_err());
        // Still usable while open, and new data goes in sealed.
        let s2 = p.student_save(&Student { name: "Yolanda Xenakis".into(), sis_id: "112233".into(), ..Default::default() }).unwrap();
        assert_eq!(p.student_save(&Student { name: "Y. Xenakis".into(), sis_id: "112233".into(), ..Default::default() }).unwrap(), s2);
        let src2 = d.path().join("xenakis.txt");
        std::fs::write(&src2, "Owls again.").unwrap();
        let w2 = p.work_add(a.id, s2, &src2).unwrap();
        assert!(!w2.path.contains("xenakis"));
        assert_eq!(p.work_bytes(&w2).unwrap(), b"Owls again.");
        assert_eq!(p.student_list().unwrap()[0].name, "Zebulon Quizzically");
        assert_eq!(p.hidden_words_add(w1.id, "Zebbie").unwrap(), ["Zeb Quizzo", "Zebbie"]);
        drop(p);
        assert!(Project::is_locked_at(&dir).unwrap());
        let needles = ["Zebulon", "Quizzically", "778899", "zq@example", "owls are", "Xenakis", "112233", "Owls again", "See me", "Quizzo", "Zebbie"];
        assert_absent(&dir, &needles);

        assert_eq!(Project::open(&dir).err().unwrap(), crypto::NEEDS_PASSPHRASE);
        assert_eq!(Project::open_with(&dir, Some("not the passphrase")).err().unwrap(), crypto::WRONG_PASSPHRASE);
        let p = Project::open_with(&dir, Some("owls are underrated, truly")).unwrap();
        let g = p.grade_get(a.id, s).unwrap();
        assert_eq!(g.rows[0].comment, "Nice work, Zebulon.");
        assert_eq!(g.additional, "See me, Quizzically.");
        let w = p.work_list(a.id).unwrap();
        assert_eq!(w[0].original_name, "quizzically-paper.txt");
        assert_eq!(p.work_bytes(&w[0]).unwrap(), b"Thesis: owls are underrated.");

        p.change_passphrase("owls are underrated, truly", "a different long passphrase").unwrap();
        drop(p);
        assert!(Project::open_with(&dir, Some("owls are underrated, truly")).is_err());
        let mut p = Project::open_with(&dir, Some("a different long passphrase")).unwrap();
        p.unlock_permanently("a different long passphrase").unwrap();
        drop(p);
        let p = Project::open(&dir).unwrap();
        assert!(!p.is_locked());
        let w = p.work_list(a.id).unwrap();
        assert!(w[0].path.ends_with("quizzically-paper.txt"));
        assert_eq!(p.hidden_words_undo(w[0].id).unwrap(), ["Zeb Quizzo"]);
        assert_eq!(std::fs::read(&w[0].path).unwrap(), b"Thesis: owls are underrated.");
        assert_eq!(p.grade_get(a.id, s).unwrap().additional, "See me, Quizzically.");
    }

    #[test]
    fn a_grammar_suggestion_is_settled_by_dismissing_it_or_marking_the_paper() {
        let (d, mut p) = temp();
        let r = p.rubric_save(&sample_rubric()).unwrap();
        let a = p.assignment_create("A", r.id).unwrap();
        let s = p.student_save(&Student { name: "N".into(), ..Default::default() }).unwrap();
        let src = d.path().join("n.txt");
        std::fs::write(&src, "x").unwrap();
        let w = p.work_add(a.id, s, &src).unwrap().id;
        let text = "She could of met an university dean.";
        let found = || crate::grammar::check(&[crate::work::Para { text: text.into(), ..Default::default() }], true, &[]);
        assert_eq!(p.undecided(w, found()).unwrap().len(), 2);
        let first = found().remove(0);
        p.dismiss(w, &first.rule, first.paragraph, first.start, first.end, true).unwrap();
        assert_eq!(p.undecided(w, found()).unwrap().len(), 1);
        p.dismiss(w, &first.rule, first.paragraph, first.start, first.end, false).unwrap();
        assert_eq!(p.undecided(w, found()).unwrap().len(), 2);
        // A comment on the whole sentence leaves both; an edit to the words settles that one.
        let mark = Mark { id: None, work_file_id: w, paragraph: 0, start: 0, end: 36, quote: text.into(), note: "Hm".into(), replacement: None, comment_id: None };
        p.mark_save(&mark).unwrap();
        assert_eq!(p.undecided(w, found()).unwrap().len(), 2);
        let f = first.fix.unwrap();
        p.mark_save(&Mark { start: f.start, end: f.end, quote: f.quote, note: String::new(), replacement: Some(f.replacement), ..mark }).unwrap();
        assert_eq!(p.undecided(w, found()).unwrap().len(), 1);
    }

    #[test]
    fn a_course_has_the_nine_writing_patterns_and_its_own() {
        use crate::patterns::{Pattern, PATTERNS};
        let (_d, p) = temp();
        let all = p.pattern_list().unwrap();
        assert_eq!(all.len(), PATTERNS.len());
        assert_eq!((all[0].builtin.as_deref(), all[0].words.as_str(), all[0].enabled), (Some(PATTERNS[0].0), PATTERNS[0].1, true));
        // One of the nine: only switched on or off, never reworded or deleted; it stays off when the course is opened again.
        p.pattern_save(&Pattern { enabled: false, words: "changed".into(), advice: "changed".into(), ..all[8].clone() }).unwrap();
        p.patterns_seed().unwrap();
        let after = p.pattern_list().unwrap();
        assert_eq!((after[8].enabled, after[8].words.as_str(), after[8].advice.as_str()), (false, PATTERNS[8].1, PATTERNS[8].2));
        assert!(p.pattern_delete(all[0].id.unwrap()).is_err());
        let mine = p.pattern_save(&Pattern { words: " tapestry ".into(), advice: " Say it plainly. ".into(), enabled: true, ..Default::default() }).unwrap();
        assert_eq!((mine.words.as_str(), mine.advice.as_str(), mine.builtin.as_deref()), ("tapestry", "Say it plainly.", None));
        assert_eq!(p.pattern_list().unwrap().last(), Some(&mine));
        assert!(p.pattern_save(&Pattern { words: " ; ".into(), advice: "x".into(), ..Default::default() }).is_err());
        assert!(p.pattern_save(&Pattern { words: "x".into(), advice: "  ".into(), ..Default::default() }).is_err());
        p.pattern_delete(mine.id.unwrap()).unwrap();
        assert_eq!(p.pattern_list().unwrap().len(), PATTERNS.len());
    }

    #[test]
    fn a_course_has_the_built_in_checks_and_its_own() {
        let (_d, p) = temp();
        let all = p.check_list().unwrap();
        assert_eq!(all.len(), crate::grammar::BUILTIN.len());
        let gr017 = p.comment_list().unwrap().into_iter().find(|c| c.catalog_id.as_deref() == Some("GR-017")).unwrap().id;
        assert_eq!((all[0].builtin.as_deref(), all[0].comment_id, all[0].enabled), (Some("this-then-verb"), gr017, true));
        // Switched off, it stays off when the course is opened again.
        p.check_save(&crate::grammar::Check { enabled: false, ..all[0].clone() }).unwrap();
        p.checks_seed().unwrap();
        assert!(!p.check_list().unwrap()[0].enabled);
        assert!(p.check_delete(all[0].id.unwrap()).is_err());
        let mine = p.check_save(&crate::grammar::Check { kind: "phrase".into(), words: " utilize ".into(), comment_id: gr017, enabled: true, ..Default::default() }).unwrap();
        assert_eq!((mine.words.as_str(), mine.builtin.as_deref()), ("utilize", None));
        assert!(p.check_save(&crate::grammar::Check { kind: "phrase".into(), words: " ; ".into(), ..Default::default() }).is_err());
        assert!(p.check_save(&crate::grammar::Check { kind: "nowhere".into(), words: "x".into(), ..Default::default() }).is_err());
        p.check_delete(mine.id.unwrap()).unwrap();
        assert_eq!(p.check_list().unwrap().len(), crate::grammar::BUILTIN.len());
    }

    #[test]
    fn purge_leaves_no_names_on_disk() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("course");
        let mut p = Project::create(&dir, "C").unwrap();
        let r = p.rubric_save(&sample_rubric()).unwrap();
        let a = p.assignment_create("A", r.id).unwrap();
        let name = "Zebulon Quizzically";
        let s = p.student_save(&Student { name: name.into(), email: "zq@example.edu".into(), ..Default::default() }).unwrap();
        let src = d.path().join("zq-paper.txt");
        std::fs::write(&src, "my paper").unwrap();
        p.work_add(a.id, s, &src).unwrap();
        p.grade_set_comment(a.id, s, r.criteria[1].id.unwrap(), 0, "Well done, Zebulon Quizzically").unwrap();
        p.comment_save(&Comment { text: "Library comment stays".into(), ..Default::default() }).unwrap();
        assert_eq!(p.purge().unwrap(), 1);
        assert!(p.student_list().unwrap().is_empty());
        assert_eq!(p.comment_list().unwrap().iter().filter(|c| c.catalog_id.is_none()).count(), 1);
        assert_eq!(p.rubric_list().unwrap().len(), 1);
        drop(p);
        // No file anywhere in the course folder holds the name.
        let mut stack = vec![dir.clone()];
        while let Some(x) = stack.pop() {
            for e in std::fs::read_dir(&x).unwrap().flatten() {
                let path = e.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    let hay = String::from_utf8_lossy(&bytes);
                    assert!(!hay.contains("Zebulon") && !hay.contains("zq@example"), "{} still holds student data", path.display());
                    assert!(!path.to_string_lossy().contains("zq-paper"));
                }
            }
        }
    }

    #[test]
    fn committed_writes_survive_without_close() {
        // A force-quit is modelled by leaking the connection (no clean close, no checkpoint) and opening the file again.
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("course");
        let mut p = Project::create(&dir, "X").unwrap();
        let r = p.rubric_save(&sample_rubric()).unwrap();
        let a = p.assignment_create("A", r.id).unwrap();
        let s = p.student_save(&Student { name: "D".into(), ..Default::default() }).unwrap();
        let c1 = r.criteria[1].id.unwrap();
        p.grade_set_score(a.id, s, c1, 0, None, Some(11_000)).unwrap();
        p.grade_set_comment(a.id, s, c1, 0, "typed so far").unwrap();
        std::mem::forget(p);
        let p = Project::open(&dir).unwrap();
        let g = p.grade_get(a.id, s).unwrap();
        assert_eq!(g.rows[0].score, Some(11_000));
        assert_eq!(g.rows[0].comment, "typed so far");
    }
}
