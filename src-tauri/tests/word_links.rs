// SPDX-License-Identifier: Apache-2.0
//! Papers that name something outside themselves, by each way found of doing it: none may make Word fetch anything. These are kept out of
//! the app's own source because one of them listens for Word's requests, and the app's source holds no network code at all.

use grade::word_links::without_links;
use std::io::{Cursor, Read, Write};

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";


fn pack(parts: &[(&str, String)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, b) in parts {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}
fn rels(list: &str) -> String {
    format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#)
}
fn rel(id: &str, kind: &str, target: &str, outside: bool) -> String {
    format!(r#"<Relationship Id="{id}" Type="{R}/{kind}" Target="{target}"{}/>"#, if outside { r#" TargetMode="External""# } else { "" })
}
/// A made-up paper: what follows its one line of text, its links, its settings with their links, and any other parts.
fn paper(body: &str, links: &str, settings: &str, settings_links: &str, more: &[(&str, &str)]) -> Vec<u8> {
    let mut parts = vec![
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="html" ContentType="text/html"/><Default Extension="svg" ContentType="image/svg+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/><Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>"#.to_string()),
        ("_rels/.rels", rels(&(rel("rId1", "officeDocument", "word/document.xml", false) + &rel("rId2", "extended-properties", "docProps/app.xml", false)))),
        ("word/document.xml", format!(r#"<w:document xmlns:w="{W}" xmlns:r="{R}" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><w:body><w:p><w:r><w:t>Made-up paper.</w:t></w:r></w:p>{body}</w:body></w:document>"#)),
        ("word/_rels/document.xml.rels", rels(&(rel("rIdS", "settings", "settings.xml", false) + links))),
        ("word/settings.xml", format!(r#"<w:settings xmlns:w="{W}" xmlns:r="{R}">{settings}</w:settings>"#)),
        ("word/_rels/settings.xml.rels", rels(settings_links)),
    ];
    parts.extend(more.iter().map(|(n, b)| (*n, b.to_string())));
    if !more.iter().any(|m| m.0 == "docProps/app.xml") {
        parts.push(("docProps/app.xml", r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"/>"#.into()));
    }
    pack(&parts)
}
fn picture(blip: &str) -> String {
    format!(r#"<w:p><w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="900000" cy="900000"/><wp:docPr id="1" name="p"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="1" name="p"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip {blip}/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="900000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"/></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#)
}
fn field(code: &str) -> String {
    format!(r#"<w:p><w:r><w:fldChar w:fldCharType="begin" w:dirty="true"/></w:r><w:r><w:instrText xml:space="preserve"> {code} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>x</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#)
}
fn part(docx: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

/// Papers that name something at `at`, each by a different way Word has of doing it.
fn papers(at: &str) -> Vec<(&'static str, Vec<u8>)> {
    let host = at.trim_start_matches("http://").replace(':', ",");
    let merge = |how: &str| format!(r#"<w:mailMerge><w:mainDocumentType w:val="formLetters"/><w:linkToQuery/><w:dataType w:val="native"/><w:connectString w:val="{how}"/><w:query w:val="SELECT * FROM t"/>{}<w:viewMergedData/></w:mailMerge>"#, if how.is_empty() { r#"<w:dataSource r:id="rId1"/>"# } else { "" });
    let update = r#"<w:updateFields w:val="true"/>"#;
    let vml = |a: &str| format!(r#"<w:p><w:r><w:pict><v:shape id="s" style="width:90pt;height:90pt"><v:imagedata {a}/></v:shape></w:pict></w:r></w:p>"#);
    vec![
        ("template", paper("", "", r#"<w:attachedTemplate r:id="rId1"/>"#, &rel("rId1", "attachedTemplate", &format!("{at}/t.dotx"), true), &[])),
        ("linked picture", paper(&picture(r#"r:link="rId5""#), &rel("rId5", "image", &format!("{at}/p.png"), true), "", "", &[])),
        ("linked picture in a header", paper(r#"<w:sectPr><w:headerReference w:type="default" r:id="rIdH"/></w:sectPr>"#, &rel("rIdH", "header", "header1.xml", false), "", "", &[
            ("word/header1.xml", &format!(r#"<w:hdr xmlns:w="{W}" xmlns:r="{R}">{}</w:hdr>"#, picture(r#"r:link="rId5""#))),
            ("word/_rels/header1.xml.rels", &rels(&rel("rId5", "image", &format!("{at}/h.png"), true)))])),
        ("picture on a link base", paper(&picture(r#"r:link="rId5""#), &rel("rId5", "image", "base.png", true), "", "", &[("docProps/app.xml", &format!(r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><HyperlinkBase>{at}/</HyperlinkBase></Properties>"#))])),
        ("older linked picture", paper(&vml(r#"r:href="rId5""#), &rel("rId5", "image", &format!("{at}/v.png"), true), "", "", &[])),
        ("older picture by address", paper(&vml(&format!(r#"src="{at}/s.png""#)), "", "", "", &[])),
        ("picture field", paper(&field(&format!("INCLUDEPICTURE &quot;{at}/f.png&quot; \\d")), "", update, "", &[])),
        ("text field", paper(&field(&format!("INCLUDETEXT &quot;{at}/i.docx&quot;")), "", update, "", &[])),
        ("linked object field", paper(&field(&format!("LINK Word.Document.12 &quot;{at}/l.docx&quot; &quot;&quot; \\a \\p")), "", update, "", &[])),
        ("mail merge by address", paper("", "", &merge(&format!("Provider=SQLOLEDB;Data Source={host};Initial Catalog=d;User ID=u;Password=p")), "", &[])),
        ("mail merge by link", paper("", "", &merge(""), &rel("rId1", "mailMergeSource", &format!("{at}/m.docx"), true), &[])),
        ("ordinary hyperlink", paper(r#"<w:p><w:hyperlink r:id="rId5"><w:r><w:t>a link</w:t></w:r></w:hyperlink></w:p>"#, &rel("rId5", "hyperlink", &format!("{at}/a"), true), "", "", &[])),
        ("drawing with a link in it", paper(&picture(r#"r:embed="rId5""#), &rel("rId5", "image", "media/i.svg", false), "", "", &[("word/media/i.svg", &format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="90" height="90"><image xlink:href="{at}/g.png" width="90" height="90"/></svg>"#))])),
        ("web page inside", paper(r#"<w:altChunk r:id="rId5"/>"#, &rel("rId5", "aFChunk", "c.html", false), "", "", &[("word/c.html", &format!(r#"<html><body>hi<img src="{at}/c.png"></body></html>"#))])),
        ("web page named .docx", format!(r#"<html><body>hi<img src="{at}/w.png"></body></html>"#).into_bytes()),
        ("rich text named .docx", format!(r#"{{\rtf1{{\*\template {at}/r.dotx}}hi{{\field{{\*\fldinst INCLUDEPICTURE "{at}/r.png" \\d}}{{\fldrslt x}}}}}}"#).into_bytes()),
    ]
}

#[test]
fn no_link_list_points_outside_the_paper() {
    for (what, docx) in papers("http://198.51.100.7") {
        let Ok(clean) = without_links(&docx) else {
            assert!(["web page inside", "web page named .docx", "rich text named .docx"].contains(&what), "{what} was refused");
            continue;
        };
        let z = zip::ZipArchive::new(Cursor::new(&clean[..])).unwrap();
        for n in z.file_names().map(|n| n.unwrap().to_string()).filter(|n| n.ends_with(".rels")) {
            assert!(!part(&clean, &n).contains("198.51.100.7"), "{what}: {n}");
        }
        assert!(part(&clean, "word/document.xml").contains("Made-up paper."), "{what}");
    }
}

/// Needs Word, so it is run by hand: `cargo test --test word_links -- --ignored --nocapture`. Every address is a listener on this computer.
#[cfg(windows)]
#[test]
#[ignore]
fn word_fetches_nothing_for_a_paper() {
    use std::sync::{Arc, Mutex};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let l_at = l.local_addr().unwrap();
    let at = format!("http://{l_at}");
    let asked: Arc<Mutex<Vec<String>>> = Default::default();
    let log = asked.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let log = log.clone();
            std::thread::spawn(move || {
                let mut s = s;
                let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                let mut b = [0; 2048];
                let n = s.read(&mut b).unwrap_or(0);
                log.lock().unwrap().push(String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("(connected)").to_string());
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            });
        }
    });
    let seen = || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        std::mem::take(&mut *asked.lock().unwrap())
    };
    // The listener does hear what is sent to it.
    std::net::TcpStream::connect(l_at).unwrap().write_all(b"GET /check HTTP/1.1\r\n\r\n").unwrap();
    assert_eq!(seen().len(), 1);
    let mut bad = Vec::new();
    for (what, docx) in papers(&at) {
        let shown = grade::pages::of_word(&docx);
        let after = seen();
        println!("{what}: {}, {after:?}", shown.as_ref().map_or_else(|e| e.clone(), |_| "opened".into()));
        if !after.is_empty() {
            bad.push(what);
        }
    }
    grade::pages::forget();
    assert!(bad.is_empty(), "{bad:?}");
}
