// SPDX-License-Identifier: Apache-2.0
// Ready to return, in words: what is unfinished for one student, and whether the feedback seems to name a classmate. Kept free of the DOM so
// tests can run it in Node. Finding names is a guess on the side of few false alarms: a surname alone is most often an author being
// discussed, so it counts only after a title such as Ms., and a nickname or a misspelling is missed.

import type { ReadyRow, Student } from "./api.ts";
import { nameOf, plain } from "./names.ts";
import { plainText } from "./rich.ts";

/** First names that are also ordinary words. Alone, they count only where someone is spoken to: "Grace, your thesis is clear." */
const WORDS = new Set(["april", "art", "august", "autumn", "bill", "case", "chance", "chase", "christian", "dawn", "drew", "faith", "france", "grace", "grant", "harmony", "hope", "ivy", "joy", "june", "justice", "major", "mark", "may", "melody", "miles", "page", "paris", "rich", "rose", "sky", "summer", "will", "winter"]);
const TITLE = /^(mr|ms|mrs|mx|miss)$/;

interface Word { word: string; text: string; capital: boolean; start: number; end: number }

/** Names of classmates in something written for a student, as they stand there. */
export function classmatesNamed(stored: string, student: Student, students: Student[]): string[] {
  const text = plainText(stored);
  const own = nameOf(student);
  const mine = new Set([...own.first, ...own.last]);
  const words: Word[] = [...text.matchAll(/[\p{L}\p{M}\p{N}]+(?:['’-][\p{L}\p{M}\p{N}]+)*/gu)].map((m) => {
    const said = m[0].replace(/['’]s$/i, "");
    return { word: plain(said), text: said, capital: /^\p{Lu}/u.test(said), start: m.index, end: m.index + said.length };
  });
  /** What stands between a word and the next. */
  const gap = (i: number) => text.slice(words[i].end, words[i + 1]?.start ?? text.length);
  const runs = (i: number, parts: string[]) => parts.length > 0 && parts.every((p, k) => words[i + k]?.word === p && (k === parts.length - 1 || /^[\s,]+$/.test(gap(i + k))));
  const found = new Set<string>();
  for (const s of students) {
    // A student added from a file name, such as "Essay 2", has no name to look for.
    if (s.id === student.id || /\d/.test(s.name)) continue;
    const { first, last } = nameOf(s);
    if (!first.length || !last.length) continue;
    const whole = [[...first, ...last], [first[0], ...last], [...last, ...first], [...last, first[0]]];
    const same = [...first, ...last].every((p) => mine.has(p));
    /** Words up to here are part of a whole name already found. */
    let past = 0;
    words.forEach((w, i) => {
      if (!w.capital || same || i < past) return;
      const full = whole.find((parts) => runs(i, parts));
      if (full) {
        past = i + full.length;
        return void found.add(text.slice(w.start, words[past - 1].end));
      }
      const next = words[i + 1];
      if (last.length === 1 && w.word === last[0] && !mine.has(w.word) && i > 0 && TITLE.test(words[i - 1].word) && /^\.?\s+$/.test(gap(i - 1))) return void found.add(w.text);
      if (w.word !== first[0] || w.word.length < 2 || mine.has(w.word)) return;
      // "Maria Gonzalez found" and "Maria (2020)" are about an author.
      if (next && /^ +$/.test(gap(i)) && next.capital && next.word !== "i") return;
      if (/^(?:['’]s)?,?\s*\(?(?:19|20)\d\d\b/.test(text.slice(w.end))) return;
      if (WORDS.has(w.word) && !((i === 0 || /[.!?\n]/.test(gap(i - 1))) && /^\s*[,!]/.test(gap(i)) && !/^\s*,\s*\p{Lu}/u.test(text.slice(w.end)))) return;
      found.add(w.text);
    });
  }
  return [...found];
}

const many = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** Whether grading has begun for a student: a score, a comment or a note. */
export const started = (r: ReadyRow): boolean => r.scored || r.said.length > 0 || r.papers.some((p) => (p.marks ?? 0) > 0);

/** What to look at before this student's work goes back; empty when nothing was found. `hidden`: names are hidden, so none is given. */
export function lookAt(r: ReadyRow, student: Student, students: Student[], hidden: boolean): string[] {
  const out: string[] = [];
  if (r.noFinal) out.push("The gradebook uses a final score typed by hand, and none is typed yet.");
  if (!r.scored && r.unscored.length) out.push("Nothing is scored yet.");
  else if (r.unscored.length) out.push(`No score for ${r.unscored.slice(0, 3).join("; ")}${r.unscored.length > 3 ? `; and ${r.unscored.length - 3} more` : ""}.`);
  if (!r.said.length) out.push("No comments or note yet.");
  r.papers.forEach((p, i) => {
    const which = r.papers.length > 1 ? ` (file ${i + 1})` : "";
    if (p.marks === 0 && r.said.length) out.push(`No comments on the paper itself${which}.`);
    if (p.unread) out.push(`${many(p.unread, "style comment")} added with the whole class, and the paper${which} has not been opened since.`);
  });
  const places = new Map<string, number>();
  for (const s of r.said) {
    const names = classmatesNamed(s.text, student, students);
    if (!names.length) continue;
    const line = `${hidden ? "A classmate's name seems to be" : `${names.map((n) => `"${n}"`).join(" and ")}, a name from your roster, is`} in ${s.place}.`;
    places.set(line, (places.get(line) ?? 0) + 1);
  }
  for (const [line, n] of places) out.push(n > 1 ? line.replace("a comment on the paper", `${n} comments on the paper`) : line);
  return out;
}
