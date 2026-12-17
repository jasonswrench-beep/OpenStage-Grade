// SPDX-License-Identifier: Apache-2.0
// The student's paper (a Word file, or the words of a PDF or text file) with the instructor's comments and edits on it, as in Word: comments as bubbles in a margin beside their
// paragraph, edits as tracked changes in the text only (struck-through deletions, underlined insertions), so a heavily edited paper
// keeps its shape. Clicking an edit, or Enter on it, opens a box to change it or take it back. Nothing here changes the student's file; each comment and edit is stored in the course and written into the annotated Word copy.
//
// Select words and type to replace them, press Delete to delete them, or click between words and type to insert. Ctrl+Alt+M (as in
// Word) comments on the selection; a slash code in a comment becomes that library comment. Ctrl+Z takes back the last comment or edit
// made. Without a mouse, the Comment and Edit buttons ask which words to mark; Tab reaches the edits as one stop, and Left and Right
// move from edit to edit.
//
// Positions are counted in characters (code points) of the paragraph as the file is read, the same count the Rust side uses.

import { api, type Comment, type Mark, type Para, type Place } from "../api.ts";
import { dialog, fail, h, labelled, status } from "../ui.ts";
import { codeBeforeCaret } from "../logic.ts";
import { dressed, plainText, type Span } from "../rich.ts";
import { formatButtons, richBox, richNodes, type RichBox } from "../richbox.ts";
import { COVER, COVERED, opening, type NameFinder, type Where } from "../names.ts";
import type { Pages } from "./pages.ts";

export interface Sel { paragraph: number; start: number; end: number; quote: string }

export interface PaperOptions {
  workId: number;
  paragraphs: Para[];
  marks: Mark[];
  /** The scrolling viewer the paper sits in; the comment and edit boxes are placed in it. */
  viewer: HTMLElement;
  /** The library comment a slash code stands for, if any. */
  findCode(code: string): Comment | null;
  /** Told whenever words on the paper are selected (or the selection is used up), so library comments can go there. */
  onSelect(sel: Sel | null): void;
  /** The paper's own pages, to put the comments and edits on. Without them the paper's words are laid out instead. */
  pages?: Pages | null;
  /** While names are hidden, finds the ones to cover. */
  names?: NameFinder | null;
  /** How large to show the pages, as a share of the size that fits. */
  scale?(): number;
  /** Told whenever a comment or edit is added, changed or taken away. */
  onChange?(): void;
}

export interface Paper {
  el: HTMLElement;
  /** The words last selected on the paper, if not yet used. */
  selection(): Sel | null;
  /** Puts a library comment on the selected words, exactly as stored. True when it was saved. */
  commentWith(c: Comment): Promise<boolean>;
  /** Puts a comment or an edit on a passage already known (a grammar suggestion). Throws when it cannot be saved. */
  place(s: Sel, what: { note?: string; commentId?: number | null; replacement?: string }): Promise<void>;
  /** Selects a passage and brings it into view (an APA finding, say). */
  show(paragraph: number, start: number | null, end: number | null): void;
  openComment(): void;
  openEdit(): void;
  /** Where the marks stand on the paper's own pages; null when its words are shown instead. */
  places(): Place[] | null;
  /** Fits the pages to the room and the reading size. */
  fit(): void;
  /** Whether a comment or edit is being typed. */
  busy(): boolean;
  /** A passage's words as they may be shown: with names covered while they are hidden. */
  words(s: { paragraph: number; start: number; end: number; quote: string }): string;
  /** Where a paragraph stands, for covering names in what is said about it. */
  where(paragraph: number | null): Where;
  /** Covers names again after the words to hide changed. */
  rename(): void;
  /** How many places are covered; null until the pages are laid out. */
  hidden(): number | null;
  /** Stops listening and lets the pages go. */
  close(): void;
  /** How many comments and how many edits are on the paper. */
  counts(): { comments: number; edits: number };
  /** Moves to the next (1) or previous (-1) comment or edit. */
  step(by: 1 | -1): void;
  /** Puts several comments on the paper at once, leaving out ones already there. Returns how many were added. */
  placeAll(items: { paragraph: number; start: number; end: number; comment: Comment }[]): Promise<number>;
}

const chars = (s: string) => Array.from(s);
const shorten = (s: string, n = 60) => (chars(s).length > n ? chars(s).slice(0, n).join("") + "…" : s);

export function createPaper(o: PaperOptions): Paper {
  let marks = [...o.marks];
  let last: Sel | null = null;
  /** Marks made in this visit, newest last, for Ctrl+Z. */
  const made: number[] = [];
  const pages = o.pages ?? null;
  const root = pages ? pages.el : h("div", { class: "paper" });
  let popover: HTMLElement | null = null;

  // ---------------------------------------------------------------- hidden names
  const names = o.names ?? null;
  const lead = opening(o.paragraphs.map((p) => p.text));
  const where = (paragraph: number | null): Where => (paragraph === null || paragraph < lead ? "top" : "body");
  /** The paragraphs as they are shown: the same length as the student's, so places in them are the same. */
  let seen: string[] = [];
  const maskAll = () => {
    seen = o.paragraphs.map((p, i) => (names ? names.mask(p.text, where(i)) : p.text));
  };
  maskAll();
  const words = (s: { paragraph: number; start: number; end: number; quote: string }) =>
    names ? (seen[s.paragraph] === undefined ? names.mask(s.quote, "top") : chars(seen[s.paragraph]).slice(s.start, s.end).join("")) : s.quote;
  /** What the instructor wrote, with names covered. */
  const told = (t: string) => (names ? names.mask(t, "note") : t);
  /** A comment with its bold and italic words, names covered while they are hidden. */
  const noted = (t: string): Span[] => dressed(t, told(plainText(t)));
  /** Text to show, with each covered name as a dark box that is read aloud as hidden. */
  function shownText(t: string): Node[] {
    if (!names || !t.includes(COVER)) return [document.createTextNode(t)];
    return t.split(/(█+)/).filter(Boolean).flatMap((x): Node[] => x[0] === COVER
      ? [h("span", { class: "sr-only", "data-x": "1" }, COVERED), h("span", { class: "name-block", "aria-hidden": "true" }, x)]
      : [document.createTextNode(x)]);
  }

  // ---------------------------------------------------------------- drawing
  function paraEl(p: Para, i: number): HTMLElement {
    const lvl = p.headingLevel && p.headingLevel <= 5 ? p.headingLevel + 1 : 0;
    const el = lvl ? h(`h${Math.min(6, lvl)}` as "h2", { "data-para": String(i) }) : h("p", { "data-para": String(i) });
    if (p.alignment === "center") el.classList.add("center");
    if (p.alignment === "right") el.classList.add("right");
    if ((p.hangingIndentTwips ?? 0) > 0) el.classList.add("hanging");
    else if ((p.firstLineIndentTwips ?? 0) > 0) el.classList.add("indent");
    if (p.bold) el.classList.add("bold");
    el.classList.add("ptext");
    return el;
  }

  const isEdit = (m: Mark) => m.replacement !== null;
  const hasNote = (m: Mark) => m.note.trim() !== "";
  const editName = (m: Mark) => (m.start === m.end ? `Inserted “${told(m.replacement ?? "")}”` : m.replacement === "" ? `Deleted “${words(m)}”` : `Changed “${words(m)}” to “${told(m.replacement ?? "")}”`);
  /** Makes the first piece of an edit the control that opens it. One edit at a time is in the Tab order. */
  function control(el: HTMLElement, m: Mark): HTMLElement {
    el.dataset.edit = String(m.id);
    el.tabIndex = -1;
    el.setAttribute("role", "button");
    el.setAttribute("aria-haspopup", "dialog");
    el.setAttribute("aria-label", editName(m));
    return el;
  }

  /** The paragraph's text with its marks: comment highlights, deletions struck through, insertions underlined. */
  function fill(el: HTMLElement, text: string, ms: Mark[]): void {
    const cs = chars(text);
    const pts = [...new Set([0, cs.length, ...ms.flatMap((m) => [m.start, m.end])])].sort((a, b) => a - b);
    const out: Node[] = [];
    const begun = new Set<number>();
    const insEl = (m: Mark) => {
      const el = h("ins", { class: "t-ins" + (hasNote(m) ? " c-span" : ""), "data-x": "1", "data-marks": String(m.id) }, h("span", { class: "sr-only" }, "[inserted: "), told(m.replacement ?? ""), h("span", { class: "sr-only" }, "]"));
      return m.start === m.end ? control(el, m) : el;
    };
    for (let k = 0; k < pts.length; k++) {
      const pos = pts[k];
      for (const m of ms) if (isEdit(m) && m.end === pos && m.end > m.start && m.replacement) out.push(insEl(m));
      for (const m of ms) if (isEdit(m) && m.start === pos && m.end === pos) out.push(insEl(m));
      for (const m of ms) if (!isEdit(m) && m.start === pos && m.end === pos) out.push(h("span", { class: "c-point", "data-x": "1", "data-marks": String(m.id), title: told(plainText(m.note)) }, "▸"));
      const next = pts[k + 1];
      if (next === undefined || next <= pos) continue;
      let piece: Node[] = shownText(cs.slice(pos, next).join(""));
      const edit = ms.find((m) => isEdit(m) && m.start <= pos && m.end >= next && m.end > m.start);
      if (edit) {
        const del = h("del", { class: "t-del", "data-marks": String(edit.id) }, h("span", { class: "sr-only", "data-x": "1" }, "[deleted: "), piece, h("span", { class: "sr-only", "data-x": "1" }, "]"));
        piece = [begun.has(edit.id!) ? del : control(del, edit)];
        begun.add(edit.id!);
      }
      const cms = ms.filter((m) => hasNote(m) && m.start <= pos && m.end >= next && m.end > m.start);
      if (cms.length) piece = [h("span", { class: "c-span", "data-marks": cms.map((m) => m.id).join(" ") }, piece)];
      out.push(...piece);
    }
    el.replaceChildren(...out);
  }

  function bubble(m: Mark, num: number | undefined): HTMLElement {
    const kind = !isEdit(m) ? `Comment ${num}` : m.start === m.end ? "Inserted" : m.replacement === "" ? "Deleted" : "Changed";
    const head = isEdit(m) && num ? `${kind}, comment ${num}` : kind;
    const change = isEdit(m)
      ? h("p", { class: "change" },
        m.quote ? h("del", {}, h("span", { class: "sr-only" }, "Deleted: "), words(m)) : null,
        m.quote && m.replacement ? " → " : null,
        m.replacement ? h("ins", {}, h("span", { class: "sr-only" }, "Inserted: "), told(m.replacement)) : null)
      : m.quote ? h("p", { class: "quote" }, `“${shorten(words(m))}”`) : h("p", { class: "quote" }, "At a point in the text");
    const b = h("div", { class: "bubble" + (isEdit(m) ? " edit" : ""), id: `bubble-${m.id}`, tabindex: "-1", role: "group", "aria-label": `${head}, paragraph ${m.paragraph + 1}` },
      h("p", { class: "bubble-head" }, h("strong", {}, head)),
      change,
      hasNote(m) ? h("p", { class: "note" }, richNodes(noted(m.note))) : null,
      h("div", { class: "bubble-actions" },
        h("button", { type: "button", class: "small", onclick: () => changeMark(m) }, isEdit(m) ? "Change" : "Edit"),
        h("button", { type: "button", class: "small", onclick: () => remove(m) }, "Delete"),
      ),
    );
    const light = (on: boolean) => root.querySelectorAll(`[data-marks~="${m.id}"]`).forEach((x) => x.classList.toggle("active", on));
    b.addEventListener("mouseenter", () => light(true));
    b.addEventListener("mouseleave", () => light(false));
    b.addEventListener("focusin", () => light(true));
    b.addEventListener("focusout", () => light(false));
    return b;
  }

  function draw(): void {
    const keep = o.viewer.scrollTop;
    marks.sort((a, b) => a.paragraph - b.paragraph || a.start - b.start || a.end - b.end || (a.id ?? 0) - (b.id ?? 0));
    const numbers = new Map<number, number>();
    let n = 0;
    for (const m of marks) if (hasNote(m)) numbers.set(m.id!, ++n);
    if (pages) pages.draw(marks, numbers, (m) => bubble(m, numbers.get(m.id!)), control);
    else root.replaceChildren(...o.paragraphs.map((p, i) => {
      const el = paraEl(p, i);
      const ms = marks.filter((m) => m.paragraph === i);
      fill(el, seen[i], ms);
      return h("div", { class: "prow" }, el, h("div", { class: "bubbles" }, ms.filter(hasNote).map((m) => bubble(m, numbers.get(m.id!)))));
    }));
    const first = root.querySelector<HTMLElement>("[data-edit]");
    if (first) first.tabIndex = 0;
    o.viewer.scrollTop = keep;
    o.onChange?.();
  }

  /** The comment or edit last moved to. */
  let at: number | null = null;
  function step(by: 1 | -1): void {
    if (!marks.length) return status("There are no comments or edits on this paper yet.");
    const i = marks.findIndex((m) => m.id === at);
    const next = i < 0 ? (by > 0 ? 0 : marks.length - 1) : i + by;
    if (next < 0 || next >= marks.length) return status(by > 0 ? "This is the last comment or edit." : "This is the first comment or edit.");
    const m = marks[next];
    at = m.id;
    const el = root.querySelector<HTMLElement>(hasNote(m) ? `#bubble-${m.id}` : `[data-edit="${m.id}"]`);
    el?.focus({ preventScroll: true });
    el?.scrollIntoView({ block: "center" });
    status(`${next + 1} of ${marks.length} comments and edits.`);
  }

  // ---------------------------------------------------------------- positions
  function paraOf(node: Node | null): HTMLElement | null {
    const el = node && (node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement);
    const p = el?.closest<HTMLElement>("[data-para]") ?? null;
    return p && root.contains(p) ? p : null;
  }
  /** Characters of the student's text from the start of the paragraph to a point, leaving out insertions and screen-reader words. */
  function offsetAt(para: HTMLElement, node: Node, offset: number): number {
    const r = document.createRange();
    r.setStart(para, 0);
    r.setEnd(node, offset);
    const frag = r.cloneContents();
    frag.querySelectorAll("[data-x]").forEach((x) => x.remove());
    return chars(frag.textContent ?? "").length;
  }
  /** A DOM range over characters start..end of a paragraph. */
  function rangeFor(para: HTMLElement, start: number, end: number): Range {
    const r = document.createRange();
    let count = 0;
    let setStart = false;
    const walker = document.createTreeWalker(para, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      if ((n.parentElement as HTMLElement).closest("[data-x]")) continue;
      const cs = chars(n.textContent ?? "");
      const unitsTo = (k: number) => cs.slice(0, k).join("").length;
      if (!setStart && start <= count + cs.length) {
        r.setStart(n, unitsTo(start - count));
        setStart = true;
      }
      if (setStart && end <= count + cs.length) {
        r.setEnd(n, unitsTo(end - count));
        return r;
      }
      count += cs.length;
    }
    r.selectNodeContents(para);
    return r;
  }
  /** The words selected on the paper now, trimmed of spaces at either end; a click between words gives an insertion point. */
  function current(): Sel | null {
    if (pages) {
      const s = pages.selected();
      if (s === "apart") status("Select words within one paragraph to comment on them or change them.");
      if (s === "outside") status("That is not part of the paper's text (a page header or number, say), so it cannot be marked." + (names ? " Hide this works on it." : ""));
      if (!s || typeof s === "string") return null;
      return { ...s, quote: chars(o.paragraphs[s.paragraph].text).slice(s.start, s.end).join("") };
    }
    const s = getSelection();
    if (!s || !s.rangeCount) return null;
    const r = s.getRangeAt(0);
    const pa = paraOf(r.startContainer);
    const pb = paraOf(r.endContainer);
    if (!pa || !pb) return null;
    if (pa !== pb) {
      status("Select words within one paragraph to comment on them or change them.");
      return null;
    }
    const i = Number(pa.dataset.para);
    const cs = chars(o.paragraphs[i].text);
    let start = offsetAt(pa, r.startContainer, r.startOffset);
    let end = offsetAt(pa, r.endContainer, r.endOffset);
    while (end > start && /\s/.test(cs[end - 1])) end--;
    while (start < end && /\s/.test(cs[start])) start++;
    return { paragraph: i, start, end, quote: cs.slice(start, end).join("") };
  }
  const off = new AbortController();
  document.addEventListener("selectionchange", () => {
    if (!root.isConnected || !root.offsetWidth) return;
    const s = current();
    if (!s) return;
    last = s;
    o.onSelect(s.start < s.end ? s : null);
  }, { signal: off.signal });
  // The pages are fitted, and the marks placed on them, once they are on screen and whenever the room changes.
  const refit = () => {
    const keep = o.viewer.scrollTop / Math.max(1, o.viewer.scrollHeight);
    const first = !root.dataset.fitted;
    pages?.fit(o.scale?.() ?? 1);
    if (first) draw();
    else o.viewer.scrollTop = keep * o.viewer.scrollHeight;
  };
  let wide = 0;
  const resized = new ResizeObserver(() => {
    if (!root.clientWidth || root.clientWidth === wide) return;
    wide = root.clientWidth;
    refit();
  });
  if (pages) resized.observe(root);

  // ---------------------------------------------------------------- saving
  async function save(m: Mark, fresh: boolean): Promise<Mark> {
    const saved = await api.markSave(m);
    marks = marks.filter((x) => x.id !== saved.id);
    marks.push(saved);
    if (fresh) made.push(saved.id!);
    getSelection()?.removeAllRanges();
    last = null;
    o.onSelect(null);
    draw();
    return saved;
  }
  function blank(s: Sel): Mark {
    return { id: null, workFileId: o.workId, paragraph: s.paragraph, start: s.start, end: s.end, quote: s.quote, note: "", replacement: null, commentId: null };
  }
  async function remove(m: Mark): Promise<void> {
    try {
      await api.markDelete(m.id!);
      if (made.includes(m.id!)) made.splice(made.indexOf(m.id!), 1);
      marks = marks.filter((x) => x.id !== m.id);
      draw();
      status(isEdit(m) ? "Edit taken back." : "Comment deleted.");
      paraFocus(m.paragraph);
    } catch (e) {
      fail(e);
    }
  }
  function paraFocus(i: number): void {
    o.viewer.focus({ preventScroll: true });
    // On its own pages the paper is already showing the place the mark was made.
    root.querySelector(`[data-para="${i}"]`)?.scrollIntoView({ block: "nearest" });
  }

  // ---------------------------------------------------------------- the box for typing a comment or an edit
  function closePopover(): void {
    popover?.remove();
    popover = null;
  }
  function place(box: HTMLElement, s: Sel, existing: Mark | null): void {
    const para = root.querySelector<HTMLElement>(`[data-para="${s.paragraph}"]`);
    const shown = existing && root.querySelector(`[data-edit="${existing.id}"]`);
    const rect = shown ? shown.getBoundingClientRect() : pages ? pages.rect(s) : para ? rangeFor(para, s.start, s.end).getBoundingClientRect() : null;
    const v = o.viewer.getBoundingClientRect();
    const top = (rect && rect.height ? rect.bottom : (para?.getBoundingClientRect().bottom ?? v.top + (pages ? 40 : 0))) - v.top + o.viewer.scrollTop + 6;
    const left = Math.max(8, Math.min((rect?.left ?? v.left) - v.left + o.viewer.scrollLeft, o.viewer.clientWidth - 360));
    box.style.top = `${top}px`;
    box.style.left = `${left}px`;
  }
  /** Opens the box under the passage. `kind` edit: one line, the new text. `kind` comment: the comment, with slash codes. */
  function openBox(kind: "edit" | "comment", s: Sel, initial: string, existing: Mark | null): void {
    closePopover();
    if (kind === "edit" && !existing && words(s).includes(COVER)) return status("Part of that is a hidden name, so it cannot be edited now. You can comment on it, or show names first.");
    const back = () => {
      closePopover();
      const from = existing && root.querySelector<HTMLElement>(`[data-edit="${existing.id}"]`);
      if (from) from.focus({ preventScroll: true });
      else paraFocus(s.paragraph);
    };
    const what = s.start === s.end ? "at this point" : `“${shorten(words(s), 40)}”`;
    const label = kind === "edit" ? (s.start === s.end ? "Insert at this point" : `Replace ${what} with`) : `Comment on ${what}`;
    // A one-line box cannot cover part of what it holds, so while names are hidden an edit is typed in the other kind.
    const input = kind === "edit" && !names ? h("input", { type: "text", id: "paper-input" }) : richBox({ rows: kind === "edit" ? 1 : 4, id: "paper-input" }, kind === "edit");
    input.value = initial;
    if (names) (input as RichBox).cover(told);
    let chosen: number | null = existing?.commentId ?? null;
    const commit = async () => {
      try {
        const m: Mark = existing ? { ...existing } : blank(s);
        if (kind === "edit") m.replacement = input.value.replace(/[\r\n]+/g, " ");
        else {
          m.note = input.value;
          m.commentId = chosen;
        }
        const saved = await save(m, !existing);
        status(kind === "edit" ? (saved.replacement === "" ? "Deleted, as a tracked change." : "Changed, as a tracked change.") : "Comment added to the paper.");
        back();
      } catch (e) {
        problem.textContent = `Not saved: ${String(e)}`;
        problem.hidden = false;
        input.focus();
      }
    };
    const problem = h("p", { class: "dlg-error", role: "alert", hidden: true });
    input.addEventListener("keydown", (e) => {
      const ev = e as KeyboardEvent;
      if (ev.key === "Escape") {
        ev.preventDefault();
        ev.stopPropagation();
        back();
      } else if (ev.key === "Enter" && (kind === "edit" || ev.ctrlKey)) {
        ev.preventDefault();
        ev.stopPropagation();
        void commit();
      } else if (kind === "comment" && (ev.key === " " || ev.key === "Tab" || ev.key === "Enter") && !ev.ctrlKey && !ev.altKey && !ev.shiftKey) {
        const box = input as RichBox;
        const hit = codeBeforeCaret(box.words, box.selectionStart);
        const lib = hit ? o.findCode(hit.code.toLowerCase()) : null;
        if (!hit || !lib) return;
        ev.preventDefault();
        box.insert(hit.start, hit.end, lib.text);
        chosen = lib.id;
      }
    });
    const name = h("label", { for: "paper-input" }, label);
    labelled(name, input);
    const box = h("div", { class: "popover", role: "dialog", "aria-label": label },
      kind === "comment" ? h("div", { class: "label-row" }, name, formatButtons(input as RichBox)) : name,
      input,
      problem,
      h("div", { class: "button-row" },
        h("button", { type: "button", class: "primary small", onclick: () => void commit() }, kind === "edit" ? "Save edit" : "Comment"),
        existing && kind === "edit" ? h("button", { type: "button", class: "small", onclick: () => { closePopover(); void remove(existing); } }, "Take back this edit") : null,
        h("button", { type: "button", class: "small", onclick: back }, "Cancel"),
        h("span", { class: "hint" }, kind === "edit" ? "Enter saves. Leave it empty to delete." : "Ctrl+Enter posts. Ctrl+B is bold, Ctrl+I italic. Type a slash and a code for a library comment."),
      ),
    );
    box.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        back();
      }
    });
    o.viewer.append(box);
    popover = box;
    place(box, s, existing);
    input.focus();
    if (kind === "edit") input.setSelectionRange(input.value.length, input.value.length);
    box.scrollIntoView({ block: "nearest" });
  }
  function changeMark(m: Mark): void {
    const s = { paragraph: m.paragraph, start: m.start, end: m.end, quote: m.quote };
    if (isEdit(m)) openBox("edit", s, m.replacement ?? "", m);
    else openBox("comment", s, m.note, m);
  }

  /** Without a selection (keyboard use), asks which paragraph and which words. */
  async function askPassage(): Promise<Sel | null> {
    const pick = h("select", { id: "passage-para" }, seen.map((text, i) => h("option", { value: String(i) }, `${i + 1}. ${shorten(text, 70)}`)));
    const words = h("input", { type: "text", id: "passage-words" });
    let found: Sel | null = null;
    await dialog("Which words?", h("div", {},
      h("label", { for: "passage-para" }, "Paragraph"), pick,
      h("label", { for: "passage-words" }, "Words in it (leave empty for the start of the paragraph)"), words,
    ), [
      { label: "Choose", primary: true, run: () => {
        const i = Number(pick.value);
        const text = o.paragraphs[i].text;
        const at = words.value ? text.indexOf(words.value) : 0;
        if (at < 0) throw new Error("Those words are not in that paragraph. Check the spelling and the paragraph.");
        const start = chars(text.slice(0, at)).length;
        found = { paragraph: i, start, end: start + chars(words.value).length, quote: words.value };
      } },
      { label: "Cancel", run: () => undefined },
    ]);
    return found;
  }
  async function passage(): Promise<Sel | null> {
    return last ?? (await askPassage());
  }

  // ---------------------------------------------------------------- keys and clicks on the paper
  o.viewer.addEventListener("keydown", (e) => {
    if (!root.isConnected || !root.offsetWidth || popover?.contains(e.target as Node) || (e.target as HTMLElement).closest?.("input, textarea, select, button, [contenteditable]")) return;
    const s = current();
    if (e.ctrlKey && e.altKey && (e.key === "m" || e.key === "M")) {
      e.preventDefault();
      openComment();
      return;
    }
    if (e.ctrlKey && !e.altKey && (e.key === "z" || e.key === "Z")) {
      const id = made.pop();
      const m = marks.find((x) => x.id === id);
      if (!m) return;
      e.preventDefault();
      void remove(m);
      return;
    }
    if (!s || e.ctrlKey || e.altKey || e.metaKey) return;
    if ((e.key === "Delete" || e.key === "Backspace") && s.end > s.start) {
      e.preventDefault();
      save({ ...blank(s), replacement: "" }, true).then(() => status(`Deleted “${shorten(words(s))}”, as a tracked change. Ctrl+Z takes it back.`), fail);
      return;
    }
    // A typed character starts an edit: it replaces the selected words, or is inserted at the point clicked. Space only with words selected.
    if (e.key.length === 1 && (e.key !== " " || s.end > s.start)) {
      e.preventDefault();
      openBox("edit", s, e.key, null);
    }
  }, { signal: off.signal });
  root.addEventListener("click", (e) => {
    const hit = (e.target as HTMLElement).closest<HTMLElement>("[data-marks]") ?? pages?.at(e.clientX, e.clientY);
    if (!hit || getSelection()?.toString()) return;
    const id = hit.dataset.marks!.split(" ")[0];
    const edit = marks.find((m) => String(m.id) === id && isEdit(m));
    if (edit) return changeMark(edit);
    const b = root.querySelector<HTMLElement>(`#bubble-${id}`);
    b?.focus();
    b?.scrollIntoView({ block: "nearest" });
  });

  root.addEventListener("focusin", (e) => {
    const on = (e.target as HTMLElement).closest<HTMLElement>("[data-edit]");
    if (!on) return;
    root.querySelectorAll<HTMLElement>('[data-edit][tabindex="0"]').forEach((x) => (x.tabIndex = -1));
    on.tabIndex = 0;
  });
  root.addEventListener("keydown", (e) => {
    const on = (e.target as HTMLElement).closest<HTMLElement>("[data-edit]");
    if (!on || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
    if (e.key === "Enter" || e.key === " ") {
      const m = marks.find((x) => String(x.id) === on.dataset.edit);
      if (m) changeMark(m);
    } else if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
      const all = [...root.querySelectorAll<HTMLElement>("[data-edit]")];
      const next = all[all.indexOf(on) + (e.key === "ArrowRight" ? 1 : -1)];
      if (next) {
        next.focus({ preventScroll: true });
        next.scrollIntoView({ block: "nearest" });
      } else status(e.key === "ArrowRight" ? "This is the last edit." : "This is the first edit.");
    } else return;
    e.preventDefault();
    e.stopPropagation();
  });

  function openComment(): void {
    void passage().then((s) => s && openBox("comment", s, "", null));
  }
  function openEdit(): void {
    void passage().then((s) => s && openBox("edit", s, s.quote, null));
  }

  if (!pages) draw();
  return {
    el: root,
    selection: () => last,
    async commentWith(c: Comment) {
      const s = last ?? (await askPassage());
      if (!s) return false;
      try {
        await save({ ...blank(s), note: c.text, commentId: c.id }, true);
        status(`Put ${c.code ? "/" + c.code : c.title ? `“${c.title}”` : "the comment"} on “${shorten(words(s) || "the paper")}”.`);
        return true;
      } catch (e) {
        fail(e);
        return false;
      }
    },
    async place(s, what) {
      await save({ ...blank(s), note: what.note ?? "", commentId: what.commentId ?? null, replacement: what.replacement ?? null }, true);
    },
    show(paragraph, start, end) {
      if (pages) {
        const r = pages.range({ paragraph, start: start ?? 0, end: end ?? start ?? 0 });
        if (!r) return status("Those words could not be found on the page. Words only shows them.");
        const sel = getSelection();
        sel?.removeAllRanges();
        sel?.addRange(r);
        r.startContainer.parentElement?.scrollIntoView({ block: "center" });
        return;
      }
      const para = root.querySelector<HTMLElement>(`[data-para="${paragraph}"]`);
      if (!para) return;
      const r = start !== null && end !== null ? rangeFor(para, start, end) : rangeFor(para, 0, 0);
      const sel = getSelection();
      sel?.removeAllRanges();
      sel?.addRange(r);
      para.scrollIntoView({ block: "center" });
    },
    openComment,
    openEdit,
    counts: () => ({ comments: marks.filter(hasNote).length, edits: marks.filter(isEdit).length }),
    places: () => (pages ? pages.places(marks) : null),
    fit: refit,
    busy: () => popover !== null,
    words,
    where,
    rename() {
      maskAll();
      pages?.cover();
      draw();
      popover?.querySelector<RichBox>(".rich-box")?.recover();
    },
    hidden: () => (pages ? pages.covered() : seen.reduce((n, t) => n + (t.match(/█+(\s+█+)*/g)?.length ?? 0), 0)),
    close() {
      off.abort();
      resized.disconnect();
      closePopover();
      pages?.close();
    },
    step,
    async placeAll(items) {
      let added = 0;
      try {
        for (const { paragraph, start, end, comment } of items) {
          if (marks.some((m) => m.paragraph === paragraph && m.start === start && m.end === end && m.note === comment.text)) continue;
          const quote = chars(o.paragraphs[paragraph]?.text ?? "").slice(start, end).join("");
          const saved = await api.markSave({ ...blank({ paragraph, start, end, quote }), note: comment.text, commentId: comment.id });
          marks.push(saved);
          made.push(saved.id!);
          added++;
        }
      } finally {
        draw();
      }
      return added;
    },
  };
}
