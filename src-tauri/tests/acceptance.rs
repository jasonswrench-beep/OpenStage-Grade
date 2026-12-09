// SPDX-License-Identifier: Apache-2.0
//! The specification's acceptance tests, as far as they can run without a person at the keyboard.
//!
//! | Acceptance test in the specification                          | Where it is checked                                              |
//! |---------------------------------------------------------------|------------------------------------------------------------------|
//! | No network traffic, with the network off or blocked          | `no_network_code_in_the_app` (here), plus the page's CSP         |
//! | A library comment is inserted byte for byte                   | `project::tests::level_fills_library_comment_verbatim`, and the  |
//! |                                                               | real-app run (`tests/e2e/real-app.mjs`) for the grading screen   |
//! | Totals match hand arithmetic, with sub-rows and rounding      | `score::tests::*`, `project::tests::rubric_round_trip_and_grading`|
//! | An annotated .docx rejects back to the original text          | `annotate::tests::comments_and_fixes_reject_back_to_the_original`|
//! | The PDF form matches the template and is tagged               | `pdf::tests::renders_tagged_pdf`, `export::tests::*`             |
//! | Force-quitting during grading loses no scores or comments     | `force_quit_loses_nothing` (here: a real process, really killed) |
//! | A purged course leaves no student names or files on disk      | `project::tests::purge_leaves_no_names_on_disk`                  |
//!
//! Also here: a paper typed one paragraph per line keeps its paragraphs all the way through the APA 7 review (found in the first
//! real-app run, 2026-12-08).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use grade::project::{Criterion, Level, Project, Rubric, Student, Subrow};

fn rubric() -> Rubric {
    let lv = |label: &str, score: i64| Level { id: None, label: label.into(), score, description: format!("{label} work") };
    Rubric {
        id: None,
        name: "Paper".into(),
        weighted: false,
        criteria: vec![
            Criterion {
                id: None,
                title: "Evidence".into(),
                description: String::new(),
                max: 10_000,
                weight: None,
                levels: vec![],
                subrows: vec![
                    Subrow { id: None, letter: "A".into(), title: "Sources".into(), max: 5_000, levels: vec![lv("Strong", 5_000), lv("Weak", 1_500)] },
                    Subrow { id: None, letter: "B".into(), title: "Integration".into(), max: 5_000, levels: vec![lv("Strong", 5_000), lv("Weak", 2_500)] },
                ],
            },
            Criterion { id: None, title: "Style".into(), description: String::new(), max: 5_000, weight: None, levels: vec![lv("Clean", 5_000), lv("Rough", 3_000)], subrows: vec![] },
        ],
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Force-quit

/// The child half of `force_quit_loses_nothing`: grades one student the way the commands do, says READY, then waits to be killed.
/// It does nothing unless the parent test started it.
#[test]
fn force_quit_child() {
    let Some(dir) = std::env::var_os("OSG_FORCE_QUIT_DIR") else { return };
    let dir = PathBuf::from(dir);
    let mut p = Project::create(&dir, "Force quit").unwrap();
    let r = p.rubric_save(&rubric()).unwrap();
    let a = p.assignment_create("Paper 1", r.id).unwrap();
    let s = p.student_save(&Student { name: "Rowan Test".into(), ..Default::default() }).unwrap();
    let ev = &r.criteria[0];
    p.grade_set_score(a.id, s, ev.id.unwrap(), ev.subrows[0].id.unwrap(), ev.subrows[0].levels[1].id, None).unwrap();
    p.grade_set_score(a.id, s, ev.id.unwrap(), ev.subrows[1].id.unwrap(), None, Some(4_250)).unwrap();
    p.grade_set_comment(a.id, s, ev.id.unwrap(), ev.subrows[1].id.unwrap(), "Typed a moment before the crash \u{2014} keep me.").unwrap();
    p.grade_set_additional(a.id, s, "Additional comments, also just typed.").unwrap();
    println!("READY");
    std::io::Write::flush(&mut std::io::stdout()).unwrap();
    // The project stays open with no clean close, as in a real crash.
    std::thread::sleep(std::time::Duration::from_secs(120));
    panic!("the parent test should have killed this process");
}

#[test]
fn force_quit_loses_nothing() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("course");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "force_quit_child", "--nocapture", "--test-threads=1"])
        .env("OSG_FORCE_QUIT_DIR", &dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut ready = false;
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        if line.unwrap().contains("READY") {
            ready = true;
            break;
        }
    }
    assert!(ready, "the grading process did not get as far as saving");
    // TerminateProcess on Windows, SIGKILL elsewhere: no chance to tidy up.
    child.kill().unwrap();
    child.wait().unwrap();

    let p = Project::open(&dir).unwrap();
    let a = p.assignment_list().unwrap().remove(0);
    let s = p.student_list().unwrap().remove(0).id.unwrap();
    let g = p.grade_get(a.id, s).unwrap();
    let scores: Vec<Option<i64>> = g.rows.iter().map(|r| r.score).collect();
    assert_eq!(scores, vec![Some(1_500), Some(4_250)]);
    assert_eq!(g.rows[1].comment, "Typed a moment before the crash \u{2014} keep me.");
    assert_eq!(g.additional, "Additional comments, also just typed.");
    assert_eq!(g.total.unwrap().value, 5_750);
}

// ---------------------------------------------------------------------------------------------------------------------------------
// No network

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn files_under(dir: &Path, ext: &[&str], out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            files_under(&p, ext, out);
        } else if p.extension().is_some_and(|x| ext.contains(&x.to_string_lossy().as_ref())) {
            out.push(p);
        }
    }
}

/// The app holds no code that could send anything: no network calls in the page, no sockets or HTTP library in the Rust side, a
/// window policy that allows only the app itself, and curl run only by the model download in ai.rs.
#[test]
fn no_network_code_in_the_app() {
    let root = repo();

    let mut page = Vec::new();
    files_under(&root.join("src"), &["ts", "js"], &mut page);
    assert!(!page.is_empty());
    for f in &page {
        let text = std::fs::read_to_string(f).unwrap();
        for bad in ["fetch(", "XMLHttpRequest", "WebSocket", "EventSource", "sendBeacon", "navigator.serviceWorker", "import(\"http"] {
            assert!(!text.contains(bad), "{} uses {bad}", f.display());
        }
    }

    let mut rust = Vec::new();
    files_under(&root.join("src-tauri").join("src"), &["rs"], &mut rust);
    for f in &rust {
        let text = std::fs::read_to_string(f).unwrap();
        for bad in ["TcpStream", "UdpSocket", "TcpListener", "reqwest::", "ureq::", "hyper::", "isahc::", "curl::"] {
            assert!(!text.contains(bad), "{} uses {bad}", f.display());
        }
        let runs_curl = text.contains("curl.exe") || text.contains("/usr/bin/curl");
        assert!(!runs_curl || f.ends_with("ai.rs"), "{} runs curl; only the model download in ai.rs may", f.display());
    }

    let conf: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("src-tauri").join("tauri.conf.json")).unwrap()).unwrap();
    let csp = conf["app"]["security"]["csp"].as_str().unwrap();
    let directive = |name: &str| csp.split(';').map(str::trim).find(|d| d.starts_with(name)).unwrap_or_default().to_string();
    assert_eq!(directive("default-src"), "default-src 'self'");
    assert_eq!(directive("connect-src"), "connect-src 'self' ipc: http://ipc.localhost");
    assert!(!csp.contains("https:"), "the window policy allows an outside address: {csp}");

    // No HTTP library is built into the app for this computer's platform. (Tauri lists reqwest for platforms this app does not
    // build for, so the lockfile alone would mislead.)
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    for krate in ["reqwest", "ureq", "hyper", "isahc", "curl"] {
        let out = Command::new(&cargo)
            .args(["tree", "--offline", "-e", "normal", "-i", krate])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap();
        let printed = String::from_utf8_lossy(&out.stdout);
        assert!(printed.trim().is_empty(), "{krate} is built into the app:\n{printed}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Text papers

/// The synthetic clean paper, saved as a Markdown or text file with one paragraph per line and no blank lines, is read as separate
/// paragraphs, so the APA 7 review finds its reference list and reports no citation problems.
#[test]
fn a_clean_paper_typed_one_paragraph_per_line_has_no_citation_findings() {
    let md = std::fs::read_to_string(repo().join("crates/apa7/tests/fixtures/clean_paper.md")).unwrap();
    // As a .txt file would hold it: the same lines, with headings as plain lines.
    let txt: String = md.lines().map(|l| l.trim_start_matches('#').trim_start()).collect::<Vec<_>>().join("
");
    for (markdown, text) in [(true, md.as_str()), (false, txt.as_str())] {
        let paras = grade::work::read_text(text.as_bytes(), markdown);
        assert!(paras.len() > 15, "markdown={markdown}: only {} paragraphs", paras.len());
        let findings = apa7::review(&grade::work::to_apa(&paras));
        let cites: Vec<&str> = findings.iter().filter(|f| f.rule.starts_with("cite.") || f.rule.starts_with("refs.")).map(|f| f.rule).collect();
        assert!(cites.is_empty(), "markdown={markdown}: {cites:?}");
    }
}
