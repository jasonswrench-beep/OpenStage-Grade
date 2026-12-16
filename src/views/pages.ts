// SPDX-License-Identifier: Apache-2.0
// A paper's own pages, exactly as they were handed in, drawn by pdf.js, with the words on them matched to the paper's paragraphs so
// comments and edits can be put on the page. The pages are never changed: highlights, struck-through words and inserted words are
// laid over them, and comment bubbles sit in a margin beside them.
//
// pdf.js runs on this computer from the app's own files and is given the page data directly, so nothing is fetched.

import * as pdfjs from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import type { CleanLine, CleanPage, Mark, Para, Place } from "../api.ts";
import { drawnLetters, type FontShape } from "../glyphs.ts";
import { align, letters, type Letter } from "../match.ts";
import { COVERED, REMOVED, isUpper, opening, type Glyph, type NameFinder, type Where } from "../names.ts";
import { h } from "../ui.ts";

pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;

/** The colours of the margin, the widest a page is drawn at 100 percent, and the room kept for bubbles. */
const MARGIN = 320;
const WIDEST = 1.6;

interface Spot { paragraph: number; start: number; end: number }
interface Box { page: number; x: number; y: number; w: number; h: number }
interface Page {
  page: pdfjs.PDFPageProxy;
  width: number;
  height: number;
  row: HTMLElement;
  sheet: HTMLElement;
  canvas: HTMLCanvasElement;
  under: HTMLElement;
  over: HTMLElement;
  margin: HTMLElement;
  /** The boxes over hidden names. */
  covers: HTMLElement;
  /** The scale the page was last drawn at; 0 when it has not been drawn. */
  drawn: number;
  seen: boolean;
}

/** Pages for a copy without names, and what the instructor should look at before sharing it. Page numbers start at 1. */
export interface Clean {
  pages: CleanPage[];
  /** How many places were removed. */
  removed: number;
  /** How many times part of the student's name is left in the body, where it may be an author the paper cites. */
  left: number;
  /** Pages with a picture, whose words cannot be checked. */
  pictures: number[];
  /** Pages with no words the computer can read. */
  unread: number[];
  /** Pages with typed-on notes or form answers, which the copy leaves out. */
  notes: number[];
}

export interface Pages {
  el: HTMLElement;
  /** Puts the marks on the pages. `bubble` gives the bubble for a mark with a comment; `control` makes an element open an edit. */
  draw(marks: Mark[], numbers: Map<number, number>, bubble: (m: Mark) => HTMLElement, control: (el: HTMLElement, m: Mark) => HTMLElement): void;
  /** The words selected on the pages; null when nothing is, "apart" when they run over more than one paragraph, "outside" when they are
   * not part of the paper's text (a page header, say). */
  selected(): Spot | null | "apart" | "outside";
  /** A range over a passage, to select it; null when it is not on the pages. */
  range(s: Spot): Range | null;
  /** Where a passage is in the window. */
  rect(s: Spot): DOMRect | null;
  /** Where each mark stands, for the graded PDF. */
  places(marks: Mark[]): Place[];
  /** Covers the names the finder gives, again after it changed. Returns how many places were covered. */
  cover(): number;
  /** How many places are covered now; null before the pages are first fitted. */
  covered(): number | null;
  /** The pages as pictures with the names gone, and the words on them without the names. The pages must be in the window and fitted. */
  clean(): Promise<Clean>;
  /** Fits the pages to the room there is. */
  fit(scale: number): void;
  /** The marks under a point in the window. */
  at(x: number, y: number): HTMLElement | null;
  close(): void;
}

export async function openPages(data: ArrayBuffer, paragraphs: Para[], names: NameFinder | null = null): Promise<Pages> {
  const task = pdfjs.getDocument({ data: new Uint8Array(data), isEvalSupported: false, useWasm: false, enableXfa: false } as Parameters<typeof pdfjs.getDocument>[0]);
  const doc = await task.promise;
  const el = h("div", { class: "pages" });
  const pages: Page[] = [];
  /** The page's pieces of text, in the order they are drawn, and every letter in them. */
  const pieces: { el: HTMLElement; page: number; first: number; last: number }[] = [];
  const shown: (Letter & { piece: number })[] = [];
  let scale = 1;

  for (let i = 0; i < doc.numPages; i++) {
    const page = await doc.getPage(i + 1);
    const view = page.getViewport({ scale: 1 });
    const canvas = h("canvas", { "aria-hidden": "true" });
    const under = h("div", { class: "page-marks" });
    const text = h("div", { class: "textLayer" });
    const over = h("div", { class: "page-marks over" });
    const covers = h("div", { class: "page-marks", "aria-hidden": "true" });
    const sheet = h("div", { class: "sheet", role: "group", "aria-label": `Page ${i + 1} of ${doc.numPages}` }, canvas, under, text, over, covers);
    const margin = h("div", { class: "page-margin" });
    const row = h("div", { class: "page-row" }, sheet, margin);
    const p: Page = { page, width: view.width, height: view.height, row, sheet, canvas, under, over, margin, covers, drawn: 0, seen: false };
    const layer = new pdfjs.TextLayer({ textContentSource: await page.getTextContent(), container: text, viewport: view });
    await layer.render();
    layer.textDivs.forEach((div) => {
      const first = shown.length;
      for (const l of letters(div.textContent ?? "", "units")) shown.push({ ...l, piece: pieces.length });
      pieces.push({ el: div, page: i, first, last: shown.length });
    });
    pages.push(p);
    el.append(row);
  }
  const pieceOf = new Map(pieces.map((p, i) => [p.el, i]));

  // Every letter of the paper's paragraphs, and where each stands on the pages.
  const own: (Letter & { paragraph: number })[] = [];
  const starts: number[] = [];
  paragraphs.forEach((p, i) => {
    starts.push(own.length);
    for (const l of letters(p.text, "points")) own.push({ ...l, paragraph: i });
  });
  starts.push(own.length);
  const onPage = align(own.map((l) => l.c), shown.map((l) => l.c));
  const inPaper = new Int32Array(shown.length).fill(-1);
  onPage.forEach((q, p) => {
    if (q >= 0) inPaper[q] = p;
  });

  /** The letters on the page for a passage, as runs within one piece of text each. */
  function runs(s: Spot): { piece: number; from: number; to: number }[] {
    const out: { piece: number; from: number; to: number }[] = [];
    for (let p = starts[s.paragraph] ?? 0; p < (starts[s.paragraph + 1] ?? 0); p++) {
      if (own[p].end <= s.start || own[p].start >= s.end) continue;
      const q = onPage[p];
      if (q < 0) continue;
      const last = out[out.length - 1];
      if (last && last.piece === shown[q].piece && shown[q].start >= last.from) last.to = Math.max(last.to, shown[q].end);
      else out.push({ piece: shown[q].piece, from: shown[q].start, to: shown[q].end });
    }
    return out;
  }
  function over(piece: number, from: number, to: number): Range | null {
    const node = pieces[piece].el.firstChild;
    if (!node) return null;
    const r = document.createRange();
    r.setStart(node, from);
    r.setEnd(node, to);
    return r;
  }
  /** For a point between letters: the letter it stands before, or failing that the one it follows. */
  function point(s: Spot): { piece: number; at: number; after: boolean } | null {
    let before: number | null = null;
    for (let p = starts[s.paragraph] ?? 0; p < (starts[s.paragraph + 1] ?? 0); p++) {
      if (onPage[p] < 0) continue;
      if (own[p].start >= s.start) {
        // Right after a letter, the point belongs to that letter's line, not the next one's.
        if (before !== null && own[before].end === s.start) break;
        const l = shown[onPage[p]];
        return { piece: l.piece, at: l.start, after: false };
      }
      before = p;
    }
    if (before === null) return null;
    const l = shown[onPage[before]];
    return { piece: l.piece, at: l.end, after: true };
  }
  /** Adds the place of some words to `out`, as a share of their page. */
  function adder(out: Box[]) {
    return (piece: number, r: DOMRect, thin = false) => {
      const page = pieces[piece].page;
      const p = pages[page];
      const b = p.sheet.getBoundingClientRect();
      if (!b.width || (!r.width && !thin)) return;
      const box = { page, x: (r.left - b.left) / b.width, y: (r.top - b.top) / b.height, w: r.width / b.width, h: r.height / b.height };
      const last = out[out.length - 1];
      // Pieces that run on along one line become one box.
      if (last && last.page === page && Math.abs(last.y - box.y) < box.h * 0.5 && box.x >= last.x && box.x - (last.x + last.w) < 0.03) {
        const bottom = Math.max(last.y + last.h, box.y + box.h);
        last.w = Math.max(last.x + last.w, box.x + box.w) - last.x;
        last.y = Math.min(last.y, box.y);
        last.h = bottom - last.y;
      } else out.push(box);
    };
  }
  function boxes(s: Spot): Box[] {
    const out: Box[] = [];
    const add = adder(out);
    if (s.start === s.end) {
      const at = point(s);
      if (!at) return out;
      const len = pieces[at.piece].el.textContent?.length ?? 0;
      const r = over(at.piece, at.after ? Math.max(0, at.at - 1) : at.at, at.after ? at.at : Math.min(len, at.at + 1))?.getBoundingClientRect();
      if (r) add(at.piece, new DOMRect(at.after ? r.right : r.left, r.top, 0, r.height), true);
      return out;
    }
    for (const run of runs(s)) {
      const r = over(run.piece, run.from, run.to);
      for (const x of r ? r.getClientRects() : []) add(run.piece, x);
    }
    return out;
  }

  // ---------------------------------------------------------------- covering names
  const lead = opening(paragraphs.map((p) => p.text));
  let covered: number | null = null;
  /** Every letter on the pages, with where it stands, and which of them to hide. */
  function seek(finder: NameFinder): { g: Glyph[]; hide: Uint8Array; n: number } {
    // The top and bottom of a page are its header and footer. Elsewhere, words before the body are the title page.
    const edge = pieces.map((p) => {
      const s = pages[p.page].sheet.getBoundingClientRect();
      const r = p.el.getBoundingClientRect();
      const y = (r.top + r.height / 2 - s.top) / s.height;
      return y < 0.085 || y > 0.93;
    });
    const texts = pieces.map((p) => p.el.textContent ?? "");
    const g = shown.map((l, q): Glyph => {
      const before = shown[q - 1];
      const own_ = inPaper[q] >= 0 ? own[inPaper[q]].paragraph : -1;
      const top = edge[l.piece] || (own_ >= 0 ? own_ < lead : pieces[l.piece].page === 0);
      return { c: l.c, loose: !before || before.piece !== l.piece || (l.start !== before.end && l.start !== before.start), upper: isUpper(texts[l.piece][l.start] ?? ""), where: (top ? "top" : "body") as Where };
    });
    const hide = new Uint8Array(shown.length);
    const found = finder.find(g);
    for (const [a, b] of found) hide.fill(1, a, b);
    let n = found.length;
    for (let i = 0; i < lead; i++) {
      const line = finder.authorLine(paragraphs[i].text);
      if (!line) continue;
      let fresh = false;
      for (let p = starts[i]; p < starts[i + 1]; p++) {
        if (own[p].start < line[0] || own[p].end > line[1] || onPage[p] < 0) continue;
        fresh ||= !hide[onPage[p]];
        hide[onPage[p]] = 1;
      }
      if (fresh) n++;
    }
    return { g, hide, n };
  }
  /** Puts a box over each name on the pages, page headers included, and gives screen readers the line without it. The page under the box
   * is as it was handed in. */
  function cover(): number {
    for (const p of pages) p.covers.replaceChildren();
    el.querySelectorAll(".name-stand-in").forEach((x) => x.remove());
    for (const p of pieces) p.el.removeAttribute("aria-hidden");
    if (!names) return (covered = 0);
    const { hide, n } = seek(names);
    const texts = pieces.map((p) => p.el.textContent ?? "");
    pieces.forEach((piece, i) => {
      let said = "";
      let at = 0;
      const out: Box[] = [];
      const add = adder(out);
      for (let q = piece.first; q < piece.last; q++) {
        if (!hide[q]) continue;
        const from = shown[q].start;
        while (q + 1 < piece.last && hide[q + 1]) q++;
        const to = shown[q].end;
        for (const r of over(i, from, to)?.getClientRects() ?? []) add(i, r);
        said += texts[i].slice(at, from) + COVERED;
        at = to;
      }
      if (!out.length) return;
      for (const b of out) {
        // A little larger than the letters, whose shapes can reach past the space they are given.
        pages[b.page].covers.append(box("div", "name-cover", { ...b, x: b.x - 0.003, w: b.w + 0.006, y: b.y - b.h * 0.04, h: b.h * 1.14 }));
      }
      piece.el.setAttribute("aria-hidden", "true");
      piece.el.after(h("span", { class: "sr-only name-stand-in" }, said + texts[i].slice(at)));
    });
    return (covered = n);
  }

  // ---------------------------------------------------------------- a copy without names
  /** Each page is drawn as a picture and the names are painted out of it, so nothing is left under the black. The words go with it as
   * text, without the names, for searching and for screen readers. Notes laid on a PDF, links and hidden details are left out. */
  async function clean(): Promise<Clean> {
    if (!names || !width) throw new Error("The pages are not ready.");
    const SHARP = 200 / 72;
    const { g, hide, n } = seek(names);
    const out: Clean = { pages: [], removed: n, left: names.left(g, hide), pictures: [], unread: [], notes: [] };
    const O = pdfjs.OPS as unknown as Record<string, number>;
    const photo = new Set([O.paintImageXObject, O.paintInlineImageXObject, O.paintInlineImageXObjectGroup, O.paintImageXObjectRepeat, O.paintImageMaskXObject, O.paintImageMaskXObjectGroup, O.paintImageMaskXObjectRepeat]);
    for (const [at, p] of pages.entries()) {
      const view = p.page.getViewport({ scale: SHARP });
      const canvas = h("canvas");
      canvas.width = Math.ceil(view.width);
      canvas.height = Math.ceil(view.height);
      const annotationMode = pdfjs.AnnotationMode.DISABLE;
      await p.page.render({ canvas, viewport: view, annotationMode }).promise;
      const list = await p.page.getOperatorList({ annotationMode });
      const ink = canvas.getContext("2d")!;
      ink.setTransform(1, 0, 0, 1, 0, 0);
      ink.globalAlpha = 1;
      ink.globalCompositeOperation = "source-over";
      ink.fillStyle = "#000";

      const mine = pieces.map((x, i) => ({ ...x, i })).filter((x) => x.page === at);
      const first = mine[0]?.first ?? 0;
      const here = shown.slice(first, mine[mine.length - 1]?.last ?? 0);
      // Where each letter is really drawn. If that cannot be worked out, whole lines are painted out below.
      let drawn: { c: string; box: number[] }[] = [];
      try {
        drawn = drawnLetters(list, O, (name) => p.page.commonObjs.get(name) as FontShape).map((d) => {
          const [x0, y0] = view.convertToViewportPoint(d.box[0], d.box[1]);
          const [x1, y1] = view.convertToViewportPoint(d.box[2], d.box[3]);
          return { c: d.c, box: [Math.min(x0, x1), Math.min(y0, y1), Math.max(x0, x1), Math.max(y0, y1)] };
        });
      } catch (e) {
        console.error("The letters on a page could not be placed", e);
      }
      const spot = align(here.map((l) => l.c), drawn.map((d) => d.c));
      const sheet = p.sheet.getBoundingClientRect();
      const [kx, ky] = [canvas.width / sheet.width, canvas.height / sheet.height];
      const lines: CleanLine[] = [];
      for (const [k, piece] of mine.entries()) {
        const r = piece.el.getBoundingClientRect();
        const line = [(r.left - sheet.left) * kx, (r.top - sheet.top) * ky, (r.right - sheet.left) * kx, (r.bottom - sheet.top) * ky];
        const text = piece.el.textContent ?? "";
        const slack = Math.min(line[2] - line[0], line[3] - line[1]);
        let said = "";
        let done = 0;
        for (let q = piece.first; q < piece.last; q++) {
          if (!hide[q]) continue;
          const from = shown[q].start;
          const box = [Infinity, Infinity, -Infinity, -Infinity];
          let sure = true;
          for (;;) {
            const b = drawn[spot[q - first]]?.box;
            // The letter found must stand on this line.
            const [x, y] = b ? [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2] : [NaN, NaN];
            if (b && x > line[0] - slack && x < line[2] + slack && y > line[1] - slack / 2 && y < line[3] + slack / 2) {
              for (const j of [0, 1]) box[j] = Math.min(box[j], b[j]);
              for (const j of [2, 3]) box[j] = Math.max(box[j], b[j]);
            } else sure = false;
            if (q + 1 >= piece.last || !hide[q + 1]) break;
            q++;
          }
          const [x0, y0, x1, y1] = sure ? box : line;
          // Slanted letters reach past their own space.
          const past = sure ? Math.min(x1 - x0, y1 - y0) * 0.12 : slack * 0.3;
          ink.fillRect(x0 - past, y0 - (sure ? 0 : past), x1 - x0 + past * 2, y1 - y0 + (sure ? 0 : past * 2));
          said += text.slice(done, from) + REMOVED;
          done = shown[q].end;
        }
        said += text.slice(done);
        if (!said.trim()) continue;
        const next = mine[k + 1]?.el.getBoundingClientRect();
        if (!/\s$/.test(said) && (!next || Math.abs(next.top - r.top) > r.height / 2)) said += " ";
        let paragraph = -1;
        for (let q = piece.first; q < piece.last && paragraph < 0; q++) if (inPaper[q] >= 0) paragraph = own[inPaper[q]].paragraph;
        lines.push({ text: said, paragraph, x: line[0] / canvas.width, y: line[1] / canvas.height, w: (line[2] - line[0]) / canvas.width, h: (line[3] - line[1]) / canvas.height });
      }
      const picture = Array.from(list.fnArray).some((f) => photo.has(f));
      if (picture) out.pictures.push(at + 1);
      if (!here.length) out.unread.push(at + 1);
      if ((await p.page.getAnnotations()).some((x: { subtype?: string }) => !["Link", "Popup"].includes(x.subtype ?? ""))) out.notes.push(at + 1);
      out.pages.push({ width: p.width, height: p.height, across: canvas.width, down: canvas.height, picture, jpeg: canvas.toDataURL("image/jpeg", 0.9).split(",")[1], lines });
      canvas.width = canvas.height = 0;
    }
    return out;
  }

  // ---------------------------------------------------------------- drawing
  async function paint(p: Page): Promise<void> {
    if (p.drawn === scale) return;
    const want = (p.drawn = scale);
    const sharp = Math.min(3, Math.max(1, window.devicePixelRatio || 1));
    const view = p.page.getViewport({ scale: want * sharp });
    // Drawn aside and then swapped in, so the page never flashes blank.
    const fresh = h("canvas", { "aria-hidden": "true" });
    fresh.width = Math.floor(view.width);
    fresh.height = Math.floor(view.height);
    try {
      await p.page.render({ canvas: fresh, viewport: view }).promise;
    } catch (e) {
      if (p.drawn === want) p.drawn = 0;
      console.error("A page could not be drawn", e);
      return;
    }
    if (scale !== want) return;
    p.canvas.replaceWith(fresh);
    p.canvas = fresh;
  }
  const watch = new IntersectionObserver((es) => {
    for (const e of es) {
      const p = pages.find((x) => x.row === e.target);
      if (!p) continue;
      p.seen = e.isIntersecting;
      if (p.seen) void paint(p);
    }
  }, { rootMargin: "800px" });
  for (const p of pages) watch.observe(p.row);

  /** Sets each bubble beside its passage, or under the bubble above when they would meet. */
  function settle(): void {
    for (const p of pages) {
      const beside = p.margin.offsetLeft > p.sheet.offsetLeft + 10;
      let y = 0;
      for (const b of p.margin.children as HTMLCollectionOf<HTMLElement>) {
        b.style.position = beside ? "absolute" : "";
        if (!beside) continue;
        y = Math.max(y, Number(b.dataset.y) * p.height * scale);
        b.style.top = `${y}px`;
        y += b.offsetHeight + 6;
      }
      p.margin.style.minHeight = beside ? `${y}px` : "";
    }
  }
  let width = 0;
  function fit(reading: number): void {
    if (!el.clientWidth) return;
    const widest = Math.max(...pages.map((p) => p.width));
    const narrow = getComputedStyle(el).getPropertyValue("--stacked").trim() === "1";
    const room = el.clientWidth - (narrow ? 0 : MARGIN);
    const next = Math.round(Math.max(0.3, Math.min(WIDEST, room / widest)) * reading * 1000) / 1000;
    width = el.clientWidth;
    if (next === scale && el.dataset.fitted) return settle();
    scale = next;
    el.dataset.fitted = "1";
    for (const p of pages) {
      p.sheet.style.width = `${p.width * scale}px`;
      p.sheet.style.height = `${p.height * scale}px`;
      p.sheet.style.setProperty("--total-scale-factor", String(scale));
      if (p.seen) void paint(p);
    }
    // Before any page is drawn: a page is painted only after this has run.
    if (covered === null) cover();
    settle();
  }

  const box = (tag: "div" | "span", cls: string, b: Box, attrs: Record<string, string> = {}) => {
    const e = h(tag, { class: cls, ...attrs });
    e.style.left = `${b.x * 100}%`;
    e.style.top = `${b.y * 100}%`;
    e.style.width = `${b.w * 100}%`;
    e.style.height = `${b.h * 100}%`;
    return e;
  };

  return {
    el,
    draw(marks, numbers, bubble, control) {
      for (const p of pages) {
        p.under.replaceChildren();
        p.over.replaceChildren();
        p.margin.replaceChildren();
      }
      let page = 0;
      let y = 0;
      for (const m of marks) {
        const spots = boxes(m);
        const id = String(m.id);
        const noted = m.note.trim() !== "";
        const edit = m.replacement !== null;
        for (const b of spots) pages[b.page].under.append(box("div", [noted ? "m-note" : "", edit && m.end > m.start ? "m-del" : "", m.start === m.end ? "m-point" : ""].join(" "), b, { "data-marks": id }));
        const first = spots[0];
        if (first) {
          page = first.page;
          y = first.y;
          if (edit) {
            // Inserted words go above the line, as in marking by hand. A deletion gets a thin control over the struck words.
            const ins = m.replacement ? h("span", { class: "m-ins", "data-marks": id }, m.replacement) : box("span", "m-cut", first, { "data-marks": id });
            if (m.replacement) {
              ins.style.left = `${Math.min(first.x, 0.9) * 100}%`;
              ins.style.bottom = `${(1 - first.y) * 100}%`;
            }
            pages[page].over.append(control(ins, m));
          }
          if (noted) {
            const last = spots[spots.length - 1];
            const n = h("span", { class: "m-number", "data-marks": id, "aria-hidden": "true" }, String(numbers.get(m.id!)));
            n.style.left = `${(last.x + last.w) * 100}%`;
            n.style.top = `${last.y * 100}%`;
            pages[last.page].over.append(n);
          }
        }
        if (noted) {
          const b = bubble(m);
          // A passage that cannot be found on the pages keeps its bubble, after the one before it.
          b.dataset.y = String(y);
          if (!first) b.querySelector(".quote, .change")?.after(h("p", { class: "hint" }, "These words could not be found on the page."));
          pages[page].margin.append(b);
        }
      }
      settle();
    },
    selected() {
      const s = getSelection();
      if (!s || !s.rangeCount) return null;
      const r = s.getRangeAt(0);
      if (!el.contains(r.commonAncestorContainer)) return null;
      const pieceAt = (n: Node) => pieceOf.get((n.nodeType === Node.TEXT_NODE ? n.parentElement : n) as HTMLElement);
      if (r.collapsed) {
        // Between letters: after the letter before it in the same piece, or before the next.
        const i = pieceAt(r.startContainer);
        if (i === undefined || r.startContainer.nodeType !== Node.TEXT_NODE) return null;
        let near: { paragraph: number; at: number } | null = null;
        for (let q = pieces[i].first; q < pieces[i].last; q++) {
          const p = inPaper[q];
          if (p < 0) continue;
          const gap = (from: number, to: number) => /^\s*$/.test((pieces[i].el.textContent ?? "").slice(from, to));
          if (shown[q].end <= r.startOffset) {
            near = { paragraph: own[p].paragraph, at: own[p].end };
            if (gap(shown[q].end, r.startOffset) && r.startOffset > shown[q].end) near.at += 1;
          } else {
            if (!near || shown[q].start === r.startOffset) near = { paragraph: own[p].paragraph, at: own[p].start };
            break;
          }
        }
        if (!near) return "outside";
        const at = Math.min(near.at, Array.from(paragraphs[near.paragraph].text).length);
        return { paragraph: near.paragraph, start: at, end: at };
      }
      let from = -1;
      let to = -1;
      for (let i = 0; i < pieces.length; i++) {
        const x = pieces[i];
        if (x.first === x.last || !r.intersectsNode(x.el)) continue;
        const inside = (n: Node) => n === x.el || n === x.el.firstChild;
        const len = x.el.textContent?.length ?? 0;
        const a = inside(r.startContainer) ? (r.startContainer === x.el ? (r.startOffset ? len : 0) : r.startOffset) : 0;
        const b = inside(r.endContainer) ? (r.endContainer === x.el ? (r.endOffset ? len : 0) : r.endOffset) : len;
        for (let q = x.first; q < x.last; q++) {
          if (inPaper[q] < 0 || shown[q].start < a || shown[q].end > b) continue;
          if (from < 0 || inPaper[q] < from) from = inPaper[q];
          if (inPaper[q] > to) to = inPaper[q];
        }
      }
      if (from < 0) return "outside";
      if (own[from].paragraph !== own[to].paragraph) return "apart";
      return { paragraph: own[from].paragraph, start: own[from].start, end: own[to].end };
    },
    range(s) {
      if (s.start === s.end) {
        const at = point(s);
        return at && over(at.piece, at.at, at.at);
      }
      const found = runs(s);
      if (!found.length) return null;
      const a = found[0];
      const b = found[found.length - 1];
      const r = over(a.piece, a.from, a.to);
      const end = pieces[b.piece].el.firstChild;
      if (r && end) r.setEnd(end, b.to);
      return r;
    },
    rect(s) {
      const b = boxes(s)[0];
      if (!b) return null;
      const at = pages[b.page].sheet.getBoundingClientRect();
      return new DOMRect(at.left + b.x * at.width, at.top + b.y * at.height, b.w * at.width, b.h * at.height);
    },
    places: (marks) => marks.flatMap((m) => {
      const spots = boxes(m);
      // A passage that runs over the page has a place on each.
      return [...new Set(spots.map((b) => b.page))].map((page) => ({ markId: m.id!, page, boxes: spots.filter((b) => b.page === page).map((b) => [b.x, b.y, b.w, b.h] as [number, number, number, number]) }));
    }),
    cover: () => (width ? cover() : 0),
    covered: () => covered,
    clean,
    fit(reading) {
      const first = !width;
      fit(reading);
      if (first) settle();
    },
    at: (x, y) => (document.elementsFromPoint(x, y).find((e) => e instanceof HTMLElement && e.dataset.marks && el.contains(e)) as HTMLElement | undefined) ?? null,
    close() {
      watch.disconnect();
      void task.destroy();
    },
  };
}

/** Lays a paper's pages out out of sight while `use` works with them, because the place of each word is read from the layout. */
export async function withPages<T>(data: ArrayBuffer, paragraphs: Para[], names: NameFinder | null, use: (pages: Pages) => T | Promise<T>): Promise<T> {
  const stage = h("div", { class: "offstage", "aria-hidden": "true", inert: true });
  document.body.append(stage);
  const pages = await openPages(data, paragraphs, names).catch((e) => {
    stage.remove();
    throw e;
  });
  try {
    stage.append(pages.el);
    pages.fit(1);
    return await use(pages);
  } finally {
    pages.close();
    stage.remove();
  }
}
