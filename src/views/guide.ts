// SPDX-License-Identifier: Apache-2.0
// The step guide: the order the work goes in, why each step matters, and where each one stands, with the button that does it.
// Status is always said in words (Done, To do, 3 of 12) as well as shown by an icon, never by colour alone.

import { api, type Assignment, type OverviewRow, type RubricSummary, type WorkFile } from "../api.ts";
import { formatMilli, gradingStatus } from "../logic.ts";
import { go } from "../state.ts";
import { fail, h, icon, status } from "../ui.ts";

type State = "done" | "todo" | "partly" | "optional";

interface Step {
  title: string;
  why: string;
  state: State;
  /** Words for the state, read out with the step. */
  said: string;
  body: (HTMLElement | null)[];
}

function stepItem(s: Step, n: number): HTMLElement {
  const iconName = s.state === "done" ? "status-graded" : s.state === "partly" ? "status-in-progress" : "status-not-started";
  return h("li", { class: `step step-${s.state}` },
    h("div", { class: "step-head" },
      h("span", { class: "step-num", "aria-hidden": "true" }, String(n)),
      h("h3", {}, s.title),
      h("span", { class: `state state-${s.state}` }, icon(iconName), s.said),
    ),
    h("p", { class: "step-why" }, s.why),
    ...s.body,
  );
}

function rubricLabel(r: RubricSummary): string {
  return `${r.name} (${r.weighted ? "weighted" : formatMilli(r.max) + " points"})`;
}

/** Moves to a heading on this page, for the keyboard as well as the eye. */
function goTo(id: string): void {
  const el = document.getElementById(id);
  if (!el) return;
  el.setAttribute("tabindex", "-1");
  el.scrollIntoView({ block: "start" });
  el.focus();
}

/** The steps for one assignment, at the top of its page. */
export function assignmentSteps(a: Assignment, rubrics: RubricSummary[], rows: OverviewRow[], files: WorkFile[], onImportRubric: () => void, onCopyRubric: () => void, look = 0): HTMLElement {
  const rubric = rubrics.find((r) => r.id === a.rubricId) ?? null;
  const withWork = rows.filter((r) => r.files > 0).length;
  const graded = rows.filter((r) => gradingStatus(r.scoredRows, r.total?.complete ?? false) === "graded").length;
  const firstToGrade = rows.find((r) => r.files > 0 && gradingStatus(r.scoredRows, r.total?.complete ?? false) !== "graded") ?? rows.find((r) => r.files > 0) ?? rows[0];

  const choose = h("select", { "aria-label": "Rubric for this assignment" },
    h("option", { value: "" }, rubric ? "No rubric" : "Choose a rubric…"),
    rubrics.map((r) => h("option", { value: String(r.id), selected: r.id === a.rubricId }, rubricLabel(r))),
  );
  choose.addEventListener("change", async () => {
    try {
      await api.assignmentUpdate({ ...a, rubricId: choose.value ? Number(choose.value) : null });
      status(choose.value ? "Rubric chosen." : "Rubric removed from this assignment.");
      go({ view: "assignment", id: a.id });
    } catch (e) { fail(e); }
  });
  const rubricStep: Step = {
    title: "Rubric",
    why: "The rubric is what you score against: its criteria and levels become the rows you pick on the grading screen and the form the student receives.",
    state: rubric ? "done" : "todo",
    said: rubric ? "Done" : "To do",
    body: [
      rubric ? h("p", {}, "Using ", h("strong", {}, rubric.name), ".") : null,
      h("div", { class: "button-row" },
        rubrics.length ? choose : null,
        rubric ? h("button", { type: "button", class: "small", onclick: () => go({ view: "rubric", id: rubric.id, assignmentId: a.id }) }, "Edit this rubric") : null,
        h("button", { type: "button", class: rubric ? "small" : "small primary", onclick: () => go({ view: "rubric", id: null, assignmentId: a.id, attach: true }) }, "Build a new rubric"),
        h("button", { type: "button", class: "small", onclick: onImportRubric }, "Import a rubric from a file…"),
        h("button", { type: "button", class: "small", onclick: onCopyRubric }, "Copy from another course…"),
      ),
    ],
  };

  const studentsStep: Step = {
    title: "Students",
    why: "Each paper and score belongs to a student. Import your class list to match papers to names, or skip this: papers added without a roster each become a student named from the file.",
    state: rows.length ? "done" : "optional",
    said: rows.length ? `${rows.length} student${rows.length === 1 ? "" : "s"}` : "Optional",
    body: [h("div", { class: "button-row" }, h("button", { type: "button", class: "small", onclick: () => go({ view: "roster" }) }, rows.length ? "Open the roster" : "Import a roster…"))],
  };

  const papersStep: Step = {
    title: "Papers",
    why: "The students' files, copied into the course so you can read them beside the rubric. Your own copies are never changed.",
    state: !files.length ? "todo" : withWork === rows.length ? "done" : "partly",
    said: !files.length ? "To do" : `${withWork} of ${rows.length} have work`,
    body: [h("p", { class: "hint" }, "Use the buttons under Students below to add files, a folder, or a .zip download from your learning management system.")],
  };

  const gradeStep: Step = {
    title: "Grade",
    why: "Read each paper, pick a level for every row, add comments from this assignment's own list or your library, and write a note to the student. Everything saves as you go.",
    state: !rows.length || !graded ? "todo" : graded === rows.length ? "done" : "partly",
    said: rows.length ? `${graded} of ${rows.length} graded` : "To do",
    body: [h("div", { class: "button-row" },
      h("button", {
        type: "button", class: rubric && files.length ? "small primary" : "small",
        disabled: !rubric || !firstToGrade,
        onclick: () => firstToGrade && go({ view: "grade", assignmentId: a.id, studentId: firstToGrade.studentId }),
      }, graded ? "Continue grading" : "Start grading"),
      !rubric ? h("span", { class: "hint" }, "Choose a rubric first.") : null,
    )],
  };

  const exportStep: Step = {
    title: "Give back and record",
    why: "Ready to return lists anything unfinished. Then make graded PDFs, PDF forms or annotated Word copies to return to students, and a grade file to upload to your learning management system by hand.",
    state: graded ? "partly" : "todo",
    said: !graded ? "After grading" : look ? `${look} to look at first` : "Ready",
    body: [h("div", { class: "button-row" }, graded ? h("button", { type: "button", class: "small", onclick: () => goTo("ready-h") }, "Go to Ready to return") : null, h("button", { type: "button", class: "small", onclick: () => goTo("export-h") }, "Go to Export"))],
  };

  return h("section", { class: "panel steps-panel", "aria-labelledby": "steps-h" },
    h("h2", { id: "steps-h" }, "Steps"),
    h("ol", { class: "steps" }, [rubricStep, studentsStep, papersStep, gradeStep, exportStep].map(stepItem)),
  );
}

/** For a course with no assignments yet: what the app is for and the order of the work. */
export function courseIntro(): HTMLElement {
  const items: [string, string][] = [
    ["Make or import a rubric", "Under Rubrics: build one, copy one from another course, or import it from a Word, Excel, CSV or PDF file."],
    ["Add students (optional)", "Under Roster: import your class list, so papers match to names. Without one, each paper becomes a student."],
    ["Add an assignment and its papers", "Below: name the assignment, or copy one from another course with its rubric and comments. Then add the papers, a folder of them, or your learning management system's .zip."],
    ["Grade", "Pick a level for each row, insert comments from your library by code or search, and write a note to the student."],
    ["Give back and record", "Write PDF forms and annotated Word copies for students, and a grade file for your learning management system."],
  ];
  return h("section", { class: "panel steps-panel", "aria-labelledby": "intro-h" },
    h("h2", { id: "intro-h" }, "How grading works here"),
    h("ol", { class: "steps" }, items.map(([t, why], i) =>
      h("li", { class: "step" }, h("div", { class: "step-head" }, h("span", { class: "step-num", "aria-hidden": "true" }, String(i + 1)), h("h3", {}, t)), h("p", { class: "step-why" }, why)),
    )),
  );
}
