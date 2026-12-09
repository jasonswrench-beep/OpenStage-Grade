// SPDX-License-Identifier: Apache-2.0
// Bringing in a rubric the instructor already has: from a file (Excel, CSV, Word or PDF), or from another course. A file is read and shown
// as the rubric it would make, with notes on anything guessed; nothing is created until the instructor says so, and the builder then opens
// to adjust it. The file itself is only read.

import { api, type Assignment, type Rubric, type RubricReading } from "../api.ts";
import { formatMilli } from "../logic.ts";
import { go } from "../state.ts";
import { dialog, fail, field, h, pickFiles, pickFolder, pickSave, status } from "../ui.ts";

const RUBRIC_EXTS = ["xlsx", "csv", "tsv", "docx", "pdf"];

/** The rubric as a table: criteria down the side, levels with their scores and descriptions. */
function rubricPreview(r: Rubric): HTMLElement {
  return h("div", { class: "table-wrap rubric-preview" },
    h("table", { class: "data" },
      h("caption", {}, `${r.criteria.length} criteria, ${r.weighted ? "weighted by percentage" : `${formatMilli(r.criteria.reduce((t, c) => t + (c.subrows.length ? c.subrows.reduce((u, s) => u + s.max, 0) : c.max), 0))} points in all`}`),
      h("thead", {}, h("tr", {}, ["Criterion", "Out of", "Levels (score: description)"].map((x) => h("th", { scope: "col" }, x)))),
      h("tbody", {}, r.criteria.map((c) => {
        const levels = c.subrows.length
          ? c.subrows.flatMap((s) => s.levels.map((l) => `${s.letter}. ${s.title}, ${l.label} (${formatMilli(l.score)})${l.description ? `: ${l.description}` : ""}`))
          : c.levels.map((l) => `${l.label || "(no name)"} (${formatMilli(l.score)})${l.description ? `: ${l.description}` : ""}`);
        const max = c.subrows.length ? c.subrows.reduce((t, s) => t + s.max, 0) : c.max;
        return h("tr", {},
          h("th", { scope: "row" }, c.title, c.description ? h("div", { class: "hint" }, c.description) : ""),
          h("td", { class: "num" }, formatMilli(max)),
          h("td", {}, h("ul", { class: "plain" }, levels.map((t) => h("li", {}, t)))),
        );
      })),
    ),
  );
}

/** Opens the builder on a newly created rubric, tied to the assignment when there is one. */
function openBuilt(id: number, assignment: Assignment | null): void {
  if (assignment) go({ view: "rubric", id, assignmentId: assignment.id, attach: true });
  else go({ view: "rubric", id });
}

async function assignmentFor(assignmentId?: number): Promise<Assignment | null> {
  if (!assignmentId) return null;
  return (await api.assignmentList()).find((a) => a.id === assignmentId) ?? null;
}

/** Imports a rubric from an Excel, CSV, Word or PDF file, after showing what was read. */
export async function importRubricFile(assignmentId?: number): Promise<void> {
  const [path] = await pickFiles("A rubric (Excel, CSV, Word or PDF)", RUBRIC_EXTS, false);
  if (!path) return;
  const assignment = await assignmentFor(assignmentId);
  const sources = await api.rubricFileTables(path);
  const base = path.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, "");

  const name = h("input", { type: "text", value: base });
  const table = h("select", {}, sources.map((s, i) => h("option", { value: String(i) }, `${s.name} (${s.rows} row${s.rows === 1 ? "" : "s"})`)));
  const turn = h("input", { type: "checkbox" });
  const result = h("div", { "aria-live": "polite" });
  let reading: RubricReading | null = null;

  const read = async () => {
    reading = null;
    result.replaceChildren(h("p", {}, "Reading…"));
    try {
      reading = await api.rubricFileRead(path, Number(table.value), turn.checked, name.value);
      const r = reading;
      result.replaceChildren(
        h("p", {}, r.layout === "grid"
          ? "Read as a grid: criteria down the left, levels across the top."
          : "Read one row per level, with Criterion, Level and Score columns."),
        r.notes.length ? h("div", { class: "notice" }, h("p", {}, h("strong", {}, "Check these:")), h("ul", {}, r.notes.map((n) => h("li", {}, n)))) : "",
        rubricPreview(r.rubric),
      );
    } catch (e) {
      result.replaceChildren(h("p", { class: "problem", role: "alert" }, String(e)), h("p", { class: "hint" },
        "If the levels run down the side instead of across the top, tick \"Levels run down the side\". If another table in the file is the rubric, choose it above."));
    }
  };
  table.addEventListener("change", () => void read());
  turn.addEventListener("change", () => void read());

  const body = h("div", {},
    h("p", {}, "The rubric is read from the file and shown below before anything is made. Afterwards it opens in the builder, where you can change anything. The file itself is not changed."),
    field("Rubric name", name),
    sources.length > 1 ? field("Table to read", table) : "",
    h("label", { class: "check" }, turn, " Levels run down the side (criteria across the top)"),
    result,
  );
  const shown = dialog("Import a rubric", body, [
    {
      label: "Create this rubric",
      primary: true,
      run: async () => {
        if (!reading) {
          status("Nothing usable was read from this file yet.", "error");
          return true;
        }
        const r = reading as RubricReading;
        const saved = await api.rubricSave({ ...r.rubric, name: name.value.trim() || base });
        status(`Created the rubric ${saved.name}. Check it, then save and return.`);
        openBuilt(saved.id!, assignment);
      },
    },
    { label: "Cancel", run: () => {} },
  ]);
  await read();
  await shown;
}

/** Copies one or more rubrics from another course into this one. */
export async function copyRubricFromCourse(assignmentId?: number): Promise<void> {
  const dir = await pickFolder("The other course's folder (the one that holds course.osgrade)");
  if (!dir) return;
  const assignment = await assignmentFor(assignmentId);
  const other = await api.rubricOtherCourse(dir);
  if (!other.rubrics.length) return status(`${other.course || "That course"} has no rubrics to copy.`, "error");
  const boxes = other.rubrics.map((r) => ({ r, box: h("input", { type: "checkbox", checked: other.rubrics.length === 1 }) }));
  const body = h("div", {},
    h("p", {}, `Rubrics in ${other.course || other.dir}. Copies are made in this course; the other course is only read, and no student information is read from it.`),
    h("fieldset", {},
      h("legend", {}, "Rubrics to copy"),
      boxes.map(({ r, box }) => h("label", { class: "check" }, box, ` ${r.name} (${r.criteria} criteria, ${r.weighted ? "weighted" : `${formatMilli(r.max)} points`})`)),
    ),
  );
  await dialog("Copy rubrics from another course", body, [
    {
      label: "Copy the chosen rubrics",
      primary: true,
      run: async () => {
        const ids = boxes.filter((b) => b.box.checked).map((b) => b.r.id);
        if (!ids.length) {
          status("Tick at least one rubric to copy.", "error");
          return true;
        }
        const made = await api.rubricCopyFrom(other.dir, ids);
        status(`Copied ${made.length} rubric${made.length === 1 ? "" : "s"}.`);
        if (made.length === 1) openBuilt(made[0].id!, assignment);
        else go({ view: "rubrics" });
      },
    },
    { label: "Cancel", run: () => {} },
  ]);
}

/** Saves a sample file showing the layout an import reads (Excel, Word or CSV by the name chosen), to fill in and import. */
export async function saveSampleFile(kind: "comments" | "rubric"): Promise<void> {
  const what = kind === "rubric" ? "a rubric" : "comments";
  const path = await pickSave(`Save a sample file for ${what} (Excel, Word or CSV by the file type)`, `sample ${kind === "rubric" ? "rubric" : "comments"}.xlsx`, ["xlsx", "docx", "csv"]);
  if (!path) return;
  try {
    await api.sampleFile(kind, path);
    status(`Saved ${path}. Open it, replace the samples with your own, then import it.`);
  } catch (e) { fail(e); }
}
