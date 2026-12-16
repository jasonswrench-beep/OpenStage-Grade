// SPDX-License-Identifier: Apache-2.0
// Bold and italic in comments. A comment is kept as its words with <b>, </b>, <i> and </i> around the bold and italic ones, so a comment
// without any is stored exactly as it was typed. A tag counts only as half of a pair; anything else is words. src-tauri/src/rich.rs
// follows the same rules for PDF, Word and grade files. Kept free of the DOM so tests can run it in Node.

export interface Span { text: string; bold: boolean; italic: boolean }

/** Joins neighbours that look alike and drops empty ones. */
export function joined(spans: Span[]): Span[] {
  const out: Span[] = [];
  for (const s of spans) {
    const last = out[out.length - 1];
    if (!s.text) continue;
    if (last && last.bold === s.bold && last.italic === s.italic) last.text += s.text;
    else out.push({ ...s });
  }
  return out;
}

/** The stretches of a comment that look alike, in order. Their texts together are the words of the comment. */
export function spansOf(text: string): Span[] {
  const out: Span[] = [];
  let bold = false;
  let italic = false;
  let from = 0;
  for (const m of text.matchAll(/<(\/?)([bi])>/g)) {
    const closing = m[1] === "/";
    const on = m[2] === "b" ? bold : italic;
    if (closing !== on || (!closing && !text.includes(`</${m[2]}>`, m.index))) continue;
    out.push({ text: text.slice(from, m.index), bold, italic });
    from = m.index + m[0].length;
    if (m[2] === "b") bold = !bold;
    else italic = !italic;
  }
  out.push({ text: text.slice(from), bold, italic });
  return joined(out);
}

/** The spans written back as one comment. Italic always stands inside bold. */
export function tagged(spans: Span[]): string {
  let out = "";
  let bold = false;
  let italic = false;
  for (const s of [...joined(spans), { text: "", bold: false, italic: false }]) {
    if (italic && (!s.italic || s.bold !== bold)) {
      out += "</i>";
      italic = false;
    }
    if (s.bold !== bold) out += (bold = s.bold) ? "<b>" : "</b>";
    if (s.italic && !italic) {
      out += "<i>";
      italic = true;
    }
    out += s.text;
  }
  return out;
}

/** The words alone. */
export const plainText = (text: string): string => (text.includes("<") ? spansOf(text).map((s) => s.text).join("") : text);

/** The part of some spans between two places, counted in their words. */
export function cut(spans: Span[], start: number, end = Infinity): Span[] {
  let at = 0;
  return joined(spans.map((s) => {
    const from = at;
    at += s.text.length;
    return { ...s, text: s.text.slice(Math.max(0, start - from), Math.max(0, end - from)) };
  }));
}

/** Other words of the same length, in a comment's bold and italic: the comment with its names covered. */
export function dressed(text: string, words: string): Span[] {
  let at = 0;
  return spansOf(text).map((s) => ({ ...s, text: words.slice(at, (at += s.text.length)) }));
}

/**
 * Pasted words with the bold and italic they had where they were copied. `plain` is what was copied as plain text and is kept to the
 * letter; `styled` is the same passage as formatted text, whose spaces and line breaks may differ. When the two hold different letters,
 * the words come in plain.
 */
export function pasted(plain: string, styled: Span[]): Span[] {
  const looks = styled.flatMap((s) => Array.from(s.text.replace(/\s/g, ""), (c) => ({ c, bold: s.bold, italic: s.italic })));
  const letters = Array.from(plain);
  const solid = letters.filter((c) => !/\s/.test(c));
  if (solid.length !== looks.length || solid.some((c, i) => c !== looks[i].c)) return joined([{ text: plain, bold: false, italic: false }]);
  let i = 0;
  return joined(letters.map((c) => {
    if (!/\s/.test(c)) return { text: c, bold: looks[i].bold, italic: looks[i++].italic };
    // A space between two italic words is italic too; one at the edge is not.
    const [a, b] = [looks[i - 1], looks[i]];
    return { text: c, bold: !!a?.bold && !!b?.bold, italic: !!a?.italic && !!b?.italic };
  }));
}
