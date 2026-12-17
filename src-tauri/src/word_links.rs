// SPDX-License-Identifier: Apache-2.0
//! Takes the links to outside files out of a Word paper before Word is given it. A paper can name a template, a picture or other content
//! at an internet address or on another computer, and Word fetches it as the paper opens, without asking. That would tell whoever wrote
//! the paper when and where it was opened. The paper's words and its own pictures are left as they are, and so is the student's file:
//! this works on a copy in memory.
//!
//! Every link list in the file is read and written anew, so Word sees only what was understood here. A file that cannot be read that way is
//! not given to Word, and its words are shown instead.

use crate::project::{err, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::io::{Cursor, Read, Write};

/// Where a link points once it is taken out: a file that does not exist on this computer. The link itself stays, since Word calls a
/// paper damaged when one it expects is missing.
const NOWHERE: &str = "file:///C:/OpenStage-Grade/link-removed";
/// The most a paper may hold once unpacked.
const MOST: u64 = 1024 * 1024 * 1024;
const REFUSED: &str = "This paper is built in a way that is not given to Word, for safety.";

/// The same paper with no link to anything outside it.
pub fn without_links(docx: &[u8]) -> Result<Vec<u8>> {
    let mut z = zip::ZipArchive::new(Cursor::new(docx)).map_err(|_| "This file is not a Word paper that can be shown as pages.".to_string())?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut total = 0;
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(err)?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map_err(err)?.to_string();
        let mut body = Vec::new();
        f.take(MOST - total + 1).read_to_end(&mut body).map_err(err)?;
        total += body.len() as u64;
        if total > MOST {
            return Err("This paper is too large to show as pages.".into());
        }
        let low = name.to_lowercase();
        // A part may be stored in pieces, which are not put together here, or have its name written in code, which Word may read.
        let coded = low.split('%').skip(1).any(|x| x.get(..2).and_then(|h| u8::from_str_radix(h, 16).ok()).is_some_and(|b| b.is_ascii_alphanumeric() || b"./\\".contains(&b)));
        if low.ends_with(".piece") || coded {
            return Err(REFUSED.into());
        }
        if low.ends_with(".rels") {
            body = clean_list(&body)?;
        }
        // Two parts with one name are refused here, as Word might read the other one.
        out.start_file(name, opts).map_err(|_| REFUSED.to_string())?;
        out.write_all(&body).map_err(err)?;
    }
    Ok(out.finish().map_err(err)?.into_inner())
}

fn text(body: &[u8]) -> Result<&str> {
    let s = std::str::from_utf8(body).map_err(|_| REFUSED.to_string())?;
    if s.contains('\0') {
        return Err(REFUSED.into());
    }
    Ok(s.trim_start_matches('\u{feff}'))
}

/// One of the file's link lists, written anew with every outside link pointing nowhere.
fn clean_list(body: &[u8]) -> Result<Vec<u8>> {
    let mut r = Reader::from_str(text(body)?);
    let mut out = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    loop {
        match r.read_event().map_err(|_| REFUSED.to_string())? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"Relationship" => {
                let (mut id, mut kind, mut target, mut mode) = (None, None, None, None);
                for a in e.attributes().with_checks(false) {
                    let a = a.map_err(|_| REFUSED.to_string())?;
                    let slot = match a.key.as_ref() {
                        b"Id" => &mut id,
                        b"Type" => &mut kind,
                        b"Target" => &mut target,
                        b"TargetMode" => &mut mode,
                        _ => continue,
                    };
                    if slot.replace(a.unescape_value().map_err(|_| REFUSED.to_string())?.into_owned()).is_some() {
                        return Err(REFUSED.into());
                    }
                }
                let (Some(id), Some(kind), Some(target)) = (id, kind, target) else { return Err(REFUSED.into()) };
                // A web page or other document kept whole inside the paper, with links of its own that Word follows.
                if kind.to_lowercase().ends_with("/afchunk") {
                    return Err(REFUSED.into());
                }
                // Add-ins a paper asks Word to show, which come from the internet. Nothing on the page needs them.
                if kind.to_lowercase().contains("webextension") {
                    continue;
                }
                let t = target.trim();
                let away = mode.is_some_and(|m| m != "Internal") || t.contains(':') || t.starts_with("//") || t.contains('\\');
                let esc = |s: &str| quick_xml::escape::escape(s).into_owned();
                out.push_str(&format!(r#"<Relationship Id="{}" Type="{}" Target="{}"{}/>"#, esc(&id), esc(&kind), if away { NOWHERE.into() } else { esc(&target) }, if away { r#" TargetMode="External""# } else { "" }));
            }
            Event::DocType(_) => return Err(REFUSED.into()),
            Event::Eof => break,
            _ => {}
        }
    }
    out.push_str("</Relationships>");
    Ok(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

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

    #[test]
    fn the_papers_own_parts_stay_and_odd_links_do_not() {
        let odd = [r#"Target="\\host\share\a.png""#, r#"Target="//host/a.png""#, r#"Target="&#104;ttp://host/a.png""#, r#"Target="a.png" TargetMode="external""#];
        for o in odd {
            let got = String::from_utf8(clean_list(rels(&format!(r#"<Relationship Id="a" Type="{R}/image" {o}/>"#)).as_bytes()).unwrap()).unwrap();
            assert!(got.contains(NOWHERE) && !got.contains("host") && !got.contains("a.png"), "{o}: {got}");
        }
        let own = rels(&rel("a&amp;b", "image", "media/one.png", false));
        assert!(String::from_utf8(clean_list(own.as_bytes()).unwrap()).unwrap().contains(r#"Id="a&amp;b""#));
        let addin = rels(r#"<Relationship Id="w" Type="http://schemas.microsoft.com/office/2011/relationships/webextensiontaskpanes" Target="word/webextensions/taskpanes.xml"/>"#);
        assert!(!String::from_utf8(clean_list(addin.as_bytes()).unwrap()).unwrap().contains("taskpanes"));
        assert!(without_links(&pack(&[("word/_rels/document.xml.re%6Cs", own.clone())])).is_err());
        assert!(without_links(&pack(&[("word/media/my%20picture.png", String::new())])).is_ok());
        assert!(clean_list(br#"<!DOCTYPE x [<!ENTITY e "http://host">]><Relationships/>"#).is_err());
        assert!(clean_list(&"<Relationships/>".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()).is_err());
    }
}
