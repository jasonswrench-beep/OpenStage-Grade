// SPDX-License-Identifier: Apache-2.0
//! Rubric import from the files instructors already have: Excel, CSV, Word and PDF. Each file gives one or more tables (a sheet, a
//! Word table, a PDF's text laid out in columns), and each table is read in one of two layouts:
//!
//! - one row per level, with Criterion, Level and Score columns (the grading-workbook layout, and what "Save as Excel" writes); or
//! - the grid most rubrics are printed as: criteria down the left, levels across the top, a description in each cell, with the points
//!   in the level headings ("Exemplary (4)"), in the cells ("18-20 pts"), or in the criterion cell ("Thesis, 20 points").
//!
//! Nothing is saved here. The window shows what was read, with notes on anything guessed, and the instructor creates the rubric from
//! it and adjusts it in the builder. PDF reading is a best effort: a PDF keeps no table, only text at positions.

use crate::office::{self, Table};
use crate::project::{Criterion, Level, Result, Rubric};
use crate::score::Milli;
use crate::workbook::{self, cell_milli};
use regex::Regex;
use serde::Serialize;
use std::path::Path;
use std::sync::OnceLock;

/// One table found in the file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// "Sheet Rubric", "Table 2", "Pages 1 to 2".
    pub name: String,
    pub rows: usize,
}

/// What a table reads as.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub rubric: Rubric,
    /// "grid" or "rows".
    pub layout: String,
    /// Things guessed or left out, in plain words, for the instructor to check.
    pub notes: Vec<String>,
}

/// The tables in a rubric file, in order, with names to show.
pub fn tables_in(path: &Path) -> Result<Vec<(Source, Table)>> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let keep = |t: Table| -> Table { t.into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect() };
    let mut out: Vec<(Source, Table)> = Vec::new();
    match ext.as_str() {
        "xlsx" => {
            for (name, _) in office::xlsx_sheets(path)? {
                let t = keep(office::read_xlsx_sheet(path, &name)?);
                out.push((Source { name: format!("Sheet {name}"), rows: t.len() }, t));
            }
        }
        "csv" | "tsv" | "txt" => {
            let text = crate::roster::decode(&std::fs::read(path).map_err(|e| format!("The file could not be read: {e}"))?);
            let delim = if ext == "tsv" || text.lines().next().is_some_and(|l| l.matches('\t').count() > l.matches(',').count()) { b'\t' } else { b',' };
            let mut rd = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(delim).from_reader(text.as_bytes());
            let mut t = Table::new();
            for rec in rd.records() {
                t.push(rec.map_err(|e| format!("The CSV file could not be read: {e}"))?.iter().map(str::to_string).collect());
            }
            let t = keep(t);
            out.push((Source { name: "The CSV table".into(), rows: t.len() }, t));
        }
        "docx" => {
            let (tables, _) = office::read_docx(path)?;
            for (i, t) in tables.into_iter().enumerate() {
                let t = keep(t);
                out.push((Source { name: format!("Table {}", i + 1), rows: t.len() }, t));
            }
            if out.is_empty() {
                return Err("This Word file has no table. A rubric in Word is read from a table: criteria down the left, levels across the top.".into());
            }
        }
        "pdf" => {
            let t = pdf_table(&std::fs::read(path).map_err(|e| format!("The file could not be read: {e}"))?)?;
            out.push((Source { name: "The PDF's text, laid out in columns".into(), rows: t.len() }, t));
        }
        _ => return Err("Rubrics can be imported from Excel (.xlsx), CSV, Word (.docx) or PDF files.".into()),
    }
    out.retain(|(s, _)| s.rows > 0);
    if out.is_empty() {
        return Err("Nothing was found in this file to read as a rubric.".into());
    }
    Ok(out)
}

/// Reads one table as a rubric. `transpose` swaps rows and columns, for a grid printed with levels down the side.
pub fn interpret(table: &Table, name: &str, transpose: bool) -> Result<Reading> {
    let mut t = workbook::trimmed(table.clone());
    if transpose {
        t = transposed(&t);
        t = workbook::trimmed(t);
    }
    if t.len() < 2 {
        return Err("This table has too few rows to be a rubric.".into());
    }
    let m = workbook::guess_mapping(&t[0]);
    if m.criterion.is_some() && m.level.is_some() && m.score.is_some() {
        let rubric = workbook::rubric_from(&t, &m, name)?;
        return Ok(Reading { rubric, layout: "rows".into(), notes: vec![] });
    }
    grid(&t, name)
}

fn transposed(t: &Table) -> Table {
    let w = t.iter().map(Vec::len).max().unwrap_or(0);
    (0..w).map(|j| t.iter().map(|r| r.get(j).cloned().unwrap_or_default()).collect()).collect()
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a valid pattern"))
}

/// "18-20 pts", "4 points", "5 marks", "(4)", "/ 20", "out of 20": the points a piece of text gives, if it gives any. A range counts as
/// its top. Numbers in ordinary sentences ("at least 3 sources") do not count.
fn points_in(text: &str) -> Option<Milli> {
    static PTS: OnceLock<Regex> = OnceLock::new();
    static PAREN: OnceLock<Regex> = OnceLock::new();
    static OUT_OF: OnceLock<Regex> = OnceLock::new();
    static ONLY: OnceLock<Regex> = OnceLock::new();
    let num = r"(\d+(?:\.\d+)?)";
    let top = |c: &regex::Captures| c.get(2).or(c.get(1)).and_then(|m| cell_milli(m.as_str()));
    if let Some(c) = re(&PTS, &format!(r"(?i){num}(?:\s*(?:-|–|to)\s*{num})?\s*(?:pts?|points?|marks?)\b")).captures(text) {
        return top(&c);
    }
    if let Some(c) = re(&OUT_OF, &format!(r"(?i)(?:/|out of)\s*{num}")).captures(text) {
        return cell_milli(&c[1]);
    }
    if let Some(c) = re(&PAREN, &format!(r"\(\s*{num}(?:\s*(?:-|–|to)\s*{num})?\s*\)")).captures(text) {
        return top(&c);
    }
    if let Some(c) = re(&ONLY, &format!(r"^\s*{num}(?:\s*(?:-|–|to)\s*{num})?\s*$")).captures(text) {
        return top(&c);
    }
    None
}

/// The text with any points notation taken out, and tidied.
fn without_points(text: &str) -> String {
    static STRIP: OnceLock<Regex> = OnceLock::new();
    static LEAD: OnceLock<Regex> = OnceLock::new();
    let num = r"\d+(?:\.\d+)?";
    let s = re(&STRIP, &format!(r"(?i)\(?\s*(?:/|out of)?\s*{num}(?:\s*(?:-|–|to)\s*{num})?\s*(?:pts?|points?|marks?)?\.?\s*\)?\s*$|\(\s*{num}(?:\s*(?:-|–|to)\s*{num})?\s*(?:pts?|points?|marks?)?\s*\)|(?i)\b{num}(?:\s*(?:-|–|to)\s*{num})?\s*(?:pts?|points?|marks?)\b"))
        .replace_all(text, "");
    // "4 - Excellent", "4: Excellent", "4. Excellent" in a heading.
    let s = re(&LEAD, &format!(r"^\s*{num}\s*[-–:.)]\s+")).replace(&s, "");
    s.lines().map(|l| l.trim().trim_end_matches([',', ';', ':', '-', '–']).trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Whether the levels run from the lowest to the highest, going by the words in the first and last headings.
fn lowest_first(labels: &[&str]) -> bool {
    static LOW: OnceLock<Regex> = OnceLock::new();
    static HIGH: OnceLock<Regex> = OnceLock::new();
    let low = re(&LOW, r"(?i)\b(?:unsatisfactory|unacceptable|inadequate|insufficient|beginning|beginner|novice|emerging|poor|weak|fail(?:ing|s)?|missing|below|needs|not|no|does not)\b");
    let high = re(&HIGH, r"(?i)\b(?:exemplary|excellent|outstanding|advanced|mastery|master|expert|distinguished|superior|exceeds|exceptional|accomplished|proficient|strong)\b");
    let (Some(first), Some(last)) = (labels.first(), labels.last()) else { return false };
    low.is_match(first) && !low.is_match(last) && high.is_match(last)
}

enum Col {
    Level { label: String, score: Option<Milli> },
    Max,
    Skip,
}

/// The grid layout: criteria down the left, levels across the top.
fn grid(t: &Table, name: &str) -> Result<Reading> {
    let mut notes = Vec::new();
    let header = &t[0];
    let width = t.iter().map(Vec::len).max().unwrap_or(0);
    let mut cols: Vec<Col> = Vec::new();
    for j in 1..width {
        let h = header.get(j).map(|s| s.trim().to_string()).unwrap_or_default();
        let n = norm(&h);
        let used = t.iter().skip(1).any(|r| r.get(j).is_some_and(|c| !c.trim().is_empty()));
        if ["comments", "comment", "feedback", "notes", "instructor comments"].contains(&n.as_str()) {
            notes.push(format!("The \"{h}\" column was left out; it is for comments, not a level."));
            cols.push(Col::Skip);
        } else if ["points", "pts", "score", "total", "max", "max points", "points possible", "possible", "total points", "weight", "out of"].contains(&n.as_str()) {
            cols.push(Col::Max);
        } else if h.is_empty() && !used {
            cols.push(Col::Skip);
        } else {
            let label = without_points(&h).lines().next().unwrap_or("").to_string();
            let score = if h.chars().any(|c| c.is_ascii_digit()) {
                points_in(&h).or_else(|| {
                    static ANY: OnceLock<Regex> = OnceLock::new();
                    re(&ANY, r"(\d+(?:\.\d+)?)").find_iter(&h).filter_map(|m| cell_milli(m.as_str())).max()
                })
            } else {
                None
            };
            cols.push(Col::Level { label, score });
        }
    }
    let level_cols = cols.iter().filter(|c| matches!(c, Col::Level { .. })).count();
    if level_cols < 2 {
        return Err("This table does not look like a rubric: there should be a column for each level (such as Exemplary, Proficient, Developing), or Criterion, Level and Score columns.".into());
    }
    let mut criteria: Vec<Criterion> = Vec::new();
    let mut guessed_scores = false;
    // Some rubrics give each criterion's points in a row of their own, above the row of descriptions or below it.
    let points_row = |r: &[String]| {
        let filled: Vec<&str> = cols.iter().enumerate().filter(|(_, c)| matches!(c, Col::Level { .. })).filter_map(|(j, _)| r.get(j + 1)).map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
        r.first().is_none_or(|c| c.trim().is_empty()) && filled.len() >= 2 && filled.iter().all(|c| points_in(c).is_some() && without_points(c).is_empty())
    };
    let points_above = t.get(1).is_some_and(|r| points_row(r));
    let mut above: Vec<Option<Milli>> = Vec::new();
    for r in t.iter().skip(1) {
        if points_row(r) {
            let scores: Vec<Option<Milli>> = cols.iter().enumerate().filter(|(_, c)| matches!(c, Col::Level { .. })).map(|(j, _)| r.get(j + 1).and_then(|c| points_in(c))).collect();
            if points_above {
                above = scores;
            } else if let Some(last) = criteria.last_mut() {
                for (l, s) in last.levels.iter_mut().zip(scores) {
                    l.score = s.unwrap_or(l.score);
                }
            }
            continue;
        }
        let c0 = r.first().map(|s| s.trim().to_string()).unwrap_or_default();
        if norm(&c0).starts_with("total") {
            continue;
        }
        let cells: Vec<String> = (1..width).map(|j| r.get(j).map(|s| s.trim().to_string()).unwrap_or_default()).collect();
        if c0.is_empty() {
            // A row with no criterion carries on the one above (a cell broken over two lines, as PDFs and merged cells give).
            if let Some(last) = criteria.last_mut() {
                let mut k = 0;
                for (col, text) in cols.iter().zip(&cells) {
                    if let Col::Level { .. } = col {
                        if !text.is_empty() {
                            if let Some(l) = last.levels.get_mut(k) {
                                l.description = format!("{}\n{text}", l.description).trim().to_string();
                            }
                        }
                        k += 1;
                    }
                }
            }
            continue;
        }
        let mut lines = c0.lines();
        let first = lines.next().unwrap_or("");
        let title = without_points(first);
        let title = if title.is_empty() { first.trim().to_string() } else { title };
        let description = lines.map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        let mut max = points_in(first).or_else(|| points_in(&description));
        let mut levels = Vec::new();
        for (col, text) in cols.iter().zip(&cells) {
            match col {
                Col::Max => {
                    if let Some(v) = points_in(text).or_else(|| cell_milli(text)) {
                        max = Some(v);
                    }
                }
                Col::Skip => {}
                Col::Level { label, score } => {
                    let own = points_in(text);
                    levels.push(Level { id: None, label: label.clone(), score: own.or(*score).unwrap_or(-1), description: without_points(text) });
                }
            }
        }
        for (l, s) in levels.iter_mut().zip(std::mem::take(&mut above)) {
            l.score = s.unwrap_or(l.score);
        }
        criteria.push(Criterion { id: None, title, description, max: max.unwrap_or(0), weight: None, levels, subrows: vec![] });
    }
    if criteria.is_empty() {
        return Err("No criteria were found down the left of the table.".into());
    }
    for c in &mut criteria {
        let k = c.levels.len() as i64;
        if c.levels.iter().any(|l| l.score < 0) {
            guessed_scores = true;
            // No points in the file: spread the levels evenly below the criterion's maximum, or number them k down to 1.
            let top = if c.max > 0 { c.max } else { k * 1000 };
            let mut order: Vec<usize> = (0..c.levels.len()).collect();
            // Levels across the top usually run from best to worst, unless their names say otherwise.
            if lowest_first(&c.levels.iter().map(|l| l.label.as_str()).collect::<Vec<_>>()) {
                order.reverse();
            }
            for (i, li) in order.into_iter().enumerate() {
                if c.levels[li].score < 0 {
                    c.levels[li].score = top * (k - i as i64) / k;
                }
            }
        }
        c.levels.sort_by(|a, b| b.score.cmp(&a.score));
        if c.max == 0 {
            c.max = c.levels.iter().map(|l| l.score).max().unwrap_or(0);
        }
    }
    if guessed_scores {
        notes.push("Some levels had no points in the file, so they were spread evenly from the top level down. Check the scores.".into());
    }
    if criteria.iter().any(|c| c.levels.iter().any(|l| l.label.is_empty())) {
        notes.push("Some level columns had no heading; their levels have no name yet.".into());
    }
    Ok(Reading { rubric: Rubric { id: None, name: name.trim().to_string(), weighted: false, criteria }, layout: "grid".into(), notes })
}

// ---------------------------------------------------------------------------------------------------------------------------------
// PDF: text at positions, laid out into a table.

#[derive(Debug, Clone)]
pub(crate) struct Word {
    pub(crate) x0: f64,
    pub(crate) x1: f64,
    /// From the top of the page, so it grows downwards.
    pub(crate) y: f64,
    pub(crate) size: f64,
    pub(crate) text: String,
}

#[derive(Default)]
struct Collect {
    pages: Vec<Vec<Word>>,
    flip: f64,
    cur: Option<Word>,
}

impl Collect {
    fn flush(&mut self) {
        if let Some(w) = self.cur.take() {
            if !w.text.trim().is_empty() {
                if let Some(p) = self.pages.last_mut() {
                    p.push(w);
                }
            }
        }
    }
}

impl pdf_extract::OutputDev for Collect {
    fn begin_page(&mut self, _n: u32, media_box: &pdf_extract::MediaBox, _art: Option<(f64, f64, f64, f64)>) -> std::result::Result<(), pdf_extract::OutputError> {
        self.flip = media_box.ury - media_box.lly;
        self.pages.push(Vec::new());
        Ok(())
    }
    fn end_page(&mut self) -> std::result::Result<(), pdf_extract::OutputError> {
        self.flush();
        Ok(())
    }
    fn output_character(&mut self, trm: &pdf_extract::Transform, width: f64, _spacing: f64, font_size: f64, ch: &str) -> std::result::Result<(), pdf_extract::OutputError> {
        // The font size as drawn: the text matrix applied to a font_size square, as the library's own text output measures it.
        let (vx, vy) = (font_size * (trm.m11 + trm.m21), font_size * (trm.m12 + trm.m22));
        let size = (vx * vy).abs().sqrt().max(1.0);
        let (x, y) = (trm.m31, self.flip - trm.m32);
        let x1 = x + width * size;
        let joins = self.cur.as_ref().is_some_and(|w| (w.y - y).abs() < size * 0.4 && x >= w.x1 - size * 0.3 && x - w.x1 < size * 0.25);
        if ch.trim().is_empty() {
            self.flush();
            return Ok(());
        }
        if joins {
            let w = self.cur.as_mut().expect("joins means a word is open");
            w.text.push_str(ch);
            w.x1 = x1.max(w.x1);
        } else {
            self.flush();
            self.cur = Some(Word { x0: x, x1, y, size, text: ch.to_string() });
        }
        Ok(())
    }
    fn begin_word(&mut self) -> std::result::Result<(), pdf_extract::OutputError> {
        Ok(())
    }
    fn end_word(&mut self) -> std::result::Result<(), pdf_extract::OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> std::result::Result<(), pdf_extract::OutputError> {
        Ok(())
    }
}

/// Rewrites the letter widths a font gives for a run of letters ("76 76 278") as a list ("76 [278]"), in memory only. pdf-extract 0.12
/// misreads runs and uses the font's default width instead, which puts words on top of each other and loses the spaces between them.
/// PDFs from Google Docs and Chrome are full of runs.
fn spell_out_widths(doc: &mut pdf_extract::Document) {
    use pdf_extract::Object;
    let fonts: Vec<_> = doc.objects.iter().filter(|(_, o)| o.as_dict().is_ok_and(|d| d.has(b"W") && d.has(b"CIDSystemInfo"))).map(|(id, _)| *id).collect();
    for id in fonts {
        let real = |o: &Object| doc.dereference(o).map_or(Object::Null, |x| x.1.clone());
        let Some(Object::Array(w)) = doc.get_dictionary(id).and_then(|d| d.get(b"W")).ok().map(real) else { continue };
        let w: Vec<Object> = w.iter().map(real).collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i + 1 < w.len() {
            if let Object::Array(list) = &w[i + 1] {
                out.extend([w[i].clone(), Object::Array(list.iter().map(real).collect())]);
                i += 2;
                continue;
            }
            let (Ok(first), Ok(last), Some(width)) = (w[i].as_i64(), w[i + 1].as_i64(), w.get(i + 2)) else { break };
            // Letter numbers have two bytes, so a longer run is a damaged file.
            if (0..=0xffff).contains(&first) && (first..=0xffff).contains(&last) {
                out.extend([w[i].clone(), Object::Array(vec![width.clone(); (last - first + 1) as usize])]);
            }
            i += 3;
        }
        if let Ok(d) = doc.get_dictionary_mut(id) {
            d.set("W", Object::Array(out));
        }
    }
}

/// The words of a PDF, page by page, with where each stands. A damaged file is an error, never a crash.
pub(crate) fn pdf_words(bytes: &[u8]) -> Result<Vec<Vec<Word>>> {
    pdf_words_with(bytes, true)
}

/// As [`pdf_words`]; `widths` false leaves the letter widths misread, as Grade did before `spell_out_widths`.
pub(crate) fn pdf_words_with(bytes: &[u8], widths: bool) -> Result<Vec<Vec<Word>>> {
    let read = || -> Result<Vec<Vec<Word>>> {
        let mut doc = pdf_extract::Document::load_mem(bytes).map_err(|e| format!("This PDF could not be read: {e}"))?;
        if doc.is_encrypted() {
            return Err("This PDF is protected with a password, so its text cannot be read.".into());
        }
        if widths {
            spell_out_widths(&mut doc);
        }
        let mut c = Collect::default();
        pdf_extract::output_doc(&doc, &mut c).map_err(|e| format!("This PDF's text could not be read: {e}"))?;
        c.flush();
        Ok(c.pages)
    };
    // The PDF library stops on some malformed files.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or_else(|_| Err("This PDF's text could not be read.".into()))
}

/// The PDF's text as one table: columns where the pages have vertical gaps, and rows where the line spacing opens up.
pub fn pdf_table(bytes: &[u8]) -> Result<Table> {
    let mut out = Table::new();
    for words in pdf_words(bytes)? {
        let page = page_table(words);
        // A heading row repeated on later pages is dropped.
        let skip = usize::from(!out.is_empty() && page.first().is_some_and(|r| Some(r) == out.first()));
        out.extend(page.into_iter().skip(skip));
    }
    if out.iter().all(|r| r.iter().all(|c| c.trim().is_empty())) {
        return Err("This PDF has no text to read (it may be a scan). Type the rubric in the builder, or import it from Word or Excel.".into());
    }
    Ok(out)
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn page_table(mut words: Vec<Word>) -> Table {
    if words.is_empty() {
        return Table::new();
    }
    let size = median(words.iter().map(|w| w.size).collect());
    // Lines: words at the same height.
    words.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
    let mut lines: Vec<Vec<Word>> = Vec::new();
    for w in words {
        match lines.last_mut() {
            Some(l) if (l[0].y - w.y).abs() < size * 0.5 => l.push(w),
            _ => lines.push(vec![w]),
        }
    }
    for l in &mut lines {
        l.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    }
    // Columns: runs of the page's width that almost no line puts text in. Lines in one piece (titles) are not counted.
    let multi: Vec<&Vec<Word>> = lines.iter().filter(|l| l.windows(2).any(|p| p[1].x0 - p[0].x1 > size * 1.2)).collect();
    let (lo, hi) = lines.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), w| (lo.min(w.x0), hi.max(w.x1)));
    let bins = ((hi - lo).ceil() as usize).max(1);
    let mut cover = vec![0usize; bins + 1];
    for l in &multi {
        for w in l.iter() {
            let a = ((w.x0 - lo).floor().max(0.0) as usize).min(bins);
            let b = ((w.x1 - lo).ceil().max(0.0) as usize).min(bins);
            for c in cover.iter_mut().take(b + 1).skip(a) {
                *c += 1;
            }
        }
    }
    let quiet = (multi.len() as f64 * 0.04).floor() as usize;
    let min_gap = (size * 0.8).max(4.0) as usize;
    let mut bounds: Vec<f64> = Vec::new();
    let mut run = 0usize;
    for (i, c) in cover.iter().enumerate() {
        if *c <= quiet {
            run += 1;
        } else {
            if run >= min_gap && i > run {
                bounds.push(lo + (i - run / 2) as f64);
            }
            run = 0;
        }
    }
    let col_of = |w: &Word| bounds.iter().filter(|b| (w.x0 + w.x1) / 2.0 > **b).count();
    let ncols = bounds.len() + 1;
    // Rows: a table row starts where the gap above a line is clearly bigger than the usual line spacing.
    let gaps: Vec<f64> = lines.windows(2).map(|p| p[1][0].y - p[0][0].y).collect();
    // The spacing of lines inside one cell: the tightest gap on the page, but never more than ordinary line spacing, so a table whose
    // cells are all one line long still splits into rows.
    let usual = gaps.iter().copied().filter(|g| *g > size * 0.5).fold(size * 1.25, f64::min).max(size * 0.8);
    let mut table: Table = Vec::new();
    let mut prev_y: Option<f64> = None;
    for l in &lines {
        let y = l[0].y;
        let new_row = prev_y.is_none_or(|p| y - p > usual * 1.35);
        prev_y = Some(y);
        let mut cells = vec![String::new(); ncols];
        for w in l {
            let c = &mut cells[col_of(w)];
            if !c.is_empty() {
                c.push(' ');
            }
            c.push_str(&w.text);
        }
        if new_row || table.is_empty() {
            table.push(cells);
        } else {
            let row = table.last_mut().expect("a row exists");
            for (i, c) in cells.into_iter().enumerate() {
                if c.is_empty() {
                    continue;
                }
                if row[i].is_empty() {
                    row[i] = c;
                } else {
                    row[i] = format!("{}\n{c}", row[i]);
                }
            }
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(rows: &[&[&str]]) -> Table {
        rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect()
    }

    #[test]
    fn points_are_read_from_the_usual_notations() {
        assert_eq!(points_in("18-20 pts"), Some(20_000));
        assert_eq!(points_in("Exemplary (4)"), Some(4_000));
        assert_eq!(points_in("Thesis, 20 points"), Some(20_000));
        assert_eq!(points_in("Organization / 15"), Some(15_000));
        assert_eq!(points_in("2.5"), Some(2_500));
        assert_eq!(points_in("Cites at least 3 sources."), None);
        assert_eq!(without_points("Exemplary (4 pts)"), "Exemplary");
        assert_eq!(without_points("4 - Excellent"), "Excellent");
        assert_eq!(without_points("Clear and arguable. 18-20 pts"), "Clear and arguable.");
        assert_eq!(without_points("Cites at least 3 sources."), "Cites at least 3 sources.");
    }

    #[test]
    fn reads_a_grid_with_points_in_the_headings() {
        let table = t(&[
            &["Speech rubric"],
            &["Criteria", "Exemplary (4)", "Proficient (3)", "Developing (2)", "Beginning (1)", "Comments"],
            &["Thesis\nA claim the speech proves", "Clear and arguable.", "Clear.", "Vague.", "Missing.", ""],
            &["Delivery", "Polished.", "Steady.", "Halting.", "Read aloud.", ""],
            &["Total", "", "", "", "", ""],
        ]);
        let r = interpret(&table, "Speech", false).unwrap();
        assert_eq!(r.layout, "grid");
        let c = &r.rubric.criteria;
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].title, "Thesis");
        assert_eq!(c[0].description, "A claim the speech proves");
        assert_eq!(c[0].max, 4_000);
        assert_eq!(c[0].levels.iter().map(|l| (l.label.as_str(), l.score)).collect::<Vec<_>>(), [("Exemplary", 4_000), ("Proficient", 3_000), ("Developing", 2_000), ("Beginning", 1_000)]);
        assert_eq!(c[1].levels[3].description, "Read aloud.");
        assert!(r.notes.iter().any(|n| n.contains("Comments")));
    }

    #[test]
    fn reads_points_from_cells_and_criterion_maximums() {
        let table = t(&[
            &["", "Excellent", "Good", "Needs work"],
            &["Argument (20 pts)", "Compelling. 18-20 pts", "Sound. 14-17 pts", "Weak. 0-13 pts"],
            &["Sources (10 pts)", "Varied. 9-10 pts", "Some. 7-8 pts", "Few. 0-6 pts"],
        ]);
        let r = interpret(&table, "Essay", false).unwrap();
        let c = &r.rubric.criteria;
        assert_eq!((c[0].title.as_str(), c[0].max), ("Argument", 20_000));
        assert_eq!(c[0].levels.iter().map(|l| l.score).collect::<Vec<_>>(), [20_000, 17_000, 13_000]);
        assert_eq!(c[0].levels[0].description, "Compelling.");
        assert_eq!(c[1].max, 10_000);
        assert!(r.notes.is_empty(), "{:?}", r.notes);
    }

    #[test]
    fn points_in_a_row_of_their_own_go_with_their_criterion() {
        let row = |c: &[&str]| c.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let head = row(&["Criteria", "Unsatisfactory-Beginning", "Developing", "Exemplary", "Total"]);
        let (p1, c1) = (row(&["", "9 points", "10.5 points", "15 points", "/15"]), row(&["Sources", "Few.", "Some.", "Exactly ten.", "/15"]));
        let (p2, c2) = (row(&["", "3 points", "3.5 points", "5 points", "/5"]), row(&["Describe", "Vague.", "Uneven.", "Clear.", "/5"]));
        for t in [vec![head.clone(), p1.clone(), c1.clone(), p2.clone(), c2.clone()], vec![head.clone(), c1.clone(), p1, c2.clone(), p2]] {
            let r = interpret(&t, "R", false).unwrap();
            assert!(r.notes.is_empty(), "{:?}", r.notes);
            let got: Vec<(String, i64, Vec<(String, i64, String)>)> = r.rubric.criteria.iter().map(|c| (c.title.clone(), c.max, c.levels.iter().map(|l| (l.label.clone(), l.score, l.description.clone())).collect())).collect();
            let lv = |a: &str, s: i64, d: &str| (a.to_string(), s, d.to_string());
            assert_eq!(got, [
                ("Sources".to_string(), 15_000, vec![lv("Exemplary", 15_000, "Exactly ten."), lv("Developing", 10_500, "Some."), lv("Unsatisfactory-Beginning", 9_000, "Few.")]),
                ("Describe".to_string(), 5_000, vec![lv("Exemplary", 5_000, "Clear."), lv("Developing", 3_500, "Uneven."), lv("Unsatisfactory-Beginning", 3_000, "Vague.")]),
            ]);
        }
        // With no points anywhere, the names of the levels say which end is the top.
        let r = interpret(&vec![head, c1, c2], "R", false).unwrap();
        assert_eq!((r.rubric.criteria[0].levels[0].label.as_str(), r.rubric.criteria[0].levels[0].score), ("Exemplary", 15_000));
        assert_eq!(r.notes.len(), 1);
    }

    #[test]
    fn levels_without_points_are_spread_and_said() {
        let table = t(&[&["Criterion", "Strong", "Fair", "Weak"], &["Voice, 12 points", "a", "b", "c"]]);
        let r = interpret(&table, "R", false).unwrap();
        assert_eq!(r.rubric.criteria[0].levels.iter().map(|l| l.score).collect::<Vec<_>>(), [12_000, 8_000, 4_000]);
        assert!(r.notes.iter().any(|n| n.contains("Check the scores")));
    }

    #[test]
    fn rows_per_level_still_read_and_grids_can_be_turned() {
        let rows = t(&[&["Criterion", "Level", "Score"], &["Body", "Good", "4"], &["Body", "Fair", "2"]]);
        assert_eq!(interpret(&rows, "R", false).unwrap().layout, "rows");
        let sideways = t(&[&["", "Thesis", "Delivery"], &["Exemplary (4)", "Clear.", "Polished."], &["Beginning (1)", "Missing.", "Read aloud."]]);
        let r = interpret(&sideways, "R", true).unwrap();
        assert_eq!(r.rubric.criteria.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Thesis", "Delivery"]);
        assert!(interpret(&t(&[&["Just one column"], &["text"]]), "R", false).is_err());
    }

    /// A PDF with a small rubric grid drawn as text at positions, as word processors print one.
    fn grid_pdf() -> Vec<u8> {
        use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};
        let mut pdf = Pdf::new();
        let (catalog, tree, page, font, content) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4), Ref::new(5));
        pdf.catalog(catalog).pages(tree);
        pdf.pages(tree).kids([page]).count(1);
        let mut p = pdf.page(page);
        p.media_box(Rect::new(0.0, 0.0, 612.0, 792.0)).parent(tree).contents(content);
        p.resources().fonts().pair(Name(b"F1"), font);
        p.finish();
        pdf.type1_font(font).base_font(Name(b"Helvetica"));
        let mut c = Content::new();
        let mut put = |x: f32, y: f32, s: &str| {
            c.begin_text();
            c.set_font(Name(b"F1"), 10.0);
            c.next_line(x, y);
            c.show(Str(s.as_bytes()));
            c.end_text();
        };
        put(72.0, 740.0, "Essay Rubric");
        put(72.0, 700.0, "Criteria");
        put(220.0, 700.0, "Exemplary (4)");
        put(340.0, 700.0, "Proficient (3)");
        put(460.0, 700.0, "Beginning (1)");
        put(72.0, 670.0, "Thesis");
        put(220.0, 670.0, "Clear and");
        put(220.0, 658.0, "arguable.");
        put(340.0, 670.0, "Clear.");
        put(460.0, 670.0, "Missing.");
        put(72.0, 630.0, "Evidence");
        put(220.0, 630.0, "Strong and");
        put(220.0, 618.0, "varied.");
        put(340.0, 630.0, "Adequate.");
        put(460.0, 630.0, "None.");
        pdf.stream(content, &c.finish());
        pdf.finish()
    }

    #[test]
    fn reads_a_rubric_grid_from_a_pdf() {
        let table = pdf_table(&grid_pdf()).unwrap();
        let r = interpret(&table, "Essay", false).unwrap();
        let c = &r.rubric.criteria;
        assert_eq!(c.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), ["Thesis", "Evidence"], "{table:?}");
        assert_eq!(c[0].levels.iter().map(|l| (l.label.as_str(), l.score)).collect::<Vec<_>>(), [("Exemplary", 4_000), ("Proficient", 3_000), ("Beginning", 1_000)]);
        assert_eq!(c[0].levels[0].description, "Clear and\narguable.");
        assert_eq!(c[1].levels[1].description, "Adequate.");
    }
}
