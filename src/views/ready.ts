// SPDX-License-Identifier: Apache-2.0
// Ready to return, on the assignment page just above Export: what is unfinished, student by student, worked out each time the page opens.

import { api, type Assignment, type OverviewRow, type ReadyRow, type Student } from "../api.ts";
import { lookAt, started } from "../ready.ts";
import { go } from "../state.ts";
import { h, icon } from "../ui.ts";

export interface Ready {
  /** Students whose grading has begun, with what to look at for each, in the order of the page. */
  rows: { studentId: number; look: string[] }[];
  /** How many have a paper and no grading yet. */
  waiting: number;
}

/** `rows` are in the order of the page. */
export async function readyFor(a: Assignment, rows: OverviewRow[]): Promise<Ready> {
  const [checks, students] = await Promise.all([api.readyCheck(a.id), api.studentList()]);
  const check = new Map<number, ReadyRow>(checks.map((r) => [r.studentId, r]));
  const who = new Map<number, Student>(students.map((s) => [s.id!, s]));
  const out: Ready = { rows: [], waiting: 0 };
  for (const { studentId } of rows) {
    const r = check.get(studentId);
    const s = who.get(studentId);
    if (!r || !s) continue;
    if (started(r)) out.rows.push({ studentId, look: lookAt(r, s, students, a.blind) });
    else if (r.papers.length) out.waiting++;
  }
  return out;
}

export function readySection(a: Assignment, rows: OverviewRow[], ready: Ready): HTMLElement | null {
  if (!rows.length || !a.rubricId) return null;
  const name = new Map(rows.map((r) => [r.studentId, r.name]));
  const look = ready.rows.filter((r) => r.look.length);
  const clear = ready.rows.length - look.length;
  const students = (n: number) => `${n} student${n === 1 ? "" : "s"}`;
  const waiting = ready.waiting ? ` ${students(ready.waiting)} with a paper ${ready.waiting === 1 ? "has" : "have"} not been started.` : "";
  return h("section", { "aria-labelledby": "ready-h" },
    h("h2", { id: "ready-h" }, "Ready to return"),
    !ready.rows.length
      ? h("p", {}, "Once you start grading, this lists anything unfinished, so you can look before you hand work back.")
      : h("p", { class: "ready-sum" },
          h("span", { class: `state ${look.length ? "state-in-progress" : "state-graded"}` }, icon(look.length ? "status-in-progress" : "status-graded"), look.length ? `${look.length} to look at` : "Nothing to look at"),
          ` ${clear} of ${students(ready.rows.length)} you have started ${clear === 1 ? "has" : "have"} nothing unfinished.${waiting}`),
    look.length ? h("div", { class: "table-wrap" }, h("table", { class: "data" },
      h("caption", {}, "Worth a look before you hand them back. Nothing here stops you."),
      h("thead", {}, h("tr", {}, ["Student", "Look at", ""].map((c) => h("th", { scope: "col" }, c)))),
      h("tbody", {}, look.map((r) => h("tr", {},
        h("th", { scope: "row" }, name.get(r.studentId) ?? "A student"),
        h("td", {}, h("ul", { class: "ready-list" }, r.look.map((t) => h("li", {}, t)))),
        h("td", { class: "actions" }, h("button", { type: "button", class: "small", "aria-label": `Open ${name.get(r.studentId) ?? "this student"}`, onclick: () => go({ view: "grade", assignmentId: a.id, studentId: r.studentId }) }, "Open")),
      ))))) : null,
    ready.rows.length ? h("p", { class: "hint" }, "This checks that nothing was left blank, not whether the feedback is right. Names are looked for in your comments and note, and a nickname or a misspelled name is missed.") : null,
  );
}
