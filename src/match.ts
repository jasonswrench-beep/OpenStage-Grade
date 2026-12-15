// SPDX-License-Identifier: Apache-2.0
// Matching a paper's paragraphs to the words on its pages. The two are nearly the same letters in the same order, but the pages also
// have headers, page numbers and list numbers, and spacing, ligatures and capitals can differ. So only letters are compared, and after
// a difference the match is taken up again at the next stretch that agrees.

/** One letter, and where it stands in its text. */
export interface Letter { c: string; start: number; end: number }

/** A text's letters without spaces, in plain lower case. Places are counted in code points, or in the units a page's text uses. */
export function letters(text: string, count: "points" | "units"): Letter[] {
  const out: Letter[] = [];
  let at = 0;
  for (const ch of text) {
    const size = count === "units" ? ch.length : 1;
    const plain = ch.normalize("NFKC").toLowerCase()
      .replace(/[\s­​-‏⁠﻿]/g, "")
      .replace(/[‐-‒−]/g, "-")
      .replace(/[‘’]/g, "'")
      .replace(/[“”]/g, '"');
    for (const c of plain) out.push({ c, start: at, end: at + size });
    at += size;
  }
  return out;
}

/** For each letter of `a`, the place of the same letter in `b`, or -1. */
export function align(a: string[], b: string[]): Int32Array {
  const out = new Int32Array(a.length).fill(-1);
  const used = new Uint8Array(b.length);
  // Letters that are more than one unit long would put places out, so each stands for one unit.
  const one = (x: string[]) => x.map((c) => (c.length === 1 ? c : "￿")).join("");
  const [from, to] = [one(a), one(b)];
  const RUN = 10;
  let i = 0;
  let j = 0;
  while (i < a.length) {
    if (j < b.length && from[i] === to[j] && !used[j]) {
      out[i] = j;
      used[j] = 1;
      i++;
      j++;
      continue;
    }
    // Look for the nearest place where a stretch agrees again: a little further on in the paper, and near in the pages.
    let best: { i: number; j: number; cost: number } | null = null;
    for (let d = 0; d <= 60 && i + d < a.length; d++) {
      if (best && d >= best.cost) break;
      const run = from.slice(i + d, i + d + RUN);
      if (run.length < Math.min(RUN, 4)) break;
      const at = to.indexOf(run, j);
      if (at >= 0 && at - j < 4000 && !used[at]) {
        const cost = d + (at - j);
        if (!best || cost < best.cost) best = { i: i + d, j: at, cost };
      }
    }
    if (!best) {
      // Out of order on the page (a table or a text box): take it from anywhere not yet matched.
      const run = from.slice(i, i + RUN * 2);
      let at = run.length >= RUN ? to.indexOf(run) : -1;
      while (at >= 0 && used[at]) at = to.indexOf(run, at + 1);
      if (at >= 0) best = { i, j: at, cost: 0 };
    }
    if (!best) {
      i++;
      continue;
    }
    i = best.i;
    j = best.j;
  }
  return out;
}
