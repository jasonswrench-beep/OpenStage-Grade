// SPDX-License-Identifier: Apache-2.0
// Where each letter of a PDF page is drawn, worked out from the page's drawing steps as pdf.js gives them. The words laid over a page for
// selecting are only close to the letters under them, which is not enough when a name must be wholly gone from a saved copy.

import { letters } from "./match.ts";

type Matrix = [number, number, number, number, number, number];
/** A letter and the box it is drawn in, in the page's own units: left, bottom, right, top. */
export interface Drawn { c: string; box: [number, number, number, number] }
/** What is needed of a font. */
export interface FontShape { fontMatrix?: number[] | null; vertical?: boolean }
interface Glyph { unicode: string; width: number; isSpace: boolean }

const times = (m: Matrix, n: ArrayLike<number>): Matrix => [
  m[0] * n[0] + m[2] * n[1], m[1] * n[0] + m[3] * n[1],
  m[0] * n[2] + m[2] * n[3], m[1] * n[2] + m[3] * n[3],
  m[0] * n[4] + m[2] * n[5] + m[4], m[1] * n[4] + m[3] * n[5] + m[5],
];
const listed = (args: unknown[]) => (typeof args[0] === "number" ? args : args[0]) as ArrayLike<number>;

/** Every letter drawn on a page, in drawing order. Letters written top to bottom are left out, so whoever asks must allow for missing ones. */
export function drawnLetters(list: { fnArray: ArrayLike<number>; argsArray: ArrayLike<unknown[] | null> }, ops: Record<string, number>, fontOf: (name: string) => FontShape): Drawn[] {
  const out: Drawn[] = [];
  let s = { ctm: [1, 0, 0, 1, 0, 0] as Matrix, tm: [1, 0, 0, 1, 0, 0] as Matrix, x: 0, y: 0, lineX: 0, lineY: 0, leading: 0, size: 0, turn: 1, font: {} as FontShape, gap: 0, wordGap: 0, across: 1, rise: 0 };
  const kept: (typeof s)[] = [];
  const move = (x: number, y: number) => {
    s.x = s.lineX += x;
    s.y = s.lineY += y;
  };
  const setFont = (name: string, size: number) => {
    s.font = fontOf(name);
    s.size = Math.abs(size);
    s.turn = size < 0 ? -1 : 1;
  };
  for (let i = 0; i < list.fnArray.length; i++) {
    const a = (list.argsArray[i] ?? []) as any[];
    switch (list.fnArray[i]) {
      case ops.save: case ops.beginGroup: kept.push({ ...s }); break;
      case ops.restore: case ops.endGroup: case ops.paintFormXObjectEnd: s = kept.pop() ?? s; break;
      case ops.paintFormXObjectBegin:
        kept.push({ ...s });
        if (a[0]) s.ctm = times(s.ctm, a[0]);
        break;
      case ops.transform: s.ctm = times(s.ctm, listed(a)); break;
      case ops.beginText: s.tm = [1, 0, 0, 1, 0, 0]; s.x = s.y = s.lineX = s.lineY = 0; break;
      case ops.setTextMatrix: s.tm = Array.from(listed(a)) as Matrix; s.x = s.y = s.lineX = s.lineY = 0; break;
      case ops.setCharSpacing: s.gap = a[0]; break;
      case ops.setWordSpacing: s.wordGap = a[0]; break;
      case ops.setHScale: s.across = a[0] / 100; break;
      case ops.setLeading: s.leading = -a[0]; break;
      case ops.setTextRise: s.rise = a[0]; break;
      case ops.setFont: setFont(a[0], a[1]); break;
      case ops.setGState: for (const [k, v] of a[0] ?? []) if (k === "Font") setFont(v[0], v[1]); break;
      case ops.moveText: move(a[0], a[1]); break;
      case ops.setLeadingMoveText: s.leading = a[1]; move(a[0], a[1]); break;
      case ops.nextLine: move(0, s.leading); break;
      case ops.showText: {
        if (s.font.vertical) break;
        const m = times(s.ctm, s.tm);
        const wide = s.size * (s.font.fontMatrix?.[0] ?? 0.001);
        for (const g of a[0] as (Glyph | number)[]) {
          if (typeof g === "number") {
            s.x -= (g * s.size * s.across * s.turn) / 1000;
            continue;
          }
          const ink = g.width * wide * s.across * s.turn;
          const [l, r, b, t] = [s.x, s.x + ink, s.y + s.rise - 0.27 * s.size, s.y + s.rise + 0.98 * s.size];
          const at = [[l, b], [r, b], [l, t], [r, t]].map(([x, y]) => [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]);
          const [xs, ys] = [at.map((p) => p[0]), at.map((p) => p[1])];
          const box: Drawn["box"] = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
          for (const c of letters(g.unicode ?? "", "points")) out.push({ c: c.c, box });
          s.x += ink + ((g.isSpace ? s.wordGap : 0) + s.gap) * s.across;
        }
        break;
      }
    }
  }
  return out;
}
