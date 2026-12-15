// SPDX-License-Identifier: Apache-2.0
//! Reading student work for the viewer and the APA review. A .docx is read as paragraphs with the formatting that matters for APA (style,
//! alignment, indents, line spacing, font, size, bold), resolved through the document's styles. Plain text and Markdown are read as
//! paragraphs. PDFs and images are shown by the window itself from the course's originals folder. Nothing is ever written to the file.

use crate::checks::Checks;
use crate::project::{err, Result};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Para {
    pub text: String,
    pub style: Option<String>,
    pub heading_level: Option<u8>,
    pub alignment: Option<String>,
    pub first_line_indent_twips: Option<i32>,
    pub hanging_indent_twips: Option<i32>,
    pub left_indent_twips: Option<i32>,
    pub line_spacing: Option<f32>,
    pub font: Option<String>,
    pub font_size_pt: Option<f32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    /// Italic stretches of the text as character ranges (Word files only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub italic_spans: Vec<(usize, usize)>,
    /// Whether the paragraph starts a new page (Word files only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_page: Option<bool>,
    /// Whether the paragraph is a table cell (Word files only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_table: bool,
    /// Footnote and endnote numbers in the paragraph: where each stands (in characters), its id, and whether it is an endnote.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub note_refs: Vec<(usize, String, bool)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum View {
    /// Text the window lays out itself.
    Text { paragraphs: Vec<Para>, formatted: bool },
    /// A file the window shows directly (PDF, image).
    File { path: String, mime: String },
    /// A file the window shows from memory (a locked course's PDF or image), as base64.
    Data { data: String, mime: String },
    /// Audio or video from a locked course, unsealed in memory and served by the app's own `osgmedia` scheme under this token.
    Stream { token: String, mime: String },
    Unsupported { message: String },
}

pub fn kind_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn view(path: &Path) -> Result<View> {
    view_bytes(&kind_of(path), &std::fs::read(path).map_err(err)?, Some(path))
}

/// The view of a file's contents. `ext` is the original file's extension. With `on_disk`, PDFs and images are shown from that plain
/// file; without it (a locked course) they are passed to the window in memory and never written out unsealed.
pub fn view_bytes(ext: &str, bytes: &[u8], on_disk: Option<&Path>) -> Result<View> {
    use base64::Engine;
    let ext = ext.to_lowercase();
    let file = |mime: String| match on_disk {
        Some(p) => View::File { path: p.to_string_lossy().into_owned(), mime },
        None => View::Data { data: base64::engine::general_purpose::STANDARD.encode(bytes), mime },
    };
    match ext.as_str() {
        "docx" => Ok(View::Text { paragraphs: read_docx_bytes(bytes)?, formatted: true }),
        "txt" | "text" => Ok(View::Text { paragraphs: read_text(bytes, false), formatted: false }),
        "md" | "markdown" => Ok(View::Text { paragraphs: read_text(bytes, true), formatted: false }),
        "pdf" => Ok(file("application/pdf".into())),
        "png" | "gif" | "webp" | "bmp" => Ok(file(format!("image/{ext}"))),
        "jpg" | "jpeg" => Ok(file("image/jpeg".into())),
        e if crate::media::mime_of(e).is_some() => Ok(file(crate::media::mime_of(e).unwrap_or_default().into())),
        _ => Ok(View::Unsupported { message: format!("Files of type .{ext} cannot be shown yet. The file is kept in the course folder.") }),
    }
}

pub fn read_text(bytes: &[u8], markdown: bool) -> Vec<Para> {
    let text = crate::roster::decode(bytes).replace("\r\n", "\n");
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let block = block.trim_matches('\n');
        if block.trim().is_empty() {
            continue;
        }
        // Lines between Markdown headings; in plain text, the whole block.
        let mut run: Vec<&str> = Vec::new();
        for line in block.lines() {
            let hashes = if markdown { line.chars().take_while(|&c| c == '#').count() } else { 0 };
            if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
                push_lines(&mut out, &run);
                run.clear();
                out.push(Para { text: line[hashes..].trim().to_string(), heading_level: Some(hashes as u8), ..Default::default() });
            } else {
                run.push(line);
            }
        }
        push_lines(&mut out, &run);
    }
    out
}

/// Adds a run of lines that has no blank line in it. Usually that is one paragraph wrapped across lines, joined with spaces. But
/// when every line is short (a title page) or ends like a finished paragraph (a paper typed one paragraph per line, or a reference
/// list typed one entry per line), each line is its own paragraph.
fn push_lines(out: &mut Vec<Para>, run: &[&str]) {
    let lines: Vec<&str> = run.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
        return;
    }
    let ends_paragraph = |l: &str| {
        let last_word = l.rsplit(' ').next().unwrap_or("");
        l.ends_with(['.', '!', '?', ':', '"', '\u{201d}']) || last_word.starts_with("http") || last_word.starts_with("doi:")
    };
    if lines.len() > 1 && lines.iter().all(|l| l.chars().count() < 60 || ends_paragraph(l)) {
        out.extend(lines.iter().map(|l| Para { text: l.to_string(), ..Default::default() }));
    } else {
        out.push(Para { text: lines.join(" "), ..Default::default() });
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// .docx

#[derive(Debug, Clone, Default)]
struct Props {
    jc: Option<String>,
    first_line: Option<i32>,
    hanging: Option<i32>,
    left: Option<i32>,
    line: Option<f32>,
    font: Option<String>,
    size: Option<f32>,
    bold: Option<bool>,
    italic: Option<bool>,
    outline: Option<u8>,
}

impl Props {
    fn over(&self, base: &Props) -> Props {
        Props {
            jc: self.jc.clone().or(base.jc.clone()),
            // Word keeps one first-line value: an indent or a hanging indent. Setting either replaces both.
            first_line: if self.first_line.is_some() || self.hanging.is_some() { self.first_line } else { base.first_line },
            hanging: if self.first_line.is_some() || self.hanging.is_some() { self.hanging } else { base.hanging },
            left: self.left.or(base.left),
            line: self.line.or(base.line),
            font: self.font.clone().or(base.font.clone()),
            size: self.size.or(base.size),
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            outline: self.outline.or(base.outline),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Style {
    name: String,
    based_on: Option<String>,
    props: Props,
}

fn zip_part(bytes: &[u8], name: &str) -> Result<Option<String>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| "This .docx file could not be opened. It may be damaged or not a Word file.".to_string())?;
    let r = match z.by_name(name) {
        Ok(mut part) => {
            let mut s = String::new();
            part.read_to_string(&mut s).map_err(err)?;
            Some(s)
        }
        Err(_) => None,
    };
    Ok(r)
}

fn attr(e: &BytesStart, key: &str) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.as_ref() == key.as_bytes()).and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
}

fn on_off(e: &BytesStart) -> bool {
    !matches!(attr(e, "w:val").as_deref(), Some("0") | Some("false") | Some("off"))
}

/// Applies one property element (inside pPr or rPr) to `p`.
fn apply_prop(e: &BytesStart, p: &mut Props) {
    match e.name().as_ref() {
        b"w:jc" => p.jc = attr(e, "w:val"),
        b"w:ind" => {
            if let Some(v) = attr(e, "w:firstLine").and_then(|v| v.parse().ok()) {
                p.first_line = Some(v);
            }
            if let Some(v) = attr(e, "w:hanging").and_then(|v| v.parse().ok()) {
                p.hanging = Some(v);
            }
            if let Some(v) = attr(e, "w:left").or_else(|| attr(e, "w:start")).and_then(|v| v.parse().ok()) {
                p.left = Some(v);
            }
        }
        b"w:spacing" => {
            if let Some(line) = attr(e, "w:line").and_then(|v| v.parse::<f32>().ok()) {
                let rule = attr(e, "w:lineRule").unwrap_or_else(|| "auto".into());
                if rule == "auto" {
                    p.line = Some((line / 240.0 * 100.0).round() / 100.0);
                }
            }
        }
        b"w:rFonts" => {
            if let Some(f) = attr(e, "w:ascii").or_else(|| attr(e, "w:hAnsi")) {
                p.font = Some(f);
            }
        }
        b"w:sz" => p.size = attr(e, "w:val").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 2.0),
        b"w:b" => p.bold = Some(on_off(e)),
        b"w:i" => p.italic = Some(on_off(e)),
        b"w:outlineLvl" => p.outline = attr(e, "w:val").and_then(|v| v.parse::<u8>().ok()).map(|v| v + 1),
        _ => {}
    }
}

fn read_styles(xml: &str) -> (Props, HashMap<String, Style>, Option<String>) {
    let mut defaults = Props::default();
    let mut styles = HashMap::new();
    let mut default_para: Option<String> = None;
    let mut r = Reader::from_str(xml);
    let mut cur: Option<(String, Style)> = None;
    let mut in_defaults = false;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:docDefaults" => in_defaults = true,
                b"w:style" => {
                    let id = attr(&e, "w:styleId").unwrap_or_default();
                    if attr(&e, "w:type").as_deref() == Some("paragraph") && attr(&e, "w:default").as_deref() == Some("1") {
                        default_para = Some(id.clone());
                    }
                    cur = Some((id, Style::default()));
                }
                b"w:name" => {
                    if let Some((_, s)) = cur.as_mut() {
                        s.name = attr(&e, "w:val").unwrap_or_default();
                    }
                }
                b"w:basedOn" => {
                    if let Some((_, s)) = cur.as_mut() {
                        s.based_on = attr(&e, "w:val");
                    }
                }
                _ => {
                    if let Some((_, s)) = cur.as_mut() {
                        apply_prop(&e, &mut s.props);
                    } else if in_defaults {
                        apply_prop(&e, &mut defaults);
                    }
                }
            },
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:docDefaults" => in_defaults = false,
                b"w:style" => {
                    if let Some((id, s)) = cur.take() {
                        styles.insert(id, s);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    (defaults, styles, default_para)
}

fn resolve(styles: &HashMap<String, Style>, id: &str, depth: u8) -> Props {
    match styles.get(id) {
        Some(s) if depth < 20 => {
            let base = s.based_on.as_deref().map(|b| resolve(styles, b, depth + 1)).unwrap_or_default();
            s.props.over(&base)
        }
        _ => Props::default(),
    }
}

fn heading_from_name(name: &str) -> Option<u8> {
    let n = name.to_lowercase();
    n.strip_prefix("heading ").and_then(|d| d.trim().parse().ok()).filter(|d| (1..=9).contains(d))
}

pub fn read_docx(path: &Path) -> Result<Vec<Para>> {
    read_docx_bytes(&std::fs::read(path).map_err(err)?)
}

pub fn read_docx_bytes(bytes: &[u8]) -> Result<Vec<Para>> {
    let doc = zip_part(bytes, "word/document.xml")?.ok_or("This file has no document part; it may not be a Word file.")?;
    let (defaults, styles, default_para) = zip_part(bytes, "word/styles.xml")?.map(|s| read_styles(&s)).unwrap_or_default();
    let mut out = Vec::new();
    let mut r = Reader::from_str(&doc);
    // State for the paragraph being read.
    let mut in_p = false;
    let mut in_ppr = false;
    let mut in_rpr = false;
    let mut in_t = false;
    let mut in_del = 0u32;
    let mut style_id: Option<String> = None;
    let mut direct = Props::default();
    let mut run = Props::default();
    let mut runs: Vec<(usize, Props)> = Vec::new(); // characters, run props
    let mut text = String::new();
    // Page breaks: one before this paragraph's text, and one carried to the next paragraph with text
    // (a break after the text, a section break, or a break in a blank paragraph).
    let mut break_here = false;
    let mut break_next = false;
    let mut carried = false;
    let mut tables = 0u32;
    let mut note_refs: Vec<(usize, String, bool)> = Vec::new();
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"w:p" => {
                    in_p = true;
                    break_here = false;
                    carried = std::mem::take(&mut break_next);
                    note_refs.clear();
                    style_id = None;
                    direct = Props::default();
                    runs.clear();
                    text.clear();
                }
                b"w:pPr" if in_p => in_ppr = true,
                b"w:tbl" => tables += 1,
                // A section break in a paragraph's properties: the next section starts on a new page unless it says otherwise.
                b"w:sectPr" if in_ppr => break_next = true,
                b"w:rPr" if in_p && !in_ppr => in_rpr = true,
                b"w:r" => run = Props::default(),
                b"w:t" => in_t = true,
                b"w:del" => in_del += 1,
                _ => {
                    if in_rpr {
                        apply_prop(&e, &mut run);
                    } else if in_ppr {
                        apply_prop(&e, &mut direct);
                    }
                }
            },
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:pStyle" if in_ppr => style_id = attr(&e, "w:val"),
                b"w:footnoteReference" | b"w:endnoteReference" if in_p && in_del == 0 => {
                    if let Some(id) = attr(&e, "w:id") {
                        note_refs.push((text.chars().count(), id, e.name().as_ref() == b"w:endnoteReference"));
                    }
                }
                b"w:pageBreakBefore" if in_ppr => break_here = attr(&e, "w:val").is_none_or(|v| v != "0" && v != "false"),
                b"w:type" if in_ppr => {
                    // A section break that does not start a new page.
                    if attr(&e, "w:val").as_deref() == Some("continuous") {
                        break_next = false;
                    }
                }
                b"w:br" if in_p && in_del == 0 && attr(&e, "w:type").as_deref() == Some("page") => {
                    if text.trim().is_empty() {
                        break_here = true;
                    } else {
                        break_next = true;
                    }
                    text.push('\n');
                    runs.push((1, run.clone()));
                }
                b"w:tab" if in_p && !in_ppr && in_del == 0 => {
                    text.push('\t');
                    runs.push((1, run.clone()));
                }
                b"w:br" | b"w:cr" if in_p && in_del == 0 => {
                    text.push('\n');
                    runs.push((1, run.clone()));
                }
                // A character style such as Emphasis: its italics, unless the run says otherwise after it.
                b"w:rStyle" if in_rpr => {
                    if let Some(i) = attr(&e, "w:val").map(|s| resolve(&styles, &s, 0).italic).flatten() {
                        run.italic = Some(i);
                    }
                }
                _ => {
                    if in_rpr {
                        apply_prop(&e, &mut run);
                    } else if in_ppr && !in_rpr {
                        apply_prop(&e, &mut direct);
                    }
                }
            },
            Ok(Event::Text(t)) if in_t && in_del == 0 => {
                let s = t.unescape().map(|c| c.into_owned()).unwrap_or_default();
                runs.push((s.chars().count(), run.clone()));
                text.push_str(&s);
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:t" => in_t = false,
                b"w:pPr" => in_ppr = false,
                b"w:rPr" => in_rpr = false,
                b"w:del" => in_del = in_del.saturating_sub(1),
                b"w:tbl" => tables = tables.saturating_sub(1),
                b"w:p" if in_p => {
                    in_p = false;
                    let sid = style_id.clone().or(default_para.clone());
                    let style_props = sid.as_deref().map(|s| resolve(&styles, s, 0)).unwrap_or_default();
                    let para = direct.over(&style_props.over(&defaults));
                    // Run formatting that covers most of the text wins over the paragraph's own.
                    let total: usize = runs.iter().map(|(n, _)| n).sum();
                    let majority = |f: &dyn Fn(&Props) -> bool| total > 0 && runs.iter().filter(|(_, p)| f(p)).map(|(n, _)| n).sum::<usize>() * 2 > total;
                    let font = runs.iter().find_map(|(_, p)| p.font.clone()).filter(|_| majority(&|p: &Props| p.font.is_some())).or(para.font.clone());
                    let size = runs.iter().find_map(|(_, p)| p.size).filter(|_| majority(&|p: &Props| p.size.is_some())).or(para.size);
                    let bold = if majority(&|p: &Props| p.bold == Some(true)) { Some(true) } else { Some(para.bold.unwrap_or(false)) };
                    let italic = if majority(&|p: &Props| p.italic == Some(true)) { Some(true) } else { Some(para.italic.unwrap_or(false)) };
                    let mut italic_spans: Vec<(usize, usize)> = Vec::new();
                    let mut at = 0;
                    for (n, p) in &runs {
                        if p.italic.or(para.italic) == Some(true) {
                            match italic_spans.last_mut() {
                                Some(last) if last.1 == at => last.1 += n,
                                _ => italic_spans.push((at, at + n)),
                            }
                        }
                        at += n;
                    }
                    let name = sid.as_deref().and_then(|s| styles.get(s)).map(|s| s.name.clone());
                    let heading = name.as_deref().and_then(heading_from_name).or(para.outline).map(|h| h.min(9));
                    out.push(Para {
                        text: std::mem::take(&mut text),
                        style: name,
                        heading_level: heading,
                        alignment: Some(match para.jc.as_deref() {
                            Some("center") => "center".into(),
                            Some("right") | Some("end") => "right".into(),
                            Some("both") | Some("distribute") => "justify".into(),
                            _ => "left".into(),
                        }),
                        first_line_indent_twips: Some(para.first_line.unwrap_or(0)),
                        hanging_indent_twips: Some(para.hanging.unwrap_or(0)),
                        left_indent_twips: Some(para.left.unwrap_or(0)),
                        line_spacing: Some(para.line.unwrap_or(1.0)),
                        font,
                        font_size_pt: size,
                        bold,
                        italic,
                        italic_spans,
                        new_page: Some(break_here),
                        in_table: tables > 0,
                        note_refs: std::mem::take(&mut note_refs),
                    });
                    let last = out.last_mut().unwrap();
                    if last.text.trim().is_empty() {
                        // A blank paragraph passes its breaks on.
                        break_next |= break_here || carried;
                    } else {
                        last.new_page = Some(break_here || carried);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("This .docx file could not be read: {e}")),
            _ => {}
        }
    }
    // Empty paragraphs (blank lines) are layout, not content.
    out.retain(|p| !p.text.trim().is_empty());
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    /// Builds a minimal .docx for tests (synthetic content only).
    pub fn make_docx(path: &Path, body: &str, styles: &str) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("[Content_Types].xml", o).unwrap();
        z.write_all(br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#).unwrap();
        z.start_file("word/document.xml", o).unwrap();
        write!(z, r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#).unwrap();
        z.start_file("word/styles.xml", o).unwrap();
        write!(z, r#"<?xml version="1.0"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{styles}</w:styles>"#).unwrap();
        z.finish().unwrap();
    }

    #[test]
    fn italics_are_read_word_by_word() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.docx");
        let styles = r#"<w:style w:type="character" w:styleId="Emphasis"><w:name w:val="Emphasis"/><w:rPr><w:i/></w:rPr></w:style>"#;
        let body = r#"<w:p><w:r><w:t xml:space="preserve">Lee, A. (2020). Title. </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>Mind,</w:t></w:r><w:r><w:rPr><w:rStyle w:val="Emphasis"/></w:rPr><w:t xml:space="preserve"> 4</w:t></w:r><w:r><w:t>(2), 1</w:t></w:r><w:r><w:rPr><w:rStyle w:val="Emphasis"/><w:i w:val="0"/></w:rPr><w:t>.</w:t></w:r></w:p>"#;
        make_docx(&p, body, styles);
        let paras = read_docx_bytes(&std::fs::read(&p).unwrap()).unwrap();
        let s = &paras[0];
        let it: Vec<String> = s.italic_spans.iter().map(|r| s.text.chars().skip(r.0).take(r.1 - r.0).collect()).collect();
        assert_eq!(it, ["Mind, 4"]);
        assert_eq!(to_apa(&paras).paragraphs[0].italic_spans.as_ref().map(|v| v.len()), Some(1));
    }

    #[test]
    fn docx_paragraphs_and_formatting() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.docx");
        let styles = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman"/><w:sz w:val="24"/></w:rPr></w:rPrDefault>
            <w:pPrDefault><w:pPr><w:spacing w:line="480" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
            <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:ind w:firstLine="720"/></w:pPr></w:style>
            <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="center"/><w:ind w:firstLine="0"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>"#;
        let body = r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Method</w:t></w:r></w:p>
            <w:p><w:r><w:t xml:space="preserve">Body text </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>here</w:t></w:r><w:del><w:r><w:delText>gone</w:delText></w:r></w:del></w:p>
            <w:p/>
            <w:p><w:pPr><w:ind w:left="720" w:hanging="720"/><w:spacing w:line="240" w:lineRule="auto"/></w:pPr><w:r><w:t>Lee, A. (2020). Title.</w:t></w:r></w:p>"#;
        make_docx(&p, body, styles);
        let paras = read_docx(&p).unwrap();
        assert_eq!(paras.len(), 3);
        assert_eq!(paras[0].text, "Method");
        assert_eq!(paras[0].heading_level, Some(1));
        assert_eq!(paras[0].alignment.as_deref(), Some("center"));
        assert_eq!(paras[0].bold, Some(true));
        assert_eq!(paras[0].first_line_indent_twips, Some(0));
        assert_eq!(paras[1].text, "Body text here");
        assert_eq!(paras[1].first_line_indent_twips, Some(720));
        assert_eq!(paras[1].line_spacing, Some(2.0));
        assert_eq!(paras[1].font.as_deref(), Some("Times New Roman"));
        assert_eq!(paras[1].font_size_pt, Some(12.0));
        assert_eq!(paras[2].hanging_indent_twips, Some(720));
        assert_eq!(paras[2].line_spacing, Some(1.0));
        assert_eq!(paras.iter().map(|p| p.new_page).collect::<Vec<_>>(), [Some(false); 3]);
    }

    #[test]
    fn a_paragraphs_own_first_line_replaces_the_styles_hanging_indent() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.docx");
        let styles = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:ind w:firstLine="720"/></w:pPr></w:style>
            <w:style w:type="paragraph" w:styleId="Entry"><w:name w:val="Entry"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="720" w:hanging="720"/></w:pPr></w:style>"#;
        let body = r#"<w:p><w:pPr><w:pStyle w:val="Entry"/></w:pPr><w:r><w:t>Abel, Ann. Hanging.</w:t></w:r></w:p>
            <w:p><w:pPr><w:pStyle w:val="Entry"/><w:ind w:firstLine="0" w:left="0"/></w:pPr><w:r><w:t>Baker, Bo. Flat.</w:t></w:r></w:p>"#;
        make_docx(&p, body, styles);
        let paras = read_docx(&p).unwrap();
        assert_eq!((paras[0].hanging_indent_twips, paras[0].left_indent_twips), (Some(720), Some(720)));
        assert_eq!((paras[1].hanging_indent_twips, paras[1].first_line_indent_twips), (Some(0), Some(0)));
    }

    #[test]
    fn page_breaks_and_margins() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.docx");
        // A break after the text, a break in a blank paragraph, a break before the text, page-break-before, and a section break.
        let body = r#"<w:p><w:r><w:t>One</w:t><w:br w:type="page"/></w:r></w:p>
            <w:p><w:r><w:t>Two</w:t></w:r></w:p>
            <w:p><w:r><w:br w:type="page"/></w:r></w:p>
            <w:p><w:r><w:t>Three</w:t></w:r></w:p>
            <w:p><w:r><w:br w:type="page"/><w:t>Four</w:t></w:r></w:p>
            <w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:r><w:t>Five</w:t></w:r></w:p>
            <w:p><w:pPr><w:sectPr><w:pgMar w:top="1440" w:right="1152" w:bottom="1440" w:left="1440"/></w:sectPr></w:pPr><w:r><w:t>Six</w:t></w:r></w:p>
            <w:p><w:r><w:t>Seven</w:t><w:br/></w:r></w:p>
            <w:p><w:r><w:t>Eight</w:t></w:r></w:p>
            <w:sectPr><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>"#;
        make_docx(&p, body, "");
        let bytes = std::fs::read(&p).unwrap();
        let paras = read_docx_bytes(&bytes).unwrap();
        let got: Vec<(&str, bool)> = paras.iter().map(|p| (p.text.trim(), p.new_page == Some(true))).collect();
        assert_eq!(got, [("One", false), ("Two", true), ("Three", true), ("Four", true), ("Five", true), ("Six", false), ("Seven", true), ("Eight", false)]);
        assert_eq!(read_margins(&bytes).unwrap(), [[1440, 1152, 1440, 1440], [1440, 1440, 1440, 1440]]);
    }

    #[test]
    fn footnotes_and_endnotes_are_read_with_where_their_numbers_stand() {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
        let parts = [
            ("word/document.xml", format!(r#"<w:document {w}><w:body><w:p><w:r><w:t>Rest helps.</w:t></w:r><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="1"/></w:r><w:r><w:t xml:space="preserve"> Sleep too,</w:t></w:r><w:r><w:endnoteReference w:id="2"/></w:r><w:r><w:t xml:space="preserve"> they say.</w:t></w:r></w:p></w:body></w:document>"#)),
            ("word/footnotes.xml", format!(r#"<w:footnotes {w}><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> Ana Vega, </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>Sleep</w:t></w:r><w:r><w:t xml:space="preserve"> (Norton, 2019), 42.</w:t></w:r></w:p></w:footnote></w:footnotes>"#)),
            ("word/endnotes.xml", format!(r#"<w:endnotes {w}><w:endnote w:id="2"><w:p><w:r><w:endnoteRef/></w:r><w:r><w:t xml:space="preserve"> Vega, </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>Sleep</w:t></w:r><w:r><w:t>, 44.</w:t></w:r></w:p></w:endnote></w:endnotes>"#)),
        ];
        for (name, x) in parts {
            z.start_file(name, o).unwrap();
            z.write_all(x.as_bytes()).unwrap();
        }
        let bytes = z.finish().unwrap().into_inner();
        let paras = read_docx_bytes(&bytes).unwrap();
        assert_eq!(paras[0].text, "Rest helps. Sleep too, they say.");
        let notes = notes_of(&paras, &bytes).unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!((notes[0].at, notes[0].endnote, notes[0].text.as_str()), (11, false, "Ana Vega, Sleep (Norton, 2019), 42."));
        assert_eq!((notes[1].at, notes[1].endnote, notes[1].text.as_str()), (22, true, "Vega, Sleep, 44."));
        let italic = |n: &apa7::Note| n.italic_spans.iter().map(|&(s, e)| n.text.chars().skip(s).take(e - s).collect::<String>()).collect::<Vec<_>>();
        assert_eq!(italic(&notes[0]), ["Sleep"]);
        assert_eq!(italic(&notes[1]), ["Sleep"]);
    }

    #[test]
    fn table_cells_are_marked() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.docx");
        let body = r#"<w:p><w:r><w:t>Before</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>35S</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>After</w:t></w:r></w:p>"#;
        make_docx(&p, body, "");
        let paras = read_docx(&p).unwrap();
        assert_eq!(paras.iter().map(|p| (p.text.as_str(), p.in_table)).collect::<Vec<_>>(), [("Before", false), ("35S", true), ("After", false)]);
        assert_eq!(to_apa(&paras).paragraphs[1].in_table, Some(true));
    }

    #[test]
    fn text_and_markdown() {
        let t = read_text(b"Title\nName\n\nA long paragraph that wraps across two lines in the file and should be joined into one paragraph\nhere.", false);
        assert_eq!(t.len(), 3);
        assert!(t[2].text.ends_with("paragraph here."));
        let m = read_text(b"# Intro\nA Markdown paragraph wrapped by an editor at a fixed width, so it\nruns on here.\n\n## Part\nx", true);
        assert_eq!(m[0].heading_level, Some(1));
        assert_eq!(m[1].text, "A Markdown paragraph wrapped by an editor at a fixed width, so it runs on here.");
        assert_eq!(m[2].heading_level, Some(2));
    }

    #[test]
    fn a_paper_typed_one_paragraph_per_line_keeps_its_paragraphs() {
        // No blank lines at all: a title line, two body paragraphs, a heading and two reference entries ending in a DOI or URL.
        let text = "Sleep and Adjustment\n\
            First-year students who sleep poorly report more stress than their peers, and the gap widens by spring term (Ames, 2020).\n\
            A second study found the same pattern among commuting students, though the effect was smaller (Bell & Cho, 2019).\n\
            # References\n\
            Ames, R. (2020). Sleep in the first year. Journal of College Life, 4(1), 1-9. https://doi.org/10.5555/jcl.2020.041\n\
            Bell, T., & Cho, M. (2019). Commuting and rest. Student Health Notes, 2(3), 5-8. https://www.example.org/bell-2019";
        for md in [false, true] {
            let p = read_text(text.as_bytes(), md);
            let texts: Vec<&str> = p.iter().map(|x| x.text.as_str()).collect();
            assert_eq!(texts.len(), 6, "markdown={md}: {texts:?}");
            assert!(texts[4].starts_with("Ames, R. (2020)"));
            assert!(texts[5].starts_with("Bell, T."));
            assert_eq!(p[3].heading_level, if md { Some(1) } else { None });
        }
    }
}

/// The page headers a Word paper uses: for each section, the header most pages show and, where the first page has its own, that one.
/// A section without headers of its own carries on with the previous section's, as Word does.
/// The page margins of each section of a Word paper, in twips: top, right, bottom, left.
pub fn read_margins(bytes: &[u8]) -> Result<Vec<[i32; 4]>> {
    let doc = zip_part(bytes, "word/document.xml")?.ok_or("This file has no document part; it may not be a Word file.")?;
    let mut out = Vec::new();
    let mut r = Reader::from_str(&doc);
    loop {
        match r.read_event() {
            Ok(Event::Empty(e)) | Ok(Event::Start(e)) if e.name().as_ref() == b"w:pgMar" => {
                let v = |k: &str| attr(&e, k).and_then(|s| s.parse::<i32>().ok()).unwrap_or(1440);
                out.push([v("w:top"), v("w:right"), v("w:bottom"), v("w:left")]);
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("This .docx file could not be read: {e}")),
            _ => {}
        }
    }
    Ok(out)
}

pub fn read_headers(bytes: &[u8]) -> Result<Vec<apa7::Header>> {
    read_running(bytes, b"w:headerReference")
}

/// The page footers, read the same way as the headers. Chicago and Turabian allow the page number at the foot of the page.
pub fn read_footers(bytes: &[u8]) -> Result<Vec<apa7::Header>> {
    read_running(bytes, b"w:footerReference")
}

/// The headers (`w:headerReference`) or footers (`w:footerReference`) the paper's sections use.
fn read_running(bytes: &[u8], reference: &[u8]) -> Result<Vec<apa7::Header>> {
    let doc = zip_part(bytes, "word/document.xml")?.ok_or("This file has no document part; it may not be a Word file.")?;
    let mut targets: HashMap<String, String> = HashMap::new();
    if let Some(rels) = zip_part(bytes, "word/_rels/document.xml.rels")? {
        let mut r = Reader::from_str(&rels);
        loop {
            match r.read_event() {
                Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == b"Relationship" => {
                    if let (Some(id), Some(t)) = (attr(&e, "Id"), attr(&e, "Target")) {
                        targets.insert(id, t.strip_prefix('/').map(str::to_string).unwrap_or_else(|| format!("word/{t}")));
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
    }
    let (mut main, mut first): (Option<String>, Option<String>) = (None, None);
    // (part, for the first page only), in order, without repeats.
    let mut used: Vec<(Option<String>, bool)> = Vec::new();
    let mut r = Reader::from_str(&doc);
    let (mut in_sect, mut in_old, mut title_page) = (false, false, false);
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:sectPr" if !in_old => {
                    in_sect = true;
                    title_page = false;
                }
                b"w:sectPrChange" => in_old = true,
                b"w:titlePg" if in_sect && !in_old => title_page = on_off(&e),
                n if n == reference && in_sect && !in_old => {
                    let part = attr(&e, "r:id").and_then(|id| targets.get(&id).cloned());
                    match attr(&e, "w:type").as_deref() {
                        Some("first") => first = part,
                        Some("even") => {}
                        _ => main = part,
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:sectPrChange" => in_old = false,
                b"w:sectPr" if !in_old => {
                    in_sect = false;
                    for h in [title_page.then(|| (first.clone(), true)), Some((main.clone(), false))].into_iter().flatten() {
                        if !used.contains(&h) {
                            used.push(h);
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("This .docx file could not be read: {e}")),
            _ => {}
        }
    }
    if used.is_empty() {
        used.push((None, false));
    }
    used.into_iter()
        .map(|(part, first_page)| {
            let xml = match part {
                Some(p) => zip_part(bytes, &p)?.unwrap_or_default(),
                None => String::new(),
            };
            let (text, page_number) = header_text(&xml);
            Ok(apa7::Header { text, page_number, first_page })
        })
        .collect()
}

/// A header's words without its automatic page number, and whether it has one.
fn header_text(xml: &str) -> (String, bool) {
    let is_page = |instr: &str| instr.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("PAGE"));
    let mut text = String::new();
    let mut page = false;
    // The instructions of the fields we are inside, outermost first.
    let mut fields: Vec<String> = Vec::new();
    let (mut in_t, mut in_instr, mut skip) = (false, false, 0u32);
    let mut r = Reader::from_str(xml);
    loop {
        let ev = r.read_event();
        let empty = matches!(ev, Ok(Event::Empty(_)));
        match ev {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:t" => in_t = !empty,
                b"w:instrText" => in_instr = !empty,
                b"w:del" | b"mc:Fallback" if !empty => skip += 1,
                b"w:pgNum" if skip == 0 => page = true,
                b"w:tab" | b"w:br" if skip == 0 => text.push(' '),
                b"w:fldSimple" => {
                    let instr = attr(&e, "w:instr").unwrap_or_default();
                    page |= skip == 0 && is_page(&instr);
                    if !empty {
                        fields.push(instr);
                    }
                }
                b"w:fldChar" => match attr(&e, "w:fldCharType").as_deref() {
                    Some("begin") => fields.push(String::new()),
                    Some("end") => {
                        if let Some(f) = fields.pop() {
                            page |= skip == 0 && is_page(&f);
                        }
                    }
                    _ => {}
                },
                _ => {}
            },
            Ok(Event::Text(t)) => {
                let s = t.unescape().map(|c| c.into_owned()).unwrap_or_default();
                if in_instr {
                    if let Some(f) = fields.last_mut() {
                        f.push_str(&s);
                    }
                } else if in_t && skip == 0 && !fields.iter().any(|f| is_page(f)) {
                    text.push_str(&s);
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:t" => in_t = false,
                b"w:instrText" => in_instr = false,
                b"w:del" | b"mc:Fallback" => skip = skip.saturating_sub(1),
                b"w:p" => text.push(' '),
                b"w:fldSimple" => {
                    fields.pop();
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    (text.split_whitespace().collect::<Vec<_>>().join(" "), page)
}

/// The text of a paper the checks can read: Word, PDF, plain text or Markdown.
pub fn paragraphs_of(ext: &str, bytes: &[u8]) -> Result<Vec<Para>> {
    if ext.eq_ignore_ascii_case("pdf") {
        return crate::pdf_text::read(bytes);
    }
    match view_bytes(ext, bytes, None)? {
        View::Text { paragraphs, .. } => Ok(paragraphs),
        _ => Err("The checks read Word (.docx), PDF, text and Markdown files. This work file is another kind.".into()),
    }
}

/// How many sources a paper read as an annotated bibliography has.
pub fn source_count(ext: &str, bytes: &[u8]) -> Result<usize> {
    Ok(crate::checks::sources(&to_apa(&paragraphs_of(ext, bytes)?)))
}

/// The APA 7 review of a paper (.docx, .pdf, .txt or .md), as the kind of paper the assignment asks for.
pub fn apa_findings(ext: &str, bytes: &[u8], paper: &apa7::PaperType, checks: &Checks) -> Result<Vec<apa7::Finding>> {
    let mut doc = to_apa(&paragraphs_of(ext, bytes)?);
    if ext == "docx" {
        doc.headers = Some(read_headers(bytes)?);
        doc.margins = Some(read_margins(bytes)?);
    }
    let prep = checks.prepare(doc, "apa7");
    Ok(settle!(apa7::review_as(&prep.doc, paper), checks, prep))
}

/// A paper read for the Chicago and Turabian reviews: with its headers and footers, margins and notes when it is a Word file.
fn chicago_document(ext: &str, bytes: &[u8]) -> Result<apa7::Document> {
    let paragraphs = paragraphs_of(ext, bytes)?;
    let mut doc = to_apa(&paragraphs);
    if ext == "docx" {
        let mut running = read_headers(bytes)?;
        running.extend(read_footers(bytes)?);
        doc.headers = Some(running);
        doc.margins = Some(read_margins(bytes)?);
        doc.notes = Some(notes_of(&paragraphs, bytes)?);
    }
    Ok(doc)
}

/// The Chicago 18 review of a paper (.docx, .pdf, .txt or .md) in the assignment's citation system.
pub fn chicago_findings(ext: &str, bytes: &[u8], system: chicago18::System, checks: &Checks) -> Result<Vec<chicago18::Finding>> {
    let style = match system {
        chicago18::System::Notes => "chicago18",
        chicago18::System::AuthorDate => "chicago18ad",
    };
    let prep = checks.prepare(chicago_document(ext, bytes)?, style);
    Ok(settle!(chicago18::review(&prep.doc, system), checks, prep))
}

/// The Turabian 10 review of a paper (.docx, .pdf, .txt or .md) in the assignment's citation system.
pub fn turabian_findings(ext: &str, bytes: &[u8], system: chicago18::System, checks: &Checks) -> Result<Vec<turabian10::Finding>> {
    let style = match system {
        chicago18::System::Notes => "turabian10",
        chicago18::System::AuthorDate => "turabian10ad",
    };
    let prep = checks.prepare(chicago_document(ext, bytes)?, style);
    Ok(settle!(turabian10::review(&prep.doc, system), checks, prep))
}

/// The citation system an assignment's style names: "…ad" styles use author-date citations.
pub fn citation_system(style: &str) -> chicago18::System {
    if style.ends_with("ad") {
        chicago18::System::AuthorDate
    } else {
        chicago18::System::Notes
    }
}

/// Whether a style has a review besides APA's: MLA, Chicago and Turabian.
pub fn has_style_review(style: &str) -> bool {
    matches!(style, "mla9" | "chicago18" | "chicago18ad" | "turabian10" | "turabian10ad")
}

/// One finding of the MLA, Chicago or Turabian review, as the annotated paper uses it.
pub struct StyleFinding {
    pub paragraph: Option<usize>,
    pub start: Option<usize>,
    pub end: Option<usize>,
    pub palette_code: Option<&'static str>,
    pub fix: Option<String>,
}

/// The MLA, Chicago or Turabian review of a paper, for the assignment's style.
pub fn style_findings(style: &str, ext: &str, bytes: &[u8], checks: &Checks) -> Result<Vec<StyleFinding>> {
    macro_rules! keep {
        ($v:expr) => {
            $v.into_iter().map(|f| StyleFinding { paragraph: f.paragraph, start: f.start, end: f.end, palette_code: f.palette_code, fix: f.fix }).collect()
        };
    }
    Ok(match style {
        "mla9" => keep!(mla_findings(ext, bytes, checks)?),
        "chicago18" | "chicago18ad" => keep!(chicago_findings(ext, bytes, citation_system(style), checks)?),
        "turabian10" | "turabian10ad" => keep!(turabian_findings(ext, bytes, citation_system(style), checks)?),
        _ => vec![],
    })
}

/// The MLA 9 review of a paper (.docx, .pdf, .txt or .md).
pub fn mla_findings(ext: &str, bytes: &[u8], checks: &Checks) -> Result<Vec<mla9::Finding>> {
    let mut doc = to_apa(&paragraphs_of(ext, bytes)?);
    if ext == "docx" {
        doc.headers = Some(read_headers(bytes)?);
        doc.margins = Some(read_margins(bytes)?);
    }
    let prep = checks.prepare(doc, "mla9");
    Ok(settle!(mla9::review(&prep.doc), checks, prep))
}

#[cfg(test)]
mod mla_trial {
    /// Run with MLA_TRIAL_DIR set to a folder of MLA papers kept in test-data/private, which never leave the computer or the repository.
    /// Prints each finding with the words it points at, to tune the MLA review.
    #[test]
    #[ignore]
    fn mla_trial_on_private_papers() {
        let dir = std::env::var("MLA_TRIAL_DIR").expect("set MLA_TRIAL_DIR to a folder of .docx files");
        let mut n: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "docx")).collect();
        files.sort();
        for f in files {
            let bytes = std::fs::read(&f).unwrap();
            let got = super::mla_findings("docx", &bytes, &Default::default()).unwrap();
            let super::View::Text { paragraphs, .. } = super::view_bytes("docx", &bytes, None).unwrap() else { panic!() };
            println!("== {} ({} findings)", f.file_name().unwrap().to_string_lossy(), got.len());
            for x in &got {
                let quote: String = x.paragraph.map(|i| { let s = x.start.unwrap_or(0); let e = x.end.unwrap_or(0); let cs: Vec<char> = paragraphs[i].text.chars().collect(); format!("{}<<{}>>{}", cs[s.saturating_sub(60)..s].iter().collect::<String>(), cs[s..e.min(s + 70)].iter().collect::<String>(), cs[e.min(cs.len())..(e + 40).min(cs.len())].iter().collect::<String>()) }).unwrap_or_default();
                println!("  {} p{:?} [{}] {}", x.rule, x.paragraph, quote, x.message);
                *n.entry(x.rule).or_default() += 1;
            }
        }
        println!("{n:#?}");
    }

    /// Run with APA_TRIAL_DIR set to a folder of APA papers kept in test-data/private, read as student papers.
    #[test]
    #[ignore]
    fn apa_trial_on_private_papers() {
        let dir = std::env::var("APA_TRIAL_DIR").expect("set APA_TRIAL_DIR to a folder of .docx files");
        let mut n: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "docx")).collect();
        files.sort();
        for f in files {
            let bytes = std::fs::read(&f).unwrap();
            let got = super::apa_findings("docx", &bytes, &apa7::PaperType::default(), &Default::default()).unwrap();
            let super::View::Text { paragraphs, .. } = super::view_bytes("docx", &bytes, None).unwrap() else { panic!() };
            println!("== {} ({} findings)", f.file_name().unwrap().to_string_lossy(), got.len());
            for x in &got {
                let quote: String = x.paragraph.map(|i| { let cs: Vec<char> = paragraphs[i].text.chars().collect(); let s = x.start.unwrap_or(0).min(cs.len()); let e = x.end.unwrap_or(0).clamp(s, cs.len()); format!("{}<<{}>>{}", cs[s.saturating_sub(60)..s].iter().collect::<String>(), cs[s..e.min(s + 70)].iter().collect::<String>(), cs[e..(e + 40).min(cs.len())].iter().collect::<String>()) }).unwrap_or_default();
                println!("  {} p{:?} [{}] {}", x.rule, x.paragraph, quote, x.message);
                *n.entry(x.rule).or_default() += 1;
            }
        }
        println!("{n:#?}");
    }

    /// Run with CMS_TRIAL_DIR set to a folder of Chicago or Turabian papers kept in test-data/private, and CMS_STYLE set to an
    /// assignment style (chicago18, chicago18ad, turabian10 or turabian10ad). CMS_FILES may name some of the files, comma-separated.
    #[test]
    #[ignore]
    fn chicago_trial_on_private_papers() {
        let dir = std::env::var("CMS_TRIAL_DIR").expect("set CMS_TRIAL_DIR to a folder of .docx files");
        let style = std::env::var("CMS_STYLE").unwrap_or_else(|_| "chicago18".into());
        let only = std::env::var("CMS_FILES").ok();
        let mut n: std::collections::BTreeMap<String, usize> = Default::default();
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "docx")).collect();
        files.retain(|f| only.as_ref().is_none_or(|o| o.split(',').any(|x| f.file_name().is_some_and(|n| n.to_string_lossy() == x))));
        files.sort();
        for f in files {
            let bytes = std::fs::read(&f).unwrap();
            let system = super::citation_system(&style);
            let got: Vec<(String, Option<usize>, Option<usize>, Option<usize>, String, Option<String>)> = if style.starts_with("turabian") {
                super::turabian_findings("docx", &bytes, system, &Default::default()).unwrap().into_iter().map(|x| (x.rule.to_string(), x.paragraph, x.start, x.end, x.message, x.fix)).collect()
            } else {
                super::chicago_findings("docx", &bytes, system, &Default::default()).unwrap().into_iter().map(|x| (x.rule.to_string(), x.paragraph, x.start, x.end, x.message, x.fix)).collect()
            };
            let super::View::Text { paragraphs, .. } = super::view_bytes("docx", &bytes, None).unwrap() else { panic!() };
            println!("== {} ({} findings, {style})", f.file_name().unwrap().to_string_lossy(), got.len());
            for (rule, para, start, end, message, fix) in &got {
                let quote: String = para.map(|i| { let cs: Vec<char> = paragraphs[i].text.chars().collect(); let s = start.unwrap_or(0).min(cs.len()); let e = end.unwrap_or(0).clamp(s, cs.len()); format!("{}<<{}>>{}", cs[s.saturating_sub(50)..s].iter().collect::<String>(), cs[s..e.min(s + 70)].iter().collect::<String>(), cs[e..(e + 30).min(cs.len())].iter().collect::<String>()) }).unwrap_or_default();
                println!("  {rule} p{para:?} [{quote}] {message}{}", fix.as_ref().map(|f| format!(" FIX={f:?}")).unwrap_or_default());
                *n.entry(rule.clone()).or_default() += 1;
            }
        }
        println!("{n:#?}");
    }

    /// Prints every paragraph of the papers named in MLA_SHOW (comma-separated file names) with what the review reads of it.
    #[test]
    #[ignore]
    fn mla_show_paragraphs() {
        let dir = std::env::var("MLA_TRIAL_DIR").unwrap();
        for name in std::env::var("MLA_SHOW").unwrap().split(',') {
            let bytes = std::fs::read(std::path::Path::new(&dir).join(name)).unwrap();
            let super::View::Text { paragraphs, .. } = super::view_bytes("docx", &bytes, None).unwrap() else { panic!() };
            println!("== {name} headers {:?}", super::read_headers(&bytes).unwrap());
            for (i, p) in paragraphs.iter().enumerate() {
                let t: String = p.text.chars().take(160).collect();
                println!("{i} [{:?} al={:?} fi={:?} hi={:?} li={:?} sp={:?} sz={:?} b={:?} lvl={:?} pg={:?} n={:?}] {t}", p.style, p.alignment, p.first_line_indent_twips, p.hanging_indent_twips, p.left_indent_twips, p.line_spacing, p.font_size_pt, p.bold, p.heading_level, p.new_page, p.note_refs.iter().map(|r| r.0).collect::<Vec<_>>());
            }
            println!("margins {:?}", super::read_margins(&bytes).unwrap());
            for n in super::notes_of(&paragraphs, &bytes).unwrap() {
                println!("NOTE p{} at {} end={} [{}] {}", n.paragraph, n.at, n.endnote, n.italic_spans.iter().map(|&(s, e)| n.text.chars().skip(s).take(e - s).collect::<String>()).collect::<Vec<_>>().join("|"), n.text);
            }
        }
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;
    use std::io::Write;

    fn docx(sect: &str, headers: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        let rels: String = headers.iter().map(|(n, _)| format!(r#"<Relationship Id="{n}" Type="header" Target="{n}.xml"/>"#)).collect();
        let body = format!("<w:document><w:body><w:p><w:r><w:t>Words.</w:t></w:r></w:p>{sect}</w:body></w:document>");
        for (name, text) in [("word/document.xml".to_string(), body), ("word/_rels/document.xml.rels".to_string(), format!("<Relationships>{rels}</Relationships>"))]
            .into_iter()
            .chain(headers.iter().map(|(n, x)| (format!("word/{n}.xml"), format!("<w:hdr><w:p>{x}</w:p></w:hdr>"))))
        {
            z.start_file(name, o).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }
    const FIELD: &str = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE  \* MERGEFORMAT </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>2</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#;

    #[test]
    fn reads_the_running_head_apart_from_the_page_number() {
        let h = format!("<w:r><w:t>SLEEP &amp; RECALL</w:t></w:r><w:r><w:tab/></w:r>{FIELD}");
        let got = read_headers(&docx(r#"<w:sectPr><w:headerReference w:type="default" r:id="h1"/></w:sectPr>"#, &[("h1", &h)])).unwrap();
        assert_eq!(got, [apa7::Header { text: "SLEEP & RECALL".into(), page_number: true, first_page: false }]);
        let simple = r#"<w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple>"#;
        let got = read_headers(&docx(r#"<w:sectPr><w:headerReference w:type="default" r:id="h1"/></w:sectPr>"#, &[("h1", simple)])).unwrap();
        assert_eq!(got, [apa7::Header { text: String::new(), page_number: true, first_page: false }]);
    }

    #[test]
    fn first_page_headers_count_only_when_turned_on_and_sections_carry_on() {
        let refs = r#"<w:headerReference w:type="first" r:id="h1"/><w:headerReference w:type="default" r:id="h2"/>"#;
        let parts = [("h1", ""), ("h2", FIELD)];
        assert_eq!(read_headers(&docx(&format!("<w:sectPr>{refs}</w:sectPr>"), &parts)).unwrap().len(), 1);
        let on = read_headers(&docx(&format!("<w:p><w:pPr><w:sectPr>{refs}<w:titlePg/></w:sectPr></w:pPr></w:p><w:sectPr></w:sectPr>"), &parts)).unwrap();
        assert_eq!(on.iter().map(|h| (h.first_page, h.page_number)).collect::<Vec<_>>(), [(true, false), (false, true)]);
        // No header at all.
        assert_eq!(read_headers(&docx("<w:sectPr/>", &[])).unwrap(), [apa7::Header::default()]);
    }
}

/// The paragraphs in the form the APA 7 review reads.
pub fn to_apa(paras: &[Para]) -> apa7::Document {
    use apa7::Alignment;
    apa7::Document {
        paragraphs: paras
            .iter()
            .map(|p| apa7::Paragraph {
                text: p.text.clone(),
                style: p.style.clone(),
                heading_level: p.heading_level,
                alignment: p.alignment.as_deref().map(|a| match a {
                    "center" => Alignment::Center,
                    "right" => Alignment::Right,
                    "justify" => Alignment::Justify,
                    _ => Alignment::Left,
                }),
                first_line_indent_twips: p.first_line_indent_twips,
                hanging_indent_twips: p.hanging_indent_twips,
                left_indent_twips: p.left_indent_twips,
                line_spacing: p.line_spacing,
                font: p.font.clone(),
                font_size_pt: p.font_size_pt,
                bold: p.bold,
                italic: p.italic,
                // Only a Word file says which words are italic.
                italic_spans: p.italic.map(|_| p.italic_spans.clone()),
                new_page: p.new_page,
                // Only a Word file has tables.
                in_table: p.italic.map(|_| p.in_table),
            })
            .collect(),
        headers: None,
        margins: None,
        notes: None,
    }
}

/// The footnotes and endnotes of a Word paper by (endnote, id): each note's text, without its number, and its italic stretches.
pub fn read_notes(bytes: &[u8]) -> Result<HashMap<(bool, String), (String, Vec<(usize, usize)>)>> {
    let mut out = HashMap::new();
    for (endnote, part, tag) in [(false, "word/footnotes.xml", b"w:footnote".as_slice()), (true, "word/endnotes.xml", b"w:endnote".as_slice())] {
        let Some(xml) = zip_part(bytes, part)? else { continue };
        let mut r = Reader::from_str(&xml);
        let mut cur: Option<String> = None;
        let mut in_t = false;
        let mut text = String::new();
        let mut italic = false;
        let mut spans: Vec<(usize, usize)> = Vec::new();
        loop {
            match r.read_event() {
                Ok(Event::Start(e)) if e.name().as_ref() == tag => {
                    // The separator lines Word keeps as notes have a type; real notes have none.
                    cur = if attr(&e, "w:type").is_none_or(|t| t == "normal") { attr(&e, "w:id") } else { None };
                    text.clear();
                    spans.clear();
                }
                Ok(Event::Start(e)) if e.name().as_ref() == b"w:r" => italic = false,
                Ok(Event::Empty(e)) if e.name().as_ref() == b"w:i" => italic = attr(&e, "w:val").is_none_or(|v| v != "0" && v != "false"),
                Ok(Event::Start(e)) if e.name().as_ref() == b"w:t" => in_t = true,
                Ok(Event::End(e)) if e.name().as_ref() == b"w:t" => in_t = false,
                Ok(Event::End(e)) if e.name().as_ref() == b"w:p" && cur.is_some() && !text.is_empty() => text.push(' '),
                Ok(Event::Empty(e)) if e.name().as_ref() == b"w:tab" && cur.is_some() => text.push(' '),
                Ok(Event::Text(t)) if in_t && cur.is_some() => {
                    let s = t.unescape().map(|c| c.into_owned()).unwrap_or_default();
                    let at = text.chars().count();
                    let n = s.chars().count();
                    if italic && n > 0 {
                        match spans.last_mut() {
                            Some(last) if last.1 == at => last.1 += n,
                            _ => spans.push((at, at + n)),
                        }
                    }
                    text.push_str(&s);
                }
                Ok(Event::End(e)) if e.name().as_ref() == tag => {
                    if let Some(id) = cur.take() {
                        // Trim the leading space after the number, keeping the italic stretches in step.
                        let lead = text.chars().take_while(|c| c.is_whitespace()).count();
                        let kept: String = text.chars().skip(lead).collect::<String>().trim_end().to_string();
                        let n = kept.chars().count();
                        let sp = spans.iter().map(|&(s, e)| (s.saturating_sub(lead), e.saturating_sub(lead).min(n))).filter(|(s, e)| s < e).collect();
                        out.insert((endnote, id), (kept, sp));
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(format!("This .docx file could not be read: {e}")),
                _ => {}
            }
        }
    }
    Ok(out)
}

/// The notes of a Word paper in reading order, tied to the paragraphs `paras` were read as.
pub fn notes_of(paras: &[Para], bytes: &[u8]) -> Result<Vec<apa7::Note>> {
    let texts = read_notes(bytes)?;
    Ok(paras
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.note_refs.iter().map(move |r| (i, r)))
        .filter_map(|(i, (at, id, endnote))| {
            texts.get(&(*endnote, id.clone())).map(|(t, sp)| apa7::Note { paragraph: i, at: *at, endnote: *endnote, text: t.clone(), italic_spans: sp.clone() })
        })
        .collect())
}
