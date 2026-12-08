// SPDX-License-Identifier: Apache-2.0
// Answer-sheet scores from OpenAssess: the Scores sheet of its results workbook (or the scores CSV) goes into one rubric row, each sheet's
// Earned of Possible scaled to that row's maximum. Rows are matched by the name or ID typed in OpenAssess's Name column; nothing is saved
// until the instructor has looked at the review and pressed Save.

import { api, type AnswerProposal, type Assignment, type Student } from "../api.ts";
import { formatMilli, scaleMilli } from "../logic.ts";
import { go } from "../state.ts";
import { dialog, field, h, pickFiles, status } from "../ui.ts";

export async function importAnswerSheet(a: Assignment): Promise<void> {
  const [path] = await pickFiles("OpenAssess scores (results workbook .xlsx or scores .csv)", ["xlsx", "csv"], false);
  if (!path) return;
  const [preview, students] = await Promise.all([api.answerSheetPreview(a.id, path), api.studentList()]);
  const byId = new Map<number, Student>(students.filter((s) => s.id !== null).map((s) => [s.id as number, s]));
  const rows = preview.rows;

  const target = h(
    "select",
    {},
    preview.targets.map((t, i) => h("option", { value: String(i) }, `${t.label} (out of ${formatMilli(t.max)})`)),
  );
  const summary = h("p", { id: "answers-summary", "aria-live": "polite" });
  const tbody = h("tbody");
  const picks: HTMLSelectElement[] = [];
  const scoreCells: HTMLElement[] = [];
  const noteCells: HTMLElement[] = [];
  let existing = new Set<number>();

  const studentSelect = (r: AnswerProposal, i: number): HTMLSelectElement => {
    const likely = r.studentId !== null ? [r.studentId, ...r.candidates] : r.candidates;
    const first = likely.map((id) => byId.get(id)).filter((s): s is Student => !!s);
    const rest = students.filter((s) => !likely.includes(s.id as number));
    const opt = (s: Student) => h("option", { value: String(s.id) }, s.sisId ? `${s.name} (${s.sisId})` : s.name);
    const chosen = r.studentId !== null && r.settled ? String(r.studentId) : "";
    const sel = h(
      "select",
      { "aria-label": `Student for sheet ${r.sheet}` },
      h("option", { value: "" }, "Skip this row"),
      first.length ? h("optgroup", { label: "Possible matches" }, first.map(opt)) : null,
      h("optgroup", { label: "All students" }, rest.map(opt)),
    );
    sel.value = chosen;
    sel.addEventListener("change", redraw);
    picks[i] = sel;
    return sel;
  };

  rows.forEach((r, i) => {
    const score = h("td");
    const note = h("td");
    scoreCells[i] = score;
    noteCells[i] = note;
    tbody.append(
      h("tr", {}, h("th", { scope: "row" }, r.sheet), h("td", {}, r.name || "(blank)"), score, h("td", {}, studentSelect(r, i)), note),
    );
  });

  function redraw(): void {
    const t = preview.targets[Number(target.value)];
    const counts = new Map<string, number>();
    for (const p of picks) if (p.value) counts.set(p.value, (counts.get(p.value) ?? 0) + 1);
    let saving = 0;
    let replacing = 0;
    let doubled = 0;
    rows.forEach((r, i) => {
      scoreCells[i].textContent = `${formatMilli(r.earned)} of ${formatMilli(r.possible)}, so ${formatMilli(scaleMilli(r.earned, r.possible, t.max))} of ${formatMilli(t.max)}`;
      const notes: string[] = [];
      const v = picks[i].value;
      if (!r.settled) {
        const who = r.studentId !== null ? byId.get(r.studentId)?.name : undefined;
        notes.push(`Not settled in OpenAssess (${r.note.replace(/^No:\s*/, "")}). Skipped unless you choose a student${who ? ` (it matches ${who})` : ""}.`);
      }
      if (!r.name) notes.push("No name was typed in OpenAssess.");
      else if (r.studentId === null && r.candidates.length > 1) notes.push("More than one student matches. Choose one.");
      else if (r.studentId === null && r.candidates.length === 1) notes.push("Another row matches this student too. Choose which row is theirs.");
      else if (r.studentId === null) notes.push("No student matches this name or ID.");
      if (v) {
        saving++;
        if (existing.has(Number(v))) {
          replacing++;
          notes.push("Replaces this student's current score in the row.");
        }
        if ((counts.get(v) ?? 0) > 1) {
          doubled++;
          notes.push("Error: this student is chosen for more than one row.");
        }
      }
      noteCells[i].textContent = notes.join(" ");
    });
    const skipped = rows.length - saving;
    summary.textContent =
      `${rows.length} row${rows.length === 1 ? "" : "s"}: ${saving} to save, ${skipped} skipped` +
      (replacing ? `, ${replacing} replacing a current score` : "") +
      (doubled ? `. ${doubled} rows share a student: fix them before saving.` : ".");
  }

  const loadExisting = async () => {
    const t = preview.targets[Number(target.value)];
    existing = new Set(await api.answerSheetExisting(a.id, t.criterionId, t.subrowId));
    redraw();
  };
  target.addEventListener("change", () => void loadExisting());
  await loadExisting();

  const body = h(
    "div",
    { class: "answers-import" },
    h("p", {}, "Each sheet's score is scaled to the rubric row you choose. Check the student for every row; rows left on Skip are not saved."),
    a.blind ? h("p", { class: "notice" }, "This assignment uses blind grading. Matching sheets to students shows their names here; the grading screen still shows codes.") : null,
    field("Rubric row for these scores", target),
    summary,
    h(
      "div",
      { class: "table-wrap" },
      h(
        "table",
        { class: "data", "aria-describedby": "answers-summary" },
        h("thead", {}, h("tr", {}, ["Sheet", "Name in OpenAssess", "Score", "Student", "Notes"].map((c) => h("th", { scope: "col" }, c)))),
        tbody,
      ),
    ),
  );

  await dialog("Answer-sheet scores from OpenAssess", body, [
    {
      label: "Save scores",
      primary: true,
      run: async () => {
        const t = preview.targets[Number(target.value)];
        const chosen = rows.map((r, i) => ({ r, v: picks[i].value })).filter((x) => x.v);
        const ids = chosen.map((x) => x.v);
        if (new Set(ids).size !== ids.length) {
          status("Two rows are given to the same student. Choose one, or skip the other.", "error");
          return true;
        }
        if (!chosen.length) {
          status("No rows have a student chosen, so nothing was saved.");
          return;
        }
        const n = await api.answerSheetApply(
          a.id,
          t.criterionId,
          t.subrowId,
          chosen.map(({ r, v }) => ({ studentId: Number(v), earned: r.earned, possible: r.possible })),
        );
        status(`Saved ${n} answer-sheet score${n === 1 ? "" : "s"} into ${t.label}, scaled to ${formatMilli(t.max)} points.`);
        go({ view: "assignment", id: a.id });
      },
    },
    { label: "Cancel", run: () => undefined },
  ]);
}
