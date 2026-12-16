// SPDX-License-Identifier: Apache-2.0
// Finding names on a paper so the grading screen can cover them. Nothing here changes a file: it only says which letters to cover.
//
// A student's full name (either order, with or without middle names), email, ID and username are covered wherever they stand, and so are
// their classmates'. One part of the student's name alone is covered only in the opening lines (the title page) and in page headers and
// footers, because in the body it is as likely to be an author the student cites. Words the instructor chose to hide are covered everywhere.
//
// No finder catches every name: a nickname, a misspelling or a name in a picture is missed. The screen says so.

import type { Student } from "./api.ts";
import { letters } from "./match.ts";

/** Where the words stand: the opening lines or a header, the body, or something the instructor wrote. */
export type Where = "top" | "body" | "note";

/** One letter of a text. `loose`: it may begin a word. `upper`: it is a capital. */
export interface Glyph { c: string; loose: boolean; upper: boolean; where: Where }

/** What stands in for each covered letter in text. */
export const COVER = "█";
/** What a screen reader is told in its place. */
export const COVERED = "[name hidden]";
/** What stands in its place in a copy saved without names. */
export const REMOVED = "[name removed]";

export const plain = (s: string) => s.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase().replace(/[^\p{L}\p{N}@]/gu, "");
/** Parts of surnames that are ordinary words on their own. */
const SMALL = new Set(["de", "da", "di", "do", "dos", "del", "della", "der", "den", "des", "du", "la", "le", "el", "al", "bin", "ibn", "van", "von", "jr", "sr", "ii", "iii", "iv", "and", "the", "of"]);

interface Term {
  text: string;
  /** Where a word of the term begins; a short term must have its words apart, so "Bo Li" is not found in "bolivia". */
  joints: number[];
  where: Where[];
  /** Only with a capital: one part of a name can also be an ordinary word (Will, May, Grace). */
  capital: boolean;
}

const words = (s: string) => s.split(/[\s,]+/).map(plain).filter(Boolean);

export function nameOf(s: Student): { first: string[]; last: string[] } {
  let first = words(s.firstName);
  let last = words(s.lastName);
  if (!first.length || !last.length) {
    const comma = s.name.includes(",") ? s.name : s.sortName.includes(",") ? s.sortName : "";
    if (comma) {
      const [l, f] = comma.split(",", 2);
      first = words(f);
      last = words(l);
    } else {
      const all = words(s.name);
      last = all.slice(-1);
      first = all.slice(0, -1);
    }
  }
  return { first, last };
}

function phrase(parts: string[], where: Where[], capital = false): Term {
  const joints: number[] = [];
  let at = 0;
  for (const p of parts) {
    if (at) joints.push(at);
    at += p.length;
  }
  return { text: parts.join(""), joints, where, capital };
}

const ALL: Where[] = ["top", "body", "note"];

/** What identifies a student anywhere: the full name in either order, email, ID and username. */
function fullTerms(s: Student): Term[] {
  const { first, last } = nameOf(s);
  const out: Term[] = [];
  if (first.length && last.length) {
    const firsts = [first, first.slice(0, 1)];
    const lasts = [last, ...(last.length > 1 ? last.filter((x) => !SMALL.has(x) && x.length > 1).map((x) => [x]) : [])];
    for (const f of firsts) for (const l of lasts) out.push(phrase([...f, ...l], ALL), phrase([...l, ...f], ALL));
  }
  const shown = words(s.name);
  if (shown.length > 1) out.push(phrase(shown, ALL));
  if (s.email.includes("@")) out.push(phrase([plain(s.email)], ALL));
  const names = new Set([...first, ...last]);
  for (const id of [s.sisId, s.username, s.lmsId]) {
    const t = plain(id);
    // A short number could be a year or a score, and a username that is only a surname would cover the authors cited.
    if (t.length >= 5 && !names.has(t) && !/^(19|20)\d\d$/.test(t)) out.push(phrase([t], ALL));
  }
  return out;
}

export class NameFinder {
  private terms: Term[] = [];
  private chosen: Term[] = [];
  private first = "";
  private lasts: string[] = [];
  private parts = new Set<string>();

  constructor(student: Student, classmates: Student[], hidden: string[] = []) {
    const { first, last } = nameOf(student);
    const own = [...first, ...last].filter((x) => x.length > 1 && !SMALL.has(x));
    this.parts = new Set(own);
    this.first = first[0] ?? "";
    this.lasts = last.filter((x) => x.length > 1 && !SMALL.has(x));
    this.terms = fullTerms(student);
    for (const p of own) this.terms.push(phrase([p], ["top"], true));
    // A note to a student often opens with the first name.
    if (this.first.length > 1) this.terms.push(phrase([this.first], ["note"], true));
    for (const c of classmates) if (c.id !== student.id) this.terms.push(...fullTerms(c));
    const seen = new Set<string>();
    this.terms = this.terms.filter((t) => {
      const key = `${t.text} ${t.where} ${t.joints}`;
      return t.text.length > 1 && !seen.has(key) && !!seen.add(key);
    });
    this.setHidden(hidden);
  }

  /** The words the instructor chose to hide on this paper. */
  setHidden(hidden: string[]): void {
    this.chosen = hidden.map((t) => phrase(words(t), ALL)).filter((t) => t.text.length > 0);
  }

  /** The stretches of letters to cover, as [from, to) places in `g`, in order and not overlapping. */
  find(g: Glyph[]): [number, number][] {
    // Compared letter by letter, without spaces, punctuation or accents.
    const at: number[] = [];
    const loose: boolean[] = [];
    let text = "";
    let gap = true;
    g.forEach((x, i) => {
      const p = plain(x.c);
      if (x.loose) gap = true;
      if (!p) {
        // An accent standing alone is part of its letter; anything else left out ends a word.
        if (!/^\p{M}+$/u.test(x.c)) gap = true;
        return;
      }
      for (const u of p) {
        if (u.length > 1) continue;
        at.push(i);
        loose.push(gap);
        text += u;
        gap = false;
      }
    });
    const starts = (i: number) => i >= text.length || loose[i];
    const found: [number, number][] = [];
    for (const t of [...this.terms, ...this.chosen]) {
      for (let i = text.indexOf(t.text); i >= 0; i = text.indexOf(t.text, i + 1)) {
        const x = g[at[i]];
        if (!starts(i) || !starts(i + t.text.length) || !t.where.includes(x.where) || (t.capital && !x.upper)) continue;
        if (t.text.length < 8 && !t.joints.every((j) => loose[i + j])) continue;
        found.push([i, i + t.text.length]);
      }
    }
    // First name, then one or two middle names or initials, then surname. In the body only initials count, so "Ada and Lovelace" is left.
    if (this.first) {
      for (let i = text.indexOf(this.first); i >= 0; i = text.indexOf(this.first, i + 1)) {
        let j = i + this.first.length;
        if (!starts(i) || !starts(j) || !g[at[i]].upper) continue;
        const top = g[at[i]].where === "top";
        for (let n = 0; n < 2 && j < text.length; n++) {
          const from = j;
          if (!g[at[from]].upper) break;
          j++;
          while (j < text.length && !loose[j]) j++;
          if (!top && j - from > 1) break;
          const last = this.lasts.find((l) => text.startsWith(l, j) && starts(j + l.length));
          if (last) {
            found.push([i, j + last.length]);
            break;
          }
        }
      }
    }
    found.sort((a, b) => a[0] - b[0] || b[1] - a[1]);
    const out: [number, number][] = [];
    for (const [a, b] of found) {
      const last = out[out.length - 1];
      const [from, to] = [at[a], at[b - 1] + 1];
      if (last && from <= last[1]) last[1] = Math.max(last[1], to);
      else out.push([from, to]);
    }
    return out;
  }

  /** How many times one part of the student's name still shows: left because it may be an author the paper cites. `hide` is what is hidden. */
  left(g: Glyph[], hide: Uint8Array): number {
    const any = new NameFinder({ name: "", firstName: "", lastName: "", sortName: "", email: "", sisId: "", username: "", lmsId: "" } as unknown as Student, []);
    any.terms = [...this.parts].map((p) => phrase([p], ALL, true));
    return any.find(g).filter(([a, b]) => hide.subarray(a, b).some((x) => !x)).length;
  }

  /** A text with its names replaced by words that say so, for a copy without names. */
  strip(text: string, where: Where): { text: string; removed: number; left: number } {
    const cs = Array.from(this.mask(text, where));
    let out = "";
    let removed = 0;
    for (let i = 0; i < cs.length; i++) {
      if (cs[i] !== COVER) {
        out += cs[i];
        continue;
      }
      // The words of one name are one place.
      while (cs[i + 1] === COVER || (/\s/.test(cs[i + 1] ?? "") && cs[i + 2] === COVER)) i++;
      out += REMOVED;
      removed++;
    }
    const g = glyphs(out, where).map((x) => x.glyph);
    return { text: out, removed, left: this.left(g, new Uint8Array(g.length)) };
  }

  /** In the opening lines, a short line that gives an author ("By Kate Lovelace", "Name: K. Lovelace"): the part to cover, in characters. */
  authorLine(text: string): [number, number] | null {
    const cs = Array.from(text);
    if (cs.length > 80) return null;
    const label = /^\s*(?:by|name|author|student|student name|written by|prepared by|submitted by)\s*:\s*(?=\S)/i.exec(text) ?? /^\s*(?:written by|prepared by|submitted by|by)\s+/i.exec(text);
    const from = label ? Array.from(label[0]).length : cs.length - Array.from(text.trimStart()).length;
    const rest = cs.slice(from).join("").trimEnd();
    const ws = rest.split(/\s+/).filter(Boolean);
    if (!ws.length || ws.length > 5) return null;
    // Without a label and colon, the line must be nothing but a name: every word a capital and, without "by", one of them the student's.
    const capitals = ws.every((w) => /^\p{Lu}[\p{L}\p{M}.'’-]*,?$/u.test(w));
    const own = ws.some((w) => w.split("-").some((p) => this.parts.has(plain(p))) || this.parts.has(plain(w)));
    return label?.[0].includes(":") || (capitals && (label || own)) ? [from, from + Array.from(rest).length] : null;
  }

  /** A text with its names covered, letter for letter, so places in it stay the same. */
  mask(text: string, where: Where): string {
    const cs = Array.from(text);
    const g = glyphs(text, where);
    const cover = (from: number, to: number) => {
      for (let i = from; i < to; i++) if (!/\s/.test(cs[i])) cs[i] = COVER;
    };
    for (const [a, b] of this.find(g.map((x) => x.glyph))) cover(g[a].at, g[b - 1].at + 1);
    if (where === "top") {
      const line = this.authorLine(text);
      if (line) cover(...line);
    }
    return cs.join("");
  }
}

/** A text's letters with the character each stands at. */
export function glyphs(text: string, where: Where): { glyph: Glyph; at: number }[] {
  const cs = Array.from(text);
  let end = 0;
  return letters(text, "points").map((l) => {
    const glyph = { c: l.c, loose: l.start !== end || l.start === 0, upper: isUpper(cs[l.start]), where };
    end = l.end;
    return { glyph, at: l.start };
  });
}

export const isUpper = (c: string) => c !== c.toLowerCase();

/** How many opening paragraphs count as the title page: those before the first long one, up to twenty. */
export function opening(texts: string[]): number {
  const body = texts.findIndex((t) => Array.from(t).length > 150);
  return Math.min(20, body < 0 ? texts.length : body);
}
