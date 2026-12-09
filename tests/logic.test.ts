// SPDX-License-Identifier: Apache-2.0
// Run with `npm test` (Node 22.6 or later runs TypeScript directly).
import { test } from "node:test";
import assert from "node:assert/strict";
import { parseMilli, formatMilli, formatFixed, codeBeforeCaret, splice, letterFor, evenLevels, matches, gradingStatus, scaleMilli, formatClock, timestampsIn, queued, flushSaves } from "../src/logic.ts";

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
