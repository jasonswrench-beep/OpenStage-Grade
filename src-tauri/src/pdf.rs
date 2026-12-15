// SPDX-License-Identifier: Apache-2.0
//! The PDF grading form: one per student, or all students in one file. The layout comes from templates/grading-form.json, so it can change
//! without code changes. Every form is a tagged PDF: a structure tree (Document, headings, paragraphs, a table with header cells), the
//! language, the title shown in the window, real text with a Unicode map, an embedded font subset, and decoration (bands, rules, repeated
//! header rows) marked as artifacts so screen readers skip it.

use crate::project::{err, Mark, Result};
use crate::work::Para;
use pdf_writer::types::{ArtifactType, CidFontType, FontFlags, StructRole, SystemInfo, UnicodeCmap};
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
}

enum Op {
    Fill { x: f32, y: f32, w: f32, h: f32, color: (f32, f32, f32) },
    Line { x1: f32, y1: f32, x2: f32, y2: f32, color: (f32, f32, f32) },
    Text { x: f32, y: f32, font: F, size: f32, glyphs: Vec<u16>, color: (f32, f32, f32) },
    BeginTag { mcid: i32 },
    BeginArtifact,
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
}

struct Page {
    ops: Vec<Op>,
    /// For each marked-content id on the page, the structure element it belongs to.
    mc_parent: Vec<usize>,
}

struct Builder<'t> {
    t: &'t Template,
    regular: FontData,
    bold: FontData,
    pages: Vec<Page>,
    elems: Vec<Elem>,
    y: f32,
}

impl<'t> Builder<'t> {
    fn font(&mut self, f: F) -> &mut FontData {
        match f {
            F::Regular => &mut self.regular,
            F::Bold => &mut self.bold,
        }
    }

    fn new_page(&mut self) {
        self.pages.push(Page { ops: Vec::new(), mc_parent: Vec::new() });
        self.y = self.t.page.height - self.t.page.margin;
    }

    fn page(&mut self) -> &mut Page {
        self.pages.last_mut().expect("a page")
    }

    fn elem(&mut self, role: StructRole, parent: usize) -> usize {
        self.elems.push(Elem { role, parent: Some(parent), kids: Vec::new(), header_scope: false });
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

    fn text(&mut self, x: f32, y: f32, font: F, size: f32, s: &str, color: (f32, f32, f32)) {
        let glyphs = self.font(font).glyphs(s);
        self.page().ops.push(Op::Text { x, y, font, size, glyphs, color });
    }

    /// Breaks text into lines that fit `width`, keeping the instructor's own line breaks. Words longer than a line are split.
    fn wrap(&self, text: &str, font: F, size: f32, width: f32) -> Vec<String> {
        let fd = match font {
            F::Regular => &self.regular,
            F::Bold => &self.bold,
        };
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
            "comments" => lines.extend(b.wrap(&row.comment, F::Regular, t.sizes.body, w).into_iter().map(|l| (l, F::Regular, t.sizes.body))),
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
                let lw = b.font(*font).width(line, *size);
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
    for para in form.additional.replace("\r\n", "\n").split("\n\n") {
        if para.trim().is_empty() {
            continue;
        }
        let p = b.elem(StructRole::P, parent);
        let lines = b.wrap(para, F::Regular, t.sizes.body, width);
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
            b.text(x0, b.y + t.sizes.body * 0.25, F::Regular, t.sizes.body, &line, text);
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

fn layout_paper(b: &mut Builder, paper: &MarkedPaper, form: &Form, parent: usize) {
    const DELETED: &str = "#A61B1B";
    const INSERTED: &str = "#0B5C2E";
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
    let mut marks: Vec<&Mark> = paper.marks.iter().collect();
    marks.sort_by_key(|m| (m.paragraph, m.start, m.end, m.id));
    let mut n = 0;
    let marks: Vec<(&Mark, Option<usize>)> = marks
        .into_iter()
        .map(|m| {
            (m, (!m.note.trim().is_empty()).then(|| {
                n += 1;
                n
            }))
        })
        .collect();
    let edits = marks.iter().filter(|(m, _)| m.replacement.is_some()).count();
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let about = format!(
        "{} and {} on the paper. Numbers in brackets lead to the comments beside the text.{} The rubric and the note to the student follow the paper.{}",
        count(n, "comment"),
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
                text.extend(b.wrap(&m.note, F::Regular, small, margin.width).into_iter().map(|l| (l, F::Regular, c, false)));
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

fn embed(pdf: &mut Pdf, next: &mut impl FnMut() -> Ref, font: &FontData) -> Result<Embedded> {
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
        .flags(FontFlags::NON_SYMBOLIC)
        .bbox(Rect::new(font.bbox[0], font.bbox[1], font.bbox[2], font.bbox[3]))
        .italic_angle(0.0)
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
    write(template, title, |b| {
        for form in forms {
            let parent = if forms.len() > 1 { b.elem(StructRole::Sect, 0) } else { 0 };
            layout_form(b, form, parent);
        }
    })
}

/// One graded paper in one PDF: the paper's words with the comments beside them and the edits shown in place, then the grading form
/// and the note to the student.
pub fn render_graded(template: &Template, paper: &MarkedPaper, form: &Form, title: &str) -> Result<Vec<u8>> {
    write(template, title, |b| {
        let sect = b.elem(StructRole::Sect, 0);
        layout_paper(b, paper, form, sect);
        let sect = b.elem(StructRole::Sect, 0);
        layout_form(b, form, sect);
    })
}

fn write(template: &Template, title: &str, layout: impl FnOnce(&mut Builder)) -> Result<Vec<u8>> {
    let regular = find_font(&template.fonts.regular).ok_or("No usable font was found on this computer for the PDF form. The template lists the fonts it looks for.")?;
    let bold = find_font(&template.fonts.bold).unwrap_or_else(|| regular.clone());
    let mut b = Builder { t: template, regular: FontData::load(regular)?, bold: FontData::load(bold)?, pages: Vec::new(), elems: Vec::new(), y: 0.0 };
    b.elems.push(Elem { role: StructRole::Document, parent: None, kids: Vec::new(), header_scope: false });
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
    let reg = embed(&mut pdf, &mut next, &b.regular)?;
    let bld = embed(&mut pdf, &mut next, &b.bold)?;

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
                        F::Regular => (Name(b"F1"), &reg.remap),
                        F::Bold => (Name(b"F2"), &bld.remap),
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
            .media_box(Rect::new(0.0, 0.0, template.page.width, template.page.height))
            .contents(content_refs[i])
            .struct_parents(i as i32);
        p.pair(Name(b"Tabs"), Name(b"S"));
        let mut res = p.resources();
        let mut fonts = res.fonts();
        fonts.pair(Name(b"F1"), reg.type0);
        fonts.pair(Name(b"F2"), bld.type0);
        fonts.finish();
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
    Ok(pdf.finish())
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

/// Today's date as YYYY-MM-DD, from the system clock (local offset is not known without a time library; the date is UTC).
pub fn today() -> String {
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
        let d = today();
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"));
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
