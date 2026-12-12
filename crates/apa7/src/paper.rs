//! What APA 7 asks of a student paper and of a professional paper: the title page, author note, abstract and page header
//! (sections 2.1 to 2.3, 2.7 to 2.9 and 2.18).

use crate::rules::make;
use crate::structure::Structure;
use crate::{Document, Finding, PaperType};
use regex::Regex;
use std::sync::LazyLock;

static COURSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[A-Z]{2,5}[ \u{a0}-]?\d{2,4}[A-Z]?\b").unwrap());
/// A course number after a subject word: "English 101", "Biology 102".
static COURSE_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?P<w>\p{Lu}\p{Ll}{2,20})[ \u{a0}-]?\d{3,4}[A-Z]?\b").unwrap());
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn has_course(text: &str) -> bool {
    COURSE.is_match(text) || COURSE_WORD.captures_iter(text).any(|c| !MONTHS.contains(&&c["w"]))
}

static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)\b.*\b\d{4}\b|\b\d{4}-\d{1,2}-\d{1,2}\b|\b\d{1,2}[/.]\d{1,2}[/.]\d{2,4}\b",
    )
    .unwrap()
});
static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*running\s+head\s*:?\s*").unwrap());

pub fn check(doc: &Document, st: &Structure, want: &PaperType, out: &mut Vec<Finding>) {
    title_page(doc, st, want, out);
    author_note(doc, st, want, out);
    if (want.professional || want.abstract_required) && st.title.is_some() && st.abstract_label.is_none() {
        let why = if want.professional { "A professional paper includes one" } else { "This assignment asks for one" };
        out.push(make("paper.abstract-missing", None, "", None, format!("No abstract was found. {why}, on its own page after the title page, under the label \"Abstract\".")));
    }
    header(doc, want, out);
}

fn title_page(doc: &Document, st: &Structure, want: &PaperType, out: &mut Vec<Finding>) {
    let Some(t) = st.title else { return };
    let text = &doc.paragraphs[t].text;
    let whole = Some((0, text.len()));
    let lines: Vec<usize> = (0..st.body_start).filter(|&i| i != t && !doc.paragraphs[i].text.trim().is_empty()).collect();
    if lines.is_empty() {
        let needs = if want.professional { "the title, author, affiliation and author note" } else { "the title, author, affiliation, course, instructor and due date" };
        out.push(make("paper.title-page", Some(t), text, whole, format!("No title page was found. It gives {needs}.")));
        return;
    }
    let course = lines.iter().copied().find(|&i| has_course(&doc.paragraphs[i].text));
    if want.professional {
        if let Some(i) = course {
            let p = &doc.paragraphs[i].text;
            out.push(make("paper.title-page", Some(i), p, Some((0, p.len())), "This looks like a course number. The title page of a professional paper has no course, instructor or due date.".into()));
        }
        return;
    }
    let mut missing = Vec::new();
    if course.is_none() {
        missing.push("a course number");
    }
    if !lines.iter().any(|&i| DATE.is_match(&doc.paragraphs[i].text)) {
        missing.push("a due date");
    }
    if !missing.is_empty() {
        out.push(make("paper.title-page", Some(t), text, whole, format!("The title page does not seem to have {}. A student title page gives the course, instructor and due date below the affiliation.", missing.join(" or "))));
    }
}

fn author_note(doc: &Document, st: &Structure, want: &PaperType, out: &mut Vec<Finding>) {
    let end = st.refs_label.unwrap_or(doc.paragraphs.len());
    let label = (0..end).find(|&i| doc.paragraphs[i].text.trim().trim_end_matches(':').eq_ignore_ascii_case("author note"));
    match (want.professional, label) {
        (true, None) if st.title.is_some() => out.push(make("paper.author-note", None, "", None, "No author note was found. The title page of a professional paper includes one.".into())),
        (false, Some(i)) => {
            let p = &doc.paragraphs[i].text;
            out.push(make("paper.author-note", Some(i), p, Some((0, p.len())), "A student paper does not usually have an author note.".into()));
        }
        _ => {}
    }
}

fn header(doc: &Document, want: &PaperType, out: &mut Vec<Finding>) {
    let Some(headers) = doc.headers.as_deref().filter(|h| !h.is_empty()) else { return };
    let mut say = |rule, message: String| out.push(make(rule, None, "", None, message));

    // Page numbers.
    let typed = |t: &str| !t.trim().is_empty() && t.trim().chars().all(|c| c.is_ascii_digit());
    let lacking: Vec<_> = headers.iter().filter(|h| !h.page_number).collect();
    if lacking.iter().any(|h| typed(&h.text)) {
        say("header.page-number", "The page number in the header is typed by hand, so every page shows the same one. It should be the automatic page number.".into());
    } else if lacking.len() == headers.len() {
        say("header.page-number", "No page number was found in the page header. It belongs at the top right of every page, starting with the title page.".into());
    } else if lacking.iter().any(|h| h.first_page) {
        say("header.page-number", "The first page has no page number in its header. The title page is page 1 and shows its number.".into());
    } else if !lacking.is_empty() {
        say("header.page-number", "Part of the paper has no page number in its header.".into());
    }

    // The running head: whatever else the header says.
    let words = |t: &str| if typed(t) { String::new() } else { LABEL.replace(t, "").split_whitespace().collect::<Vec<_>>().join(" ") };
    let heads: Vec<(bool, String)> = headers.iter().map(|h| (h.first_page, words(&h.text))).collect();
    let Some((_, head)) = heads.iter().find(|(first, t)| !first && !t.is_empty()).or_else(|| heads.iter().find(|(_, t)| !t.is_empty())) else {
        if want.professional || want.running_head {
            let why = if want.professional { "A professional paper has one" } else { "This assignment asks for one" };
            say("header.running-head", format!("No running head was found in the page header. {why}, at the top left of every page."));
        }
        return;
    };
    if !want.professional && !want.running_head {
        say("header.running-head-student", format!("The page header says \"{head}\". A student paper needs only the page number there, unless you ask for a running head."));
        return;
    }
    if heads.iter().any(|(_, t)| t.is_empty()) {
        say("header.running-head", "The running head is not on every page. It starts on the title page.".into());
    }
    if headers.iter().any(|h| LABEL.is_match(&h.text)) {
        say("header.running-head", "The header includes the label \"Running head\". APA 7 leaves the label out.".into());
    }
    let mut wrong = Vec::new();
    if head.chars().any(char::is_lowercase) {
        wrong.push("should be in capital letters".to_string());
    }
    let n = head.chars().count();
    if n > 50 {
        wrong.push(format!("is {n} characters long; the limit is 50"));
    }
    if !wrong.is_empty() {
        say("header.running-head-form", format!("The running head \"{head}\" {}.", wrong.join(" and ")));
    }
}
