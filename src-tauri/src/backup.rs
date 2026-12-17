// SPDX-License-Identifier: Apache-2.0
//! Copies of a course kept in case something goes wrong. A backup the instructor asks for is an ordinary course folder with the date in
//! its name: the project file and every student file, so it is opened like any course. Grade also keeps one copy of the project file
//! from just before a new version updates it, since an older version cannot read the updated one.
//!
//! What is sealed in a locked course is sealed in its copies too. Copies the instructor made are theirs to look after; the one Grade
//! keeps is removed when the course is locked, its passphrase changed, a student removed or the course purged, as it holds the data
//! those steps are meant to clear.

use crate::project::{err, free_name, wipe, Project, Result, DB_NAME, ORIGINALS};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Where the copy from before an update is kept, inside the course folder.
pub const BEFORE_UPDATE: &str = "before-update";

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LastBackup {
    /// As the window gave it, such as "2026-12-16 1015". Empty when there is none.
    pub when: String,
    /// The folder the backup was put in, if it is still there.
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupMade {
    pub path: String,
    /// Student files copied, beside the project file.
    pub files: usize,
}

/// A whole copy of an open database, with its write-ahead log taken in, read back and checked.
fn copy_db(conn: &Connection, to: &Path) -> Result<()> {
    conn.execute("VACUUM INTO ?1", params![to.to_string_lossy()]).map_err(err)?;
    let copy = Connection::open(to).map_err(err)?;
    let ok: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0)).map_err(err)?;
    let version = |c: &Connection| c.pragma_query_value(None, "user_version", |r| r.get::<_, i32>(0)).map_err(err);
    if ok != "ok" || version(&copy)? != version(conn)? {
        return Err("The copy did not match the course.".into());
    }
    Ok(())
}

/// Copies a folder and everything in it, checking each file's size. Returns the number of files.
fn copy_folder(from: &Path, to: &Path) -> Result<usize> {
    std::fs::create_dir_all(to).map_err(err)?;
    let mut n = 0;
    for e in std::fs::read_dir(from).map_err(err)? {
        let e = e.map_err(err)?;
        let target = to.join(e.file_name());
        if e.file_type().map_err(err)?.is_dir() {
            n += copy_folder(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), &target).map_err(err)?;
            if std::fs::metadata(&target).map_err(err)?.len() != e.metadata().map_err(err)?.len() {
                return Err("A student file was not copied whole.".into());
            }
            n += 1;
        }
    }
    Ok(n)
}

/// Called before an older project file is updated: keeps it as it was. Only the newest such copy is kept.
pub(crate) fn before_update(conn: &Connection, dir: &Path, version: i32) -> Result<()> {
    let folder = dir.join(BEFORE_UPDATE);
    let put = || -> Result<()> {
        std::fs::create_dir_all(&folder).map_err(err)?;
        let part = folder.join("unfinished");
        wipe(&part);
        copy_db(conn, &part)?;
        let kept = folder.join(format!("course from before the update (format {version}).osgrade"));
        for old in files_in(&folder).into_iter().filter(|f| *f != part) {
            wipe(&old);
        }
        std::fs::rename(&part, &kept).map_err(err)
    };
    put().map_err(|e| {
        wipe(&folder.join("unfinished"));
        format!("This course needs updating for this version of Grade, and a copy could not be kept first, so nothing was changed. Check that the disk has room. ({e})")
    })
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect()
}

/// The copies kept from before an update.
pub(crate) fn kept_before_update(dir: &Path) -> Vec<PathBuf> {
    files_in(&dir.join(BEFORE_UPDATE))
}

impl Project {
    /// Removes the copy kept from before an update, overwriting it first.
    pub(crate) fn forget_before_update(&self) {
        let folder = self.dir.join(BEFORE_UPDATE);
        for f in files_in(&folder) {
            wipe(&f);
        }
        let _ = std::fs::remove_dir(folder);
    }

    /// Puts a copy of the whole course in a new folder inside `parent`, named for the course and `stamp` ("2026-12-16 1015"). The copy's
    /// own course name says it is a backup. Part-made copies are removed, so a folder with the name is always a whole one.
    pub fn backup(&self, parent: &Path, stamp: &str) -> Result<BackupMade> {
        if !parent.is_dir() {
            return Err("The folder for the backup could not be found. If it is on a drive you take out, plug it in, or choose another folder.".into());
        }
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        if real(parent).starts_with(real(&self.dir)) {
            return Err("Choose a folder outside this course's own folder, so the backup is safe if that folder is lost.".into());
        }
        if self.is_locked() {
            self.clear_left_behind()?;
            let left = self.left_behind()?;
            if !left.is_empty() {
                return Err(format!("The backup was not made, because it would hold readable copies of: {}. Close the program that has them open, then try again.", left.join(", ")));
            }
        }
        let name = self.course_name()?;
        // A backup opened and backed up again is not called a backup twice.
        let name = name.split(" (backup ").next().unwrap_or_default().trim();
        let file_name: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).take(80).collect();
        let target = free_name(parent, format!("{} backup {stamp}", file_name.trim()).trim());
        let part = free_name(parent, &format!("{} (unfinished)", target.file_name().unwrap_or_default().to_string_lossy()));
        std::fs::create_dir(&part).map_err(|e| format!("The backup could not be made in that folder: {e}"))?;
        let made = (|| {
            let db = part.join(DB_NAME);
            copy_db(&self.conn, &db)?;
            {
                let copy = Connection::open(&db).map_err(err)?;
                let day = stamp.split(' ').next().unwrap_or(stamp);
                copy.execute("UPDATE meta SET value = ?1 WHERE key = 'course_name'", params![format!("{name} (backup {day})")]).map_err(err)?;
            }
            let originals = self.dir.join(ORIGINALS);
            let files = if originals.is_dir() { copy_folder(&originals, &part.join(ORIGINALS))? } else { 0 };
            std::fs::rename(&part, &target).map_err(err)?;
            Ok(files)
        })();
        let files = made.map_err(|e: String| {
            let _ = std::fs::remove_dir_all(&part);
            format!("The backup was not made, and your course is unchanged. Check that the disk has room. ({e})")
        })?;
        for (k, v) in [("last_backup", stamp), ("last_backup_folder", &*parent.to_string_lossy())] {
            self.conn.execute("INSERT OR REPLACE INTO meta(key, value) VALUES (?1, ?2)", params![k, v]).map_err(err)?;
        }
        Ok(BackupMade { path: target.to_string_lossy().into_owned(), files })
    }

    pub fn last_backup(&self) -> Result<LastBackup> {
        let get = |k: &str| -> Result<Option<String>> {
            self.conn.query_row("SELECT value FROM meta WHERE key = ?1", params![k], |r| r.get(0)).optional().map_err(err)
        };
        Ok(LastBackup { when: get("last_backup")?.unwrap_or_default(), folder: get("last_backup_folder")?.filter(|f| Path::new(f).is_dir()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Student, FORMAT_VERSION};

    fn course(d: &Path) -> Project {
        let p = Project::create(&d.join("course"), "COMM 101: Fall").unwrap();
        let a = p.assignment_create("Paper 1", None).unwrap();
        let s = p.student_save(&Student { name: "Rin Okafor".into(), ..Default::default() }).unwrap();
        std::fs::write(d.join("okafor.txt"), "A paper about sleep.").unwrap();
        p.work_add(a.id, s, &d.join("okafor.txt")).unwrap();
        p
    }

    fn has(folder: &Path, words: &str) -> bool {
        std::fs::read_dir(folder).unwrap().flatten().any(|e| {
            let p = e.path();
            if p.is_dir() { has(&p, words) } else { std::fs::read(&p).unwrap().windows(words.len()).any(|w| w == words.as_bytes()) }
        })
    }

    #[test]
    fn a_backup_is_a_whole_course_that_opens_by_itself() {
        let d = tempfile::tempdir().unwrap();
        let p = course(d.path());
        let to = d.path().join("usb");
        std::fs::create_dir(&to).unwrap();
        assert_eq!(p.last_backup().unwrap(), LastBackup::default());
        let b = p.backup(&to, "2026-12-16 1015").unwrap();
        assert_eq!(b.files, 1);
        assert!(b.path.ends_with("COMM 101_ Fall backup 2026-12-16 1015"), "{}", b.path);
        assert_eq!(p.last_backup().unwrap().when, "2026-12-16 1015");
        // The course moves on and is even lost; the backup stays as it was.
        let dir = p.dir.clone();
        p.purge().unwrap();
        drop(p);
        std::fs::remove_dir_all(dir).unwrap();
        let q = Project::open(Path::new(&b.path)).unwrap();
        assert_eq!(q.course_name().unwrap(), "COMM 101: Fall (backup 2026-12-16)");
        assert_eq!(q.student_list().unwrap()[0].name, "Rin Okafor");
        let a = q.assignment_list().unwrap().remove(0);
        assert_eq!(q.work_bytes(&q.work_list(a.id).unwrap()[0]).unwrap(), b"A paper about sleep.");
        // Two in the same minute are both kept, and a backup of a backup is named once.
        let (x, y) = (q.backup(&to, "2026-12-17 0900").unwrap(), q.backup(&to, "2026-12-17 0900").unwrap());
        assert_ne!(x.path, y.path);
        assert!(x.path.ends_with("COMM 101_ Fall backup 2026-12-17 0900"), "{}", x.path);
        assert!(!std::fs::read_dir(&to).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("unfinished")));
    }

    #[test]
    fn a_backup_of_a_locked_course_is_locked() {
        let d = tempfile::tempdir().unwrap();
        let mut p = course(d.path());
        p.lock("a long passphrase").unwrap();
        let to = d.path().join("usb");
        std::fs::create_dir(&to).unwrap();
        let b = p.backup(&to, "2026-12-16 1015").unwrap();
        assert!(!has(&to, "Okafor") && !has(&to, "about sleep"));
        assert!(Project::open(Path::new(&b.path)).is_err());
        let q = Project::open_with(Path::new(&b.path), Some("a long passphrase")).unwrap();
        assert_eq!(q.student_list().unwrap()[0].name, "Rin Okafor");
    }

    #[test]
    fn a_backup_that_cannot_be_made_leaves_nothing_behind() {
        let d = tempfile::tempdir().unwrap();
        let p = course(d.path());
        assert!(p.backup(&p.dir.join(ORIGINALS), "2026-12-16 1015").unwrap_err().contains("outside"));
        assert!(p.backup(&d.path().join("gone"), "2026-12-16 1015").is_err());
        assert_eq!(p.last_backup().unwrap(), LastBackup::default());
    }

    #[test]
    fn the_copy_from_before_an_update_is_kept_once_and_cleared_with_student_data() {
        let d = tempfile::tempdir().unwrap();
        let mut p = course(d.path());
        let kept = p.dir.join(BEFORE_UPDATE);
        before_update(&p.conn, &p.dir, 12).unwrap();
        before_update(&p.conn, &p.dir, 13).unwrap();
        let files = files_in(&kept);
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("course from before the update (format 13).osgrade"));
        let v: i32 = Connection::open(&files[0]).unwrap().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(v, FORMAT_VERSION);
        assert!(has(&kept, "Rin Okafor"));
        // It is not part of a backup.
        let to = d.path().join("usb");
        std::fs::create_dir(&to).unwrap();
        assert!(!Path::new(&p.backup(&to, "2026-12-16 1015").unwrap().path).join(BEFORE_UPDATE).exists());
        p.lock("a long passphrase").unwrap();
        assert!(!kept.exists(), "locking leaves no plain copy");
        before_update(&p.conn, &p.dir, 13).unwrap();
        p.change_passphrase("a long passphrase", "another long one").unwrap();
        assert!(!kept.exists(), "the old passphrase opens nothing");
        before_update(&p.conn, &p.dir, 13).unwrap();
        p.student_delete(p.student_list().unwrap()[0].id.unwrap()).unwrap();
        assert!(!kept.exists());
        before_update(&p.conn, &p.dir, 13).unwrap();
        p.purge().unwrap();
        assert!(!kept.exists());
    }
}
