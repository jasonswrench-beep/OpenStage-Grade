//! Paper formatting checks. Each check only looks at formatting fields that are `Some`.

use crate::references::RefEntry;
use crate::rules::make;
use crate::structure::{is_title_style, level, Structure};
use crate::text::word_count;
use crate::{Alignment, Document, Finding, Paragraph};

/// Fonts APA 7 suggests, with their sizes in points.
const FONTS: &[(&str, f32)] = &[
    ("calibri", 11.0),
    ("arial", 11.0),
    ("lucida sans unicode", 10.0),
    ("times new roman", 12.0),
    ("georgia", 11.0),
    ("computer modern", 10.0),
];

fn whole(p: &Paragraph) -> Option<(usize, usize)> {
    let lead = p.text.len() - p.text.trim_start().len();
    let t = p.text.trim();
    (!t.is_empty()).then_some((lead, lead + t.len()))
}

/// Reports one finding for a set of offending paragraphs, at the first one.
fn aggregate(
    doc: &Document,
    out: &mut Vec<Finding>,
    rule: &'static str,
    bad: &[usize],
    one: &str,
    many: &str,
) {
    if let Some(&first) = bad.first() {
        let msg = if bad.len() == 1 {
            one.to_string()
        } else {
            many.replace("{n}", &bad.len().to_string())
        };
        let p = &doc.paragraphs[first];
        out.push(make(rule, Some(first), &p.text, None, msg));
    }
}

/// Twips as inches for a message: 1080 is "0.75".
fn inches(t: i32) -> String {
    let s = format!("{:.2}", f64::from(t) / 1440.0);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn centered_bold_problems(p: &Paragraph) -> Vec<&'static str> {
    let mut v = Vec::new();
    if p.alignment.is_some_and(|a| a != Alignment::Center) {
        v.push("centered");
    }
    if p.bold == Some(false) {
        v.push("bold");
    }
    v
}

pub fn check(doc: &Document, st: &Structure, _entries: &[RefEntry], out: &mut Vec<Finding>) {
    let ps = &doc.paragraphs;
    let nonempty = || (0..ps.len()).filter(|&i| !ps[i].text.trim().is_empty());

    // Title.
    match st.title {
        None if nonempty().next().is_some() => out.push(make(
            "paper.title-missing",
            None,
            "",
            None,
            "No title was found at the start of the paper. An APA 7 paper begins with a title page.".to_string(),
        )),
        Some(t) => {
            for i in [Some(t), st.repeated_title].into_iter().flatten() {
                let p = &ps[i];
                let probs = centered_bold_problems(p);
                if !probs.is_empty() {
                    out.push(make(
                        "format.title",
                        Some(i),
                        &p.text,
                        whole(p),
                        format!("The paper title should be {}.", probs.join(" and ")),
                    ));
                }
            }
        }
        None => {}
    }

    // Double spacing.
    // A table body may be single-, one-and-a-half- or double-spaced (APA 7, section 2.21).
    let bad: Vec<usize> = nonempty()
        .filter(|&i| ps[i].in_table != Some(true) && ps[i].line_spacing.is_some_and(|s| (s - 2.0).abs() > 0.1))
        .collect();
    aggregate(doc, out, "format.line-spacing", &bad,
        "This paragraph is not double spaced. APA 7 papers are double spaced throughout, including the title page and reference list.",
        "{n} paragraphs, starting here, are not double spaced. APA 7 papers are double spaced throughout, including the title page and reference list.");

    // Justified text.
    let bad: Vec<usize> = nonempty()
        .filter(|&i| ps[i].alignment == Some(Alignment::Justify))
        .collect();
    aggregate(doc, out, "format.justified", &bad,
        "This paragraph is justified. APA 7 text is aligned left with a ragged right edge.",
        "{n} paragraphs, starting here, are justified. APA 7 text is aligned left with a ragged right edge.");

    // Fonts.
    let mut seen: Vec<(String, Option<i32>)> = Vec::new();
    for i in nonempty() {
        let p = &ps[i];
        let Some(font) = p.font.as_deref() else {
            continue;
        };
        let name = font.trim().to_lowercase();
        let ok = FONTS
            .iter()
            .any(|(f, size)| *f == name && p.font_size_pt.is_none_or(|s| (s - size).abs() < 0.26));
        let key = (
            name.clone(),
            p.font_size_pt.map(|s| (s * 2.0).round() as i32),
        );
        if ok || seen.contains(&key) {
            continue;
        }
        let count = nonempty()
            .filter(|&j| {
                ps[j].font.as_deref().map(|f| f.trim().to_lowercase()) == Some(name.clone())
                    && ps[j].font_size_pt.map(|s| (s * 2.0).round() as i32) == key.1
            })
            .count();
        seen.push(key);
        let described = match p.font_size_pt {
            Some(s) => format!("{} {} pt", font.trim(), s),
            None => font.trim().to_string(),
        };
        out.push(make(
            "format.font",
            Some(i),
            &p.text,
            None,
            format!("{count} paragraph(s) use {described}. APA 7 suggests Calibri 11, Arial 11, Lucida Sans Unicode 10, Times New Roman 12, Georgia 11 or Computer Modern 10 (check what your instructor requires)."),
        ));
    }

    // First-line indent of body paragraphs.
    let bad: Vec<usize> = nonempty()
        .filter(|&i| {
            let p = &ps[i];
            st.is_body_paragraph(doc, i)
                && word_count(&p.text) >= 15
                && p.alignment != Some(Alignment::Center)
                && p.left_indent_twips.is_none_or(|l| l < 360)
                && p.first_line_indent_twips
                    .is_some_and(|f| !(600..=860).contains(&f))
        })
        .collect();
    aggregate(
        doc,
        out,
        "format.first-line-indent",
        &bad,
        "This body paragraph does not start with a 0.5 inch first-line indent.",
        "{n} body paragraphs, starting here, do not start with a 0.5 inch first-line indent.",
    );

    // Headings.
    let mut prev_level = 1u8;
    for i in nonempty() {
        let p = &ps[i];
        if Some(i) == st.title
            || Some(i) == st.repeated_title
            || Some(i) == st.refs_label
            || is_title_style(p)
            || i < st.body_start
        {
            continue;
        }
        let Some(lv) = level(p) else { continue };
        if lv > prev_level + 1 {
            out.push(make(
                "heading.skipped-level",
                Some(i),
                &p.text,
                whole(p),
                format!("This Level {lv} heading follows a Level {prev_level} heading, skipping a level. Headings should step down one level at a time."),
            ));
        }
        prev_level = lv;
        match lv {
            1 => {
                let probs = centered_bold_problems(p);
                if !probs.is_empty() {
                    out.push(make(
                        "format.heading-l1",
                        Some(i),
                        &p.text,
                        whole(p),
                        format!(
                            "A Level 1 heading should be {} (in title case).",
                            probs.join(" and ")
                        ),
                    ));
                }
            }
            2 | 3 => {
                let mut probs = Vec::new();
                if p.alignment.is_some_and(|a| a != Alignment::Left) {
                    probs.push("flush left");
                }
                if p.bold == Some(false) {
                    probs.push("bold");
                }
                if lv == 3 && p.italic == Some(false) {
                    probs.push("italic");
                }
                if !probs.is_empty() {
                    let want = if lv == 2 {
                        "flush left and bold"
                    } else {
                        "flush left, bold and italic"
                    };
                    out.push(make(
                        "format.heading-level",
                        Some(i),
                        &p.text,
                        whole(p),
                        format!(
                            "A Level {lv} heading should be {want}; this one is not {}.",
                            probs.join(" or ")
                        ),
                    ));
                }
            }
            _ => {}
        }
    }

    // Margins: 1 inch on every side, give or take a little for rounding in the word processor.
    if let Some(m) = doc.margins.iter().flatten().find(|m| m.iter().any(|&v| (v - 1440).abs() > 30)) {
        let off: Vec<String> = ["top", "right", "bottom", "left"]
            .iter()
            .zip(m)
            .filter(|(_, v)| (**v - 1440).abs() > 30)
            .map(|(side, v)| format!("the {side} margin is {} inch", inches(*v)))
            .collect();
        let mut said = off.join(", ");
        if let Some(c) = said.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        out.push(make("format.margins", None, "", None, format!("{said}. APA 7 sets 1-inch margins on every side of the page.")));
    }

    // References label.
    if let Some(l) = st.refs_label {
        if ps[l].new_page == Some(false) {
            out.push(make(
                "format.references-page",
                Some(l),
                &ps[l].text,
                whole(&ps[l]),
                "Start the reference list on a new page: put a page break before the label.".to_string(),
            ));
        }
        let p = &ps[l];
        let probs = centered_bold_problems(p);
        if !probs.is_empty() {
            out.push(make(
                "format.references-label",
                Some(l),
                &p.text,
                whole(p),
                format!(
                    "The \"References\" label should be {} at the top of a new page.",
                    probs.join(" and ")
                ),
            ));
        }
    }
}
