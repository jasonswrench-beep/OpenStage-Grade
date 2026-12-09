// SPDX-License-Identifier: Apache-2.0
//! Comment library files in Word (.docx) and Excel (.xlsx) form, read and written with this app's own small readers and writers (both
//! formats are zip files of XML). Comment text is kept exactly as it is in the file: no trimming, no rewording.
//!
//! Reading a Word file: if it has a table whose first row has a "Text" (or "Comment") heading, each later row is a comment, with Code,
//! Title and Tags read from their columns when present. Otherwise each non-empty paragraph is one comment.
//! Reading an Excel file: the first sheet, with the same headings as the CSV import.

use crate::project::{err, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::io::{Read, Write};
use std::path::Path;

/// A table of cells: the first row is the headings.
pub type Table = Vec<Vec<String>>;

fn part(path: &Path, name: &str) -> Result<Option<String>> {
    let f = std::fs::File::open(path).map_err(err)?;
    let mut z = zip::ZipArchive::new(f).map_err(|_| "The file could not be opened. It may be damaged, or not a Word or Excel file.".to_string())?;
    let out = match z.by_name(name) {
        Ok(mut p) => {
            let mut s = String::new();
            p.read_to_string(&mut s).map_err(err)?;
            Some(s)
        }
        Err(_) => None,
    };
    Ok(out)
}

fn text_of(t: &quick_xml::events::BytesText) -> String {
    t.unescape().map(|c| c.into_owned()).unwrap_or_default()
}

/// Word: (tables, paragraphs outside tables). Line breaks inside a paragraph become "\n"; paragraphs inside one cell join with "\n".
pub fn read_docx(path: &Path) -> Result<(Vec<Table>, Vec<String>)> {
    let doc = part(path, "word/document.xml")?.ok_or("This file has no document part; it may not be a Word file.")?;
    let mut r = Reader::from_str(&doc);
    let mut tables: Vec<Table> = Vec::new();
    let mut paras = Vec::new();
    let mut depth = 0u32; // table nesting
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut cell_paras = 0;
    let mut para = String::new();
    let mut in_t = false;
    let mut in_del = 0u32;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"w:tbl" => {
                    depth += 1;
                    if depth == 1 {
                        tables.push(Vec::new());
                    }
                }
                b"w:tr" if depth == 1 => row = Vec::new(),
                b"w:tc" if depth == 1 => {
                    cell.clear();
                    cell_paras = 0;
                }
                b"w:p" => para.clear(),
                b"w:t" => in_t = true,
                b"w:del" => in_del += 1,
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:br" | b"w:cr" if in_del == 0 => para.push('\n'),
                b"w:tab" if in_del == 0 => para.push('\t'),
                _ => {}
            },
            Ok(Event::Text(t)) if in_t && in_del == 0 => para.push_str(&text_of(&t)),
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:t" => in_t = false,
                b"w:del" => in_del = in_del.saturating_sub(1),
                b"w:p" => {
                    if depth >= 1 {
                        if cell_paras > 0 {
                            cell.push('\n');
                        }
                        cell.push_str(&para);
                        cell_paras += 1;
                    } else if !para.trim().is_empty() {
                        paras.push(para.clone());
                    }
                }
                b"w:tc" if depth == 1 => row.push(std::mem::take(&mut cell)),
                b"w:tr" if depth == 1 => {
                    if let Some(t) = tables.last_mut() {
                        t.push(std::mem::take(&mut row));
                    }
                }
                b"w:tbl" => depth = depth.saturating_sub(1),
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("The Word file could not be read: {e}")),
            _ => {}
        }
    }
    Ok((tables, paras))
}

/// Excel: the first worksheet as rows of text (numbers as written in the cell).
pub fn read_xlsx(path: &Path) -> Result<Table> {
    let sheets = xlsx_sheets(path)?;
    let first = sheets.first().map(|s| s.1.clone()).unwrap_or_else(|| "xl/worksheets/sheet1.xml".into());
    read_sheet_part(path, &first)
}

/// Excel: one worksheet, by the name shown on its tab.
pub fn read_xlsx_sheet(path: &Path, name: &str) -> Result<Table> {
    let sheets = xlsx_sheets(path)?;
    let (_, part_name) = sheets.iter().find(|s| s.0 == name).ok_or_else(|| format!("The workbook has no sheet named \"{name}\"."))?;
    read_sheet_part(path, part_name)
}

/// Excel: the worksheets in tab order, as (name, part path inside the file).
pub fn xlsx_sheets(path: &Path) -> Result<Vec<(String, String)>> {
    let Some(wb) = part(path, "xl/workbook.xml")? else {
        return Err("This file is not an Excel workbook (.xlsx).".into());
    };
    let rels = part(path, "xl/_rels/workbook.xml.rels")?.unwrap_or_default();
    let mut targets: Vec<(String, String)> = Vec::new();
    let mut r = Reader::from_str(&rels);
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.local_name().as_ref() == b"Relationship" => {
                let (mut id, mut target) = (String::new(), String::new());
                for a in e.attributes().flatten() {
                    match a.key.as_ref() {
                        b"Id" => id = String::from_utf8_lossy(&a.value).into_owned(),
                        b"Target" => target = String::from_utf8_lossy(&a.value).into_owned(),
                        _ => {}
                    }
                }
                let target = match target.strip_prefix('/') {
                    Some(abs) => abs.to_string(),
                    None => format!("xl/{target}"),
                };
                targets.push((id, target));
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut r = Reader::from_str(&wb);
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.local_name().as_ref() == b"sheet" => {
                let (mut name, mut rid) = (String::new(), String::new());
                for a in e.attributes().flatten() {
                    match a.key.as_ref() {
                        b"name" => name = a.unescape_value().map(|v| v.into_owned()).unwrap_or_default(),
                        // The relationship ID, whatever prefix the file gives its namespace (r:id, or another).
                        _ if a.key.local_name().as_ref() == b"id" && a.key.prefix().is_some() => rid = String::from_utf8_lossy(&a.value).into_owned(),
                        _ => {}
                    }
                }
                if let Some((_, t)) = targets.iter().find(|t| t.0 == rid) {
                    out.push((name, t.clone()));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    Ok(out)
}

fn shared_strings(path: &Path) -> Result<Vec<String>> {
    Ok(match part(path, "xl/sharedStrings.xml")? {
        Some(xml) => {
            let mut r = Reader::from_str(&xml);
            let mut out = Vec::new();
            let mut cur = String::new();
            let (mut in_si, mut in_t, mut in_rph) = (false, false, false);
            loop {
                match r.read_event() {
                    Ok(Event::Start(e)) => match e.local_name().as_ref() {
                        b"si" => {
                            in_si = true;
                            cur.clear();
                        }
                        b"t" if in_si => in_t = true,
                        b"rPh" => in_rph = true,
                        _ => {}
                    },
                    Ok(Event::Empty(e)) if e.local_name().as_ref() == b"si" => out.push(String::new()),
                    Ok(Event::Text(t)) if in_t && !in_rph => cur.push_str(&text_of(&t)),
                    Ok(Event::End(e)) => match e.local_name().as_ref() {
                        b"t" => in_t = false,
                        b"rPh" => in_rph = false,
                        b"si" => {
                            in_si = false;
                            out.push(cur.clone());
                        }
                        _ => {}
                    },
                    Ok(Event::Eof) | Err(_) => break,
                    _ => {}
                }
            }
            out
        }
        None => Vec::new(),
    })
}

fn read_sheet_part(path: &Path, part_name: &str) -> Result<Table> {
    let shared = shared_strings(path)?;
    let sheet = part(path, part_name)?.ok_or("A sheet of this workbook is missing from the file.")?;
    let mut r = Reader::from_str(&sheet);
    let mut rows: Table = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut col = 0usize;
    let mut kind = String::new();
    let mut val = String::new();
    let (mut in_v, mut in_t) = (false, false);
    let col_of = |r: &str| -> usize {
        let letters: String = r.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        letters.chars().fold(0, |a, c| a * 26 + (c.to_ascii_uppercase() as usize - 64)).saturating_sub(1)
    };
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"row" => row = Vec::new(),
                b"c" => {
                    kind = String::new();
                    val.clear();
                    for a in e.attributes().flatten() {
                        match a.key.as_ref() {
                            b"r" => col = col_of(&String::from_utf8_lossy(&a.value)),
                            b"t" => kind = String::from_utf8_lossy(&a.value).into_owned(),
                            _ => {}
                        }
                    }
                }
                b"v" => in_v = true,
                b"t" => in_t = true,
                _ => {}
            },
            Ok(Event::Text(t)) if in_v || in_t => val.push_str(&text_of(&t)),
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"v" => in_v = false,
                b"t" => in_t = false,
                b"c" => {
                    let text = if kind == "s" { val.trim().parse::<usize>().ok().and_then(|i| shared.get(i).cloned()).unwrap_or_default() } else { val.clone() };
                    while row.len() < col {
                        row.push(String::new());
                    }
                    row.push(text);
                    col += 1;
                }
                b"row" => rows.push(std::mem::take(&mut row)),
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("The Excel file could not be read: {e}")),
            _ => {}
        }
    }
    Ok(rows)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Characters XML 1.0 cannot hold at all are dropped (they cannot be in a comment typed in a text box anyway).
fn xml_safe(s: &str) -> String {
    s.chars().filter(|&c| matches!(c, '\t' | '\n' | '\r') || (c as u32) >= 0x20).collect()
}

fn zip_write(path: &Path, parts: &[(&str, String)]) -> Result<()> {
    let f = std::fs::File::create(path).map_err(err)?;
    let mut z = zip::ZipWriter::new(f);
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in parts {
        z.start_file(*name, o).map_err(err)?;
        z.write_all(body.as_bytes()).map_err(err)?;
    }
    z.finish().map_err(err)?;
    Ok(())
}

/// Runs for one cell: text with tabs and line breaks kept, spaces preserved.
fn runs(text: &str) -> String {
    let mut out = String::new();
    for (i, line) in xml_safe(text).split('\n').enumerate() {
        if i > 0 {
            out.push_str("<w:r><w:br/></w:r>");
        }
        for (j, piece) in line.split('\t').enumerate() {
            if j > 0 {
                out.push_str("<w:r><w:tab/></w:r>");
            }
            if !piece.is_empty() {
                out.push_str(&format!(r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#, esc(piece)));
            }
        }
    }
    out
}

/// A Word file with a heading, a short note and one table (first row bold headings).
pub fn write_docx(path: &Path, title: &str, note: &str, table: &Table) -> Result<()> {
    let mut body = format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>{}</w:p><w:p>{}</w:p>"#,
        runs(title),
        runs(note)
    );
    body.push_str(r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="5000" w:type="pct"/></w:tblPr>"#);
    for (i, row) in table.iter().enumerate() {
        body.push_str(if i == 0 { r#"<w:tr><w:trPr><w:tblHeader/></w:trPr>"# } else { "<w:tr>" });
        for cell in row {
            let r = runs(cell);
            let r = if i == 0 { r.replace("<w:r>", "<w:r><w:rPr><w:b/></w:rPr>") } else { r };
            body.push_str(&format!("<w:tc><w:p>{r}</w:p></w:tc>"));
        }
        body.push_str("</w:tr>");
    }
    body.push_str(r#"</w:tbl><w:p/><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#);
    let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    zip_write(
        path,
        &[
            ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#.into()),
            ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.into()),
            ("word/_rels/document.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.into()),
            ("word/styles.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles {w}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/><w:sz w:val="22"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="auto"/></w:tblBorders></w:tblPr></w:style></w:styles>"#)),
            ("word/document.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {w}><w:body>{body}</w:body></w:document>"#)),
        ],
    )
}

fn col_name(mut i: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    s
}

/// An Excel workbook with one sheet. Cells that are whole numbers are written as numbers; everything else as text, exactly.
pub fn write_xlsx(path: &Path, sheet_name: &str, table: &Table) -> Result<()> {
    write_xlsx_sheets(path, &[(sheet_name, table)])
}

fn sheet_xml(table: &Table) -> String {
    let mut rows = String::new();
    for (r, row) in table.iter().enumerate() {
        rows.push_str(&format!(r#"<row r="{}">"#, r + 1));
        for (c, v) in row.iter().enumerate() {
            let at = format!("{}{}", col_name(c), r + 1);
            let numeric = r > 0 && !v.is_empty() && v.len() < 15 && v.chars().all(|ch| ch.is_ascii_digit()) && !(v.len() > 1 && v.starts_with('0'));
            if numeric {
                rows.push_str(&format!(r#"<c r="{at}"><v>{v}</v></c>"#));
            } else {
                rows.push_str(&format!(r#"<c r="{at}" t="inlineStr"{}><is><t xml:space="preserve">{}</t></is></c>"#, if r == 0 { r#" s="1""# } else { "" }, esc(&xml_safe(v))));
            }
        }
        rows.push_str("</row>");
    }
    format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#)
}

/// An Excel workbook with one sheet per (name, table), headings in bold.
pub fn write_xlsx_sheets(path: &Path, sheets: &[(&str, &Table)]) -> Result<()> {
    let n = sheets.len().max(1);
    let overrides: String = (1..=n)
        .map(|i| format!(r#"<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#))
        .collect();
    let rels: String = (1..=n)
        .map(|i| format!(r#"<Relationship Id="rId{i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{i}.xml"/>"#))
        .collect();
    let tabs: String = sheets
        .iter()
        .enumerate()
        .map(|(i, (name, _))| {
            let name = esc(&name.chars().filter(|c| !"[]:*?/\\".contains(*c)).take(31).collect::<String>());
            format!(r#"<sheet name="{name}" sheetId="{}" r:id="rId{}"/>"#, i + 1, i + 1)
        })
        .collect();
    let mut parts: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>{overrides}<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#)),
        ("_rels/.rels".into(), r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.into()),
        ("xl/_rels/workbook.xml.rels".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#, n + 1)),
        ("xl/workbook.xml".into(), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{tabs}</sheets></workbook>"#)),
        ("xl/styles.xml".into(), r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs></styleSheet>"#.into()),
    ];
    for (i, (_, table)) in sheets.iter().enumerate() {
        parts.push((format!("xl/worksheets/sheet{}.xml", i + 1), sheet_xml(table)));
    }
    let refs: Vec<(&str, String)> = parts.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    zip_write(path, &refs)
}

/// Comments read from a Word file: the first table with a Text heading, or else one comment per paragraph.
pub fn comments_from_docx(path: &Path) -> Result<Table> {
    let (tables, paras) = read_docx(path)?;
    for t in tables {
        if let Some(head) = t.first() {
            if head.iter().any(|h| matches!(h.trim().to_lowercase().as_str(), "text" | "comment" | "comments" | "feedback")) {
                return Ok(t);
            }
        }
    }
    let mut out = vec![vec!["Text".to_string()]];
    out.extend(paras.into_iter().map(|p| vec![p]));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        vec![
            vec!["Code".into(), "Title".into(), "Text".into(), "Tags".into(), "Uses".into()],
            vec!["thesis".into(), "Thesis".into(), "  State your thesis \u{2014} \u{201c}clearly\u{201d}.\nThen\tpreview.  ".into(), "intro".into(), "3".into()],
            vec!["".into(), "".into(), "A & B < C > D \"q\"".into(), "".into(), "0".into()],
        ]
    }

    #[test]
    fn docx_round_trip_keeps_text_exactly() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("c.docx");
        write_docx(&p, "Comment library", "Exported.", &table()).unwrap();
        let back = comments_from_docx(&p).unwrap();
        assert_eq!(back, table());
    }

    #[test]
    fn xlsx_round_trip_keeps_text_exactly() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("c.xlsx");
        write_xlsx(&p, "Comments", &table()).unwrap();
        assert_eq!(read_xlsx(&p).unwrap(), table());
    }

    #[test]
    fn docx_paragraphs_become_comments() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("p.docx");
        crate::work::tests::make_docx(&p, r#"<w:p><w:r><w:t xml:space="preserve">Good opening. </w:t></w:r></w:p><w:p/><w:p><w:r><w:t>Cite sources.</w:t></w:r></w:p>"#, "");
        let t = comments_from_docx(&p).unwrap();
        assert_eq!(t, vec![vec!["Text".to_string()], vec!["Good opening. ".to_string()], vec!["Cite sources.".to_string()]]);
    }

    #[test]
    fn column_names() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(col_name(27), "AB");
    }
}
