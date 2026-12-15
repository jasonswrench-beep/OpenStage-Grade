// SPDX-License-Identifier: Apache-2.0
//! A private run over a folder of real annotated bibliographies. It writes two kinds of file:
//! `numbers.txt` has paper numbers, counts and rule names only, so it can be shown to someone helping with the program.
//! `report.html` and `paper-key.tsv` have names and text, and are for the instructor alone.
//!
//! BIB_RUN_DIR is the folder that holds `papers`. Run it with all output thrown away, because the PDF library can print letters from a
//! file it does not understand:
//! `$env:BIB_RUN_DIR = '...'; cargo test --lib the_private_stack -- --ignored *> $null`

use super::*;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// File types named in the numbers. Any other is "other", since what follows the last stop in a file name can be anything.
const TYPES: &[&str] = &["docx", "pdf", "txt", "md", "doc", "docm", "dotx", "pages", "rtf", "odt", "zip", "html", "htm", "png", "jpg", "jpeg", "heic", "pptx", "xlsx", "gdoc", "url"];
const READ: &[&str] = &["docx", "pdf", "txt", "md"];

fn type_of(p: &Path) -> &'static str {
    let ext = crate::work::kind_of(p);
    TYPES.iter().find(|t| **t == ext).copied().unwrap_or("other")
}

/// Why a paper could not be read, in words chosen here: the program's own message can hold a path or text.
fn why(ext: &str, bytes: &[u8], message: &str) -> &'static str {
    if bytes.is_empty() {
        "empty file"
    } else if ext == "docx" && bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        "password, or an old Word file renamed"
    } else if message.contains("no text to read") {
        "scan"
    } else if message.contains("password") {
        "password"
    } else if message.contains("letters cannot be read") {
        "letters cannot be decoded"
    } else {
        "unreadable"
    }
}

#[derive(Default)]
struct Paper {
    number: usize,
    name: String,
    ext: &'static str,
    problem: Option<&'static str>,
    paragraphs: Vec<String>,
    /// The text of each piece and whether it was taken as a source.
    pieces: Vec<(String, bool)>,
    sources: usize,
    /// Pieces not taken as sources that have marks of one.
    maybe: Vec<String>,
    /// Sources long enough that an annotation may be joined to them.
    long: usize,
    /// Sources with no annotation before the next source.
    bare: usize,
    findings: Vec<apa7::Finding>,
}

/// A piece not taken as a source that a person should look at: a label with nothing recognised after it, or a source's marks.
fn maybe_source(t: &str) -> bool {
    let t = t.trim();
    let n = words(t);
    let labelled = LABEL.is_match(t) && (4..=60).contains(&n);
    labelled || (n >= 4 && SIGNAL.is_match(t) && (YEAR.is_match(t) || DATE.is_match(t)))
}

fn read_paper(number: usize, name: String, ext: &'static str, bytes: &[u8], checks: &Checks) -> Paper {
    let mut out = Paper { number, name, ext, ..Default::default() };
    let work = || -> std::result::Result<Paper, String> {
        let paras = crate::work::paragraphs_of(ext, bytes)?;
        let d = crate::work::to_apa(&paras);
        let pieces: Vec<(String, bool)> = pieces(&d).iter().map(|p| (piece_text(&d, p), p.source)).filter(|p| !p.0.trim().is_empty()).collect();
        let real = |p: &(String, bool)| p.1 && !LINK.is_match(p.0.trim());
        Ok(Paper {
            sources: sources(&d),
            maybe: pieces.iter().filter(|p| !p.1 && maybe_source(&p.0)).map(|p| p.0.clone()).collect(),
            long: pieces.iter().filter(|p| p.1 && words(&p.0) > 60).count(),
            bare: pieces.windows(2).filter(|w| w[0].1 && real(&w[1])).count() + usize::from(pieces.last().is_some_and(|p| p.1)),
            pieces,
            findings: crate::work::apa_findings(ext, bytes, &apa7::PaperType::default(), checks)?,
            paragraphs: paras.into_iter().map(|p| p.text).collect(),
            ..Default::default()
        })
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
        Ok(Ok(p)) => Paper { number: out.number, name: out.name, ext, ..p },
        Ok(Err(e)) => {
            out.problem = Some(why(ext, bytes, &e));
            out
        }
        Err(_) => {
            out.problem = Some("Grade crashed on it");
            out
        }
    }
}

fn files_in(dir: &Path, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if p.is_dir() {
            files_in(&p, out);
        } else if !name.starts_with("~$") && !name.starts_with('.') && !matches!(name.to_lowercase().as_str(), "desktop.ini" | "thumbs.db") {
            out.push(p);
        }
    }
}

/// Reads `base/papers` and writes the numbers, the report and the key into `base`. An error is one of the fixed texts here.
fn run(base: &Path, checks: &Checks) -> std::result::Result<(), &'static str> {
    use sha2::{Digest, Sha256};
    let papers = base.join("papers");
    let mut files = Vec::new();
    files_in(&papers, &mut files);
    // A paper keeps its number from run to run. New ones are numbered by their contents, so the order says nothing of the names.
    let mut key: HashMap<String, usize> = std::fs::read_to_string(base.join("paper-key.tsv"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t').and_then(|(n, name)| Some((name.to_string(), n.parse().ok()?))))
        .collect();
    let mut next = key.values().max().map_or(1, |n| n + 1);
    let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
    let mut read: Vec<(String, String, &'static str, Vec<u8>)> = Vec::new();
    for f in files {
        let ext = type_of(&f);
        if !READ.contains(&ext) {
            *skipped.entry(ext).or_default() += 1;
            continue;
        }
        let bytes = std::fs::read(&f).map_err(|_| "a paper could not be opened (is it open in Word?)")?;
        let name = f.strip_prefix(&papers).unwrap_or(&f).to_string_lossy().into_owned();
        let hash = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        read.push((hash, name, ext, bytes));
    }
    read.sort();
    let mut same: Vec<(usize, usize)> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut all: Vec<Paper> = Vec::new();
    for (hash, name, ext, bytes) in read {
        let number = *key.entry(name.clone()).or_insert_with(|| {
            next += 1;
            next - 1
        });
        match seen.get(&hash) {
            Some(first) => same.push((number, *first)),
            None => _ = seen.insert(hash, number),
        }
        all.push(read_paper(number, name, ext, &bytes, checks));
    }
    all.sort_by_key(|p| p.number);
    let mut names: Vec<_> = key.iter().collect();
    names.sort_by_key(|x| x.1);
    let key_text: String = names.iter().map(|(name, n)| format!("{n}\t{name}\n")).collect();
    let write = |name: &str, text: String| std::fs::write(base.join(name), text).map_err(|_| "a result file could not be written");
    write("paper-key.tsv", key_text)?;
    write("report.html", report(&all, checks))?;
    write("numbers.txt", numbers(&all, &skipped, &same, checks))
}

fn by_rule<'a>(papers: impl Iterator<Item = &'a Paper>) -> BTreeMap<&'static str, (usize, usize)> {
    let mut out: BTreeMap<&'static str, (usize, usize)> = BTreeMap::new();
    for p in papers {
        let mut mine: BTreeMap<&'static str, usize> = BTreeMap::new();
        for f in &p.findings {
            *mine.entry(f.rule).or_default() += 1;
        }
        for (rule, n) in mine {
            let e = out.entry(rule).or_default();
            *e = (e.0 + n, e.1 + 1);
        }
    }
    out
}

/// Counts, rule names and words written here. Nothing from a paper or its file name goes in.
fn numbers(all: &[Paper], skipped: &BTreeMap<&str, usize>, same: &[(usize, usize)], checks: &Checks) -> String {
    let mut s = String::new();
    let off: Vec<&str> = PARTS.iter().copied().filter(|p| checks.off.iter().any(|o| o == p)).collect();
    _ = writeln!(s, "APA 7 student paper, annotated: {}, parts off: {}", checks.annotated, if off.is_empty() { "none".into() } else { off.join(", ") });
    _ = writeln!(s, "Papers: {}", all.len());
    for (t, n) in skipped {
        _ = writeln!(s, "Not taken by Grade: {n} of type {t}");
    }
    for (a, b) in same {
        _ = writeln!(s, "Paper {a} is the same file as Paper {b}");
    }
    _ = writeln!(s, "\nnumber | type | read | paragraphs | sources | maybe missed | over 60 words | no annotation | suggestions");
    for p in all {
        _ = match p.problem {
            Some(why) => writeln!(s, "Paper {} | {} | {why}", p.number, p.ext),
            None => {
                let filled = p.paragraphs.iter().filter(|t| !t.trim().is_empty()).count();
                writeln!(s, "Paper {} | {} | yes | {filled} | {} | {} | {} | {} | {}", p.number, p.ext, p.sources, p.maybe.len(), p.long, p.bare, p.findings.len())
            }
        };
    }
    for p in all.iter().filter(|p| !p.findings.is_empty()) {
        let list: Vec<String> = by_rule(std::iter::once(p)).iter().map(|(r, n)| format!("{r} {}", n.0)).collect();
        _ = writeln!(s, "{}Paper {}: {}", if p.number == all[0].number { "\n" } else { "" }, p.number, list.join(", "));
    }
    _ = writeln!(s, "\nWhy lines that look like sources were not counted: words; words before the date; yes (1) or no (0) for each mark");
    for p in all {
        for (i, (t, _)) in p.pieces.iter().enumerate().filter(|(_, x)| !x.1 && maybe_source(&x.0)) {
            let beside = |j: Option<usize>| {
                j.and_then(|j| p.pieces.get(j)).map_or("none".to_string(), |(t, source)| {
                    let t = t.trim();
                    let yes = [*source, DATE.is_match(t), INITIALS.is_match(t), NAMES.is_match(t), SIGNAL.is_match(t), t.ends_with(['.', '!', '?', ')']), t.chars().next().is_some_and(char::is_uppercase)];
                    format!("{} words {}", words(t), yes.iter().map(|b| if *b { '1' } else { '0' }).collect::<String>())
                })
            };
            _ = writeln!(s, "Paper {} | {} | {} | before: {} | after: {}", p.number, p.ext, marks(t), beside(i.checked_sub(1)), beside(Some(i + 1)));
        }
    }
    let word = || all.iter().filter(|p| p.ext == "docx" && p.problem.is_none());
    let pdf = || all.iter().filter(|p| p.ext == "pdf" && p.problem.is_none());
    let (w, d, t) = (by_rule(word()), by_rule(pdf()), by_rule(all.iter()));
    _ = writeln!(s, "\nrule | all (papers) | Word (papers) | PDF (papers)");
    for (rule, n) in &t {
        let of = |m: &BTreeMap<&str, (usize, usize)>| m.get(rule).map_or("0".into(), |x| format!("{} ({})", x.0, x.1));
        _ = writeln!(s, "{rule} | {} ({}) | {} | {}", n.0, n.1, of(&w), of(&d));
    }
    for (label, n, sources) in [("Word", word().count(), word().map(|p| p.sources).sum::<usize>()), ("PDF", pdf().count(), pdf().map(|p| p.sources).sum())] {
        _ = writeln!(s, "{label}: {n} read, {sources} sources");
    }
    s
}

/// The marks of a source in a line, as counts and yes or no only.
fn marks(text: &str) -> String {
    let t = text.trim();
    let t = t[LABEL.find(t).map_or(0, |m| m.end())..].trim_start();
    let date = DATE.find(t);
    let before = date.map_or("", |d| t[..d.start()].trim_end());
    let on = |b: bool| u8::from(b);
    // The first three words of the line, as: letters in each (3 for more), then the code of what ends it (0 for a letter).
    let opening: Vec<String> = t.split_whitespace().take(3).map(|w| format!("{}+{}", w.chars().filter(|c| c.is_alphabetic()).count().min(3), w.chars().last().filter(|c| !c.is_alphanumeric()).map_or(0, |c| c as u32))).collect();
    // Marks in the names or the line's first words that are not letters or ordinary punctuation.
    let head: String = if before.is_empty() { t.chars().take(60).collect() } else { before.to_string() };
    let mut odd: Vec<u32> = head.chars().filter(|c| !c.is_alphanumeric() && !" .,&".contains(*c)).map(|c| c as u32).collect();
    odd.sort_unstable();
    odd.dedup();
    let year = YEAR.find(t).map_or(0, |y| words(&t[..y.start()]) + 1);
    format!(
        "opening {opening:?}, odd {odd:?}, year is word {year}, words {}, before date {}, label {}, date {}, stop before date {}, stop after date {}, stops inside names {}, initials {}, names {}, signal {}, link {}, opens with capital {}, opens with digit {}, opens with opener {}, line breaks {}, source after first stop {}",
        words(t),
        words(before),
        on(LABEL.is_match(text.trim())),
        on(date.is_some()),
        on(before.ends_with('.')),
        on(date.is_some_and(|d| t[d.end()..].trim_start().starts_with('.'))),
        before.matches(". ").count(),
        on(INITIALS.is_match(t)),
        on(NAMES.is_match(t)),
        on(SIGNAL.is_match(t)),
        on(t.contains("http") || t.contains("doi")),
        on(t.chars().next().is_some_and(char::is_uppercase)),
        on(t.chars().next().is_some_and(|c| c.is_ascii_digit())),
        on(OPENERS.contains(&t.split([',', ' ']).next().unwrap_or(""))),
        t.matches('\n').count(),
        on(t.match_indices(". ").any(|(i, _)| INITIALS.is_match(&t[i + 2..]) && DATE.find(&t[i + 2..]).is_some_and(|d| words(&t[i + 2..i + 2 + d.start()]) <= 25))),
    )
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\n', "<br>")
}

fn report(all: &[Paper], checks: &Checks) -> String {
    let mut s = String::from(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Annotated bibliographies: what Grade found</title><style>\
         body{font:16px/1.5 system-ui,sans-serif;max-width:60rem;margin:2rem auto;padding:0 1rem;color:#1a1a1a;background:#fff}\
         h2{margin-top:3rem;border-top:2px solid #555;padding-top:1rem}li{margin:.5rem 0}mark{background:#ffe58a}\
         table{border-collapse:collapse}td,th{border:1px solid #777;padding:.25rem .6rem;text-align:left}code{color:#444}</style></head><body>\
         <h1>Annotated bibliographies: what Grade found</h1>\
         <p><strong>Private.</strong> This file has student names and text. It stays in this folder and is not for sharing.</p>",
    );
    _ = write!(s, "<p>Read as APA 7 student papers{}.{}</p>", if checks.annotated { " and annotated bibliographies" } else { "" }, if checks.off.is_empty() { String::new() } else { format!(" Not checked: {}.", esc(&checks.off.join(", "))) });
    s.push_str("<table><thead><tr><th scope=\"col\">Paper</th><th scope=\"col\">File</th><th scope=\"col\">Sources</th><th scope=\"col\">Suggestions</th></tr></thead><tbody>");
    for p in all {
        let (a, b) = p.problem.map_or((p.sources.to_string(), p.findings.len().to_string()), |w| (format!("Not read: {w}"), String::new()));
        _ = write!(s, "<tr><th scope=\"row\"><a href=\"#p{0}\">Paper {0}</a></th><td>{1}</td><td>{a}</td><td>{b}</td></tr>", p.number, esc(&p.name));
    }
    s.push_str("</tbody></table>");
    for p in all {
        _ = write!(s, "<h2 id=\"p{0}\">Paper {0}: {1}</h2>", p.number, esc(&p.name));
        if let Some(w) = p.problem {
            _ = write!(s, "<p>Grade could not read it: {w}.</p>");
            continue;
        }
        _ = write!(s, "<h3>Sources Grade recognised ({})</h3><ol>", p.sources);
        for (t, _) in p.pieces.iter().filter(|x| x.1 && !LINK.is_match(x.0.trim())) {
            _ = write!(s, "<li>{}</li>", esc(t));
        }
        s.push_str("</ol>");
        if !p.maybe.is_empty() {
            _ = write!(s, "<h3>Not counted as sources, but worth a look ({})</h3><ul>", p.maybe.len());
            for t in &p.maybe {
                _ = write!(s, "<li>{}</li>", esc(t));
            }
            s.push_str("</ul>");
        }
        _ = write!(s, "<h3>Suggestions ({})</h3><ol>", p.findings.len());
        for f in &p.findings {
            _ = write!(s, "<li>{} <code>{}</code>", esc(&f.message), f.rule);
            if let Some(t) = f.paragraph.and_then(|i| p.paragraphs.get(i)) {
                let c: Vec<char> = t.chars().collect();
                let a = f.start.unwrap_or(0).min(c.len());
                let b = f.end.unwrap_or(a).clamp(a, c.len());
                let part = |x: &[char]| esc(&x.iter().collect::<String>());
                let (from, to) = (a.saturating_sub(120), (b + 120).min(c.len()));
                _ = write!(s, "<br>{}{}<mark>{}</mark>{}{}", if from > 0 { "..." } else { "" }, part(&c[from..a]), part(&c[a..b]), part(&c[b..to]), if to < c.len() { "..." } else { "" });
            }
            s.push_str("</li>");
        }
        s.push_str("</ol>");
    }
    s.push_str("</body></html>");
    s
}

fn settings() -> Checks {
    Checks { off: vec!["layout".into(), "title".into()], annotated: true }
}

#[test]
#[ignore]
fn the_private_stack() {
    // A crash's own message can hold text from the paper.
    std::panic::set_hook(Box::new(|_| {}));
    let base = std::env::var("BIB_RUN_DIR").expect("set BIB_RUN_DIR to the folder that holds papers");
    let base = Path::new(&base);
    // So that old numbers are never taken for new ones.
    _ = std::fs::remove_file(base.join("numbers.txt"));
    if let Err(e) = run(base, &settings()) {
        _ = std::fs::write(base.join("numbers.txt"), format!("The run stopped: {e}.\n"));
        panic!("stopped");
    }
}

#[test]
fn the_numbers_hold_no_names_and_no_text() {
    let tmp = tempfile::tempdir().unwrap();
    let papers = tmp.path().join("papers");
    std::fs::create_dir_all(papers.join("Quillfeather late")).unwrap();
    let lines = [
        "Zanzibar Topic",
        "Citation: Quillfeather, R. T. (2021). Marmalade and memory. Journal of Sample Studies, 12(3), 45-60. doi:10.1234/abcd",
        "Summary:",
        "Quillfeather (2021) studied students. Vandersnoot (2017) is not listed.",
        "Citation: Wobblethorpe, M., and Baker, L. (2019). Naps. Sample Press.",
        "This book explains marmalade.",
        "Citation: an article about marmalade with no author",
    ];
    let body: String = lines.iter().map(|l| format!("<w:p><w:r><w:t>{l}</w:t></w:r></w:p>")).collect();
    crate::work::tests::make_docx(&papers.join("Quillfeather_Zelda_bib.docx"), &body, "");
    std::fs::copy(papers.join("Quillfeather_Zelda_bib.docx"), papers.join("Quillfeather late").join("copy.docx")).unwrap();
    let at: Vec<(f32, f32, &str)> = lines.iter().enumerate().filter(|(i, _)| *i != 1).map(|(i, l)| (72.0, 72.0 + 28.0 * i as f32, *l)).collect();
    std::fs::write(papers.join("Wobblethorpe.pdf"), crate::pdf_text::tests::pdf(&[at])).unwrap();
    std::fs::write(papers.join("Vandersnoot scan.pdf"), crate::pdf_text::tests::pdf(&[vec![]])).unwrap();
    std::fs::write(papers.join("Vandersnoot.docx"), b"marmalade").unwrap();
    std::fs::write(papers.join("Vandersnoot old.docx"), [0xd0, 0xcf, 0x11, 0xe0, 1]).unwrap();
    std::fs::write(papers.join("essay.Zelda Quillfeather"), b"marmalade").unwrap();
    std::fs::write(papers.join("Zelda.pages"), b"marmalade").unwrap();
    std::fs::write(papers.join("~$illfeather.docx"), b"lock").unwrap();

    run(tmp.path(), &settings()).unwrap();
    let file = |n: &str| std::fs::read_to_string(tmp.path().join(n)).unwrap();
    let n = file("numbers.txt");
    for word in ["quill", "zelda", "wobble", "vander", "marmalade", "zanzibar", "naps", "baker", "sample", "copy", "late", "10.1234", "essay", "2021", "2017", "2019"] {
        assert!(!n.to_lowercase().contains(word), "{word} in:\n{n}");
    }
    for s in ["Papers: 6", "1 of type pages", "1 of type other", "| docx | yes | 7 | 2 | 1 | 0 | 0 | 4", "| pdf | yes | 5 | 1 | 1 |", "| pdf | scan", "| docx | unreadable", "| docx | password, or", "is the same file as", "ref.doi-format 1", "cite.missing-reference"] {
        assert!(n.contains(s), "{s} not in:\n{n}");
    }
    let r = file("report.html");
    for s in ["Quillfeather_Zelda_bib.docx", "Marmalade and memory", "<mark>", "an article about marmalade"] {
        assert!(r.contains(s), "{s} not in the report");
    }
    // Numbers stay with their papers when more arrive.
    let before = file("paper-key.tsv");
    std::fs::copy(papers.join("Wobblethorpe.pdf"), papers.join("Another.pdf")).unwrap();
    run(tmp.path(), &settings()).unwrap();
    assert!(file("paper-key.tsv").starts_with(&before) && file("paper-key.tsv").contains("7\tAnother.pdf"));
}
