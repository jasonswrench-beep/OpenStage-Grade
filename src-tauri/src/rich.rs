// SPDX-License-Identifier: Apache-2.0
//! Bold and italic in comments. A comment is kept as its words with <b>, </b>, <i> and </i> around the bold and italic ones, so a comment
//! without any is stored exactly as it was typed. A tag counts only as half of a pair; anything else is words. src/rich.ts follows the
//! same rules for the screen.

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

/// The stretches of a comment that look alike, in order. Their texts together are the words of the comment.
pub fn spans(text: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let (mut bold, mut italic) = (false, false);
    let mut put = |t: &str, bold: bool, italic: bool| match out.last_mut() {
        _ if t.is_empty() => {}
        Some(s) if s.bold == bold && s.italic == italic => s.text.push_str(t),
        _ => out.push(Span { text: t.into(), bold, italic }),
    };
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        put(&rest[..at], bold, italic);
        rest = &rest[at..];
        let (len, on) = if !bold && rest.starts_with("<b>") && rest.contains("</b>") {
            (3, (true, italic))
        } else if bold && rest.starts_with("</b>") {
            (4, (false, italic))
        } else if !italic && rest.starts_with("<i>") && rest.contains("</i>") {
            (3, (bold, true))
        } else if italic && rest.starts_with("</i>") {
            (4, (bold, false))
        } else {
            put("<", bold, italic);
            (1, (bold, italic))
        };
        (bold, italic) = on;
        rest = &rest[len..];
    }
    put(rest, bold, italic);
    out
}

/// The spans written back as one comment.
pub fn tagged(spans: &[Span]) -> String {
    let mut out = String::new();
    let (mut bold, mut italic) = (false, false);
    let mut turn = |out: &mut String, b: bool, i: bool| {
        // Italic always stands inside bold, so it closes first and opens last.
        if italic && (!i || b != bold) {
            out.push_str("</i>");
            italic = false;
        }
        if b != bold {
            out.push_str(if b { "<b>" } else { "</b>" });
            bold = b;
        }
        if i && !italic {
            out.push_str("<i>");
            italic = true;
        }
    };
    for s in spans.iter().filter(|s| !s.text.is_empty()) {
        turn(&mut out, s.bold, s.italic);
        out.push_str(&s.text);
    }
    turn(&mut out, false, false);
    out
}

/// A comment's lines, each as its spans. An empty line has one empty span.
pub fn lines(text: &str) -> Vec<Vec<Span>> {
    let mut out: Vec<Vec<Span>> = vec![vec![]];
    for s in spans(text) {
        for (i, t) in s.text.split('\n').enumerate() {
            if i > 0 {
                out.push(vec![]);
            }
            if !t.is_empty() {
                out.last_mut().expect("a line").push(Span { text: t.into(), ..s });
            }
        }
    }
    for l in &mut out {
        if l.is_empty() {
            l.push(Span { text: String::new(), bold: false, italic: false });
        }
    }
    out
}

/// A comment's paragraphs, parted by an empty line, each whole with its own tags.
pub fn paragraphs(text: &str) -> Vec<String> {
    let mut out: Vec<Vec<Span>> = vec![vec![]];
    for l in lines(text) {
        if l.iter().all(|s| s.text.is_empty()) {
            out.push(vec![]);
            continue;
        }
        let p = out.last_mut().expect("a paragraph");
        if !p.is_empty() {
            p.push(Span { text: "\n".into(), bold: false, italic: false });
        }
        p.extend(l);
    }
    out.iter().filter(|p| !p.is_empty()).map(|p| tagged(p)).collect()
}

/// The words alone, for a grade file and anywhere else that holds plain text.
pub fn plain(text: &str) -> String {
    if !text.contains('<') {
        return text.into();
    }
    spans(text).into_iter().map(|s| s.text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_of_tags_count_and_everything_else_is_words() {
        let s = |t: &str, bold, italic| Span { text: t.into(), bold, italic };
        assert_eq!(spans("See <i>The Journal</i>, <b>not <i>this</i></b>."), vec![s("See ", false, false), s("The Journal", false, true), s(", ", false, false), s("not ", true, false), s("this", true, true), s(".", false, false)]);
        for t in ["", "p < .05 and a <b> alone", "</i> first", "5 <6> 7", "a  b\r\n c ", "<I>x</I>", "é < ü"] {
            assert_eq!(plain(t), t, "left alone");
            assert_eq!(tagged(&spans(t)), t);
        }
        assert_eq!(tagged(&spans("<b>a<i>b</b>c</i>")), "<b>a<i>b</i></b><i>c</i>", "overlapping pairs are put in order");
        assert_eq!(plain("<b>a<i>b</b>c</i>"), "abc");
    }
}
