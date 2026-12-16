// SPDX-License-Identifier: Apache-2.0
// The box comments are typed in: like a plain text box, with bold (Ctrl+B) and italic (Ctrl+I) shown as they will look. It answers to the
// same names as a text box (value, selectionStart, setSelectionRange, "input" events); `value` is the comment as stored (rich.ts), and
// places in it are counted in its words.

import { cut, joined, pasted, plainText, spansOf, tagged, type Span } from "./rich.ts";
import { h } from "./ui.ts";

export interface RichBox extends HTMLDivElement {
  /** The comment as stored. Setting it does not send an "input" event. */
  value: string;
  readonly words: string;
  readonly selectionStart: number;
  readonly selectionEnd: number;
  setSelectionRange(start: number, end: number): void;
  /** Puts a stored comment in place of the words between two places, with the caret after it. */
  insert(start: number, end: number, text: string): void;
}

/** A comment for reading, with its bold and italic words. */
export function richNodes(spans: Span[] | string): Node[] {
  return (typeof spans === "string" ? spansOf(spans) : spans).map((s) => {
    const t: Node = document.createTextNode(s.text);
    const i = s.italic ? h("em", {}, t) : t;
    return s.bold ? h("strong", {}, i) : i;
  });
}

const BLOCK = /^(P|DIV|LI|UL|OL|TR|TABLE|H[1-6]|BLOCKQUOTE|PRE)$/;

/** What some page content says and how it looks, read from its own tags and styles. `stop` ends the reading at a place in it. */
function read(root: Node, stop?: { node: Node; offset: number }): Span[] {
  const out: Span[] = [];
  let done = false;
  const walk = (n: Node, bold: boolean, italic: boolean): void => {
    if (done) return;
    if (n.nodeType === Node.TEXT_NODE) {
      const text = n.textContent ?? "";
      if (stop?.node === n) done = true;
      out.push({ text: done ? text.slice(0, stop!.offset) : text, bold, italic });
      return;
    }
    if (n !== root && !(n instanceof Element)) return;
    if (n instanceof Element) {
      if (/^(STYLE|SCRIPT|TITLE|META)$/i.test(n.tagName)) return;
      if (n.tagName === "BR") return void out.push({ text: "\n", bold, italic });
      if (n !== root) {
        const css = (n as HTMLElement).style;
        if (/^(B|STRONG)$/.test(n.tagName)) bold = true;
        if (/^(I|EM|CITE)$/.test(n.tagName)) italic = true;
        if (css?.fontWeight) bold = css.fontWeight === "bold" || css.fontWeight === "bolder" || Number(css.fontWeight) >= 600;
        if (css?.fontStyle) italic = css.fontStyle !== "normal";
        if (BLOCK.test(n.tagName) && out.some((s) => s.text) && !out[out.length - 1].text.endsWith("\n")) out.push({ text: "\n", bold: false, italic: false });
      }
    }
    const kids = [...n.childNodes];
    for (let i = 0; i <= kids.length && !done; i++) {
      if (stop?.node === n && stop.offset === i) done = true;
      else if (kids[i]) walk(kids[i], bold, italic);
    }
  };
  walk(root, false, false);
  return joined(out);
}

const escaped = (t: string) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** `rows` is the height it starts with; it grows with what is typed. */
export function richBox(attrs: Record<string, string | number | null | undefined> = {}): RichBox {
  const { rows = 2, ...rest } = attrs;
  const box = h("div", { ...rest, class: "rich-box", contenteditable: "true", role: "textbox", "aria-multiline": "true", spellcheck: "true", "aria-keyshortcuts": "Control+B Control+I" }) as unknown as RichBox;
  box.style.setProperty("--rows", String(rows));
  let start = 0;
  let end = 0;
  /** The comment as it was put in, given back to the letter for as long as nothing in the box has changed. */
  let given = { stored: "", shown: "" };

  // A line break at the very end shows only when something follows it, so one more is kept there and left out on reading.
  const spans = (): Span[] => {
    const all = read(box);
    const n = all.reduce((sum, s) => sum + s.text.length, 0);
    return all[all.length - 1]?.text.endsWith("\n") ? cut(all, 0, n - 1) : all;
  };
  const length = () => spans().reduce((n, s) => n + s.text.length, 0);
  const fill = (text: string) => {
    const shown = joined(spansOf(text.replace(/\r\n?/g, "\n")));
    box.replaceChildren(...shown.map((s) => {
      const t: Node = document.createTextNode(s.text);
      const i = s.italic ? h("i", {}, t) : t;
      return s.bold ? h("b", {}, i) : i;
    }));
    if (shown[shown.length - 1]?.text.endsWith("\n")) box.append("\n");
    given = { stored: text, shown: tagged(spans()) };
  };
  const placeOf = (node: Node, offset: number) => Math.min(length(), read(box, { node, offset }).reduce((n, s) => n + s.text.length, 0));
  const note = () => {
    const sel = getSelection();
    if (!sel?.rangeCount || !box.contains(sel.anchorNode)) return;
    const r = sel.getRangeAt(0);
    start = placeOf(r.startContainer, r.startOffset);
    end = r.collapsed ? start : placeOf(r.endContainer, r.endOffset);
  };
  /** The spot in the page for a place in the words. */
  const spot = (at: number): [Node, number] => {
    const walker = document.createTreeWalker(box, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
    let left = at;
    let last: Text | null = null;
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      if (n instanceof Text) {
        if (left <= n.length) return [n, left];
        left -= n.length;
        last = n;
      } else if (n.nodeName === "BR") {
        if (left === 0) return [n.parentNode!, [...n.parentNode!.childNodes].indexOf(n as ChildNode)];
        left -= 1;
      }
    }
    return last ? [last, last.length] : [box, box.childNodes.length];
  };
  const show = () => {
    const r = document.createRange();
    r.setStart(...spot(start));
    r.setEnd(...spot(end));
    const sel = getSelection();
    sel?.removeAllRanges();
    sel?.addRange(r);
  };

  Object.defineProperties(box, {
    value: {
      get: () => {
        const now = tagged(spans());
        return now === given.shown ? given.stored : now;
      },
      set: (text: string) => {
        fill(text);
        start = end = length();
        if (document.activeElement === box) show();
      },
    },
    words: { get: () => spans().map((s) => s.text).join("") },
    selectionStart: { get: () => (note(), start) },
    selectionEnd: { get: () => (note(), end) },
  });
  box.setSelectionRange = (a, b) => {
    start = Math.min(a, length());
    end = Math.min(Math.max(a, b), length());
    if (document.activeElement === box) show();
  };
  box.insert = (a, b, text) => {
    const now = spans();
    const whole = a === 0 && b >= length();
    const add = text.replace(/\r\n?/g, "\n");
    // Alone in the box, a library comment is kept to the letter.
    box.value = whole ? text : tagged([...cut(now, 0, a), ...spansOf(add), ...cut(now, b)]);
    box.setSelectionRange(a + plainText(add).length, a + plainText(add).length);
  };

  let pointer = false;
  box.addEventListener("pointerdown", () => {
    pointer = true;
    setTimeout(() => (pointer = false), 0);
  });
  // Coming back by keyboard or by a button, the caret is where it was left.
  box.addEventListener("focus", () => {
    if (!pointer) show();
  });
  box.addEventListener("blur", () => box.dispatchEvent(new Event("look")));
  const seen = () => {
    if (!box.isConnected) return;
    if (document.activeElement !== box) return;
    note();
    box.dispatchEvent(new Event("look"));
  };
  // The page hears of the caret only while the box has it, so a box that is gone leaves nothing behind.
  box.addEventListener("focus", () => document.addEventListener("selectionchange", seen));
  box.addEventListener("blur", () => document.removeEventListener("selectionchange", seen));

  box.addEventListener("keydown", (e) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return;
    const k = e.key.toLowerCase();
    if (k !== "b" && k !== "i") return;
    e.preventDefault();
    e.stopPropagation();
    format(box, k === "b" ? "bold" : "italic");
  });
  box.addEventListener("beforeinput", (e) => {
    // Bold and italic are the only looks a comment keeps.
    if (e.inputType.startsWith("format") && e.inputType !== "formatBold" && e.inputType !== "formatItalic") e.preventDefault();
    if (e.inputType === "insertParagraph") {
      e.preventDefault();
      document.execCommand("insertLineBreak");
    }
  });
  const take = (e: Event, data: DataTransfer | null) => {
    e.preventDefault();
    const plain = (data?.getData("text/plain") ?? "").replace(/\r\n?/g, "\n");
    if (!plain) return;
    const html = data?.getData("text/html") ?? "";
    // Read without running or loading anything in it.
    const styled = html ? read(new DOMParser().parseFromString(html, "text/html").body) : [];
    const look = pasted(plain, styled).map((s) => {
      const t = escaped(s.text).replace(/\n/g, "<br>");
      const i = s.italic ? `<i>${t}</i>` : t;
      return s.bold ? `<b>${i}</b>` : i;
    }).join("");
    document.execCommand("insertHTML", false, look);
  };
  box.addEventListener("paste", (e) => take(e, e.clipboardData));
  box.addEventListener("drop", (e) => {
    const at = (document as Document & { caretRangeFromPoint?(x: number, y: number): Range | null }).caretRangeFromPoint?.(e.clientX, e.clientY);
    if (at && box.contains(at.startContainer)) {
      box.focus();
      const sel = getSelection();
      sel?.removeAllRanges();
      sel?.addRange(at);
    }
    take(e, e.dataTransfer);
  });
  return box;
}

/** Turns bold or italic on or off for the selected words, or for what is typed next. The browser's own command, so Ctrl+Z takes it back. */
function format(box: RichBox, what: "bold" | "italic"): void {
  if (document.activeElement !== box) box.focus();
  document.execCommand("styleWithCSS", false, "false");
  document.execCommand(what);
  box.dispatchEvent(new Event("look"));
}

/** Bold and Italic buttons for a box. They are out of the Tab order: from the keyboard, Ctrl+B and Ctrl+I do the same. */
export function formatButtons(box: RichBox): HTMLElement {
  const name = box.getAttribute("aria-label");
  const one = (what: "bold" | "italic", key: string, sign: HTMLElement) => {
    const label = `${what === "bold" ? "Bold" : "Italic"} (Ctrl+${key})`;
    const b = h("button", { type: "button", class: "small format", tabindex: "-1", title: label, "aria-label": name ? `${label}, ${name}` : label, "aria-pressed": "false" }, sign);
    // The box keeps its selection while the button is pressed.
    b.addEventListener("mousedown", (e) => e.preventDefault());
    b.addEventListener("click", () => format(box, what));
    box.addEventListener("look", () => b.setAttribute("aria-pressed", String(document.activeElement === box && document.queryCommandState(what))));
    return b;
  };
  return h("span", { class: "format-buttons", role: "group", "aria-label": "Format" }, one("bold", "B", h("b", {}, "B")), one("italic", "I", h("i", {}, "I")));
}
