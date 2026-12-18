// SPDX-License-Identifier: Apache-2.0
// Run with `npm test` (Node 22.6 or later runs TypeScript directly).
import { test } from "node:test";
import assert from "node:assert/strict";
import { typedName, parseMilli, formatMilli, formatFixed, codeBeforeCaret, splice, letterFor, evenLevels, matches, gradingStatus, scaleMilli, formatClock, timestampsIn, rowOf, fitOf, namesIn, queued, flushSaves, backupStamp, backupDay, fileStem, altKey } from "../src/logic.ts";
import { align, letters } from "../src/match.ts";
import { drawnLetters } from "../src/glyphs.ts";
import { NameFinder, opening } from "../src/names.ts";
import { classmatesNamed, lookAt, started } from "../src/ready.ts";
import { cut, dressed, pasted, plainText, spansOf, tagged } from "../src/rich.ts";
import type { ReadyRow, Student } from "../src/api.ts";

test("parseMilli matches the Rust parser", () => {
  assert.equal(parseMilli("12.5"), 12500);
  assert.equal(parseMilli("0.125"), 125);
  assert.equal(parseMilli(".5"), 500);
  assert.equal(parseMilli("3,25"), 3250);
  assert.equal(parseMilli("-1"), -1000);
  assert.equal(parseMilli("7"), 7000);
  assert.equal(parseMilli("1.2345"), null);
  assert.equal(parseMilli("abc"), null);
  assert.equal(parseMilli(""), null);
  assert.equal(parseMilli("."), null);
});

test("formatMilli and formatFixed", () => {
  assert.equal(formatMilli(12500), "12.5");
  assert.equal(formatMilli(12000), "12");
  assert.equal(formatMilli(125), "0.125");
  assert.equal(formatMilli(-1500), "-1.5");
  assert.equal(formatFixed(12345, 2), "12.35");
  assert.equal(formatFixed(12344, 2), "12.34");
  assert.equal(formatFixed(12000, 2), "12.00");
  assert.equal(formatFixed(12500, 0), "13");
  assert.equal(formatFixed(5, 2), "0.01");
  assert.equal(formatFixed(33333, 1), "33.3");
});

test("shortcut codes before the caret", () => {
  assert.deepEqual(codeBeforeCaret("Good work /thesis", 17), { start: 10, end: 17, code: "thesis" });
  assert.deepEqual(codeBeforeCaret("/apa-etal", 9), { start: 0, end: 9, code: "apa-etal" });
  assert.equal(codeBeforeCaret("and/or", 6), null);
  assert.equal(codeBeforeCaret("see /x y", 8), null);
  assert.equal(codeBeforeCaret("http://x", 8), null);
});

test("splice inserts text byte for byte", () => {
  const stored = "  Great eye contact — “steady” pace.\nKeep it up!  \n";
  const r = splice("Intro /eye", 6, 10, stored);
  assert.equal(r.text, "Intro " + stored);
  assert.equal(r.caret, 6 + stored.length);
  assert.equal(Buffer.from(r.text.slice(6)).equals(Buffer.from(stored)), true);
});

test("letters, levels, search, status", () => {
  assert.deepEqual([0, 1, 25, 26, 27].map(letterFor), ["A", "B", "Z", "AA", "AB"]);
  assert.deepEqual(evenLevels(10000, 4), [10000, 7500, 5000, 2500]);
  assert.deepEqual(evenLevels(5000, 3), [5000, 3333, 1667]);
  assert.equal(matches("thesis clear", "State your thesis", "clear and early"), true);
  assert.equal(matches("thesis citation", "State your thesis"), false);
  assert.equal(gradingStatus(0, false), "not started");
  assert.equal(gradingStatus(2, false), "in progress");
  assert.equal(gradingStatus(5, true), "graded");
});

test("scaleMilli rounds like the Rust side", () => {
  assert.equal(scaleMilli(18000, 20000, 30000), 27000);
  assert.equal(scaleMilli(17500, 20000, 30000), 26250);
  assert.equal(scaleMilli(1000, 3000, 10000), 3333);
  assert.equal(scaleMilli(2000, 3000, 10000), 6667);
  assert.equal(scaleMilli(21000, 20000, 10000), 10500);
  assert.equal(scaleMilli(-1000, 3000, 10000), -3333);
  assert.equal(scaleMilli(1, 2000, 1000), 1);
});

test("clock times and timestamped comment lines", () => {
  assert.equal(formatClock(0), "00:00");
  assert.equal(formatClock(135.9), "02:15");
  assert.equal(formatClock(3725), "1:02:05");
  assert.equal(formatClock(NaN), "00:00");
  const text = "Overall strong.\n[02:15] Good eye contact\n  [1:02:05] Strong close\n[2:75] not a time\n[00:07]\nText [03:00] mid-line";
  assert.deepEqual(timestampsIn(text), [
    { seconds: 135, label: "02:15", text: "Good eye contact" },
    { seconds: 3725, label: "1:02:05", text: "Strong close" },
    { seconds: 7, label: "00:07", text: "" },
  ]);
});

test("queued saves: a fast typist's backlog collapses to the newest text", async () => {
  const written: string[] = [];
  const save = (text: string) => () => new Promise<void>((r) => setTimeout(() => { written.push(text); r(); }, 20));
  const typed = "Typed just before a crash.";
  const promises = [];
  for (let i = 1; i <= typed.length; i++) promises.push(queued("box", save(typed.slice(0, i))));
  await flushSaves();
  assert.equal(written[written.length - 1], typed);
  assert.ok(written.length <= 2, `ran ${written.length} saves`);
  await Promise.all(promises);
  // Other keys keep their own order and do not replace each other.
  written.length = 0;
  await Promise.all([queued("a", save("a1")), queued("b", save("b1"))]);
  assert.deepEqual(written.sort(), ["a1", "b1"]);
});

test("an assignment's comment goes with a row, a part of it, or a level", () => {
  const rubric = { criteria: [
    { id: 1, title: "Thesis", levels: [{ id: 10, label: "Weak" }], subrows: [] },
    { id: 2, title: "Evidence", levels: [], subrows: [{ id: 5, letter: "A", title: "Sources", levels: [{ id: 20, label: "Weak" }] }, { id: 6, letter: "B", title: "Use", levels: [{ id: 21, label: "Weak" }] }] },
  ] };
  assert.equal(rowOf(rubric, { criterionId: 1, levelId: 10 }), "Thesis, Weak");
  assert.equal(rowOf(rubric, { criterionId: 2, subrowId: 6, levelId: null }), "Evidence B. Use");
  assert.equal(rowOf(rubric, { criterionId: 2, subrowId: 6, levelId: 21 }), "Evidence B. Use, Weak");
  assert.equal(rowOf(rubric, { criterionId: 9, levelId: null }), null);
  assert.equal(rowOf(rubric, { criterionId: null, levelId: null }), null);
  const row = { criterionId: 2, subrowId: 6 };
  assert.equal(fitOf({ criterionId: 2, subrowId: 6, levelId: 21 }, row, 21), 2);
  assert.equal(fitOf({ criterionId: 2, subrowId: 6, levelId: 21 }, row, null), 1);
  assert.equal(fitOf({ criterionId: 2, subrowId: 5, levelId: null }, row, 21), 0);
  assert.equal(fitOf({ criterionId: 2, levelId: null }, row, 21), 1);
  assert.equal(fitOf({ criterionId: null, levelId: null }, null, null), 0);
});

test("a student's name in a comment is noticed as a whole word", () => {
  const roster = [{ name: "Ada Lovelace", firstName: "Ada", lastName: "Lovelace" }, { name: "Will Ng", firstName: "Will", lastName: "Ng" }, { name: "Essay 2", firstName: "", lastName: "" }, { name: "J. (Jo) O'Neil", firstName: "J. (Jo)", lastName: "O'Neil" }];
  assert.deepEqual(namesIn("Ada's thesis is clear.", roster), ["Ada"]);
  assert.deepEqual(namesIn("You will adapt this. Adapt it, Nguyen.", roster), []);
  assert.deepEqual(namesIn("Well argued, O'Neil.", roster), ["O'Neil"]);
  assert.deepEqual(namesIn("This essay needs 2 sources.", roster), []);
  assert.deepEqual(namesIn("", roster), []);
  // A roster with whole names only.
  const whole = [{ name: "Lovelace, Ada", firstName: "", lastName: "" }];
  assert.deepEqual(namesIn("Ada needs a source.", whole), ["Ada"]);
  assert.deepEqual(namesIn("Ms. Lovelace cites well.", whole), ["Lovelace"]);
});

test("a paper's paragraphs are found on its pages past headers, list numbers, ligatures and broken lines", () => {
  const text = (s: string, count: "points" | "units") => letters(s, count).map((l) => l.c);
  const paper = "The first study of sleep. A diﬀerent study found little.";
  const page = "RUNNING HEAD 4The  first study of 1.sleep. A dif\nferent­ study 5 found little.";
  const at = align(text(paper, "points"), text(page, "units"));
  assert.ok([...at].filter((x) => x >= 0).length >= at.length - 2, [...at].join(" "));
  const own = letters(paper, "points");
  const shown = letters(page, "units");
  const i = own.findIndex((l) => l.start === paper.indexOf("sleep"));
  assert.equal(page.slice(shown[at[i]].start, shown[at[i]].start + 5), "sleep");
  // Words moved elsewhere on the page are still found, and words not there are left out.
  const moved = align(text("alpha beta gamma delta epsilon zeta eta theta", "points"), text("epsilon zeta eta theta alpha beta gamma delta", "units"));
  assert.ok([...moved].every((x) => x >= 0), [...moved].join(" "));
  assert.ok([...align(text("nothing like it", "points"), text("1234567", "units"))].every((x) => x === -1));
});

const person = (id: number, name: string, firstName: string, lastName: string, more: Partial<Student> = {}): Student =>
  ({ id, name, sortName: `${lastName}, ${firstName}`, firstName, lastName, sisId: "", email: "", username: "", lmsId: "", section: "", ...more });
const ada = person(1, "Ada Lovelace", "Ada", "Lovelace", { email: "alovelace@example.edu", sisId: "1001234", username: "lovelace" });
const bo = person(2, "Bo Li", "Bo", "Li");

test("names: a full name is covered anywhere, in either order, and places stay the same", () => {
  const f = new NameFinder(ada, [ada, bo]);
  assert.equal(f.mask("I, Ada Lovelace, wrote this.", "body"), "I, ███ ████████, wrote this.");
  assert.equal(f.mask("Lovelace, Ada (1001234)", "body"), "█████████ ███ (███████)");
  assert.equal(f.mask("Ada B. Lovelace's paper", "body"), "███ ██ ████████'s paper");
  assert.equal(f.mask("Ask alovelace@example.edu", "body"), "Ask █████████████████████");
  assert.equal(f.mask("ADA LOVELACE and Bo Li", "body"), "███ ████████ and ██ ██");
});
test("names: an author cited with the same surname stays readable in the body", () => {
  const f = new NameFinder(ada, [ada, bo]);
  for (const t of ["Lovelace (1843) wrote notes.", "(Lovelace, 1843)", "Ada and Lovelace", "Canada Lovelacey", "They went to Bolivia."]) assert.equal(f.mask(t, "body"), t);
});
test("names: one part of the name is covered on the title page and in headers", () => {
  const f = new NameFinder(ada, [ada, bo]);
  assert.equal(f.mask("Lovelace 3", "top"), "████████ 3");
  assert.equal(f.mask("Katherine Lovelace-Byron", "top"), "█████████ ██████████████");
  assert.equal(f.mask("By Kate Byron", "top"), "By ████ █████");
  assert.equal(f.mask("Name: kb", "top"), "Name: ██");
  for (const t of ["by the sea", "Sleep and Learning", "Department of Communication"]) assert.equal(f.mask(t, "top"), t);
});
test("names: accents, hyphens and words that are also names", () => {
  const jose = new NameFinder(person(3, "José Núñez-Díaz", "José", "Núñez-Díaz"), []);
  assert.equal(jose.mask("Jose Nunez Diaz", "body"), "████ █████ ████");
  assert.equal(new NameFinder(person(4, "José Núñez", "Jose", "Nunez"), []).mask("Jose\u0301 Nu\u0301n\u0303ez", "body").includes("N"), false);
  const will = new NameFinder(person(5, "Will May", "Will", "May"), []);
  assert.equal(will.mask("This will show what may help", "top"), "This will show what may help");
  assert.equal(will.mask("Will, good start. You may revise.", "note"), "████, good start. You may revise.");
});
test("names: words the instructor hid are covered everywhere", () => {
  const f = new NameFinder(ada, [ada], ["Countess of Byron"]);
  assert.equal(f.mask("the countess of  Byron said", "body"), "the ████████ ██  █████ said");
  f.setHidden([]);
  assert.equal(f.mask("the Countess of Byron", "body"), "the Countess of Byron");
});
test("names: the opening is what stands before the first long paragraph", () => {
  assert.equal(opening(["Title", "Ada", "x".repeat(200), "end"]), 2);
  assert.equal(opening(["Title"]), 1);
});
test("names: a text for a copy without names says where each was, and counts what is left", () => {
  const f = new NameFinder(ada, [ada, bo]);
  assert.deepEqual(f.strip("Ada Lovelace and Bo Li read Lovelace (1843).", "body"), { text: "[name removed] and [name removed] read Lovelace (1843).", removed: 2, left: 1 });
  assert.deepEqual(f.strip("Sleep helps.", "body"), { text: "Sleep helps.", removed: 0, left: 0 });
});
test("letters are placed where a page draws them, through moves, spacing and forms", () => {
  const ops = { save: 1, restore: 2, transform: 3, beginText: 4, setFont: 5, setTextMatrix: 6, moveText: 7, setCharSpacing: 8, setHScale: 9, showText: 10, paintFormXObjectBegin: 11, paintFormXObjectEnd: 12, nextLine: 13, setLeading: 14 };
  const g = (unicode: string, width: number) => ({ unicode, width, isSpace: unicode === " " });
  const steps: [number, unknown[]][] = [
    [ops.save, []], [ops.transform, [2, 0, 0, 2, 10, 0]], [ops.beginText, []], [ops.setFont, ["f", 10]], [ops.setTextMatrix, [[1, 0, 0, 1, 5, 100]]],
    [ops.showText, [[g("A", 500), -100, g(" ", 250), g("\ufb01", 600)]]], [ops.setLeading, [12]], [ops.nextLine, []], [ops.setCharSpacing, [1]], [ops.showText, [[g("b", 500), g("c", 500)]]], [ops.restore, []],
    [ops.paintFormXObjectBegin, [[1, 0, 0, 1, 100, 0], null]], [ops.setFont, ["f", 10]], [ops.beginText, []], [ops.moveText, [1, 2]], [ops.showText, [[g("d", 500)]]], [ops.paintFormXObjectEnd, []],
  ];
  const out = drawnLetters({ fnArray: steps.map((x) => x[0]), argsArray: steps.map((x) => x[1]) }, ops, () => ({}));
  assert.equal(out.map((x) => x.c).join(""), "afibcd");
  const left = out.map((x) => Math.round(x.box[0] * 100) / 100);
  // "A" at 10 + 2 x 5; the ligature after its 5, the 1 of the number and the 2.5 of the space; "c" one wider for the letter spacing.
  assert.deepEqual(left, [20, 37, 37, 20, 32, 101]);
  assert.equal(Math.round(out[0].box[2]), 30);
  assert.ok(out[3].box[3] < out[0].box[3]);
});

test("a backup's folder name and its date in words", () => {
  const s = backupStamp(new Date(2026, 11, 6, 9, 5));
  assert.equal(s, "2026-12-06 0905");
  assert.match(backupDay(s), /^December 6, 2026 at 9:05\sAM$/);
  assert.equal(backupDay("long ago"), "long ago");
});

const pupil = (id: number, name: string): Student => ({ id, name, sortName: name, firstName: "", lastName: "", sisId: "", email: "", username: "", lmsId: "", section: "" });

test("a classmate's name in the feedback is found, and an author's is left alone", () => {
  const roster = [pupil(1, "Ada Lovelace"), pupil(2, "Maria Lopez"), pupil(3, "Grace Kim"), pupil(4, "Ada Chen"), pupil(5, "Essay 2"), pupil(6, "Bj\u00f6rn \u0141uk")];
  const named = (text: string, id = 1) => classmatesNamed(text, roster.find((s) => s.id === id)!, roster);
  assert.deepEqual(named("Nice work, Maria."), ["Maria"]);
  assert.deepEqual(named("Maria\u2019s thesis is clear."), ["Maria"]);
  assert.deepEqual(named("See me, maria lopez."), [], "a name has a capital");
  assert.deepEqual(named("Lopez, Maria did well."), ["Lopez, Maria"]);
  assert.deepEqual(named("Ask Ms. Lopez about this."), ["Lopez"]);
  assert.deepEqual(named("Bj\u00f6rn, a good start."), ["Bj\u00f6rn"]);
  // The student's own name, or part of it, is not a classmate's.
  assert.deepEqual(named("Ada, a good start."), []);
  assert.deepEqual(named("Ada Chen, a good start."), ["Ada Chen"]);
  // Authors under discussion.
  for (const t of ["Lopez (2020) found this.", "Maria Gonzalez found this.", "Maria (2020) says so.", "Compare Lopez and Kim.", "Marian wrote this."]) assert.deepEqual(named(t), [], t);
  // A name that is also a word.
  assert.deepEqual(named("Grace, your thesis is clear."), ["Grace"]);
  for (const t of ["Amazing Grace is a hymn.", "The theme is Grace.", "Essay 2 was stronger."]) assert.deepEqual(named(t), [], t);
});

test("what is unfinished is put into words", () => {
  const roster = [pupil(1, "Ada Lovelace"), pupil(2, "Maria Lopez")];
  const row: ReadyRow = { studentId: 1, scored: true, unscored: [], noFinal: false, papers: [{ workId: 1, marks: 2, unread: 0 }], said: [{ place: "the note to the student", text: "Good." }] };
  const say = (change: Partial<ReadyRow>, hidden = false) => lookAt({ ...row, ...change }, roster[0], roster, hidden);
  assert.deepEqual(say({}), []);
  assert.deepEqual(say({ unscored: ["Thesis"] }), ["No score for Thesis."]);
  assert.deepEqual(say({ unscored: ["A", "B", "C", "D", "E"] }), ["No score for A; B; C; and 2 more."]);
  assert.deepEqual(say({ scored: false, unscored: ["A", "B"] }), ["Nothing is scored yet."]);
  assert.deepEqual(say({ noFinal: true }).length, 1);
  assert.deepEqual(say({ said: [], papers: [{ workId: 1, marks: 0, unread: 0 }] }), ["No comments or note yet."], "said once, not twice");
  assert.deepEqual(say({ papers: [{ workId: 1, marks: 0, unread: 0 }] }), ["No comments on the paper itself."]);
  assert.deepEqual(say({ papers: [{ workId: 1, marks: null, unread: 0 }] }), [], "a recording cannot carry comments");
  assert.deepEqual(say({ papers: [{ workId: 1, marks: 3, unread: 0 }, { workId: 2, marks: 3, unread: 1 }] }), ["1 style comment added with the whole class, and the paper (file 2) has not been opened since."]);
  const wrong = { said: [{ place: "a comment on the paper", text: "Maria, see this." }, { place: "a comment on the paper", text: "Good, Maria." }] };
  assert.deepEqual(say(wrong), ["\"Maria\", a name from your roster, is in 2 comments on the paper."]);
  assert.ok(!say(wrong, true).join().includes("Maria"), "no name is given while names are hidden");
  assert.ok(started(row) && !started({ ...row, scored: false, said: [], papers: [{ workId: 1, marks: 0, unread: 0 }] }));
});

test("bold and italic in a comment: pairs of tags count, anything else is words", () => {
  const s = (text: string, bold = false, italic = false) => ({ text, bold, italic });
  assert.deepEqual(spansOf("See <i>The Journal</i>, <b>not <i>this</i></b>."), [s("See "), s("The Journal", false, true), s(", "), s("not ", true), s("this", true, true), s(".")]);
  for (const t of ["", "p < .05 and a <b> alone", "</i> first", "5 <6> 7", "a  b\r\n c ", "<I>x</I>"]) {
    assert.equal(plainText(t), t);
    assert.equal(tagged(spansOf(t)), t);
  }
  assert.equal(tagged(spansOf("<b>a<i>b</b>c</i>")), "<b>a<i>b</i></b><i>c</i>");
  assert.equal(tagged(cut(spansOf("ab<i>cd</i>ef"), 1, 3)), "b<i>c</i>");
  assert.equal(tagged(dressed("Hi <b>Ada</b>!", "Hi \u2588\u2588\u2588!")), "Hi <b>\u2588\u2588\u2588</b>!");
  // Pasted words keep their looks when both copies say the same thing, and come in plain when they do not.
  assert.equal(tagged(pasted("The  Journal of\nSpeech, 3", [s("The\n Journal of Speech", false, true), s(", 3")])), "<i>The  Journal of\nSpeech</i>, 3");
  assert.equal(tagged(pasted("one two", [s("one", true), s(" three")])), "one two");
  assert.deepEqual(classmatesNamed("Nice, <b>Maria</b>.", pupil(1, "Ada Lovelace"), [pupil(2, "Maria Lopez")]), ["Maria"]);
});

test("a typed name is split only at one comma", () => {
  assert.deepEqual(typedName(" Lovelace,  Ada "), { name: "Ada Lovelace", firstName: "Ada", lastName: "Lovelace" });
  assert.deepEqual(typedName("Ada  Lovelace"), { name: "Ada Lovelace", firstName: "", lastName: "" });
  assert.deepEqual(typedName("Byron, Lovelace, Ada"), { name: "Byron, Lovelace, Ada", firstName: "", lastName: "" });
  assert.equal(typedName("  ").name, "");
});

test("fileStem takes the name from Windows and Mac paths", () => {
  assert.equal(fileStem("C:\\Users\\me\\Rubrics\\Essay rubric.xlsx", /\.xlsx$/i), "Essay rubric");
  assert.equal(fileStem("/Users/me/Rubrics/Essay rubric.XLSX", /\.xlsx$/i), "Essay rubric");
  assert.equal(fileStem("Essay.xlsx", /\.xlsx$/i), "Essay");
});

test("altKey reads the key's place, so Option works on a Mac", () => {
  assert.equal(altKey({ key: "¡", code: "Digit1" }), "1");
  assert.equal(altKey({ key: "†", code: "KeyT" }), "t");
  assert.equal(altKey({ key: "1", code: "Digit1" }), "1");
  assert.equal(altKey({ key: "T", code: "KeyT" }), "t");
  assert.equal(altKey({ key: "ArrowRight", code: "ArrowRight" }), "arrowright");
});
