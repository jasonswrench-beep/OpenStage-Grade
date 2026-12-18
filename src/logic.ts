// SPDX-License-Identifier: Apache-2.0
// Pure functions the interface uses, kept free of the DOM so tests can run them in Node.

/** Reads "12", "12.5", ".5", "12,5" into thousandths of a point. Null when it is not a number with at most three decimals. */
export function parseMilli(input: string): number | null {
  const s = input.trim().replace(",", ".");
  const m = /^(-?)(\d*)(?:\.(\d{0,3}))?$/.exec(s);
  if (!m || (m[2] === "" && (m[3] === undefined || m[3] === ""))) return null;
  const whole = m[2] === "" ? 0 : Number(m[2]);
  const frac = Number((m[3] ?? "").padEnd(3, "0") || "0");
  const v = whole * 1000 + frac;
  return m[1] === "-" ? -v : v;
}

/** Shortest exact text: 12500 -> "12.5". */
export function formatMilli(v: number): string {
  const neg = v < 0;
  const a = Math.abs(v);
  let s = String(Math.floor(a / 1000));
  const frac = a % 1000;
  if (frac !== 0) s += "." + String(frac).padStart(3, "0").replace(/0+$/, "");
  return neg ? "-" + s : s;
}

/** Fixed decimals, rounding half up: (12345, 2) -> "12.35". */
export function formatFixed(v: number, decimals: number): string {
  const d = Math.max(0, Math.min(3, decimals));
  const step = 10 ** (3 - d);
  const r = v >= 0 ? Math.floor((v + step / 2) / step) * step : -Math.floor((-v + step / 2 - 1) / step) * step;
  const neg = r < 0;
  const a = Math.abs(r);
  let s = String(Math.floor(a / 1000));
  if (d > 0) s += "." + String(Math.floor((a % 1000) / step)).padStart(d, "0");
  return neg ? "-" + s : s;
}

export interface CodeHit { start: number; end: number; code: string }

/**
 * Finds a shortcut code typed just before the caret: a slash at the start or after whitespace, then letters, digits, - or _.
 * Returns null when the caret is not right after such a code.
 */
export function codeBeforeCaret(text: string, caret: number): CodeHit | null {
  const before = text.slice(0, caret);
  const m = /(^|\s)\/([A-Za-z0-9][\w-]*)$/.exec(before);
  if (!m) return null;
  const start = caret - m[2].length - 1;
  return { start, end: caret, code: m[2] };
}

/** Replaces text[start, end) with `insert` exactly as given and returns the new text and caret. */
export function splice(text: string, start: number, end: number, insert: string): { text: string; caret: number } {
  return { text: text.slice(0, start) + insert + text.slice(end), caret: start + insert.length };
}

/** Letters for sub-rows: A, B, ... Z, AA, AB ... */
export function letterFor(index: number): string {
  let n = index;
  let s = "";
  do {
    s = String.fromCharCode(65 + (n % 26)) + s;
    n = Math.floor(n / 26) - 1;
  } while (n >= 0);
  return s;
}

/** Evenly spaced level scores from max down, e.g. 4 levels of 10 -> 10, 7.5, 5, 2.5 (in thousandths). */
export function evenLevels(max: number, count: number): number[] {
  if (count <= 0) return [];
  const out: number[] = [];
  for (let i = 0; i < count; i++) out.push(Math.round((max * (count - i)) / count));
  return out;
}

/** Words of a search query all present (case-insensitive) in any of the fields. */
export function matches(query: string, ...fields: string[]): boolean {
  const hay = fields.join(" ").toLowerCase();
  return query.toLowerCase().split(/\s+/).filter(Boolean).every((w) => hay.includes(w));
}

interface RowTie { criterionId: number | null; subrowId?: number | null; levelId: number | null }
interface Named { id: number | null; title: string }
interface Leveled { levels: { id: number | null; label: string }[] }

/** The rubric row (and level) a comment goes with, in words; null when this rubric has no such row. */
export function rowOf(rubric: { criteria: (Named & Leveled & { subrows: (Named & Leveled & { letter: string })[] })[] }, tie: RowTie): string | null {
  const c = tie.criterionId === null ? undefined : rubric.criteria.find((x) => x.id === tie.criterionId);
  if (!c) return null;
  const s = c.subrows.find((x) => x.id === tie.subrowId || (tie.levelId !== null && x.levels.some((l) => l.id === tie.levelId)));
  const l = tie.levelId === null ? undefined : (s ?? c).levels.find((x) => x.id === tie.levelId);
  return `${c.title}${s ? ` ${s.letter}. ${s.title}` : ""}${l ? `, ${l.label}` : ""}`;
}

/** How closely a comment fits a row: 2 for its level as picked, 1 for the row, 0 for neither. */
export function fitOf(tie: RowTie, row: { criterionId: number; subrowId: number | null } | null, levelId: number | null): number {
  if (levelId !== null && tie.levelId === levelId) return 2;
  return row && tie.criterionId === row.criterionId && (!tie.subrowId || tie.subrowId === row.subrowId) ? 1 : 0;
}

/** Names from the roster that appear in a comment as whole words, so it is not kept for other students by mistake. Capitals count, which
 * keeps "will" and "grace" from matching Will and Grace. A roster may hold only whole names, so each part of one is looked for too; a label
 * with a number in it, made from a file name ("Essay 2"), is looked for whole. */
export function namesIn(text: string, students: { name: string; firstName: string; lastName: string }[]): string[] {
  const names = new Set(students.flatMap((s) => [s.firstName, s.lastName, ...(/\d/.test(s.name) ? [s.name] : s.name.split(/[\s,()]+/).filter((w) => /^\p{Lu}/u.test(w)))]).map((n) => n.trim()).filter((n) => n.length > 1));
  return [...names].filter((n) => new RegExp(`(?<![\\p{L}\\p{M}])${n.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}(?![\\p{L}\\p{M}])`, "u").test(text));
}

/** A typed name as the roster keeps it: "Lovelace, Ada" gives both parts; anything else is kept as it is. */
export function typedName(text: string): { name: string; firstName: string; lastName: string } {
  const t = text.trim().replace(/\s+/g, " ");
  const [last, first, more] = t.split(",").map((p) => p.trim());
  if (last && first && more === undefined) return { name: `${first} ${last}`, firstName: first, lastName: last };
  return { name: t, firstName: "", lastName: "" };
}

export type Status = "graded" | "in progress" | "not started";

export function gradingStatus(scoredRows: number, complete: boolean): Status {
  if (scoredRows === 0) return "not started";
  return complete ? "graded" : "in progress";
}

/** Earned of Possible scaled to max, rounded to the nearest thousandth (the same rule as the Rust side). */
export function scaleMilli(earned: number, possible: number, max: number): number {
  const num = earned * max;
  const r = Math.floor((2 * Math.abs(num) + possible) / (2 * possible));
  return num < 0 ? -r : r;
}

/** A playback time as m:ss, or h:mm:ss from an hour on. Whole seconds, rounded down. */
export function formatClock(seconds: number): string {
  const t = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const s = String(t % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${String(m).padStart(2, "0")}:${s}`;
}

/** The lines of a comment box that start with a time in brackets, such as "[02:15] Good eye contact", in the order written. */
export function timestampsIn(text: string): { seconds: number; label: string; text: string }[] {
  const out: { seconds: number; label: string; text: string }[] = [];
  for (const line of text.split(/\r?\n/)) {
    const m = /^\s*\[(?:(\d+):)?(\d{1,2}):(\d{2})\]\s?(.*)$/.exec(line);
    if (!m) continue;
    const [, h, mm, ss, rest] = m;
    if (Number(ss) > 59 || (h !== undefined && Number(mm) > 59)) continue;
    out.push({ seconds: Number(h ?? 0) * 3600 + Number(mm) * 60 + Number(ss), label: line.slice(line.indexOf("[") + 1, line.indexOf("]")), text: rest });
  }
  return out;
}

/**
 * Runs saves for one key one at a time, and lets a newer save replace one still waiting. Each save carries the whole value (the
 * full text of a comment box, the chosen level), so only the newest matters: however fast someone types, at most one save runs and
 * one waits, and the last keystroke is written within moments. A crash then loses at most what was typed in that moment. The
 * promise settles when the save that finally ran for this key is written.
 */
interface SaveQueue { tail: Promise<unknown>; waiting: (() => Promise<unknown>) | null; done: Promise<unknown> | null }
const queues = new Map<string, SaveQueue>();
export function queued(key: string, task: () => Promise<unknown>): Promise<unknown> {
  let q = queues.get(key);
  if (!q) {
    q = { tail: Promise.resolve(), waiting: null, done: null };
    queues.set(key, q);
  }
  if (q.waiting && q.done) {
    q.waiting = task;
    return q.done;
  }
  const slot = q;
  slot.waiting = task;
  const done = slot.tail.then(() => {
    const run = slot.waiting!;
    slot.waiting = null;
    slot.done = null;
    return run();
  });
  slot.done = done;
  slot.tail = done.catch(() => undefined);
  return done;
}

/** Everything queued so far has been written. */
export async function flushSaves(): Promise<void> {
  await Promise.all([...queues.values()].map((q) => q.tail));
}

/** The local date and time as a backup's folder is named: "2026-12-16 1015". */
export function backupStamp(d: Date): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}${two(d.getMinutes())}`;
}

/** A backup's stamp in words: "December 16, 2026 at 10:15 AM". Anything else is shown as it is. */
export function backupDay(stamp: string): string {
  const m = /^(\d{4})-(\d\d)-(\d\d) (\d\d)(\d\d)$/.exec(stamp);
  if (!m) return stamp;
  const d = new Date(+m[1], +m[2] - 1, +m[3], +m[4], +m[5]);
  return `${d.toLocaleDateString("en-US", { dateStyle: "long" })} at ${d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" })}`;
}

/** A file's name without its folder or extension, for a path written with either slash: "C:\Rubrics\Essay.xlsx" gives "Essay". */
export function fileStem(path: string, extension: RegExp): string {
  return (path.split(/[\\/]/).pop() ?? "").replace(extension, "");
}

/**
 * The key pressed with Alt (Option on a Mac), read from the key's place on the keyboard rather than the character it types: Option+1
 * types "¡" and Option+T "†" on a Mac, so e.key alone never matches there. Gives "1" to "9" and "a" to "z", or the key itself.
 */
export function altKey(e: { key: string; code: string }): string {
  const m = /^(?:Digit|Numpad)(\d)$|^Key([A-Z])$/.exec(e.code);
  return m ? (m[1] ?? m[2].toLowerCase()) : e.key.toLowerCase();
}
