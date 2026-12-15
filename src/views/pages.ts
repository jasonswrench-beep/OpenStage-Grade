// SPDX-License-Identifier: Apache-2.0
// A paper's own pages, exactly as they were handed in, drawn by pdf.js, with the words on them matched to the paper's paragraphs so
// comments and edits can be put on the page. The pages are never changed: highlights, struck-through words and inserted words are
// laid over them, and comment bubbles sit in a margin beside them.
//
// pdf.js runs on this computer from the app's own files and is given the page data directly, so nothing is fetched.

import * as pdfjs from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import type { Mark, Para, Place } from "../api.ts";
import { align, letters, type Letter } from "../match.ts";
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
  /** The scale the page was last drawn at; 0 when it has not been drawn. */
  drawn: number;
  seen: boolean;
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
  /** Fits the pages to the room there is. */
  fit(scale: number): void;
  /** The marks under a point in the window. */
  at(x: number, y: number): HTMLElement | null;
  close(): void;
}

export async function openPages(data: ArrayBuffer, paragraphs: Para[]): Promise<Pages> {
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
    const sheet = h("div", { class: "sheet", role: "group", "aria-label": `Page ${i + 1} of ${doc.numPages}` }, canvas, under, text, over);
    const margin = h("div", { class: "page-margin" });
    const row = h("div", { class: "page-row" }, sheet, margin);
    const p: Page = { page, width: view.width, height: view.height, row, sheet, canvas, under, over, margin, drawn: 0, seen: false };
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
  function boxes(s: Spot): Box[] {
    const out: Box[] = [];
    const add = (piece: number, r: DOMRect, thin = false) => {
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
