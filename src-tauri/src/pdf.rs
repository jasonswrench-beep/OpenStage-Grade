// SPDX-License-Identifier: Apache-2.0
//! The PDF grading form: one per student, or all students in one file. The layout comes from templates/grading-form.json, so it can change
//! without code changes. Every form is a tagged PDF: a structure tree (Document, headings, paragraphs, a table with header cells), the
//! language, the title shown in the window, real text with a Unicode map, an embedded font subset, and decoration (bands, rules, repeated
//! header rows) marked as artifacts so screen readers skip it.

use crate::project::{err, Mark, Result};
use crate::rich::{self, Span};
use crate::work::Para;
use pdf_writer::types::{ArtifactType, BlendMode, CidFontType, FontFlags, StructRole, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------------------------------------------------------------
// The template

#[derive(Debug, Clone, Deserialize)]
pub struct PageSpec {
    pub width: f32,
    pub height: f32,
    pub margin: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Fonts {
    pub regular: Vec<String>,
    pub bold: Vec<String>,
    /// Left out of templates made before comments could be italic; the usual companions of the fonts above are looked for then.
    #[serde(default = "italic_names")]
    pub italic: Vec<String>,
    #[serde(default = "bold_italic_names", rename = "boldItalic")]
    pub bold_italic: Vec<String>,
}

fn names(n: [&str; 5]) -> Vec<String> {
    n.map(String::from).to_vec()
}

fn italic_names() -> Vec<String> {
    names(["ariali.ttf", "Arial Italic.ttf", "LiberationSans-Italic.ttf", "DejaVuSans-Oblique.ttf", "segoeuii.ttf"])
}

fn bold_italic_names() -> Vec<String> {
    names(["arialbi.ttf", "Arial Bold Italic.ttf", "LiberationSans-BoldItalic.ttf", "DejaVuSans-BoldOblique.ttf", "segoeuiz.ttf"])
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Colors {
    pub band: String,
    pub band_text: String,
    pub subtle_fill: String,
    pub rule: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Sizes {
    pub title: f32,
    pub info: f32,
    pub header: f32,
    pub body: f32,
    pub small: f32,
    pub padding: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ColumnSpec {
    pub key: String,
    pub label: String,
    pub width: f32,
    pub align: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub page: PageSpec,
    pub lang: String,
    pub fonts: Fonts,
    pub colors: Colors,
    pub sizes: Sizes,
    pub title: String,
    pub info: Vec<String>,
    pub columns: Vec<ColumnSpec>,
    pub show_level_in_score: bool,
    pub show_criterion_description: bool,
    pub total_label: String,
    pub additional_title: String,
    pub additional_on_new_page: bool,
}

pub const DEFAULT_TEMPLATE: &str = include_str!("../../templates/grading-form.json");

impl Template {
    pub fn load(path: Option<&Path>) -> Result<Template> {
        let text = match path {
            Some(p) if p.is_file() => std::fs::read_to_string(p).map_err(err)?,
            _ => DEFAULT_TEMPLATE.to_string(),
        };
        serde_json::from_str(&text).map_err(|e| format!("The grading form template could not be read: {e}"))
    }
}

fn rgb(hex: &str) -> (f32, f32, f32) {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0) as f32 / 255.0;
    (p(0), p(2), p(4))
}

// ---------------------------------------------------------------------------------------------------------------------------------
// What goes on a form

#[derive(Debug, Clone)]
pub struct FormRow {
    /// A criterion row (bold label) or a lettered sub-row under the last criterion.
    pub sub: bool,
    pub label: String,
    pub description: String,
    pub max: String,
    pub score: String,
    pub level: String,
    pub comment: String,
}

#[derive(Debug, Clone)]
pub struct Form {
    pub assignment: String,
    pub course: String,
    pub student: String,
    pub date: String,
    pub rows: Vec<FormRow>,
    pub total: String,
    pub possible: String,
    pub additional: String,
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Fonts

struct FontData {
    bytes: Vec<u8>,
    upem: f32,
    ps_name: String,
    ascent: f32,
    descent: f32,
    cap: f32,
    bbox: [f32; 4],
    /// Glyphs used: original glyph id -> character (for the Unicode map).
    used: BTreeMap<u16, char>,
}

impl FontData {
    fn load(bytes: Vec<u8>) -> Result<FontData> {
        let face = ttf_parser::Face::parse(&bytes, 0).map_err(|_| "A font could not be read.".to_string())?;
        let upem = face.units_per_em() as f32;
        let s = |v: i16| v as f32 * 1000.0 / upem;
        let ps_name = face
            .names()
            .into_iter()
            .find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME && n.is_unicode())
            .and_then(|n| n.to_string())
            .unwrap_or_else(|| "Font".into())
            .replace(' ', "");
        let b = face.global_bounding_box();
        let (ascent, descent, cap) = (s(face.ascender()), s(face.descender()), s(face.capital_height().unwrap_or(face.ascender())));
        let bbox = [s(b.x_min), s(b.y_min), s(b.x_max), s(b.y_max)];
        Ok(FontData { bytes, upem, ps_name, ascent, descent, cap, bbox, used: BTreeMap::new() })
    }

    fn face(&self) -> ttf_parser::Face<'_> {
        ttf_parser::Face::parse(&self.bytes, 0).expect("checked when loaded")
    }

    fn gid(&self, c: char) -> u16 {
        self.face().glyph_index(c).map(|g| g.0).unwrap_or(0)
    }

    fn advance(&self, gid: u16) -> f32 {
        self.face().glyph_hor_advance(ttf_parser::GlyphId(gid)).unwrap_or(0) as f32 * 1000.0 / self.upem
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        let face = self.face();
        text.chars()
            .map(|c| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).unwrap_or(0) as f32)
            .sum::<f32>()
            * size
            / self.upem
    }

    fn glyphs(&mut self, text: &str) -> Vec<u16> {
        let mut out = Vec::new();
        for c in text.chars() {
            let g = self.gid(c);
            self.used.entry(g).or_insert(c);
            out.push(g);
        }
        out
    }
}

/// Folders searched for the template's fonts, in order.
fn font_dirs() -> Vec<PathBuf> {
    let mut d = Vec::new();
    if let Ok(w) = std::env::var("WINDIR") {
        d.push(PathBuf::from(w).join("Fonts"));
    }
    if let Ok(l) = std::env::var("LOCALAPPDATA") {
        d.push(PathBuf::from(l).join("Microsoft/Windows/Fonts"));
    }
    d.extend(
        ["/System/Library/Fonts/Supplemental", "/System/Library/Fonts", "/Library/Fonts", "/usr/share/fonts/truetype/liberation", "/usr/share/fonts/truetype/dejavu", "/usr/share/fonts/TTF"]
            .iter()
            .map(PathBuf::from),
    );
    d
}

fn find_font(names: &[String]) -> Option<Vec<u8>> {
    for name in names {
        for dir in font_dirs() {
            let p = dir.join(name);
            if p.is_file() {
                if let Ok(b) = std::fs::read(&p) {
                    if ttf_parser::Face::parse(&b, 0).is_ok() {
                        return Some(b);
                    }
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Layout: pages of drawing operations plus a structure tree

#[derive(Clone, Copy, PartialEq)]
enum F {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    /// A comment, whose own tags say which words are bold or italic (rich.rs). Drawn in the four above.
    Rich,
}

impl F {
    fn of(s: &Span) -> F {
        match (s.bold, s.italic) {
            (false, false) => F::Regular,
            (true, false) => F::Bold,
            (false, true) => F::Italic,
            (true, true) => F::BoldItalic,
        }
    }
}

enum Op {
    Fill { x: f32, y: f32, w: f32, h: f32, color: (f32, f32, f32) },
    Line { x1: f32, y1: f32, x2: f32, y2: f32, color: (f32, f32, f32) },
    Text { x: f32, y: f32, font: F, size: f32, glyphs: Vec<u16>, color: (f32, f32, f32) },
    BeginTag { mcid: i32 },
    BeginArtifact,
    /// Colour laid over a page so the words under it still show.
    Shade { x: f32, y: f32, w: f32, h: f32, color: (f32, f32, f32) },
    /// One of the student's own pages, with its lower left corner this far up.
    Picture { index: usize, y: f32 },
    /// A picture that fills its page.
    Photo { index: usize },
    /// Words that are there to search, copy and hear, but are not seen. They are stretched to `w`.
    Unseen { x: f32, y: f32, w: f32, size: f32, glyphs: Vec<u16> },
    /// A stretch that says something other than its letters do, such as struck-through words, with what a screen reader should say.
    BeginSaid { text: String },
    End,
}

enum Kid {
    Elem(usize),
    Mc { page: usize, mcid: i32 },
}

struct Elem {
    role: StructRole,
    parent: Option<usize>,
    kids: Vec<Kid>,
    header_scope: bool,
    /// What a screen reader says in place of what is drawn.
    actual: Option<String>,
}

struct Page {
    size: (f32, f32),
    ops: Vec<Op>,
    /// For each marked-content id on the page, the structure element it belongs to.
    mc_parent: Vec<usize>,
}

struct Builder<'t> {
    t: &'t Template,
    regular: FontData,
    bold: FontData,
    italic: FontData,
    bold_italic: FontData,
    pages: Vec<Page>,
    elems: Vec<Elem>,
    y: f32,
}

impl<'t> Builder<'t> {
    fn font(&mut self, f: F) -> &mut FontData {
        match f {
            F::Regular | F::Rich => &mut self.regular,
            F::Bold => &mut self.bold,
            F::Italic => &mut self.italic,
            F::BoldItalic => &mut self.bold_italic,
        }
    }

    fn new_page(&mut self) {
        self.new_page_of((self.t.page.width, self.t.page.height));
    }

    fn new_page_of(&mut self, size: (f32, f32)) {
        self.pages.push(Page { size, ops: Vec::new(), mc_parent: Vec::new() });
        self.y = size.1 - self.t.page.margin;
    }

    fn page(&mut self) -> &mut Page {
        self.pages.last_mut().expect("a page")
    }

    fn elem(&mut self, role: StructRole, parent: usize) -> usize {
        self.elems.push(Elem { role, parent: Some(parent), kids: Vec::new(), header_scope: false, actual: None });
        let i = self.elems.len() - 1;
        self.elems[parent].kids.push(Kid::Elem(i));
        i
    }

    /// Opens a marked-content sequence on the current page for element `e`.
    fn tag(&mut self, e: usize) {
        let page = self.pages.len() - 1;
        let mcid = self.page().mc_parent.len() as i32;
        self.page().mc_parent.push(e);
        self.page().ops.push(Op::BeginTag { mcid });
        self.elems[e].kids.push(Kid::Mc { page, mcid });
    }

    fn end(&mut self) {
        self.page().ops.push(Op::End);
    }

    fn artifact<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.page().ops.push(Op::BeginArtifact);
        let r = f(self);
        self.page().ops.push(Op::End);
        r
    }

    fn look(&self, f: F) -> &FontData {
        match f {
            F::Regular | F::Rich => &self.regular,
            F::Bold => &self.bold,
            F::Italic => &self.italic,
            F::BoldItalic => &self.bold_italic,
        }
    }

    fn text(&mut self, x: f32, y: f32, font: F, size: f32, s: &str, color: (f32, f32, f32)) {
        if font == F::Rich {
            let mut x = x;
            for s in rich::spans(s) {
                let f = F::of(&s);
                self.text(x, y, f, size, &s.text, color);
                x += self.look(f).width(&s.text, size);
            }
            return;
        }
        let glyphs = self.font(font).glyphs(s);
        self.page().ops.push(Op::Text { x, y, font, size, glyphs, color });
    }

    /// Breaks text into lines that fit `width`, keeping the instructor's own line breaks. Words longer than a line are split.
    fn wrap(&self, text: &str, font: F, size: f32, width: f32) -> Vec<String> {
        if font == F::Rich {
            return self.wrap_rich(text, size, width);
        }
        let fd = self.look(font);
        let mut lines = Vec::new();
        for para in text.replace("\r\n", "\n").split('\n') {
            let mut line = String::new();
            for word in para.split(' ') {
                let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if fd.width(&candidate, size) <= width {
                    line = candidate;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                let mut w = String::new();
                for c in word.chars() {
                    w.push(c);
                    if fd.width(&w, size) > width && w.chars().count() > 1 {
                        let last = w.pop().unwrap();
                        lines.push(std::mem::take(&mut w));
                        w.push(last);
                    }
                }
                line = w;
            }
            lines.push(line);
        }
        lines
    }

    fn width(&self, font: F, s: &str, size: f32) -> f32 {
        match font {
            F::Rich => rich::spans(s).iter().map(|s| self.look(F::of(s)).width(&s.text, size)).sum(),
            _ => self.look(font).width(s, size),
        }
    }

    /// `wrap` for a comment with bold or italic words. Each line comes back with its own tags.
    fn wrap_rich(&self, text: &str, size: f32, width: f32) -> Vec<String> {
        if !text.contains('<') {
            return self.wrap(text, F::Regular, size, width);
        }
        type Letter = (char, F);
        let write = |l: &[Letter]| rich::tagged(&l.iter().map(|(c, f)| Span { text: c.to_string(), bold: matches!(f, F::Bold | F::BoldItalic), italic: matches!(f, F::Italic | F::BoldItalic) }).collect::<Vec<_>>());
        let wide = |l: &[Letter]| l.iter().map(|(c, f)| self.look(*f).width(c.encode_utf8(&mut [0; 4]), size)).sum::<f32>();
        let mut lines = Vec::new();
        for para in rich::lines(&text.replace("\r\n", "\n")) {
            let letters: Vec<Letter> = para.iter().flat_map(|s| s.text.chars().map(move |c| (c, F::of(s)))).collect();
            let mut line: Vec<Letter> = Vec::new();
            let mut at = 0;
            while at <= letters.len() {
                let end = letters[at..].iter().position(|l| l.0 == ' ').map_or(letters.len(), |n| at + n);
                let mut more = line.clone();
                // The space before the word goes with it, in its own look.
                more.extend(&letters[if line.is_empty() { at } else { at - 1 }..end]);
                if wide(&more) <= width {
                    line = more;
                } else {
                    if !line.is_empty() {
                        lines.push(write(&line));
                    }
                    line = Vec::new();
                    for l in &letters[at..end] {
                        line.push(*l);
                        if wide(&line) > width && line.len() > 1 {
                            line.pop();
                            lines.push(write(&line));
                            line = vec![*l];
                        }
                    }
                }
                at = end + 1;
            }
            lines.push(write(&line));
        }
        lines
    }

    fn leading(size: f32) -> f32 {
        size * 1.25
    }

    fn band(&mut self, x: f32, y_top: f32, w: f32, h: f32) {
        let color = rgb(&self.t.colors.band);
        self.artifact(|b| b.page().ops.push(Op::Fill { x, y: y_top - h, w, h, color }));
    }

    fn body_width(&self) -> f32 {
        self.t.page.width - 2.0 * self.t.page.margin
    }

    fn bottom(&self) -> f32 {
        self.t.page.margin
    }
}

fn fill_placeholders(s: &str, f: &Form) -> String {
    s.replace("{assignment}", &f.assignment)
        .replace("{course}", &f.course)
        .replace("{student}", &f.student)
        .replace("{date}", &f.date)
        .replace("{total}", &f.total)
        .replace("{possible}", &f.possible)
}

/// One row of the table, as wrapped lines per column.
struct Cells {
    /// For each column: lines with their font and size.
    cols: Vec<Vec<(String, F, f32)>>,
    fill: bool,
    band: bool,
}

fn row_cells(b: &Builder, row: &FormRow) -> Cells {
    let t = b.t;
    let pad = t.sizes.padding;
    let mut cols = Vec::new();
    for c in &t.columns {
        let w = c.width * b.body_width() - 2.0 * pad;
        let mut lines: Vec<(String, F, f32)> = Vec::new();
        match c.key.as_str() {
            "criterion" => {
                let (label, font) = if row.sub { (format!("    {}", row.label), F::Regular) } else { (row.label.clone(), F::Bold) };
                lines.extend(b.wrap(&label, font, t.sizes.body, w).into_iter().map(|l| (l, font, t.sizes.body)));
                if t.show_criterion_description && !row.description.is_empty() {
                    lines.extend(b.wrap(&row.description, F::Regular, t.sizes.small, w).into_iter().map(|l| (l, F::Regular, t.sizes.small)));
                }
            }
            "max" => lines.push((row.max.clone(), F::Regular, t.sizes.body)),
            "score" => {
                lines.push((row.score.clone(), F::Bold, t.sizes.body));
                if t.show_level_in_score && !row.level.is_empty() {
                    lines.extend(b.wrap(&row.level, F::Regular, t.sizes.small, w).into_iter().map(|l| (l, F::Regular, t.sizes.small)));
                }
            }
            "comments" => lines.extend(b.wrap(&row.comment, F::Rich, t.sizes.body, w).into_iter().map(|l| (l, F::Rich, t.sizes.body))),
            _ => {}
        }
        lines.retain(|(l, _, _)| !l.trim().is_empty());
        cols.push(lines);
    }
    Cells { cols, fill: !row.sub && row.max.is_empty(), band: false }
}

fn cells_height(t: &Template, c: &Cells) -> f32 {
    let h = c.cols.iter().map(|lines| lines.iter().map(|(_, _, s)| Builder::leading(*s)).sum::<f32>()).fold(0.0, f32::max);
    h.max(Builder::leading(t.sizes.body)) + 2.0 * t.sizes.padding
}

/// Draws one table row at the current position. When `tr` is Some the cells are tagged under that row element (header cells when
/// `header`); when None the whole row is an artifact (a header row repeated on a later page).
fn draw_row(b: &mut Builder, cells: &Cells, tr: Option<usize>, header: bool) {
    let t = b.t;
    let pad = t.sizes.padding;
    let h = cells_height(t, cells);
    let x0 = t.page.margin;
    let width = b.body_width();
    let top = b.y;
    let rule = rgb(&t.colors.rule);
    let text_color = if cells.band { rgb(&t.colors.band_text) } else { rgb(&t.colors.text) };
    // Background and grid lines are decoration.
    b.artifact(|b| {
        if cells.band {
            let color = rgb(&b.t.colors.band);
            b.page().ops.push(Op::Fill { x: x0, y: top - h, w: width, h, color });
        } else if cells.fill {
            let color = rgb(&b.t.colors.subtle_fill);
            b.page().ops.push(Op::Fill { x: x0, y: top - h, w: width, h, color });
        }
        let mut x = x0;
        b.page().ops.push(Op::Line { x1: x0, y1: top - h, x2: x0 + width, y2: top - h, color: rule });
        b.page().ops.push(Op::Line { x1: x0, y1: top, x2: x0 + width, y2: top, color: rule });
        for c in &b.t.columns {
            b.page().ops.push(Op::Line { x1: x, y1: top, x2: x, y2: top - h, color: rule });
            x += c.width * width;
        }
        b.page().ops.push(Op::Line { x1: x0 + width, y1: top, x2: x0 + width, y2: top - h, color: rule });
    });
    let mut x = x0;
    for (i, c) in t.columns.iter().enumerate() {
        let cw = c.width * width;
        let cell = tr.map(|tr| {
            let e = b.elem(if header { StructRole::TH } else { StructRole::TD }, tr);
            b.elems[e].header_scope = header;
            e
        });
        let lines = &cells.cols[i];
        if !lines.is_empty() {
            match cell {
                Some(e) => b.tag(e),
                None => b.page().ops.push(Op::BeginArtifact),
            }
            let mut y = top - pad;
            for (line, font, size) in lines {
                y -= Builder::leading(*size);
                let lw = b.width(*font, line, *size);
                let lx = match c.align.as_str() {
                    "center" => x + (cw - lw) / 2.0,
                    "right" => x + cw - pad - lw,
                    _ => x + pad,
                };
                b.text(lx, y + size * 0.25, *font, *size, line, text_color);
            }
            b.end();
        }
        x += cw;
    }
    b.y = top - h;
}

fn header_cells(b: &Builder) -> Cells {
    let t = b.t;
    Cells { cols: t.columns.iter().map(|c| vec![(c.label.clone(), F::Bold, t.sizes.header)]).collect(), fill: false, band: true }
}

fn layout_form(b: &mut Builder, form: &Form, parent: usize) {
    let t = b.t;
    b.new_page();
    let width = b.body_width();
    let x0 = t.page.margin;
    // Title in a gold band.
    let title = fill_placeholders(&t.title, form);
    let th = Builder::leading(t.sizes.title) + 2.0 * t.sizes.padding;
    let top = b.y;
    b.band(x0, top, width, th);
    let h1 = b.elem(StructRole::H1, parent);
    b.tag(h1);
    let band_text = rgb(&t.colors.band_text);
    b.text(x0 + t.sizes.padding * 2.0, top - th + t.sizes.padding + t.sizes.title * 0.3, F::Bold, t.sizes.title, &title, band_text);
    b.end();
    b.y = top - th - t.sizes.padding * 2.0;
    // Information lines.
    let text = rgb(&t.colors.text);
    for line in &t.info {
        let s = fill_placeholders(line, form);
        let p = b.elem(StructRole::P, parent);
        b.y -= Builder::leading(t.sizes.info);
        b.tag(p);
        b.text(x0, b.y + t.sizes.info * 0.25, F::Regular, t.sizes.info, &s, text);
        b.end();
    }
    b.y -= t.sizes.padding * 3.0;
    // The table.
    let table = b.elem(StructRole::Table, parent);
    let thead = header_cells(b);
    let tr = b.elem(StructRole::TR, table);
    draw_row(b, &thead, Some(tr), true);
    for row in &form.rows {
        let cells = row_cells(b, row);
        if b.y - cells_height(t, &cells) < b.bottom() {
            b.new_page();
            draw_row(b, &thead, None, true);
        }
        let tr = b.elem(StructRole::TR, table);
        draw_row(b, &cells, Some(tr), false);
    }
    let total = FormRow { sub: false, label: t.total_label.clone(), description: String::new(), max: form.possible.clone(), score: form.total.clone(), level: String::new(), comment: String::new() };
    let mut cells = row_cells(b, &total);
    cells.band = true;
    cells.fill = false;
    if b.y - cells_height(t, &cells) < b.bottom() {
        b.new_page();
        draw_row(b, &thead, None, true);
    }
    let tr = b.elem(StructRole::TR, table);
    draw_row(b, &cells, Some(tr), false);
    // Additional comments.
    if t.additional_on_new_page {
        b.new_page();
    } else {
        b.y -= t.sizes.padding * 4.0;
    }
    let top = b.y;
    let hh = Builder::leading(t.sizes.header) + 2.0 * t.sizes.padding;
    if top - hh - Builder::leading(t.sizes.body) < b.bottom() {
        b.new_page();
    }
    let top = b.y;
    b.band(x0, top, width, hh);
    let h2 = b.elem(StructRole::H2, parent);
    b.tag(h2);
    b.text(x0 + t.sizes.padding * 2.0, top - hh + t.sizes.padding + t.sizes.header * 0.3, F::Bold, t.sizes.header, &t.additional_title, band_text);
    b.end();
    b.y = top - hh - t.sizes.padding * 2.0;
    for para in rich::paragraphs(&form.additional.replace("\r\n", "\n")) {
        if para.trim().is_empty() {
            continue;
        }
        let p = b.elem(StructRole::P, parent);
        let lines = b.wrap(&para, F::Rich, t.sizes.body, width);
        let mut open = false;
        for line in lines {
            if b.y - Builder::leading(t.sizes.body) < b.bottom() {
                if open {
                    b.end();
                    open = false;
                }
                b.new_page();
            }
            if !open {
                b.tag(p);
                open = true;
            }
            b.y -= Builder::leading(t.sizes.body);
            b.text(x0, b.y + t.sizes.body * 0.25, F::Rich, t.sizes.body, &line, text);
        }
        if open {
            b.end();
        }
        b.y -= Builder::leading(t.sizes.body) * 0.5;
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The paper with its comments and edits

/// The paper's paragraphs and the comments and edits on them.
pub struct MarkedPaper {
    pub paragraphs: Vec<Para>,
    pub marks: Vec<Mark>,
    /// Said under the title, such as that a PDF's layout is not shown.
    pub about: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Ink {
    Plain,
    Deleted,
    Inserted,
    /// The number that leads to a comment in the margin.
    Number,
}

/// One character of a marked paragraph, how it is drawn, and the comment whose number ends here.
#[derive(Clone, Copy)]
struct Drawn {
    c: char,
    ink: Ink,
    shaded: bool,
    comment: Option<usize>,
}

/// The paragraph's characters with its edits in place and a number after each commented passage. `numbers` pairs marks with numbers.
fn drawn(text: &str, marks: &[(&Mark, Option<usize>)]) -> Vec<Drawn> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let put = |out: &mut Vec<Drawn>, s: &str, ink: Ink, shaded: bool| out.extend(s.chars().map(|c| Drawn { c, ink, shaded, comment: None }));
    for pos in 0..=chars.len() {
        for (m, n) in marks.iter().filter(|(m, _)| m.end.min(chars.len()) == pos) {
            if let Some(r) = &m.replacement {
                put(&mut out, r, Ink::Inserted, n.is_some());
            }
            if let Some(n) = n {
                let from = out.len();
                put(&mut out, &format!("[{n}]"), Ink::Number, false);
                out[from].comment = Some(*n);
            }
        }
        if let Some(c) = chars.get(pos) {
            let inside = |m: &Mark| m.start <= pos && pos < m.end;
            let deleted = marks.iter().any(|(m, _)| m.replacement.is_some() && inside(m));
            let shaded = marks.iter().any(|(m, n)| n.is_some() && inside(m));
            let c = if matches!(c, '\n' | '\r' | '\t') { ' ' } else { *c };
            out.push(Drawn { c, ink: if deleted { Ink::Deleted } else { Ink::Plain }, shaded, comment: None });
        }
    }
    out
}

/// Comments waiting to be drawn in the margin, with how far down the page the margin is filled.
struct Margin {
    x: f32,
    width: f32,
    y: f32,
    /// Each line, whether it is a heading, the element it belongs to, and whether a gap follows it.
    waiting: std::collections::VecDeque<(String, F, usize, bool)>,
}

impl Margin {
    fn draw(&mut self, b: &mut Builder) {
        let size = b.t.sizes.small + 0.5;
        let lead = Builder::leading(size);
        let (text, rule) = (rgb(&b.t.colors.text), rgb(&b.t.colors.band));
        while self.y - lead >= b.bottom() {
            let Some((line, font, e, last)) = self.waiting.pop_front() else { return };
            let (x, top) = (self.x, self.y);
            b.artifact(|b| b.page().ops.push(Op::Fill { x: x - 7.0, y: top - lead, w: 2.5, h: lead, color: rule }));
            self.y -= lead;
            b.tag(e);
            b.text(x, self.y + size * 0.25, font, size, &line, text);
            b.end();
            if last {
                self.y -= size * 0.8;
            }
        }
    }

    fn next_page(&mut self, b: &mut Builder) {
        b.new_page();
        self.y = b.y;
        self.draw(b);
    }
}

/// The paper's marks in reading order, each with the number of its comment if it has one.
fn numbered(marks: &[Mark]) -> Vec<(&Mark, Option<usize>)> {
    let mut marks: Vec<&Mark> = marks.iter().collect();
    marks.sort_by_key(|m| (m.paragraph, m.start, m.end, m.id));
    let mut n = 0;
    marks
        .into_iter()
        .map(|m| {
            (m, (!m.note.trim().is_empty()).then(|| {
                n += 1;
                n
            }))
        })
        .collect()
}

const DELETED: &str = "#A61B1B";
const INSERTED: &str = "#0B5C2E";

/// The student's own pages, each with a margin added on the right for the comments.
fn layout_pages(b: &mut Builder, pages: &[OwnPage], marks: &[Mark], places: &[Place], form: &Form, parent: usize) {
    const MARGIN: f32 = 230.0;
    let t = b.t;
    let small = t.sizes.small + 0.5;
    let marks = numbered(marks);
    let edits = marks.iter().filter(|(m, _)| m.replacement.is_some()).count();
    let comments = marks.iter().filter(|(_, n)| n.is_some()).count();
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    // A mark whose words could not be found on a page goes with the mark before it.
    let mut at = 0;
    let marks: Vec<(&Mark, Option<usize>, usize, Option<&Place>)> = marks
        .into_iter()
        .map(|(m, n)| {
            let p = places.iter().find(|p| Some(p.mark_id) == m.id && p.page < pages.len() && !p.boxes.is_empty());
            at = p.map_or(at, |p| p.page);
            (m, n, at, p)
        })
        .collect();
    for (i, page) in pages.iter().enumerate() {
        let (w, h) = page.size;
        let height = h.max(300.0);
        let size = (w + MARGIN, height);
        b.new_page_of(size);
        let base = height - h;
        let mut margin = Margin { x: w + 16.0, width: MARGIN - 28.0, y: height - 24.0, waiting: Default::default() };
        if i == 0 {
            let h1 = b.elem(StructRole::H1, parent);
            let title = format!("{}: {}", form.student, form.assignment);
            let mut lines: Vec<(String, F, usize, bool)> = b.wrap(&title, F::Bold, small, margin.width).into_iter().map(|l| (l, F::Bold, h1, false)).collect();
            let p = b.elem(StructRole::P, parent);
            let about = format!("{} and {} on the paper. The rubric and the note to the student follow it.", count(comments, "comment"), count(edits, "edit"));
            lines.extend(b.wrap(&about, F::Regular, small, margin.width).into_iter().map(|l| (l, F::Regular, p, false)));
            lines.last_mut().expect("a line").3 = true;
            margin.waiting.extend(lines);
            margin.draw(b);
        }
        let e = b.elem(StructRole::P, parent);
        let words = page.words.split_whitespace().collect::<Vec<_>>().join(" ");
        b.elems[e].actual = Some(if words.is_empty() { format!("Page {} of the paper, with no words that can be read aloud.", i + 1) } else { format!("Page {} of the paper: {words}", i + 1) });
        b.tag(e);
        b.page().ops.push(Op::Picture { index: i, y: base });
        b.end();
        let here: Vec<_> = marks.iter().filter(|x| x.2 == i).collect();
        let boxes = |p: Option<&Place>| -> Vec<(f32, f32, f32, f32)> { p.map(|p| p.boxes.iter().map(|r| (r[0] * w, base + h - (r[1] + r[3]) * h, r[2] * w, r[3] * h)).collect()).unwrap_or_default() };
        let (shade, deleted, inserted, text) = (rgb("#FFE58A"), rgb(DELETED), rgb(INSERTED), rgb(&t.colors.text));
        b.artifact(|b| {
            // A passage that runs over from the page before is marked here too.
            for p in places.iter().filter(|p| p.page == i) {
                let Some((m, n, _, _)) = marks.iter().find(|x| x.0.id == Some(p.mark_id)) else { continue };
                for (x, y, w, h) in boxes(Some(p)) {
                    if n.is_some() {
                        b.page().ops.push(Op::Shade { x, y, w: w.max(1.5), h, color: shade });
                    }
                    if m.replacement.is_some() && m.end > m.start {
                        b.page().ops.push(Op::Line { x1: x, y1: y + h * 0.42, x2: x + w, y2: y + h * 0.42, color: deleted });
                    }
                }
            }
        });
        for (m, n, _, p) in &here {
            let spots = boxes(*p);
            if let (Some(new), Some((x, y, w0, h0))) = (&m.replacement, spots.first().copied()) {
                let e = b.elem(StructRole::P, parent);
                b.elems[e].actual = Some(match (m.quote.is_empty(), new.is_empty()) {
                    (true, _) => format!("Edit: inserted \u{201c}{new}\u{201d}."),
                    (_, true) => format!("Edit: deleted \u{201c}{}\u{201d}.", m.quote),
                    _ => format!("Edit: changed \u{201c}{}\u{201d} to \u{201c}{new}\u{201d}.", m.quote),
                });
                // New words go above the line, as in marking by hand; a short stroke shows where they belong.
                let size = (h0 * 0.62).clamp(6.0, 9.0);
                b.tag(e);
                let sx = if m.start == m.end { x } else { x + w0 };
                b.page().ops.push(Op::Line { x1: sx, y1: y, x2: sx, y2: y + h0, color: if new.is_empty() { deleted } else { inserted } });
                if !new.is_empty() {
                    let width = b.font(F::Bold).width(new, size);
                    let x = x.min(w - width - 2.0).max(2.0);
                    b.text(x, y + h0 + 0.5, F::Bold, size, new, inserted);
                    b.page().ops.push(Op::Line { x1: x, y1: y + h0 - 0.8, x2: x + width, y2: y + h0 - 0.8, color: inserted });
                }
                b.end();
            }
            let Some(n) = n else { continue };
            if let Some((x, y, w0, h0)) = spots.last().copied() {
                b.artifact(|b| b.text((x + w0 - 4.0).min(w - 14.0), y + h0 - 0.5, F::Bold, 6.5, &format!("[{n}]"), text));
            }
            let e = b.elem(StructRole::P, parent);
            let head = if spots.is_empty() && !m.quote.is_empty() { format!("Comment {n}, on \u{201c}{}\u{201d}", m.quote.chars().take(60).collect::<String>()) } else { format!("Comment {n}") };
            let mut lines: Vec<(String, F, usize, bool)> = b.wrap(&head, F::Bold, small, margin.width).into_iter().map(|l| (l, F::Bold, e, false)).collect();
            lines.extend(b.wrap(&m.note, F::Rich, small, margin.width).into_iter().map(|l| (l, F::Rich, e, false)));
            lines.last_mut().expect("a heading").3 = true;
            if margin.waiting.is_empty() {
                if let Some((_, y, _, h0)) = spots.first() {
                    margin.y = margin.y.min(y + h0 + 2.0);
                }
            }
            margin.waiting.extend(lines);
            margin.draw(b);
        }
        // More comments than fit beside the page go on a page of their own, in columns.
        while !margin.waiting.is_empty() {
            b.new_page_of(size);
            let head = b.elem(StructRole::P, parent);
            let top = height - t.page.margin;
            b.tag(head);
            b.text(t.page.margin, top - small, F::Bold, small, &format!("Comments on page {}, continued", i + 1), text);
            b.end();
            let mut x = t.page.margin + 7.0;
            while x + margin.width <= size.0 - 12.0 && !margin.waiting.is_empty() {
                margin.x = x;
                margin.y = top - small * 3.0;
                margin.draw(b);
                x += margin.width + 22.0;
            }
        }
    }
}

fn layout_paper(b: &mut Builder, paper: &MarkedPaper, form: &Form, parent: usize) {
    let t = b.t;
    b.new_page();
    let (x0, size) = (t.page.margin, t.sizes.body + 0.5);
    let lead = size * 1.4;
    let gap = 26.0;
    let left = (b.body_width() - gap) * 0.66;
    // The title in a band, then what is on the paper.
    let th = Builder::leading(t.sizes.title) + 2.0 * t.sizes.padding;
    let top = b.y;
    b.band(x0, top, b.body_width(), th);
    let h1 = b.elem(StructRole::H1, parent);
    b.tag(h1);
    b.text(x0 + t.sizes.padding * 2.0, top - th + t.sizes.padding + t.sizes.title * 0.3, F::Bold, t.sizes.title, &format!("{}: {}", form.student, form.assignment), rgb(&t.colors.band_text));
    b.end();
    b.y = top - th - t.sizes.padding * 2.0;
    let marks = numbered(&paper.marks);
    let edits = marks.iter().filter(|(m, _)| m.replacement.is_some()).count();
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let about = format!(
        "{} and {} on the paper. Numbers in brackets lead to the comments beside the text.{} The rubric and the note to the student follow the paper.{}",
        count(marks.iter().filter(|(_, n)| n.is_some()).count(), "comment"),
        count(edits, "edit"),
        if edits > 0 { " Words taken out are struck through and words put in are underlined." } else { "" },
        if paper.about.is_empty() { String::new() } else { format!(" {}", paper.about) },
    );
    let p = b.elem(StructRole::P, parent);
    for line in b.wrap(&about, F::Regular, t.sizes.small, b.body_width()) {
        b.y -= Builder::leading(t.sizes.small);
        b.tag(p);
        b.text(x0, b.y + t.sizes.small * 0.25, F::Regular, t.sizes.small, &line, rgb(&t.colors.text));
        b.end();
    }
    b.y -= t.sizes.padding * 3.0;

    let mut margin = Margin { x: x0 + left + gap, width: b.body_width() - left - gap, y: b.y, waiting: Default::default() };
    for (i, para) in paper.paragraphs.iter().enumerate() {
        let own: Vec<(&Mark, Option<usize>)> = marks.iter().filter(|(m, _)| m.paragraph == i).copied().collect();
        if para.text.trim().is_empty() && own.is_empty() {
            continue;
        }
        let heading = para.heading_level.is_some();
        let font = if heading || para.bold == Some(true) { F::Bold } else { F::Regular };
        let hang = para.hanging_indent_twips.unwrap_or(0) > 0;
        let first = !hang && para.first_line_indent_twips.unwrap_or(0) > 0;
        let letters = drawn(&para.text, &own);
        let widths: Vec<f32> = {
            let fd = b.font(font);
            letters.iter().map(|d| fd.width(d.c.encode_utf8(&mut [0; 4]), size)).collect()
        };
        let e = b.elem(if heading { StructRole::H2 } else { StructRole::P }, parent);
        // Where each line starts and ends, broken at spaces, or inside a word longer than the line.
        let mut lines: Vec<(usize, usize, f32)> = Vec::new();
        let mut at = 0;
        while at < letters.len() {
            let indent = if (hang && !lines.is_empty()) || (first && lines.is_empty()) { 24.0 } else { 0.0 };
            let (mut end, mut w, mut space) = (at, 0.0, None);
            while end < letters.len() && (w + widths[end] <= left - indent || end == at) {
                w += widths[end];
                if letters[end].c == ' ' {
                    space = Some(end + 1);
                }
                end += 1;
            }
            if end < letters.len() && letters[end].c != ' ' {
                end = space.unwrap_or(end);
            }
            lines.push((at, end, indent));
            at = end;
            while at < letters.len() && letters[at].c == ' ' && letters[at].comment.is_none() && letters[at].ink == Ink::Plain {
                at += 1;
            }
        }
        for (from, to, indent) in lines {
            if b.y - lead < b.bottom() {
                margin.next_page(b);
            }
            let line_top = b.y;
            b.y -= lead;
            let y = b.y + size * 0.35;
            let total: f32 = widths[from..to].iter().sum();
            let mut x = x0 + indent + if para.alignment.as_deref() == Some("center") { ((left - indent - total) / 2.0).max(0.0) } else { 0.0 };
            // Runs drawn alike, with where each starts.
            let mut runs: Vec<(usize, usize, f32, f32)> = Vec::new();
            for k in from..to {
                match runs.last_mut() {
                    Some(r) if letters[r.0].ink == letters[k].ink && letters[r.0].shaded == letters[k].shaded => {
                        r.1 = k + 1;
                        r.3 += widths[k];
                    }
                    _ => runs.push((k, k + 1, x, widths[k])),
                }
                x += widths[k];
            }
            let shade = rgb(&t.colors.subtle_fill);
            b.artifact(|b| {
                for (k, _, x, w) in runs.iter().filter(|r| letters[r.0].shaded) {
                    let _ = k;
                    b.page().ops.push(Op::Fill { x: *x, y: y - size * 0.28, w: *w, h: size * 1.2, color: shade });
                }
            });
            b.tag(e);
            for (k, end, x, _) in &runs {
                let s: String = letters[*k..*end].iter().map(|d| d.c).collect();
                let ink = letters[*k].ink;
                let (said, color) = match ink {
                    Ink::Plain => (None, rgb(&t.colors.text)),
                    Ink::Deleted => (Some(format!("[deleted: {s}]")), rgb(DELETED)),
                    Ink::Inserted => (Some(format!("[inserted: {s}]")), rgb(INSERTED)),
                    Ink::Number => (Some(format!(" [comment {}] ", s.trim_matches(['[', ']']))), rgb(&t.colors.text)),
                };
                let spoken = said.is_some();
                if let Some(text) = said {
                    b.page().ops.push(Op::BeginSaid { text });
                }
                b.text(*x, y, font, size, &s, color);
                if spoken {
                    b.end();
                }
            }
            b.end();
            b.artifact(|b| {
                for (k, _, x, w) in &runs {
                    let (at, color) = match letters[*k].ink {
                        Ink::Deleted => (y + size * 0.28, rgb(DELETED)),
                        Ink::Inserted => (y - size * 0.15, rgb(INSERTED)),
                        _ => continue,
                    };
                    b.page().ops.push(Op::Line { x1: *x, y1: at, x2: x + w, y2: at, color });
                }
            });
            // The comments whose numbers stand on this line start beside it, or under the comment above.
            for n in letters[from..to].iter().filter_map(|d| d.comment) {
                let Some((m, _)) = own.iter().find(|(_, k)| *k == Some(n)) else { continue };
                let small = t.sizes.small + 0.5;
                let c = b.elem(StructRole::P, parent);
                let mut text: Vec<(String, F, usize, bool)> = vec![(format!("Comment {n}"), F::Bold, c, false)];
                text.extend(b.wrap(&m.note, F::Rich, small, margin.width).into_iter().map(|l| (l, F::Rich, c, false)));
                text.last_mut().expect("a heading").3 = true;
                if margin.waiting.is_empty() {
                    margin.y = margin.y.min(line_top);
                }
                margin.waiting.extend(text);
                margin.draw(b);
            }
        }
        b.y -= size * 0.7;
    }
    while !margin.waiting.is_empty() {
        margin.next_page(b);
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Writing the file

struct Embedded {
    type0: Ref,
    remap: subsetter::GlyphRemapper,
}

fn embed(pdf: &mut Pdf, next: &mut impl FnMut() -> Ref, font: &FontData, slant: f32) -> Result<Embedded> {
    let mut remap = subsetter::GlyphRemapper::new();
    remap.remap(0);
    for g in font.used.keys() {
        remap.remap(*g);
    }
    let data = subsetter::subset(&font.bytes, 0, &remap).map_err(|e| format!("The font could not be prepared: {e}"))?;
    let (type0, cid, desc, file, cmap) = (next(), next(), next(), next(), next());
    // A six-letter subset tag from the glyphs used, as the PDF format asks for.
    let mut h: u32 = 2166136261;
    for g in font.used.keys() {
        h = (h ^ *g as u32).wrapping_mul(16777619);
    }
    let tag: String = (0..6).map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char).collect();
    let base = format!("{tag}+{}", font.ps_name);
    let info = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
    pdf.type0_font(type0).base_font(Name(base.as_bytes())).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(cmap);
    let mut c = pdf.cid_font(cid);
    c.subtype(CidFontType::Type2).base_font(Name(base.as_bytes())).system_info(info).font_descriptor(desc).default_width(0.0);
    c.cid_to_gid_map_predefined(Name(b"Identity"));
    {
        let mut w = c.widths();
        let mut olds: Vec<(u16, u16)> = font.used.keys().map(|g| (remap.get(*g).unwrap_or(0), *g)).collect();
        olds.push((0, 0));
        olds.sort();
        olds.dedup();
        for (new, old) in olds {
            w.consecutive(new, [font.advance(old)]);
        }
    }
    c.finish();
    pdf.font_descriptor(desc)
        .name(Name(base.as_bytes()))
        .flags(if slant == 0.0 { FontFlags::NON_SYMBOLIC } else { FontFlags::NON_SYMBOLIC | FontFlags::ITALIC })
        .bbox(Rect::new(font.bbox[0], font.bbox[1], font.bbox[2], font.bbox[3]))
        .italic_angle(slant)
        .ascent(font.ascent)
        .descent(font.descent)
        .cap_height(font.cap)
        .stem_v(80.0)
        .font_file2(file);
    let compressed = deflate(&data);
    pdf.stream(file, &compressed).filter(Filter::FlateDecode).pair(Name(b"Length1"), data.len() as i32);
    let mut map = UnicodeCmap::new(Name(b"Custom"), info);
    for (old, ch) in &font.used {
        if let Some(new) = remap.get(*old) {
            map.pair(new, *ch);
        }
    }
    pdf.cmap(cmap, &map.finish());
    Ok(Embedded { type0, remap })
}

/// Zlib-wrapped deflate with stored (uncompressed) blocks: valid for every reader and needs no extra library. Font subsets are small.
fn deflate(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = if data.is_empty() { vec![&[][..]] } else { data.chunks(65535).collect() };
    for (i, ch) in chunks.iter().enumerate() {
        out.push(u8::from(i == chunks.len() - 1));
        let len = ch.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(ch);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

fn xmp(title: &str, lang: &str) -> Vec<u8> {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:pdf="http://ns.adobe.com/pdf/1.3/" xmlns:xmp="http://ns.adobe.com/xap/1.0/"><dc:title><rdf:Alt><rdf:li xml:lang="x-default">{t}</rdf:li></rdf:Alt></dc:title><dc:language><rdf:Bag><rdf:li>{l}</rdf:li></rdf:Bag></dc:language><dc:format>application/pdf</dc:format><pdf:Producer>OpenStage Grade</pdf:Producer><xmp:CreatorTool>OpenStage Grade</xmp:CreatorTool></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#,
        t = esc(title),
        l = esc(lang)
    )
    .into_bytes()
}

/// Lays out and writes one PDF holding the given forms, each starting on a new page.
pub fn render(template: &Template, forms: &[Form], title: &str) -> Result<Vec<u8>> {
    let (bytes, _) = write(template, title, 0, &[], |b| {
        for form in forms {
            let parent = if forms.len() > 1 { b.elem(StructRole::Sect, 0) } else { 0 };
            layout_form(b, form, parent);
        }
    })?;
    Ok(bytes)
}

/// One graded paper in one PDF: the paper's words with the comments beside them and the edits shown in place, then the grading form
/// and the note to the student.
pub fn render_graded(template: &Template, paper: &MarkedPaper, form: &Form, title: &str) -> Result<Vec<u8>> {
    let (bytes, _) = write(template, title, 0, &[], |b| {
        let sect = b.elem(StructRole::Sect, 0);
        layout_paper(b, paper, form, sect);
        let sect = b.elem(StructRole::Sect, 0);
        layout_form(b, form, sect);
    })?;
    Ok(bytes)
}

/// One graded paper in one PDF, on the student's own pages: each page exactly as it was handed in, with the comments beside it and the
/// edits marked on it, then the grading form and the note to the student.
pub fn render_on_pages(template: &Template, own: &[u8], marks: &[Mark], places: &[Place], form: &Form, title: &str) -> Result<Vec<u8>> {
    let bad = |e: lopdf::Error| format!("The paper's own pages could not be used: {e}");
    let mut src = lopdf::Document::load_mem(own).map_err(bad)?;
    if src.is_encrypted() {
        src.decrypt("").map_err(bad)?;
    }
    let words = pdf_extract::extract_text_from_mem_by_pages(own).unwrap_or_default();
    let mut pages = Vec::new();
    for (i, id) in src.get_pages().into_values().enumerate() {
        pages.push(OwnPage::read(&src, id, words.get(i).cloned().unwrap_or_default())?);
    }
    if pages.is_empty() {
        return Err("The paper has no pages.".into());
    }
    let (bytes, held) = write(template, title, pages.len(), &[], |b| {
        let sect = b.elem(StructRole::Sect, 0);
        layout_pages(b, &pages, marks, places, form, sect);
        let sect = b.elem(StructRole::Sect, 0);
        layout_form(b, form, sect);
    })?;
    let mut out = lopdf::Document::load_mem(&bytes).map_err(bad)?;
    // The paper's objects are numbered after the form's, so the two sets do not meet.
    let shift = out.max_id + 1;
    for ((n, gen), obj) in std::mem::take(&mut src.objects) {
        out.objects.insert((n + shift, gen), moved(&obj, shift));
    }
    out.max_id = out.objects.keys().map(|k| k.0).max().unwrap_or(shift);
    for (page, n) in pages.into_iter().zip(held) {
        let name = |v: &[u8]| lopdf::Object::Name(v.to_vec());
        let numbers = |v: &[f32]| lopdf::Object::Array(v.iter().map(|x| lopdf::Object::Real(*x)).collect());
        let mut d = lopdf::Dictionary::new();
        d.set("Type", name(b"XObject"));
        d.set("Subtype", name(b"Form"));
        d.set("BBox", numbers(&page.bbox));
        d.set("Matrix", numbers(&page.matrix));
        d.set("Resources", moved(&page.resources, shift));
        // Keeps a page's own see-through colours apart from what is drawn over it.
        let mut g = lopdf::Dictionary::new();
        g.set("S", name(b"Transparency"));
        d.set("Group", lopdf::Object::Dictionary(g));
        let mut s = lopdf::Stream::new(d, page.content);
        let _ = s.compress();
        out.objects.insert((n, 0), lopdf::Object::Stream(s));
    }
    out.prune_objects();
    let mut done = Vec::new();
    out.save_to(&mut done).map_err(|e| format!("The PDF could not be written: {e}"))?;
    Ok(done)
}

/// One page of a copy without names, as the window made it: a picture of the page with the names painted out, and its words without them.
#[derive(Debug, Clone, Deserialize)]
pub struct CleanPage {
    /// The page's size in points, and the picture's in pixels.
    pub width: f32,
    pub height: f32,
    pub across: u32,
    pub down: u32,
    /// The page has a picture in it, which no one has described.
    pub picture: bool,
    /// A JPEG, in base64.
    pub jpeg: String,
    pub lines: Vec<CleanLine>,
}

/// One line of words and its place, as shares of the page from its top left corner. `paragraph` is -1 when it is in none.
#[derive(Debug, Clone, Deserialize)]
pub struct CleanLine {
    pub text: String,
    pub paragraph: i64,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

struct Photo {
    across: u32,
    down: u32,
    jpeg: Vec<u8>,
}

/// A copy of a paper without names, from its cleaned pages. Nothing of the student's own file goes into it.
pub fn render_clean(template: &Template, pages: &[CleanPage], title: &str) -> Result<Vec<u8>> {
    use base64::Engine;
    let mut photos = Vec::new();
    for p in pages {
        let jpeg = base64::engine::general_purpose::STANDARD.decode(&p.jpeg).map_err(|_| "A page's picture could not be read.".to_string())?;
        if !jpeg.starts_with(&[0xFF, 0xD8]) || p.across == 0 || p.down == 0 || !(p.width > 0.0 && p.height > 0.0) {
            return Err("A page's picture could not be read.".into());
        }
        photos.push(Photo { across: p.across, down: p.down, jpeg });
    }
    if photos.is_empty() {
        return Err("The paper has no pages.".into());
    }
    let (bytes, _) = write(template, title, 0, &photos, |b| {
        let sect = b.elem(StructRole::Sect, 0);
        for (i, page) in pages.iter().enumerate() {
            let (w, h) = (page.width, page.height);
            b.new_page_of((w, h));
            if page.picture || page.lines.is_empty() {
                let e = b.elem(StructRole::P, sect);
                b.elems[e].actual = Some(format!("Page {} {}", i + 1, if page.lines.is_empty() { "has no words that can be read aloud." } else { "has a picture that is not described." }));
                b.tag(e);
                b.page().ops.push(Op::Photo { index: i });
                b.end();
            } else {
                b.artifact(|b| b.page().ops.push(Op::Photo { index: i }));
            }
            for lines in page.lines.chunk_by(|a, b| a.paragraph == b.paragraph) {
                let e = b.elem(StructRole::P, sect);
                // Said from here, so a letter the font does not have is still said right.
                b.elems[e].actual = Some(lines.iter().map(|l| l.text.as_str()).collect::<String>().trim().to_string());
                b.tag(e);
                for l in lines {
                    let glyphs = b.regular.glyphs(&l.text);
                    b.page().ops.push(Op::Unseen { x: l.x * w, y: h - (l.y + l.h * 0.8) * h, w: l.w * w, size: (l.h * h * 0.85).clamp(1.0, 200.0), glyphs });
                }
                b.end();
            }
        }
    })?;
    Ok(bytes)
}

/// A copy of a paper without names when it has no pages to show: its words, already without the names, one paragraph after another.
pub fn render_words(template: &Template, paragraphs: &[String], title: &str) -> Result<Vec<u8>> {
    const SIZE: f32 = 11.0;
    let (bytes, _) = write(template, title, 0, &[], |b| {
        let sect = b.elem(StructRole::Sect, 0);
        let color = rgb(&b.t.colors.text);
        let step = Builder::leading(SIZE);
        b.new_page();
        for text in paragraphs.iter().filter(|p| !p.trim().is_empty()) {
            let e = b.elem(StructRole::P, sect);
            let width = b.body_width();
            let mut open = false;
            for line in b.wrap(text, F::Regular, SIZE, width) {
                if b.y - step < b.bottom() {
                    if open {
                        b.end();
                        open = false;
                    }
                    b.new_page();
                }
                if !open {
                    b.tag(e);
                    open = true;
                }
                b.y -= step;
                let (x, y) = (b.t.page.margin, b.y);
                b.text(x, y, F::Regular, SIZE, &format!("{line} "), color);
            }
            if open {
                b.end();
            }
            b.y -= step * 0.5;
        }
    })?;
    Ok(bytes)
}

/// The same object with every reference in it moved on by `shift`.
fn moved(o: &lopdf::Object, shift: u32) -> lopdf::Object {
    use lopdf::Object;
    let dict = |d: &lopdf::Dictionary| {
        let mut n = lopdf::Dictionary::new();
        for (k, v) in d.iter() {
            n.set(k.clone(), moved(v, shift));
        }
        n
    };
    match o {
        Object::Reference((n, g)) => Object::Reference((n + shift, *g)),
        Object::Array(a) => Object::Array(a.iter().map(|x| moved(x, shift)).collect()),
        Object::Dictionary(d) => Object::Dictionary(dict(d)),
        Object::Stream(s) => {
            let mut s = s.clone();
            s.dict = dict(&s.dict);
            Object::Stream(s)
        }
        x => x.clone(),
    }
}

/// Where one mark stands: boxes on a page, as shares of the page's width and height from its top left corner.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub mark_id: i64,
    pub page: usize,
    pub boxes: Vec<[f32; 4]>,
}

/// One of the student's pages: its size as seen, and what is needed to draw it.
struct OwnPage {
    size: (f32, f32),
    bbox: [f32; 4],
    matrix: [f32; 6],
    resources: lopdf::Object,
    content: Vec<u8>,
    words: String,
}

impl OwnPage {
    fn read(doc: &lopdf::Document, id: lopdf::ObjectId, words: String) -> Result<OwnPage> {
        // A page takes what it does not say itself from the groups it is in.
        let find = |key: &[u8]| -> Option<lopdf::Object> {
            let mut at = id;
            for _ in 0..40 {
                let d = doc.get_dictionary(at).ok()?;
                if let Ok(v) = d.get(key) {
                    return doc.dereference(v).ok().map(|(_, o)| o.clone());
                }
                at = d.get(b"Parent").ok()?.as_reference().ok()?;
            }
            None
        };
        let rect = |key: &[u8]| -> Option<[f32; 4]> {
            let a = find(key)?;
            let v: Vec<f32> = a.as_array().ok()?.iter().filter_map(|x| doc.dereference(x).ok().and_then(|(_, o)| o.as_float().ok())).collect();
            (v.len() == 4).then(|| [v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
        };
        let media = rect(b"MediaBox").unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let b = match rect(b"CropBox") {
            Some(c) => [c[0].max(media[0]), c[1].max(media[1]), c[2].min(media[2]), c[3].min(media[3])],
            None => media,
        };
        let b = if b[2] - b[0] > 1.0 && b[3] - b[1] > 1.0 { b } else { media };
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let turn = find(b"Rotate").and_then(|o| o.as_i64().ok()).unwrap_or(0).rem_euclid(360);
        let (size, matrix) = match turn {
            90 => ((h, w), [0.0, -1.0, 1.0, 0.0, -b[1], b[2]]),
            180 => ((w, h), [-1.0, 0.0, 0.0, -1.0, b[2], b[3]]),
            270 => ((h, w), [0.0, 1.0, -1.0, 0.0, b[3], -b[0]]),
            _ => ((w, h), [1.0, 0.0, 0.0, 1.0, -b[0], -b[1]]),
        };
        let content = doc.get_page_content(id).map_err(|e| format!("A page of the paper could not be read: {e}"))?;
        let resources = find(b"Resources").unwrap_or_else(|| lopdf::Object::Dictionary(Default::default()));
        Ok(OwnPage { size, bbox: b, matrix, resources, content, words })
    }
}

/// Writes the file, with room held for `own_pages` of the student's pages. Returns the numbers of the objects that hold them.
fn write(template: &Template, title: &str, own_pages: usize, photos: &[Photo], layout: impl FnOnce(&mut Builder)) -> Result<(Vec<u8>, Vec<u32>)> {
    let regular = find_font(&template.fonts.regular).ok_or("No usable font was found on this computer for the PDF form. The template lists the fonts it looks for.")?;
    let bold = find_font(&template.fonts.bold).unwrap_or_else(|| regular.clone());
    let italic = find_font(&template.fonts.italic).unwrap_or_else(|| regular.clone());
    let bold_italic = find_font(&template.fonts.bold_italic).unwrap_or_else(|| bold.clone());
    let mut b = Builder { t: template, regular: FontData::load(regular)?, bold: FontData::load(bold)?, italic: FontData::load(italic)?, bold_italic: FontData::load(bold_italic)?, pages: Vec::new(), elems: Vec::new(), y: 0.0 };
    b.elems.push(Elem { role: StructRole::Document, parent: None, kids: Vec::new(), header_scope: false, actual: None });
    layout(&mut b);

    let mut pdf = Pdf::new();
    let mut counter = 0;
    let mut next = || {
        counter += 1;
        Ref::new(counter)
    };
    let catalog = next();
    let page_tree = next();
    let struct_root = next();
    let meta = next();
    let info = next();
    let page_refs: Vec<Ref> = b.pages.iter().map(|_| next()).collect();
    let content_refs: Vec<Ref> = b.pages.iter().map(|_| next()).collect();
    let elem_refs: Vec<Ref> = b.elems.iter().map(|_| next()).collect();
    let parent_arrays: Vec<Ref> = b.pages.iter().map(|_| next()).collect();
    let reg = embed(&mut pdf, &mut next, &b.regular, 0.0)?;
    let bld = embed(&mut pdf, &mut next, &b.bold, 0.0)?;
    // Only a file with italic words in it carries the italic fonts.
    let ital = if b.italic.used.is_empty() { None } else { Some(embed(&mut pdf, &mut next, &b.italic, -12.0)?) };
    let bld_ital = if b.bold_italic.used.is_empty() { None } else { Some(embed(&mut pdf, &mut next, &b.bold_italic, -12.0)?) };

    let over = next();
    pdf.ext_graphics(over).blend_mode(BlendMode::Multiply);
    // Places held for the student's own pages, filled in once the file is written.
    let pictures: Vec<Ref> = (0..own_pages).map(|_| next()).collect();
    for r in &pictures {
        pdf.form_xobject(*r, b"").bbox(Rect::new(0.0, 0.0, 1.0, 1.0));
    }

    let photo_refs: Vec<Ref> = photos.iter().map(|_| next()).collect();
    for (r, p) in photo_refs.iter().zip(photos) {
        let mut x = pdf.image_xobject(*r, &p.jpeg);
        x.filter(Filter::DctDecode);
        x.width(p.across as i32).height(p.down as i32).bits_per_component(8);
        x.color_space().device_rgb();
    }

    let mut cat = pdf.catalog(catalog);
    cat.pages(page_tree).lang(TextStr(&template.lang)).metadata(meta);
    cat.pair(Name(b"StructTreeRoot"), struct_root);
    cat.mark_info().marked(true);
    cat.viewer_preferences().display_doc_title(true);
    cat.finish();
    pdf.document_info(info).title(TextStr(title)).producer(TextStr("OpenStage Grade")).creator(TextStr("OpenStage Grade"));
    pdf.metadata(meta, &xmp(title, &template.lang));
    pdf.pages(page_tree).kids(page_refs.iter().copied()).count(page_refs.len() as i32);

    for (i, page) in b.pages.iter().enumerate() {
        let mut c = Content::new();
        for op in &page.ops {
            match op {
                Op::Fill { x, y, w, h, color } => {
                    c.set_fill_rgb(color.0, color.1, color.2).rect(*x, *y, *w, *h).fill_nonzero();
                }
                Op::Line { x1, y1, x2, y2, color } => {
                    c.set_stroke_rgb(color.0, color.1, color.2).set_line_width(0.5).move_to(*x1, *y1).line_to(*x2, *y2).stroke();
                }
                Op::Text { x, y, font, size, glyphs, color } => {
                    let (name, map) = match font {
                        F::Regular | F::Rich => (Name(b"F1"), &reg.remap),
                        F::Bold => (Name(b"F2"), &bld.remap),
                        F::Italic => (Name(b"F3"), &ital.as_ref().expect("embedded when used").remap),
                        F::BoldItalic => (Name(b"F4"), &bld_ital.as_ref().expect("embedded when used").remap),
                    };
                    let bytes: Vec<u8> = glyphs.iter().flat_map(|g| map.get(*g).unwrap_or(0).to_be_bytes()).collect();
                    c.set_fill_rgb(color.0, color.1, color.2);
                    c.begin_text().set_font(name, *size).next_line(*x, *y).show(Str(&bytes)).end_text();
                }
                Op::BeginTag { mcid } => {
                    let role = b.elems[page.mc_parent[*mcid as usize]].role;
                    let tag = role_name(role);
                    c.begin_marked_content_with_properties(Name(tag.as_bytes())).properties().identify(*mcid);
                }
                Op::BeginArtifact => {
                    c.begin_marked_content_with_properties(Name(b"Artifact")).properties().artifact().kind(ArtifactType::Layout);
                }
                Op::Shade { x, y, w, h, color } => {
                    c.save_state().set_parameters(Name(b"Over")).set_fill_rgb(color.0, color.1, color.2).rect(*x, *y, *w, *h).fill_nonzero().restore_state();
                }
                Op::Picture { index, y } => {
                    c.save_state().transform([1.0, 0.0, 0.0, 1.0, 0.0, *y]).x_object(Name(format!("Page{index}").as_bytes())).restore_state();
                }
                Op::Photo { index } => {
                    c.save_state().transform([page.size.0, 0.0, 0.0, page.size.1, 0.0, 0.0]).x_object(Name(format!("Photo{index}").as_bytes())).restore_state();
                }
                Op::Unseen { x, y, w, size, glyphs } => {
                    let natural: f32 = glyphs.iter().map(|g| b.regular.advance(*g)).sum::<f32>() * size / 1000.0;
                    let bytes: Vec<u8> = glyphs.iter().flat_map(|g| reg.remap.get(*g).unwrap_or(0).to_be_bytes()).collect();
                    let stretch = if natural > 0.0 && *w > 0.0 { (w / natural * 100.0).clamp(1.0, 1000.0) } else { 100.0 };
                    c.save_state().begin_text().set_font(Name(b"F1"), *size).set_text_rendering_mode(pdf_writer::types::TextRenderingMode::Invisible).set_horizontal_scaling(stretch);
                    c.next_line(*x, *y).show(Str(&bytes)).end_text().restore_state();
                }
                Op::BeginSaid { text } => {
                    c.begin_marked_content_with_properties(Name(b"Span")).properties().actual_text(TextStr(text));
                }
                Op::End => {
                    c.end_marked_content();
                }
            }
        }
        let bytes = c.finish();
        pdf.stream(content_refs[i], &bytes);
        let mut p = pdf.page(page_refs[i]);
        p.parent(page_tree)
            .media_box(Rect::new(0.0, 0.0, page.size.0, page.size.1))
            .contents(content_refs[i])
            .struct_parents(i as i32);
        p.pair(Name(b"Tabs"), Name(b"S"));
        let mut res = p.resources();
        let mut fonts = res.fonts();
        fonts.pair(Name(b"F1"), reg.type0);
        fonts.pair(Name(b"F2"), bld.type0);
        for (name, f) in [(b"F3", &ital), (b"F4", &bld_ital)] {
            if let Some(f) = f {
                fonts.pair(Name(name), f.type0);
            }
        }
        fonts.finish();
        res.ext_g_states().pair(Name(b"Over"), over);
        let own: Vec<usize> = page.ops.iter().filter_map(|o| if let Op::Picture { index, .. } = o { Some(*index) } else { None }).collect();
        let photo = page.ops.iter().find_map(|o| if let Op::Photo { index } = o { Some(*index) } else { None });
        if let Some(i) = photo {
            res.x_objects().pair(Name(format!("Photo{i}").as_bytes()), photo_refs[i]);
        }
        if !own.is_empty() {
            let mut x = res.x_objects();
            for i in own {
                x.pair(Name(format!("Page{i}").as_bytes()), pictures[i]);
            }
            x.finish();
        }
        res.finish();
        p.finish();
        pdf.indirect(parent_arrays[i]).array().items(page.mc_parent.iter().map(|e| elem_refs[*e]));
    }

    let mut root = pdf.indirect(struct_root).start::<pdf_writer::writers::StructTreeRoot>();
    root.children().item(elem_refs[0]);
    {
        let mut tree = root.parent_tree();
        let mut nums = tree.nums();
        for (i, r) in parent_arrays.iter().enumerate() {
            nums.insert(i as i32, *r);
        }
    }
    root.parent_tree_next_key(b.pages.len() as i32);
    root.finish();

    for (i, e) in b.elems.iter().enumerate() {
        let mut s = pdf.struct_element(elem_refs[i]);
        s.kind(e.role);
        s.parent(e.parent.map(|p| elem_refs[p]).unwrap_or(struct_root));
        if let Some(text) = &e.actual {
            s.actual_text(TextStr(text));
        }
        if e.header_scope {
            s.insert(Name(b"A")).dict().pair(Name(b"O"), Name(b"Table")).pair(Name(b"Scope"), Name(b"Column"));
        }
        let mut kids = s.children();
        for k in &e.kids {
            match k {
                Kid::Elem(j) => {
                    kids.struct_element(elem_refs[*j]);
                }
                Kid::Mc { page, mcid } => {
                    kids.marked_content_ref().marked_content_id(*mcid).page(page_refs[*page]);
                }
            }
        }
        kids.finish();
        s.finish();
    }
    Ok((pdf.finish(), pictures.iter().map(|r| r.get() as u32).collect()))
}

fn role_name(r: StructRole) -> &'static str {
    match r {
        StructRole::H1 => "H1",
        StructRole::H2 => "H2",
        StructRole::TH => "TH",
        StructRole::TD => "TD",
        _ => "P",
    }
}

/// Today's date as YYYY-MM-DD on this computer's own clock and time zone, so a form made in the evening carries that evening's date.
/// SQLite reads the local time from the system, as the Quick grade folder name does; UTC is the fallback if that ever fails.
pub fn today() -> String {
    rusqlite::Connection::open_in_memory()
        .and_then(|c| c.query_row("SELECT date('now', 'localtime')", [], |r| r.get::<_, String>(0)))
        .unwrap_or_else(|_| utc_today())
}

/// Today's date in UTC, from the system clock.
fn utc_today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn sample_form(student: &str) -> Form {
        let row = |sub: bool, label: &str, max: &str, score: &str, level: &str, comment: &str| FormRow {
            sub,
            label: label.into(),
            description: if sub { String::new() } else { "How well the work does this.".into() },
            max: max.into(),
            score: score.into(),
            level: level.into(),
            comment: comment.into(),
        };
        Form {
            assignment: "Informative Speech Outline".into(),
            course: "COMM 101".into(),
            student: student.into(),
            date: "2026-12-07".into(),
            rows: vec![
                row(false, "1. Introduction", "", "", "", ""),
                row(true, "A. Attention getter", "5", "4", "Proficient", "Your opening question \u{201c}works\u{201d} well; tie it to the topic sooner."),
                row(true, "B. Thesis", "5", "5", "Exemplary", ""),
                row(false, "2. Body", "20", "16.5", "Good", &"Each main point needs one more source. ".repeat(12)),
            ],
            total: "25.5".into(),
            possible: "30".into(),
            additional: "Strong work overall.\n\nSee me in office hours about citations.".into(),
        }
    }

    #[test]
    fn deflate_is_valid_zlib_shape() {
        let d = deflate(b"abc");
        assert_eq!(&d[..2], &[0x78, 0x01]);
        assert_eq!(d.len(), 2 + 5 + 3 + 4);
    }

    #[test]
    fn template_parses_and_widths_sum_to_one() {
        let t = Template::load(None).unwrap();
        let sum: f32 = t.columns.iter().map(|c| c.width).sum();
        assert!((sum - 1.0).abs() < 0.001);
        assert!(t.page.width > t.page.height, "landscape");
    }

    #[test]
    fn date_format() {
        for d in [today(), utc_today()] {
            assert_eq!(d.len(), 10);
            assert!(d.starts_with("20"));
        }
    }

    #[test]
    fn a_graded_paper_shows_its_comments_and_edits() {
        let t = Template::load(None).unwrap();
        if find_font(&t.fonts.regular).is_none() {
            eprintln!("no system font; skipping");
            return;
        }
        let long = "Sleep shapes how well students remember what they read the night before an exam. ".repeat(9);
        let para = |text: &str| Para { text: text.into(), ..Default::default() };
        let mut paragraphs = vec![Para { heading_level: Some(1), ..para("Sleep and Learning") }, para("Adams (2021) studyed students.")];
        paragraphs.extend((0..12).map(|_| para(&long)));
        let mark = |id: i64, paragraph: usize, start: usize, end: usize, note: &str, replacement: Option<&str>| Mark {
            id: Some(id), work_file_id: 1, paragraph, start, end,
            quote: paragraphs[paragraph].text.chars().skip(start).take(end - start).collect(),
            note: note.into(), replacement: replacement.map(Into::into), comment_id: None,
        };
        let mut marks = vec![mark(1, 1, 0, 12, "Say who Adams is.", None), mark(2, 1, 13, 20, "", Some("studied"))];
        // More comments than fit beside their paragraph run on down the margin and over the page.
        marks.extend((0..14).map(|k| mark(10 + k, 13, 6 * k as usize, 6 * k as usize + 5, &format!("Margin note {k} says something long enough to take up two or three lines beside the paper."), None)));
        let paper = MarkedPaper { paragraphs, marks, about: "Layout is not shown.".into() };
        let bytes = render_graded(&t, &paper, &sample_form("Ada Quill"), "Graded").unwrap();
        let s = String::from_utf8_lossy(&bytes);
        for needle in ["/StructTreeRoot", "/ActualText", "/S /Table", "/Marked true"] {
            assert!(s.contains(needle), "missing {needle}");
        }
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
        for needle in ["15 comments and 1 edit on the paper", "Comment 1", "Say who Adams is.", "studied", "Comment 15", "Margin note 13", "TOTAL", "Strong work overall."] {
            assert!(text.contains(needle), "missing {needle}");
        }
        if let Ok(dir) = std::env::var("GRADE_PDF_OUT") {
            std::fs::write(Path::new(&dir).join("sample-graded.pdf"), &bytes).unwrap();
        }
    }

    #[test]
    fn a_graded_paper_keeps_the_students_own_pages() {
        let t = Template::load(None).unwrap();
        if find_font(&t.fonts.regular).is_none() {
            eprintln!("no system font; skipping");
            return;
        }
        // Any PDF stands in for the paper: here, a form.
        let own = render(&t, &[sample_form("Bo Reyes")], "Paper").unwrap();
        let count = lopdf::Document::load_mem(&own).unwrap().get_pages().len();
        let mark = |id: i64, start: usize, note: &str, quote: &str, replacement: Option<&str>| Mark {
            id: Some(id), work_file_id: 1, paragraph: 0, start, end: start + quote.len(), quote: quote.into(), note: note.into(), replacement: replacement.map(Into::into), comment_id: None,
        };
        let mut marks = vec![mark(1, 0, "Name the source.", "Attention", None), mark(2, 20, "", "works", Some("succeeds")), mark(3, 30, "Nowhere on the page.", "lost", None)];
        marks.extend((0..30).map(|k| mark(10 + k, 40 + k as usize, &format!("Further note {k} with enough words in it to take up two lines."), "x", None)));
        let place = |id: i64, y: f32| Place { mark_id: id, page: 0, boxes: vec![[0.1, y, 0.12, 0.02]] };
        let mut places = vec![place(1, 0.3), place(2, 0.4)];
        places.extend((0..30).map(|k| place(10 + k, 0.5)));
        let bytes = render_on_pages(&t, &own, &marks, &places, &sample_form("Ada Quill"), "Graded").unwrap();
        let doc = lopdf::Document::load_mem(&bytes).unwrap();
        if let Ok(dir) = std::env::var("GRADE_PDF_OUT") {
            std::fs::write(Path::new(&dir).join("sample-on-pages.pdf"), &bytes).unwrap();
        }
        // The paper's pages, at least one page of further comments, and the form's.
        assert!(doc.get_pages().len() > count * 2, "{}", doc.get_pages().len());
        let drawn = doc.objects.values().filter(|o| o.as_stream().is_ok_and(|s| s.dict.get(b"Subtype").and_then(|n| n.as_name()).is_ok_and(|n| n == b"Form"))).count();
        assert_eq!(drawn, count);
        let first = lopdf::Document::load_mem(&own).unwrap();
        let page = first.get_page_content(first.get_pages()[&1]).unwrap();
        assert!(doc.objects.values().any(|o| o.as_stream().is_ok_and(|s| s.decompressed_content().is_ok_and(|c| c.trim_ascii() == page.trim_ascii()))), "the page's own drawing is kept as it was");
        assert!(doc.catalog().unwrap().has(b"StructTreeRoot"));
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
        for needle in ["Ada Quill", "32 comments and 1 edit", "Name the source.", "succeeds", "Comment 2, on \u{201c}lost\u{201d}", "Further note 29", "Comments on page 1, continued"] {
            assert!(text.contains(needle), "missing {needle}");
        }
    }

    #[test]
    fn a_copy_without_names_holds_the_picture_and_the_cleaned_words() {
        use base64::Engine;
        let t = Template::load(None).unwrap();
        if find_font(&t.fonts.regular).is_none() {
            eprintln!("no system font; skipping");
            return;
        }
        // The picture's bytes are passed through as they are, so any that open like a JPEG will do here.
        let jpeg = base64::engine::general_purpose::STANDARD.encode([0xFF, 0xD8, 0xFF, 0xD9]);
        let line = |text: &str, paragraph: i64, y: f32| CleanLine { text: text.into(), paragraph, x: 0.1, y, w: 0.5, h: 0.02 };
        let page = CleanPage { width: 612.0, height: 792.0, across: 1700, down: 2200, picture: false, jpeg, lines: vec![line("[name removed] ", 0, 0.2), line("Sleep helps ", 1, 0.3), line("students learn.", 1, 0.32)] };
        let bytes = render_clean(&t, &[page.clone(), CleanPage { picture: true, ..page.clone() }], "S-1234: Paper").unwrap();
        let s = String::from_utf8_lossy(&bytes);
        for needle in ["/StructTreeRoot", "/Marked true", "/DCTDecode", "/Photo1", "3 Tr", "(Page 2 has a picture that is not described.)"] {
            assert!(s.contains(needle), "missing {needle}");
        }
        let doc = lopdf::Document::load_mem(&bytes).unwrap();
        assert_eq!(doc.get_pages().len(), 2);
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(text.contains("[name removed]") && text.contains("Sleep helps students learn."), "{text}");
        assert!(render_clean(&t, &[CleanPage { jpeg: "bm90IGEgcGljdHVyZQ==".into(), ..page }], "x").is_err());

        let many: Vec<String> = (0..80).map(|i| format!("Paragraph {i} by [name removed].")).collect();
        let bytes = render_words(&t, &many, "S-1234: Paper").unwrap();
        assert!(lopdf::Document::load_mem(&bytes).unwrap().get_pages().len() > 1);
        assert!(pdf_extract::extract_text_from_mem(&bytes).unwrap().contains("Paragraph 79"));
    }

    #[test]
    fn bold_and_italic_words_in_comments_are_set_in_those_fonts() {
        let t = Template::load(None).unwrap();
        if [&t.fonts.regular, &t.fonts.bold, &t.fonts.italic, &t.fonts.bold_italic].iter().any(|f| find_font(f).is_none()) {
            eprintln!("no system font; skipping");
            return;
        }
        let mut form = sample_form("Ada Quill");
        let sheets = |f: &Form| {
            let bytes = render(&t, std::slice::from_ref(f), "Form").unwrap();
            (pdf_extract::extract_text_from_mem(&bytes).unwrap().split_whitespace().collect::<Vec<_>>().join(" "), String::from_utf8_lossy(&bytes).matches("/Type /Font /Subtype /Type0").count().max(String::from_utf8_lossy(&bytes).matches("/Subtype /Type0").count()))
        };
        let (_, plain) = sheets(&form);
        form.rows[3].comment = "Italicize the journal, <i>Communication Education and the Teaching of Public Speaking in Every Classroom</i>, <b>not the <i>article</i></b>. ".repeat(4);
        form.additional = "First <i>one\n\nand two</i> &c. 3 < 4".into();
        let (words, rich) = sheets(&form);
        assert_eq!((plain, rich), (2, 4), "the italic fonts come along only when they are used");
        assert!(!words.contains("<i>") && !words.contains("</b>"), "{words}");
        assert!(words.contains("First one and two &c. 3 < 4"), "{words}");
        assert_eq!(words.matches("Classroom, not the article.").count(), 4, "{words}");
        if let Ok(dir) = std::env::var("GRADE_PDF_OUT") {
            std::fs::write(Path::new(&dir).join("rich-form.pdf"), render(&t, &[form], "Form").unwrap()).unwrap();
        }
    }

    #[test]
    fn renders_tagged_pdf() {
        let t = Template::load(None).unwrap();
        if find_font(&t.fonts.regular).is_none() {
            eprintln!("no system font; skipping");
            return;
        }
        let bytes = render(&t, &[sample_form("Ada Quill"), sample_form("Bo Reyes")], "Grading forms").unwrap();
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.starts_with("%PDF-"));
        for needle in ["/StructTreeRoot", "/MarkInfo", "/Marked true", "/Lang (en-US)", "/DisplayDocTitle true", "/S /Table", "/S /TH", "/S /TD", "/S /H1", "/ToUnicode", "/FontFile2", "/Artifact", "/MCID", "/Scope /Column"] {
            assert!(s.contains(needle), "missing {needle}");
        }
        if let Ok(dir) = std::env::var("GRADE_PDF_OUT") {
            std::fs::write(Path::new(&dir).join("sample-form.pdf"), &bytes).unwrap();
        }
    }
}
