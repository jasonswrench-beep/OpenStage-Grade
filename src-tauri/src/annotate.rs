// SPDX-License-Identifier: Apache-2.0
//! Annotated Word copies. A copy of the student's .docx gets Word comments and tracked changes under the instructor's name; the student's
//! own file is never touched. Every part of the file except the document, its comments part, its relationships and the content-type list
//! is copied byte for byte.
//!
//! Comments go at the start of the document (the rubric feedback) or on a span of text (an APA 7 finding, or a comment the instructor put
//! on the paper). An edit is written as a tracked deletion of the text followed by a tracked insertion of the replacement, so rejecting
//! every change gives back the original text exactly. A deletion that crosses formatting is written one run at a time, each piece keeping
//! its own formatting; the inserted text takes the formatting of the first. Edits are made only in runs of plain text that sit directly in
//! the paragraph: a passage holding a link, a field, a tab or line break or an earlier tracked change keeps its comment, and the edit is
//! left out (`edit_fits` says so before an edit is saved).
//!
//! Positions come from the same reading of the document that the viewer and the APA review use (`work::read_docx_bytes`): paragraphs with
//! text, counted in characters. The walk below follows that reading step for step, and the paragraph texts it finds are checked against
//! it before any span is placed; if they ever differ, span comments are left out rather than put in the wrong place.

use crate::project::{err, Result};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};

/// A comment on a span of one paragraph, an edit of it, or both. Without `start`, it sits at the start of the paragraph.
#[derive(Debug, Clone)]
pub struct SpanNote {
    pub paragraph: usize,
    pub start: Option<usize>,
    pub end: Option<usize>,
    /// The comment; empty for an edit with no comment.
    pub text: String,
    /// Replacement for start..end, written as a tracked change: empty deletes, and with start equal to end it inserts.
    pub fix: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub author: String,
    /// ISO 8601 time, such as 2026-12-08T14:30:00Z.
    pub date: String,
    /// Comments placed at the start of the document, in order.
    pub start_notes: Vec<String>,
    pub span_notes: Vec<SpanNote>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub comments: usize,
    pub changes: usize,
    /// Fixes left out because the flagged text crosses formatting or sits in a field, link or earlier tracked change.
    pub fixes_skipped: usize,
    /// Span comments left out because the document could not be read the same way twice (should not happen).
    pub spans_skipped: usize,
}

fn esc(s: &str) -> String {
    s.chars()
        .filter(|&c| matches!(c, '\t' | '\n' | '\r') || (c as u32) >= 0x20)
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The time now in UTC, as Word writes it in comments and tracked changes.
pub fn now_iso() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's method).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).flat_map(char::to_uppercase).take(3).collect()
}

/// One piece of paragraph text as the reading counts it: text of a w:t, a tab, or a line break.
#[derive(Debug, Clone)]
struct Piece {
    seg: usize,
    offset: usize,
    len: usize,
    /// For w:t text: true when its run sits directly in the paragraph (not in a link, field or earlier tracked change).
    plain_run: bool,
    is_text: bool,
}

/// The reading state, shared by both passes so they count alike.
#[derive(Default)]
struct Walk {
    in_p: bool,
    in_ppr: bool,
    in_t: bool,
    in_del: u32,
    /// A run of text belongs to one segment: segments start at each paragraph start and after each paragraph is taken.
    seg: usize,
    offset: usize,
}

struct Scan {
    pieces: Vec<Piece>,
    /// (segment, text) for each paragraph the reading takes, in order.
    paras: Vec<(usize, String)>,
}

fn scan(doc: &str) -> Result<Scan> {
    let mut r = Reader::from_str(doc);
    let mut w = Walk::default();
    let mut text = String::new();
    let mut stack: Vec<Vec<u8>> = Vec::new();
    let mut run_plain = false;
    let mut pieces = Vec::new();
    let mut paras = Vec::new();
    loop {
        match r.read_event().map_err(|e| format!("The Word file could not be read: {e}"))? {
            Event::Start(e) => {
                let name = e.name().as_ref().to_vec();
                match name.as_slice() {
                    b"w:p" => {
                        w.in_p = true;
                        text.clear();
                        w.seg += 1;
                        w.offset = 0;
                    }
                    b"w:pPr" if w.in_p => w.in_ppr = true,
                    b"w:r" => run_plain = stack.last().is_some_and(|p| p.as_slice() == b"w:p"),
                    b"w:t" => w.in_t = true,
                    b"w:del" => w.in_del += 1,
                    _ => {}
                }
                stack.push(name);
            }
            Event::Empty(e) => match e.name().as_ref() {
                b"w:tab" if w.in_p && !w.in_ppr && w.in_del == 0 => {
                    pieces.push(Piece { seg: w.seg, offset: w.offset, len: 1, plain_run: false, is_text: false });
                    text.push('\t');
                    w.offset += 1;
                }
                b"w:br" | b"w:cr" if w.in_p && w.in_del == 0 => {
                    pieces.push(Piece { seg: w.seg, offset: w.offset, len: 1, plain_run: false, is_text: false });
                    text.push('\n');
                    w.offset += 1;
                }
                _ => {}
            },
            Event::Text(t) if w.in_t && w.in_del == 0 => {
                let s = t.unescape().map(|c| c.into_owned()).unwrap_or_default();
                let n = s.chars().count();
                pieces.push(Piece { seg: w.seg, offset: w.offset, len: n, plain_run: run_plain, is_text: true });
                text.push_str(&s);
                w.offset += n;
            }
            Event::End(e) => {
                match e.name().as_ref() {
                    b"w:t" => w.in_t = false,
                    b"w:pPr" => w.in_ppr = false,
                    b"w:del" => w.in_del = w.in_del.saturating_sub(1),
                    b"w:p" if w.in_p => {
                        w.in_p = false;
                        paras.push((w.seg, std::mem::take(&mut text)));
                        w.seg += 1;
                        w.offset = 0;
                    }
                    _ => {}
                }
                stack.pop();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(Scan { pieces, paras })
}

/// What goes at one position: comment ends (each followed by its reference mark), then comment starts.
#[derive(Default, Debug)]
struct Marks {
    ends: Vec<u32>,
    starts: Vec<u32>,
}

struct Fix {
    end: usize,
    del_id: u32,
    ins_id: u32,
    text: String,
}

/// Writes the comment marks for one position: ranges that end here, then comments with no span (start, end and reference together),
/// then ranges that start here.
fn marks_xml(m: &Marks) -> String {
    let end = |id: &u32| format!(r#"<w:commentRangeEnd w:id="{id}"/><w:r><w:commentReference w:id="{id}"/></w:r>"#);
    let start = |id: &u32| format!(r#"<w:commentRangeStart w:id="{id}"/>"#);
    let mut s = String::new();
    for id in m.ends.iter().filter(|id| !m.starts.contains(id)) {
        s.push_str(&end(id));
    }
    for id in m.starts.iter().filter(|id| m.ends.contains(id)) {
        s.push_str(&start(id));
        s.push_str(&end(id));
    }
    for id in m.starts.iter().filter(|id| !m.ends.contains(id)) {
        s.push_str(&start(id));
    }
    s
}

fn tag_xml(e: &BytesStart, preserve: bool) -> String {
    let mut s = format!("<{}", String::from_utf8_lossy(e.name().as_ref()));
    for a in e.attributes().flatten() {
        if preserve && a.key.as_ref() == b"xml:space" {
            continue;
        }
        s.push_str(&format!(r#" {}="{}""#, String::from_utf8_lossy(a.key.as_ref()), String::from_utf8_lossy(&a.value)));
    }
    if preserve {
        s.push_str(r#" xml:space="preserve""#);
    }
    s.push('>');
    s
}

/// The highest numeric w:id in a part, so new comments and changes take ids above every existing one.
fn max_id(xml: &str) -> u32 {
    let mut best = 0;
    let mut rest = xml;
    while let Some(i) = rest.find("w:id=\"") {
        rest = &rest[i + 6..];
        let n: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(v) = n.parse::<u32>() {
            best = best.max(v);
        }
    }
    best
}

fn comment_xml(id: u32, author: &str, date: &str, text: &str) -> String {
    let mut paras = String::new();
    for line in crate::rich::lines(&text.replace("\r\n", "\n")) {
        paras.push_str("<w:p>");
        for s in line {
            let look = format!("{}{}", if s.bold { "<w:b/>" } else { "" }, if s.italic { "<w:i/>" } else { "" });
            paras.push_str("<w:r>");
            if !look.is_empty() {
                paras.push_str(&format!("<w:rPr>{look}</w:rPr>"));
            }
            for (j, piece) in s.text.split('\t').enumerate() {
                if j > 0 {
                    paras.push_str("<w:tab/>");
                }
                if !piece.is_empty() {
                    paras.push_str(&format!(r#"<w:t xml:space="preserve">{}</w:t>"#, esc(piece)));
                }
            }
            paras.push_str("</w:r>");
        }
        paras.push_str("</w:p>");
    }
    format!(r#"<w:comment w:id="{id}" w:author="{}" w:date="{date}" w:initials="{}">{paras}</w:comment>"#, esc(author), esc(&initials(author)))
}

fn read_part(z: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>, name: &str) -> Result<Option<String>> {
    match z.by_name(name) {
        Ok(mut f) => {
            let mut s = String::new();
            f.read_to_string(&mut s).map_err(err)?;
            Ok(Some(s))
        }
        Err(_) => Ok(None),
    }
}

/// Makes the annotated copy of `docx` (the student's file, which is only read) and returns its bytes.
pub fn annotate(docx: &[u8], plan: &Plan) -> Result<(Vec<u8>, Report)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).map_err(|_| "This file could not be opened as a Word document.".to_string())?;
    let doc = read_part(&mut z, "word/document.xml")?.ok_or("This file has no document part; it may not be a Word file.")?;
    let rels_name = "word/_rels/document.xml.rels";
    let rels = read_part(&mut z, rels_name)?.unwrap_or_else(|| {
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#.into()
    });
    let types = read_part(&mut z, "[Content_Types].xml")?.ok_or("This Word file has no content-type list.")?;
    const COMMENTS_TYPE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
    // The comments part the document already points to, if any.
    let existing_target = {
        let mut target = None;
        let mut r = Reader::from_str(&rels);
        while let Ok(ev) = r.read_event() {
            match ev {
                Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == b"Relationship" => {
                    let get = |k: &[u8]| e.attributes().flatten().find(|a| a.key.as_ref() == k).map(|a| String::from_utf8_lossy(&a.value).into_owned());
                    if get(b"Type").as_deref() == Some(COMMENTS_TYPE) {
                        target = get(b"Target");
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        target
    };
    let comments_part = match &existing_target {
        Some(t) => match t.strip_prefix('/') {
            Some(abs) => abs.to_string(),
            None => format!("word/{t}"),
        },
        None => "word/comments.xml".to_string(),
    };
    let old_comments = read_part(&mut z, &comments_part)?;

    // Pass 1: where the text is.
    let sc = scan(&doc)?;
    let kept: Vec<&(usize, String)> = sc.paras.iter().filter(|p| !p.1.trim().is_empty()).collect();
    let reading = crate::work::read_docx_bytes(docx)?;
    let same_reading = reading.len() == kept.len() && reading.iter().zip(&kept).all(|(a, b)| a.text == b.1);

    let mut next_id = max_id(&doc).max(old_comments.as_deref().map(max_id).unwrap_or(0)) + 1;
    let mut take_id = || {
        let id = next_id;
        next_id += 1;
        id
    };
    let mut report = Report::default();
    let mut marks: BTreeMap<(usize, usize), Marks> = BTreeMap::new();
    let mut fixes: HashMap<(usize, usize), Fix> = HashMap::new();
    let mut new_comments = Vec::new();
    let first_seg = kept.first().map(|p| p.0).ok_or("The Word file has no text to attach comments to.")?;

    for note in &plan.start_notes {
        let id = take_id();
        let m = marks.entry((first_seg, 0)).or_default();
        m.starts.push(id);
        m.ends.push(id);
        new_comments.push(comment_xml(id, &plan.author, &plan.date, note));
    }
    for n in &plan.span_notes {
        let Some((seg, text)) = kept.get(n.paragraph).filter(|_| same_reading).map(|p| (p.0, &p.1)) else {
            report.spans_skipped += 1;
            continue;
        };
        let len = text.chars().count();
        let s = n.start.unwrap_or(0).min(len);
        let e = n.end.unwrap_or(s).clamp(s, len);
        if !n.text.is_empty() {
            let id = take_id();
            marks.entry((seg, s)).or_default().starts.push(id);
            // The end mark goes at e; a fix spanning s..e is written before it.
            marks.entry((seg, e)).or_default().ends.push(id);
            new_comments.push(comment_xml(id, &plan.author, &plan.date, &n.text));
        }
        if let Some(fix) = &n.fix {
            let overlaps = |fstart: usize, fend: usize| if e > s { fstart < e && s < fend } else { fstart < s && s < fend };
            let fits = (e > s || !fix.is_empty())
                && !fixes.contains_key(&(seg, s))
                && !fixes.iter().any(|(&(fs, fstart), f)| fs == seg && overlaps(fstart, f.end))
                && fits_runs(&sc, seg, len, s, e);
            if fits {
                fixes.insert((seg, s), Fix { end: e, del_id: take_id(), ins_id: take_id(), text: fix.clone() });
                report.changes += 1;
            } else {
                report.fixes_skipped += 1;
            }
        }
    }
    report.comments = new_comments.len();
    let busy: HashSet<usize> = marks.keys().map(|k| k.0).chain(fixes.keys().map(|k| k.0)).collect();

    // Pass 2: copy the document, adding the marks.
    let new_doc = rewrite(&doc, &marks, &fixes, &busy, &plan.author, &plan.date, &mut next_id)?;

    // The comments part.
    let comments_xml = match &old_comments {
        Some(old) => {
            let at = old.rfind("</w:comments>").ok_or("The Word file's comments part is damaged.")?;
            format!("{}{}{}", &old[..at], new_comments.concat(), &old[at..])
        }
        None => format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{}<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{}</w:comments>"#,
            "\r\n",
            new_comments.concat()
        ),
    };
    let new_rels = if existing_target.is_some() {
        rels.clone()
    } else {
        let mut n = 1;
        while rels.contains(&format!("\"rIdOSG{n}\"")) {
            n += 1;
        }
        let at = rels.rfind("</Relationships>").ok_or("The Word file's relationship list is damaged.")?;
        format!(r#"{}<Relationship Id="rIdOSG{n}" Type="{COMMENTS_TYPE}" Target="comments.xml"/>{}"#, &rels[..at], &rels[at..])
    };
    let part_name = format!("/{comments_part}");
    let new_types = if types.contains(&format!("PartName=\"{part_name}\"")) {
        types.clone()
    } else {
        let at = types.rfind("</Types>").ok_or("The Word file's content-type list is damaged.")?;
        format!(
            r#"{}<Override PartName="{part_name}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>{}"#,
            &types[..at],
            &types[at..]
        )
    };

    // Write the package: changed parts in place, everything else copied as it was.
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let replaced: HashMap<&str, &str> = [
        ("word/document.xml", new_doc.as_str()),
        (comments_part.as_str(), comments_xml.as_str()),
        (rels_name, new_rels.as_str()),
        ("[Content_Types].xml", new_types.as_str()),
    ]
    .into_iter()
    .collect();
    let mut written: HashSet<String> = HashSet::new();
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(err)?;
        let name = f.name().map_err(err)?.to_string();
        if let Some(body) = replaced.get(name.as_str()) {
            drop(f);
            out.start_file(name.clone(), opts).map_err(err)?;
            out.write_all(body.as_bytes()).map_err(err)?;
        } else {
            out.raw_copy_file(f).map_err(err)?;
        }
        written.insert(name);
    }
    for (name, body) in &replaced {
        if !written.contains(*name) {
            out.start_file(name.to_string(), opts).map_err(err)?;
            out.write_all(body.as_bytes()).map_err(err)?;
        }
    }
    let bytes = out.finish().map_err(err)?.into_inner();
    Ok((bytes, report))
}

/// Whether start..end of a paragraph's text (segment `seg`, `len` characters) lies in plain runs, so an edit of it can be written. An
/// insertion (start equal to end) needs a plain run at that point, or at the end of the paragraph.
fn fits_runs(sc: &Scan, seg: usize, len: usize, s: usize, e: usize) -> bool {
    let mut pieces = sc.pieces.iter().filter(|p| p.seg == seg);
    if e > s {
        let over: Vec<&Piece> = pieces.filter(|p| p.offset < e && s < p.offset + p.len).collect();
        !over.is_empty() && over.iter().all(|p| p.is_text && p.plain_run)
    } else {
        pieces.any(|p| p.is_text && p.plain_run && p.offset <= s && (s < p.offset + p.len || (s == len && s == p.offset + p.len)))
    }
}

/// Whether an edit of start..end in a paragraph (counted as `work::read_docx_bytes` reads the document) can be written as a Word tracked
/// change; if not, the reason, to show before the edit is saved.
pub fn edit_fits(docx: &[u8], paragraph: usize, start: usize, end: usize) -> Result<()> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).map_err(|_| "This file could not be opened as a Word document.".to_string())?;
    let doc = read_part(&mut z, "word/document.xml")?.ok_or("This file has no document part; it may not be a Word file.")?;
    let sc = scan(&doc)?;
    let kept: Vec<&(usize, String)> = sc.paras.iter().filter(|p| !p.1.trim().is_empty()).collect();
    let reading = crate::work::read_docx_bytes(docx)?;
    if !(reading.len() == kept.len() && reading.iter().zip(&kept).all(|(a, b)| a.text == b.1)) {
        return Err("This document is laid out in a way Grade cannot edit. Add a comment instead.".into());
    }
    let (seg, text) = kept.get(paragraph).map(|p| (p.0, &p.1)).ok_or("That paragraph is not in the document.")?;
    let len = text.chars().count();
    if start > end || end > len {
        return Err("That selection is outside the paragraph.".into());
    }
    if fits_runs(&sc, seg, len, start, end) {
        Ok(())
    } else {
        Err("This passage holds a link, a field, a tab or line break, or an earlier tracked change, so it cannot be changed here. Select a shorter passage, or add a comment instead.".into())
    }
}

/// The marks for one position with something written inside them: ranges that end here, then every range that starts here, then the
/// inner text (an insertion), then the ends of ranges that also started here, so a comment on an insertion covers it.
fn marks_around(m: &Marks, inner: &str) -> String {
    let end = |id: &u32| format!(r#"<w:commentRangeEnd w:id="{id}"/><w:r><w:commentReference w:id="{id}"/></w:r>"#);
    let mut s = String::new();
    for id in m.ends.iter().filter(|id| !m.starts.contains(id)) {
        s.push_str(&end(id));
    }
    for id in &m.starts {
        s.push_str(&format!(r#"<w:commentRangeStart w:id="{id}"/>"#));
    }
    s.push_str(inner);
    for id in m.ends.iter().filter(|id| m.starts.contains(id)) {
        s.push_str(&end(id));
    }
    s
}

const DEL_CLOSE: &str = "</w:delText></w:r></w:del>";

fn del_open(id: u32, author: &str, date: &str, rs: &str, rpr: &str) -> String {
    format!(r#"<w:del w:id="{id}" w:author="{author}" w:date="{date}">{rs}{rpr}<w:delText xml:space="preserve">"#)
}

fn ins_xml(id: u32, author: &str, date: &str, rs: &str, rpr: &str, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    format!(r#"<w:ins w:id="{id}" w:author="{author}" w:date="{date}">{rs}{rpr}<w:t xml:space="preserve">{}</w:t></w:r></w:ins>"#, esc(text))
}

/// A deletion under way: where it ends, and the insertion that follows it with the formatting of the run it began in.
struct Deleting {
    end: usize,
    text: String,
    ins_id: u32,
    rs: String,
    rpr: String,
}

#[allow(clippy::too_many_arguments)]
fn rewrite(doc: &str, marks: &BTreeMap<(usize, usize), Marks>, fixes: &HashMap<(usize, usize), Fix>, busy: &HashSet<usize>, author: &str, date: &str, next_id: &mut u32) -> Result<String> {
    let mut r = Reader::from_str(doc);
    let mut out = Writer::new(Vec::new());
    let mut w = Walk::default();
    let mut done: HashSet<(usize, usize)> = HashSet::new();
    let mut fixed: HashSet<(usize, usize)> = HashSet::new();
    let mut deleting: Option<Deleting> = None;
    // The last run of the paragraph, for an insertion at its end.
    let mut last_run: Option<(String, String)> = None;
    // The run being copied: its start tag and its properties, to reopen it after a split.
    let mut run_start: Option<String> = None;
    let mut rpr = String::new();
    let mut in_rpr = 0u32;
    let mut t_start: Option<String> = None;
    let raw = |out: &mut Writer<Vec<u8>>, s: &str| out.get_mut().extend_from_slice(s.as_bytes());
    let (author, date) = (esc(author), esc(date));

    loop {
        let ev = r.read_event().map_err(|e| format!("The Word file could not be read: {e}"))?;
        // Copy of the run's properties, kept as text.
        if in_rpr > 0 {
            match &ev {
                Event::Start(e) => {
                    in_rpr += 1;
                    rpr.push_str(&tag_xml(e, false));
                }
                Event::Empty(e) => {
                    let t = tag_xml(e, false);
                    rpr.push_str(&format!("{}/>", &t[..t.len() - 1]));
                }
                Event::End(e) => {
                    in_rpr -= 1;
                    rpr.push_str(&format!("</{}>", String::from_utf8_lossy(e.name().as_ref())));
                }
                Event::Text(t) => rpr.push_str(&String::from_utf8_lossy(t)),
                _ => {}
            }
            out.write_event(ev).map_err(err)?;
            continue;
        }
        match ev {
            Event::Start(e) => {
                let name = e.name().as_ref().to_vec();
                match name.as_slice() {
                    b"w:p" => {
                        w.in_p = true;
                        w.seg += 1;
                        w.offset = 0;
                        last_run = None;
                    }
                    b"w:pPr" if w.in_p => w.in_ppr = true,
                    b"w:r" => {
                        run_start = Some(tag_xml(&e, false));
                        rpr.clear();
                    }
                    b"w:rPr" if run_start.is_some() && !w.in_ppr => {
                        in_rpr = 1;
                        rpr.push_str(&tag_xml(&e, false));
                    }
                    b"w:t" => {
                        w.in_t = true;
                        let preserve = busy.contains(&w.seg);
                        let tag = tag_xml(&e, preserve);
                        t_start = Some(tag.clone());
                        raw(&mut out, &tag);
                        continue;
                    }
                    b"w:del" => w.in_del += 1,
                    _ => {}
                }
                out.write_event(Event::Start(e)).map_err(err)?;
            }
            Event::Empty(e) => {
                let counted = match e.name().as_ref() {
                    b"w:tab" => w.in_p && !w.in_ppr && w.in_del == 0,
                    b"w:br" | b"w:cr" => w.in_p && w.in_del == 0,
                    _ => false,
                };
                if counted {
                    let key = (w.seg, w.offset);
                    if let (Some(m), Some(rs)) = (marks.get(&key), &run_start) {
                        if !done.contains(&key) {
                            raw(&mut out, &format!("</w:r>{}{rs}{rpr}", marks_xml(m)));
                            done.insert(key);
                        }
                    }
                    w.offset += 1;
                }
                out.write_event(Event::Empty(e)).map_err(err)?;
            }
            Event::Text(t) if w.in_t && w.in_del == 0 => {
                let s = t.unescape().map(|c| c.into_owned()).unwrap_or_default();
                let chars: Vec<char> = s.chars().collect();
                let mut buf = String::new();
                let mut i = 0;
                let reopen = |run: &Option<String>, rpr: &str, t: &Option<String>| -> String {
                    format!("{}{rpr}{}", run.clone().unwrap_or_else(|| "<w:r>".into()), t.clone().unwrap_or_else(|| r#"<w:t xml:space="preserve">"#.into()))
                };
                let rs = run_start.clone().unwrap_or_else(|| "<w:r>".into());
                // A deletion begun in an earlier run goes on in this one, as a deletion of its own with this run's formatting.
                if deleting.as_ref().is_some_and(|d| w.offset < d.end) && !chars.is_empty() {
                    raw(&mut out, "</w:t></w:r>");
                    let id = *next_id;
                    *next_id += 1;
                    raw(&mut out, &del_open(id, &author, &date, &rs, &rpr));
                }
                while i < chars.len() {
                    let key = (w.seg, w.offset + i);
                    if let Some(d) = &deleting {
                        if key.1 < d.end {
                            buf.push(chars[i]);
                            i += 1;
                            continue;
                        }
                        // The deletion ends here: close it, add the insertion and the marks at this point, and go on in a copy of the run.
                        raw(&mut out, &esc(&buf));
                        buf.clear();
                        let d = deleting.take().unwrap_or_else(|| unreachable!());
                        let m = marks.get(&key).filter(|_| !done.contains(&key));
                        raw(&mut out, DEL_CLOSE);
                        raw(&mut out, &ins_xml(d.ins_id, &author, &date, &d.rs, &d.rpr, &d.text));
                        if let Some(m) = m {
                            raw(&mut out, &marks_xml(m));
                            done.insert(key);
                        }
                        raw(&mut out, &reopen(&run_start, &rpr, &t_start));
                        // The same point may begin another edit.
                        continue;
                    }
                    let m = marks.get(&key).filter(|_| !done.contains(&key) && run_start.is_some());
                    let f = fixes.get(&key).filter(|_| run_start.is_some() && !fixed.contains(&key));
                    if m.is_some() || f.is_some() {
                        raw(&mut out, &esc(&buf));
                        buf.clear();
                        raw(&mut out, "</w:t></w:r>");
                        match f {
                            Some(f) if f.end == key.1 => {
                                // An insertion: a comment on it goes around it.
                                let ins = ins_xml(f.ins_id, &author, &date, &rs, &rpr, &f.text);
                                raw(&mut out, &m.map(|m| marks_around(m, &ins)).unwrap_or(ins));
                            }
                            Some(f) => {
                                if let Some(m) = m {
                                    raw(&mut out, &marks_xml(m));
                                }
                                raw(&mut out, &del_open(f.del_id, &author, &date, &rs, &rpr));
                                deleting = Some(Deleting { end: f.end, text: f.text.clone(), ins_id: f.ins_id, rs: rs.clone(), rpr: rpr.clone() });
                            }
                            None => raw(&mut out, &marks_xml(m.unwrap_or_else(|| unreachable!()))),
                        }
                        if m.is_some() {
                            done.insert(key);
                        }
                        if f.is_some() {
                            fixed.insert(key);
                        }
                        if deleting.is_none() {
                            raw(&mut out, &reopen(&run_start, &rpr, &t_start));
                        }
                        continue;
                    }
                    buf.push(chars[i]);
                    i += 1;
                }
                raw(&mut out, &esc(&buf));
                w.offset += chars.len();
                if let Some(d) = &deleting {
                    // The run's text ends inside the deletion: close this run's part of it, finishing the deletion if it ends here too.
                    raw(&mut out, DEL_CLOSE);
                    if d.end <= w.offset {
                        let d = deleting.take().unwrap_or_else(|| unreachable!());
                        raw(&mut out, &ins_xml(d.ins_id, &author, &date, &d.rs, &d.rpr, &d.text));
                        let key = (w.seg, w.offset);
                        if let Some(m) = marks.get(&key).filter(|_| !done.contains(&key)) {
                            raw(&mut out, &marks_xml(m));
                            done.insert(key);
                        }
                    }
                    raw(&mut out, &reopen(&run_start, &rpr, &t_start));
                }
            }
            Event::End(e) => {
                match e.name().as_ref() {
                    b"w:t" => {
                        w.in_t = false;
                        t_start = None;
                    }
                    b"w:r" => {
                        if let Some(rs) = run_start.take() {
                            last_run = Some((rs, rpr.clone()));
                        }
                    }
                    b"w:pPr" => w.in_ppr = false,
                    b"w:del" => w.in_del = w.in_del.saturating_sub(1),
                    b"w:p" if w.in_p => {
                        // An insertion at the end of the paragraph, in the formatting of its last run, with any comment around it.
                        let key = (w.seg, w.offset);
                        if let (Some(f), Some((rs, lrpr))) = (fixes.get(&key).filter(|f| f.end == key.1 && !fixed.contains(&key)), &last_run) {
                            let ins = ins_xml(f.ins_id, &author, &date, rs, lrpr, &f.text);
                            let m = marks.get(&key).filter(|_| !done.contains(&key));
                            raw(&mut out, &m.map(|m| marks_around(m, &ins)).unwrap_or(ins));
                            if m.is_some() {
                                done.insert(key);
                            }
                            fixed.insert(key);
                        }
                        // Marks at the end of the paragraph's text (or past it) go just before the paragraph ends.
                        let rest: Vec<(usize, usize)> = marks.range((w.seg, 0)..(w.seg + 1, 0)).map(|(k, _)| *k).filter(|k| !done.contains(k)).collect();
                        for k in rest {
                            raw(&mut out, &marks_xml(&marks[&k]));
                            done.insert(k);
                        }
                        w.in_p = false;
                        w.seg += 1;
                        w.offset = 0;
                    }
                    _ => {}
                }
                out.write_event(Event::End(e)).map_err(err)?;
            }
            Event::Eof => break,
            other => out.write_event(other).map_err(err)?,
        }
    }
    String::from_utf8(out.into_inner()).map_err(err)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

    pub fn package(body: &str) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        let parts = [
            ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_string()),
            ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string()),
            ("word/_rels/document.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#.to_string()),
            ("word/document.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W}><w:body>{body}<w:sectPr/></w:body></w:document>"#)),
            ("word/media/note.bin", "untouched bytes".to_string()),
        ];
        for (n, b) in parts {
            z.start_file(n, o).unwrap();
            z.write_all(b.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    pub fn part(bytes: &[u8], name: &str) -> String {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        read_part(&mut z, name).unwrap().unwrap()
    }

    /// The document as Word shows it with every tracked change rejected.
    fn rejected(doc: &str) -> String {
        let mut s = doc.to_string();
        while let Some(a) = s.find("<w:ins ") {
            let b = s[a..].find("</w:ins>").unwrap() + a + "</w:ins>".len();
            s.replace_range(a..b, "");
        }
        while let Some(a) = s.find("<w:del ") {
            let b = s[a..].find('>').unwrap() + a + 1;
            s.replace_range(a..b, "");
        }
        s.replace("</w:del>", "").replace("<w:delText", "<w:t").replace("</w:delText>", "</w:t>")
    }

    fn texts(doc: &str) -> Vec<String> {
        crate::work::read_docx_bytes(&package_with_doc(doc)).unwrap().into_iter().map(|p| p.text).collect()
    }

    fn package_with_doc(doc: &str) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(doc.as_bytes()).unwrap();
        z.finish().unwrap().into_inner()
    }

    fn well_formed(xml: &str) {
        let mut r = Reader::from_str(xml);
        loop {
            match r.read_event() {
                Ok(Event::Eof) => break,
                Err(e) => panic!("not well formed: {e}\n{xml}"),
                _ => {}
            }
        }
    }

    #[test]
    fn comments_and_fixes_reject_back_to_the_original() {
        // Run boundaries fall inside the cited names; a tab and a line break sit before the span.
        let body = r#"<w:p><w:r><w:t>Title</w:t></w:r></w:p><w:p/>
<w:p><w:pPr><w:ind w:firstLine="720"/></w:pPr><w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">As </w:t></w:r><w:r><w:tab/><w:t>Lark &amp; Oduya</w:t></w:r><w:r><w:br/><w:t xml:space="preserve"> (2021) said, sleep matters et. al so.</w:t></w:r></w:p>
<w:p><w:hyperlink><w:r><w:t>Linked text</w:t></w:r></w:hyperlink></w:p>"#;
        let src = package(body);
        let original = crate::work::read_docx_bytes(&src).unwrap();
        let t1 = &original[1].text;
        let amp = t1.chars().position(|c| c == '&').unwrap();
        let etal = t1.find("et. al").map(|b| t1[..b].chars().count()).unwrap();
        let plan = Plan {
            author: "Pat Grader".into(),
            date: "2026-12-08T12:00:00Z".into(),
            start_notes: vec!["Rubric total: 18 of 20.".into(), "Thesis: 5 of 5.\nClear and specific.".into()],
            span_notes: vec![
                SpanNote { paragraph: 1, start: Some(amp), end: Some(amp + 1), text: "Spell out \"and\".".into(), fix: Some("and".into()) },
                SpanNote { paragraph: 1, start: Some(etal), end: Some(etal + 6), text: "Write \"et al.\"".into(), fix: Some("et al.".into()) },
                SpanNote { paragraph: 2, start: Some(0), end: Some(6), text: "Link note.".into(), fix: Some("LINKED".into()) },
                SpanNote { paragraph: 0, start: None, end: None, text: "Whole-paragraph note.".into(), fix: None },
            ],
        };
        let (out, report) = annotate(&src, &plan).unwrap();
        assert_eq!(report, Report { comments: 6, changes: 2, fixes_skipped: 1, spans_skipped: 0 });
        let doc = part(&out, "word/document.xml");
        well_formed(&doc);
        // Rejecting every change gives the original text; accepting gives the fixes.
        let orig_texts: Vec<String> = original.iter().map(|p| p.text.clone()).collect();
        assert_eq!(texts(&rejected(&doc)), orig_texts);
        let accepted = texts(&doc);
        assert_eq!(accepted[1], t1.replace('&', "and").replace("et. al", "et al."));
        assert_eq!(accepted[2], "Linked text");
        // Formatting of the split run is kept on every piece.
        assert!(doc.contains(r#"<w:del w:id="#) && doc.matches("<w:i/>").count() == 1);
        // Comments part, relationship and content type.
        let comments = part(&out, "word/comments.xml");
        well_formed(&comments);
        assert_eq!(comments.matches("<w:comment ").count(), 6);
        assert!(comments.contains(r#"w:author="Pat Grader""#) && comments.contains(r#"w:initials="PG""#));
        assert!(comments.contains("<w:t xml:space=\"preserve\">Clear and specific.</w:t>"));
        assert!(part(&out, "word/_rels/document.xml.rels").contains("relationships/comments"));
        assert!(part(&out, "[Content_Types].xml").contains(r#"PartName="/word/comments.xml""#));
        assert_eq!(part(&out, "word/media/note.bin"), "untouched bytes");
        // Every comment has a start, an end and a reference.
        for id in 1..=6 {
            assert!(doc.contains(&format!(r#"<w:commentRangeStart w:id="{id}"/>"#)) || !comments.contains(&format!(r#"w:id="{id}""#)));
        }
        assert_eq!(doc.matches("<w:commentRangeStart").count(), 6);
        assert_eq!(doc.matches("<w:commentRangeEnd").count(), 6);
        assert_eq!(doc.matches("<w:commentReference").count(), 6);
    }

    #[test]
    fn instructor_edits_cross_formatting_insert_and_delete() {
        // "The study by Lark found good results" with "study by Lark" split across a plain and an italic run.
        let body = r#"<w:p><w:r><w:t xml:space="preserve">The study </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">by Lark</w:t></w:r><w:r><w:t xml:space="preserve"> found good results</w:t></w:r></w:p>
<w:p><w:r><w:t>Second paragraph needs a period</w:t></w:r></w:p>
<w:p><w:hyperlink><w:r><w:t>Linked text</w:t></w:r></w:hyperlink></w:p>"#;
        let src = package(body);
        let original: Vec<String> = crate::work::read_docx_bytes(&src).unwrap().into_iter().map(|p| p.text).collect();
        let at = |p: usize, s: &str| original[p].find(s).map(|b| original[p][..b].chars().count()).unwrap();
        let (s1, e1) = (at(0, "study by"), at(0, " found"));
        let good = at(0, "good ");
        let end1 = original[1].chars().count();
        let first = at(1, "paragraph");
        // Every edit can be written except the one inside the link.
        assert!(edit_fits(&src, 0, s1, e1).is_ok());
        assert!(edit_fits(&src, 1, end1, end1).is_ok());
        assert!(edit_fits(&src, 2, 0, 6).unwrap_err().contains("link"));
        assert!(edit_fits(&src, 1, 0, 999).is_err());
        let note = |paragraph, start, end, text: &str, fix: Option<&str>| SpanNote { paragraph, start: Some(start), end: Some(end), text: text.into(), fix: fix.map(String::from) };
        let plan = Plan {
            author: "Pat Grader".into(),
            date: "2026-12-10T12:00:00Z".into(),
            start_notes: vec![],
            span_notes: vec![
                note(0, s1, e1, "Name the researchers.", Some("researchers")),
                note(0, good, good + 5, "", Some("")),
                note(1, end1, end1, "", Some(".")),
                note(1, first, first, "Which one?", Some("body ")),
                note(2, 0, 6, "", Some("LINK")),
            ],
        };
        let (out, report) = annotate(&src, &plan).unwrap();
        assert_eq!(report, Report { comments: 2, changes: 4, fixes_skipped: 1, spans_skipped: 0 });
        let doc = part(&out, "word/document.xml");
        well_formed(&doc);
        assert_eq!(texts(&rejected(&doc)), original);
        let accepted = texts(&doc);
        assert_eq!(accepted[0], "The researchers found results");
        assert_eq!(accepted[1], "Second body paragraph needs a period.");
        assert_eq!(accepted[2], "Linked text");
        // The italic piece is deleted in italics; the plain piece in plain text.
        assert!(doc.contains(r#"<w:rPr><w:i/></w:rPr><w:delText xml:space="preserve">by Lark</w:delText>"#), "{doc}");
        assert!(doc.contains(r#"<w:delText xml:space="preserve">study </w:delText>"#));
        // The comment on an insertion surrounds it.
        let ins_at = doc.find(">body </w:t>").unwrap();
        let before = &doc[..ins_at];
        assert!(before.rfind("<w:commentRangeStart").unwrap() > before.rfind("</w:r>").unwrap(), "{doc}");
        assert!(doc[ins_at..].starts_with(">body </w:t></w:r></w:ins><w:commentRangeEnd"), "{doc}");
        // Tracked-change ids never repeat, and none is a comment's id.
        let ids_of = |tag: &str| -> Vec<String> {
            doc.match_indices(&format!("<{tag} w:id=\"")).map(|(i, m)| doc[i + m.len()..].split('"').next().unwrap().to_string()).collect()
        };
        let mut changes = [ids_of("w:del"), ids_of("w:ins")].concat();
        let comment_ids = ids_of("w:commentRangeStart");
        assert!(changes.iter().all(|c| !comment_ids.contains(c)));
        let n = changes.len();
        changes.sort();
        changes.dedup();
        assert_eq!(changes.len(), n, "{doc}");
        assert_eq!(n, 6);
    }

    #[test]
    fn ids_follow_existing_ones_and_existing_comments_are_kept() {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        let files = [
            ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/></Types>"#.to_string()),
            ("word/_rels/document.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/></Relationships>"#.to_string()),
            ("word/document.xml", format!(r#"<w:document {W}><w:body><w:p><w:commentRangeStart w:id="40"/><w:r><w:t>Old note here.</w:t></w:r><w:commentRangeEnd w:id="40"/></w:p></w:body></w:document>"#)),
            ("word/comments.xml", format!(r#"<w:comments {W}><w:comment w:id="40" w:author="Student"><w:p><w:r><w:t>Mine</w:t></w:r></w:p></w:comment></w:comments>"#)),
        ];
        for (n, b) in files {
            z.start_file(n, o).unwrap();
            z.write_all(b.as_bytes()).unwrap();
        }
        let src = z.finish().unwrap().into_inner();
        let plan = Plan { author: "A B".into(), date: "2026-12-08T00:00:00Z".into(), start_notes: vec!["New".into()], span_notes: vec![] };
        let (out, _) = annotate(&src, &plan).unwrap();
        let comments = part(&out, "word/comments.xml");
        assert!(comments.contains(r#"w:id="40""#) && comments.contains(r#"w:id="41""#));
        assert_eq!(part(&out, "word/_rels/document.xml.rels").matches("relationships/comments").count(), 1);
        assert_eq!(part(&out, "[Content_Types].xml").matches("/word/comments.xml").count(), 1);
    }

    #[test]
    fn bold_and_italic_reach_the_word_comment() {
        let xml = comment_xml(1, "Pat Grader", "2026-12-16T12:00:00Z", "Use <i>APA &\nStyle</i>, <b>now</b>; p < .05");
        well_formed(&xml.replace("w:", ""));
        assert!(xml.contains(r#"<w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">APA &amp;</w:t></w:r></w:p><w:p><w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">Style</w:t></w:r>"#), "{xml}");
        assert!(xml.contains(r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">now</w:t></w:r><w:r><w:t xml:space="preserve">; p &lt; .05</w:t></w:r>"#), "{xml}");
    }

    #[test]
    fn date_and_initials() {
        let d = now_iso();
        assert!(d.len() == 20 && d.ends_with('Z') && d.starts_with("20"), "{d}");
        assert_eq!(initials("pat  de grader"), "PDG");
    }
}

/// Development check against real Word files (synthetic only): with GRADE_ANNOTATE_IN and GRADE_ANNOTATE_OUT set, annotates the input
/// with two rubric comments and its APA 7 findings, and writes the copy. Run with `cargo test word_round_trip -- --ignored`.
#[cfg(test)]
#[test]
#[ignore]
fn word_round_trip() {
    let (Ok(inp), Ok(out)) = (std::env::var("GRADE_ANNOTATE_IN"), std::env::var("GRADE_ANNOTATE_OUT")) else { return };
    let bytes = std::fs::read(inp).unwrap();
    let doc = crate::work::to_apa(&crate::work::read_docx_bytes(&bytes).unwrap());
    let mut plan = Plan { author: "Pat Grader".into(), date: now_iso(), start_notes: vec!["Paper 1: 17.5 of 20.".into(), "Sources: 7.5 of 10.\n  Cite two more \u{201c}peer reviewed\u{201d} sources.\tThanks!".into()], span_notes: vec![] };
    for f in apa7::review(&doc) {
        match f.paragraph {
            Some(p) => plan.span_notes.push(SpanNote { paragraph: p, start: f.start, end: f.end, text: f.message, fix: f.fix }),
            None => plan.start_notes.push(format!("APA 7: {}", f.message)),
        }
    }
    let (o, r) = annotate(&bytes, &plan).unwrap();
    std::fs::write(out, o).unwrap();
    println!("REPORT {r:?}");
}
