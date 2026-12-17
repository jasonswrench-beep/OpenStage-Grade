// SPDX-License-Identifier: Apache-2.0
//! Characters that XML writes in code (&amp;, &lt;, &#8217;) in Word and Excel files are read as the characters they stand for, in place and
//! in full, and are written back as they were. Synthetic content only.

use grade::annotate::{annotate, Plan, SpanNote};
use grade::{office, work};
use std::io::{Cursor, Read, Write};

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const CODED: &str = "&amp;R&amp;D &lt;b&gt; &quot;it&apos;s&quot; A&#8217;s &#x1F600;&amp;&amp;amp; end&amp;";
const PLAIN: &str = "&R&D <b> \"it's\" A\u{2019}s \u{1F600}&&amp; end&";

fn pack(parts: &[(&str, String)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, b) in parts {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn paper(body: &str) -> Vec<u8> {
    pack(&[
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"></Types>"#.into()),
        ("word/_rels/document.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="h&amp;1" Type="x" Target="header1.xml"/></Relationships>"#.into()),
        ("word/document.xml", format!(r#"<w:document {W}><w:body>{body}<w:sectPr><w:headerReference w:type="default" r:id="h&amp;1"/></w:sectPr></w:body></w:document>"#)),
        ("word/header1.xml", format!(r#"<w:hdr {W}><w:p><w:r><w:t>SLEEP {CODED}</w:t></w:r></w:p></w:hdr>"#)),
        ("word/footnotes.xml", format!(r#"<w:footnotes {W}><w:footnote w:id="1"><w:p><w:r><w:t xml:space="preserve">Vega &amp; Lee, </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>R&amp;D &amp; Us</w:t></w:r></w:p></w:footnote></w:footnotes>"#)),
        ("word/styles.xml", format!(r#"<w:styles {W}><w:style w:type="paragraph" w:styleId="Q"><w:name w:val="Q &amp; A"/><w:rPr><w:rFonts w:ascii="A &amp; B"/></w:rPr></w:style></w:styles>"#)),
    ])
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut s = String::new();
    zip::ZipArchive::new(Cursor::new(bytes)).unwrap().by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

fn on_disk(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join(name);
    std::fs::write(&p, bytes).unwrap();
    (d, p)
}

#[test]
fn a_word_paper() {
    let body = format!(r#"<w:p><w:pPr><w:pStyle w:val="Q"/></w:pPr><w:r><w:t xml:space="preserve"> {CODED} </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>&amp;</w:t></w:r><w:r><w:t>x&#13;&#10;y</w:t></w:r></w:p>"#);
    let file = paper(&body);
    let p = work::read_docx_bytes(&file).unwrap();
    assert_eq!(p[0].text, format!(" {PLAIN} &x\r\ny"));
    let n = PLAIN.chars().count() + 2;
    assert_eq!(p[0].italic_spans, [(n, n + 1)]);
    assert_eq!((p[0].style.as_deref(), p[0].font.as_deref()), (Some("Q & A"), Some("A & B")));
    let noted = paper(r#"<w:p><w:r><w:t>a&amp;b</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r><w:r><w:t>c</w:t></w:r></w:p>"#);
    let notes = work::notes_of(&work::read_docx_bytes(&noted).unwrap(), &noted).unwrap();
    assert_eq!((notes[0].at, notes[0].text.as_str(), notes[0].italic_spans.as_slice()), (3, "Vega & Lee, R&D & Us", &[(12, 20)][..]));
    assert_eq!(work::read_headers(&file).unwrap()[0].text, format!("SLEEP {PLAIN}"));
}

#[test]
fn comments_in_a_word_file() {
    let head = "<w:tr><w:tc><w:p><w:r><w:t>Text</w:t></w:r></w:p></w:tc></w:tr>";
    let table = format!("<w:tbl>{head}<w:tr><w:tc><w:p><w:r><w:t>{CODED}</w:t></w:r></w:p></w:tc></w:tr></w:tbl>");
    let (_d, p) = on_disk("c.docx", &paper(&table));
    assert_eq!(office::comments_from_docx(&p).unwrap(), [["Text"], [PLAIN]]);
    let (_d, p) = on_disk("p.docx", &paper(&format!("<w:p><w:r><w:t>{CODED}</w:t></w:r></w:p>")));
    assert_eq!(office::comments_from_docx(&p).unwrap(), [["Text"], [PLAIN]]);
}

#[test]
fn an_excel_workbook() {
    let x = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
    let file = pack(&[
        ("xl/workbook.xml", format!(r#"<workbook {x} xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Q &amp; A &lt;1&gt;" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#.into()),
        // A shared string whole, one in pieces of formatting, and one with a reading aid that is not part of the text.
        ("xl/sharedStrings.xml", format!(r#"<sst {x}><si><t>{CODED}</t></si><si><r><t>a&amp;</t></r><r><t>&amp;b</t></r></si><si/><si><t>c&amp;</t><rPh><t>no&amp;</t></rPh></si></sst>"#)),
        ("xl/worksheets/sheet1.xml", format!(r#"<worksheet {x}><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>3</v></c><c r="D1" t="inlineStr"><is><t>{CODED}</t></is></c><c r="E1" t="str"><f>A1&amp;B1</f><v>f&amp;g</v></c></row></sheetData></worksheet>"#)),
    ]);
    let (_d, p) = on_disk("c.xlsx", &file);
    assert_eq!(office::read_xlsx(&p).unwrap(), [[PLAIN, "a&&b", "c&", PLAIN, "f&g"]]);
    assert_eq!(office::read_xlsx_sheet(&p, "Q & A <1>").unwrap().len(), 1);
}

#[test]
fn an_annotated_copy_keeps_the_rest_of_the_paper_as_it_was() {
    // Coded characters in the marked text, in a paragraph with no marks, in a field, in an earlier deletion and in a run's properties.
    let untouched = format!(r#"<w:p><w:r><w:instrText> HYPERLINK "http://example.org/?a=1&amp;b=2" </w:instrText></w:r><w:del w:id="3"><w:r><w:delText>old &amp; gone&#8217;s</w:delText></w:r></w:del></w:p>"#);
    let marked = r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="A &amp; B"/></w:rPr><w:t>Lark &amp; Oduya &lt;2021&gt; &amp; more</w:t></w:r></w:p>"#;
    let src = paper(&format!("{marked}{untouched}"));
    let text = work::read_docx_bytes(&src).unwrap()[0].text.clone();
    assert_eq!(text, "Lark & Oduya <2021> & more");
    let note = |s, e, t: &str, fix: &str| SpanNote { paragraph: 0, start: Some(s), end: Some(e), text: t.into(), fix: Some(fix.into()) };
    let plan = Plan { author: "P & G".into(), date: "2026-12-16T12:00:00Z".into(), start_notes: vec![], span_notes: vec![note(5, 6, "and & only and", "and"), note(13, 19, "", "(2021 & on)")] };
    let (out, report) = annotate(&src, &plan).unwrap();
    assert_eq!((report.comments, report.changes, report.spans_skipped, report.fixes_skipped), (1, 2, 0, 0));
    let doc = part(&out, "word/document.xml");
    assert!(doc.contains(&untouched), "{doc}");
    assert!(doc.contains(r#"<w:delText xml:space="preserve">&amp;</w:delText>"#) && doc.contains(r#"<w:delText xml:space="preserve">&lt;2021&gt;</w:delText>"#), "{doc}");
    assert_eq!(doc.matches(r#"<w:rFonts w:ascii="A &amp; B"/>"#).count(), doc.matches("<w:rPr>").count(), "{doc}");
    assert_eq!(work::read_docx_bytes(&out).unwrap()[0].text, "Lark and Oduya (2021 & on) & more");
}

/// Not something Word writes, and Word will not open it. The rest of the paper is still read, and the copy has the same characters in it.
#[test]
fn a_lone_ampersand_does_not_stop_the_reading() {
    let body = "<w:p><w:r><w:t>Before.</w:t></w:r></w:p><w:p><w:r><w:t>a & b</w:t></w:r><w:r><w:t>kept</w:t></w:r></w:p><w:p><w:r><w:instrText>x & y &z</w:instrText></w:r><w:r><w:t>After.</w:t></w:r></w:p>";
    let src = paper(body);
    let texts: Vec<String> = work::read_docx_bytes(&src).unwrap().into_iter().map(|p| p.text).collect();
    assert_eq!(texts, ["Before.", "kept", "After."]);
    let plan = Plan { author: "P".into(), date: "2026-12-16T12:00:00Z".into(), start_notes: vec!["n".into()], span_notes: vec![] };
    let (out, _) = annotate(&src, &plan).unwrap();
    assert!(part(&out, "word/document.xml").contains("<w:instrText>x & y &z</w:instrText>"));
}
