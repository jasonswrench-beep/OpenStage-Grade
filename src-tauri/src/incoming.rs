// SPDX-License-Identifier: Apache-2.0
//! Student papers coming in: single files, whole folders, and the .zip downloads learning management systems make. A .zip is read
//! where it is; nothing is unpacked to disk, so a locked course never has an unsealed copy lying about. Each paper found becomes an
//! `Incoming` the window can show, match to a student, or hand back to be added.

use crate::project::{err, Result};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The file types the grading screen can show.
pub const WORK_EXTS: &[&str] = &[
    "docx", "pdf", "txt", "md", "png", "jpg", "jpeg", "gif", "webp", "mp3", "m4a", "aac", "wav", "ogg", "oga", "opus", "flac", "mp4", "m4v", "webm", "mov",
];

/// Largest single paper read from a .zip (uncompressed). Anything bigger is left out rather than filling memory.
const MAX_ENTRY: u64 = 1024 * 1024 * 1024;

/// One student paper found in what the instructor picked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Incoming {
    /// The file, or the .zip it sits in.
    pub path: String,
    /// The paper's path inside the .zip, if it came from one.
    pub entry: Option<String>,
    /// What the instructor sees: the path inside the .zip or the picked folder, or the file name.
    pub label: String,
}

impl Incoming {
    /// The paper's own file name, as it will be kept.
    pub fn file_name(&self) -> String {
        self.label.rsplit(['/', '\\']).next().unwrap_or(&self.label).to_string()
    }

    /// The text matched against the roster: the label without its extension, so folder names (one per student in some systems) count.
    pub fn match_text(&self) -> String {
        let l = self.label.replace('\\', "/");
        match l.rfind('.') {
            Some(i) if i > l.rfind('/').map_or(0, |s| s + 1) => l[..i].to_lowercase(),
            _ => l.to_lowercase(),
        }
    }

    /// The paper's bytes, read from the file or from inside the .zip.
    pub fn read(&self) -> Result<Vec<u8>> {
        match &self.entry {
            None => std::fs::read(&self.path).map_err(|e| format!("{} could not be read: {e}", self.label)),
            Some(entry) => {
                let f = std::fs::File::open(&self.path).map_err(|e| format!("{} could not be opened: {e}", self.path))?;
                let mut z = zip::ZipArchive::new(f).map_err(|e| format!("{} is not a .zip file that can be read: {e}", self.path))?;
                let mut e = z.by_name(entry).map_err(|e| format!("{entry} is no longer in {}: {e}", self.path))?;
                if e.size() > MAX_ENTRY {
                    return Err(format!("{entry} is too large to add."));
                }
                let mut out = Vec::with_capacity(e.size() as usize);
                e.by_ref().take(MAX_ENTRY + 1).read_to_end(&mut out).map_err(err)?;
                Ok(out)
            }
        }
    }
}

fn ext_of(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Files a system or the computer adds that are never student work: Mac resource forks, folder settings, lock files.
fn is_junk(name: &str) -> bool {
    let n = name.replace('\\', "/");
    n.split('/').any(|part| part == "__MACOSX" || part.starts_with('.'))
        || n.rsplit('/').next().is_some_and(|f| f.starts_with("~$") || f.eq_ignore_ascii_case("thumbs.db") || f.eq_ignore_ascii_case("desktop.ini"))
}

fn is_work(name: &str) -> bool {
    !is_junk(name) && WORK_EXTS.contains(&ext_of(name).as_str())
}

/// Everything gradable in the picked files, folders and .zip files, in a steady order. `skipped` gets what was left out and why.
pub fn expand(picked: &[String], skipped: &mut Vec<String>) -> Result<Vec<Incoming>> {
    let mut out = Vec::new();
    for p in picked {
        let path = PathBuf::from(p);
        if path.is_dir() {
            let mut files = Vec::new();
            walk(&path, &mut files)?;
            files.sort();
            for f in files {
                let rel = f.strip_prefix(&path).unwrap_or(&f).to_string_lossy().replace('\\', "/");
                if ext_of(&rel) == "zip" {
                    out.extend(zip_entries(&f, skipped)?);
                } else if is_work(&rel) {
                    out.push(Incoming { path: f.to_string_lossy().into_owned(), entry: None, label: rel });
                } else if !is_junk(&rel) {
                    skipped.push(format!("{rel} (not a kind of file the app can show)"));
                }
            }
        } else if ext_of(p) == "zip" {
            out.extend(zip_entries(&path, skipped)?);
        } else {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone());
            out.push(Incoming { path: p.clone(), entry: None, label: name });
        }
    }
    Ok(out)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for e in std::fs::read_dir(dir).map_err(|e| format!("{} could not be read: {e}", dir.display()))? {
        let e = e.map_err(err)?;
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "__MACOSX" {
            continue;
        }
        let ft = e.file_type().map_err(err)?;
        if ft.is_dir() {
            walk(&p, out)?;
        } else if ft.is_file() {
            out.push(p);
        }
    }
    Ok(())
}

fn zip_entries(path: &Path, skipped: &mut Vec<String>) -> Result<Vec<Incoming>> {
    let f = std::fs::File::open(path).map_err(|e| format!("{} could not be opened: {e}", path.display()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("{} is not a .zip file that can be read: {e}", path.display()))?;
    let mut out = Vec::new();
    for i in 0..z.len() {
        let e = z.by_index(i).map_err(err)?;
        if e.is_dir() {
            continue;
        }
        let name = match e.name() {
            Ok(n) => n.to_string(),
            Err(_) => {
                skipped.push(format!("A file in {} whose name could not be read", path.display()));
                continue;
            }
        };
        if is_junk(&name) {
            continue;
        }
        if !is_work(&name) {
            skipped.push(format!("{name} (not a kind of file the app can show)"));
        } else if e.size() > MAX_ENTRY {
            skipped.push(format!("{name} (too large)"));
        } else {
            out.push(Incoming { path: path.to_string_lossy().into_owned(), entry: Some(name.clone()), label: name });
        }
    }
    out.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(out)
}

/// A readable student label for a paper when there is no roster (quick grade), from the names learning management systems give:
///
/// - Canvas: `smithjane_12345_67890_essay.docx` (or with `_LATE_`) gives "smithjane".
/// - D2L Brightspace: `123-456 - Jane Smith - Dec 9, 2026 1015 AM - essay.docx` gives "Jane Smith".
/// - Moodle: a folder `Jane Smith_1234_assignsubmission_file_` gives "Jane Smith".
/// - Blackboard: `Essay 1_jsmith_attempt_2026-12-09-10-15-00_essay.docx` gives "jsmith".
///
/// Otherwise a paper inside a folder is labelled by the folder (one folder per student), and a loose paper by its file name, with
/// underscores read as spaces.
pub fn student_label(inc: &Incoming) -> String {
    let label = inc.label.replace('\\', "/");
    let parts: Vec<&str> = label.split('/').filter(|s| !s.is_empty()).collect();
    let file = parts.last().copied().unwrap_or("");
    let stem = match file.rfind('.') {
        Some(i) if i > 0 => &file[..i],
        _ => file,
    };
    // Moodle: the student's folder.
    for part in &parts {
        if let Some(i) = part.find("_assignsubmission") {
            if let Some(name) = strip_trailing_id(&part[..i]) {
                return tidy(name);
            }
        }
    }
    // D2L: "number - Name - date - file".
    let dashed: Vec<&str> = stem.split(" - ").collect();
    if dashed.len() >= 3 && dashed[0].chars().all(|c| c.is_ascii_digit() || c == '-') && !dashed[1].trim().is_empty() {
        return tidy(dashed[1]);
    }
    // Blackboard: "assignment_username_attempt_...".
    if let Some(i) = stem.find("_attempt_") {
        if let Some(user) = stem[..i].rsplit('_').next().filter(|u| !u.is_empty()) {
            return user.to_string();
        }
    }
    // Canvas: "name_[late_]userid_submissionid_file".
    let toks: Vec<&str> = stem.split('_').collect();
    if toks.len() >= 3 {
        let mut i = 1;
        if toks[i].eq_ignore_ascii_case("late") {
            i += 1;
        }
        let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        if i + 1 < toks.len() && digits(toks[i]) && digits(toks[i + 1]) && !toks[0].is_empty() {
            return toks[0].to_string();
        }
    }
    // One folder per student.
    if parts.len() >= 2 {
        return tidy(parts[parts.len() - 2]);
    }
    tidy(stem)
}

/// "Jane Smith_1234" without the trailing number, if there is a name before it.
fn strip_trailing_id(s: &str) -> Option<&str> {
    let s = s.trim_end_matches('_');
    let name = match s.rfind('_') {
        Some(i) if s[i + 1..].chars().all(|c| c.is_ascii_digit()) => &s[..i],
        _ => s,
    };
    (!name.trim().is_empty()).then_some(name)
}

fn tidy(s: &str) -> String {
    let t = s.replace('_', " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        "Untitled paper".into()
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn inc(label: &str) -> Incoming {
        Incoming { path: String::new(), entry: None, label: label.into() }
    }

    #[test]
    fn labels_from_lms_names() {
        assert_eq!(student_label(&inc("smithjane_12345_67890_essay.docx")), "smithjane");
        assert_eq!(student_label(&inc("smithjane_LATE_12345_67890_essay.docx")), "smithjane");
        assert_eq!(student_label(&inc("123-456 - Jane Smith - Dec 9, 2026 1015 AM - essay.docx")), "Jane Smith");
        assert_eq!(student_label(&inc("Jane Smith_1234_assignsubmission_file_/essay.docx")), "Jane Smith");
        assert_eq!(student_label(&inc("Essay 1_jsmith_attempt_2026-12-09-10-15-00_essay.docx")), "jsmith");
        assert_eq!(student_label(&inc("Period 2/Jane Smith/draft.docx")), "Jane Smith");
        assert_eq!(student_label(&inc("paper_07.pdf")), "paper 07");
        assert_eq!(student_label(&inc("Student 14.docx")), "Student 14");
    }

    #[test]
    fn match_text_keeps_folders_and_drops_the_extension() {
        assert_eq!(inc("Jane Smith_1234_assignsubmission_file_/essay.docx").match_text(), "jane smith_1234_assignsubmission_file_/essay");
        assert_eq!(inc("v1.2/readme").match_text(), "v1.2/readme");
    }

    #[test]
    fn folders_and_zips_are_expanded_and_junk_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("Jane Smith");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("essay.docx"), b"x").unwrap();
        std::fs::write(sub.join("notes.exe"), b"x").unwrap();
        std::fs::write(dir.path().join("~$essay.docx"), b"x").unwrap();
        let zpath = dir.path().join("submissions.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zpath).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("smithjane_1_2_essay.docx", o).unwrap();
            z.write_all(b"paper one").unwrap();
            z.start_file("__MACOSX/._smithjane_1_2_essay.docx", o).unwrap();
            z.write_all(b"junk").unwrap();
            z.start_file("index.html", o).unwrap();
            z.write_all(b"junk").unwrap();
            z.finish().unwrap();
        }
        let mut skipped = Vec::new();
        let found = expand(&[dir.path().to_string_lossy().into_owned()], &mut skipped).unwrap();
        let labels: Vec<&str> = found.iter().map(|f| f.label.as_str()).collect();
        assert_eq!(labels, vec!["Jane Smith/essay.docx", "smithjane_1_2_essay.docx"]);
        assert_eq!(skipped.len(), 2, "{skipped:?}");
        let from_zip = &found[1];
        assert_eq!(from_zip.read().unwrap(), b"paper one");
        assert_eq!(from_zip.file_name(), "smithjane_1_2_essay.docx");
    }
}
