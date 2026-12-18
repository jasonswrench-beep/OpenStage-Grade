// SPDX-License-Identifier: Apache-2.0
// Adding student papers in bulk: files, a folder, or the .zip a learning management system makes. Papers are matched to students by
// the names in them; any that match no one are listed with a student picker beside each, so nothing is left to guesswork.

import { api, type Assignment, type Incoming, type OverviewRow, type WorkFile } from "../api.ts";
import { typedName } from "../logic.ts";
import { dialog, h, pickFiles, pickFolder, status } from "../ui.ts";

export const WORK_EXTS = ["docx", "pdf", "txt", "md", "png", "jpg", "jpeg", "gif", "webp", "mp3", "m4a", "aac", "wav", "ogg", "oga", "opus", "flac", "mp4", "m4v", "webm", "mov"];

/** Asks for papers: files (a .zip counts as many) or one folder. Returns the picked paths, or none if cancelled. */
export async function pickPapers(from: "files" | "folder", title: string): Promise<string[]> {
  if (from === "folder") {
    const f = await pickFolder(title);
    return f ? [f] : [];
  }
  return pickFiles(title, [...WORK_EXTS, "zip"]);
}

/** A list of what was left out, if anything. */
export function skippedList(skipped: string[]): HTMLElement | null {
  if (!skipped.length) return null;
  return h("details", {}, h("summary", {}, `${skipped.length} file(s) left out`), h("ul", {}, skipped.map((s) => h("li", {}, s))));
}

/** Adds papers matched to the roster, then asks who wrote any that did not match. `rows` give the names (or blind codes) shown. */
export async function addMatchedPapers(a: Assignment, rows: OverviewRow[], paths: string[]): Promise<void> {
  status("Reading the papers…");
  const r = await api.workMatch(a.id, paths);
  if (!r.unmatched.length) {
    status(`Added ${r.matched.length} paper(s), each matched to a student.`);
    if (r.skipped.length) await dialog("Papers added, with some left out", h("div", {}, skippedList(r.skipped)), [{ label: "OK", primary: true, run: () => undefined }]);
    return;
  }
  await assignUnmatched(a, rows, r.matched, r.unmatched, r.names, r.skipped);
}

async function assignUnmatched(a: Assignment, rows: OverviewRow[], matched: WorkFile[], unmatched: Incoming[], names: string[], skipped: string[]): Promise<void> {
  // The rows come in the roster's order (by last name, or by code when names are hidden), as the Roster page lists them.
  const sorted = rows;
  const hint = h("p", { class: "hint", id: "new-student-hint", hidden: true }, "New students are added to the roster. The name comes from the file, so check it. Type it as Last, First to sort it by last name. Two papers with the same new name go to one student.");
  const picks = unmatched.map((inc, i) => {
    const sel = h("select", { "aria-label": `Student who wrote ${inc.label}` },
      h("option", { value: "" }, "Leave it out"),
      h("option", { value: "new" }, "New student…"),
      sorted.map((r) => h("option", { value: String(r.studentId) }, r.name)),
    );
    const name = h("input", { type: "text", autocomplete: "off", value: names[i] ?? "", "aria-label": `New student's name for ${inc.label}`, "aria-describedby": "new-student-hint" });
    const fresh = h("div", { class: "new-student", hidden: true }, name);
    sel.addEventListener("change", () => {
      fresh.hidden = sel.value !== "new";
      hint.hidden = !picks.some((p) => p.sel.value === "new");
    });
    return { inc, sel, name, fresh, done: false };
  });
  const table = h("table", { class: "data" },
    h("caption", {}, "Pick the student for each paper"),
    h("thead", {}, h("tr", {}, h("th", { scope: "col" }, "Paper"), h("th", { scope: "col" }, "Student"))),
    h("tbody", {}, picks.map(({ inc, sel, fresh }) => h("tr", {}, h("th", { scope: "row" }, inc.label), h("td", {}, sel, fresh)))),
  );
  let added = 0;
  let students = 0;
  /** Students made here, by name, so a second try or a second paper finds them. */
  const made = new Map<string, number>();
  await dialog(
    "Who wrote these papers?",
    h("div", {},
      h("p", {}, `${matched.length} paper(s) were matched by the names in them. ${unmatched.length} could not be, because their names point to no student or to more than one (anonymised downloads do this). Choose the student for each one, add a new student, or leave it out.`),
      h("div", { class: "table-wrap" }, table),
      hint,
      skippedList(skipped),
    ),
    [
      {
        label: "Add the chosen papers",
        primary: true,
        run: async () => {
          // Every new name is checked before anything is added.
          const roster = new Set((await api.studentList()).map((s) => s.name.toLowerCase()));
          for (const { inc, sel, name, done } of picks) {
            if (sel.value !== "new" || done) continue;
            const typed = typedName(name.value).name;
            const why = !typed
              ? `Type a name for the new student who wrote ${inc.label}.`
              : roster.has(typed.toLowerCase()) && !made.has(typed.toLowerCase())
                ? `${typed} is already on the roster. Choose that student for ${inc.label}, or, if this is someone else, add something to the name to tell them apart.`
                : "";
            if (why) {
              name.focus();
              throw new Error(why);
            }
          }
          for (const p of picks) {
            if (!p.sel.value || p.done) continue;
            let student = Number(p.sel.value);
            if (p.sel.value === "new") {
              const n = typedName(p.name.value);
              const key = n.name.toLowerCase();
              if (!made.has(key)) {
                made.set(key, await api.studentSave({ id: null, sortName: "", sisId: "", email: "", username: "", lmsId: "", section: "", ...n }));
                students += 1;
              }
              student = made.get(key)!;
            }
            await api.workAddIncoming(a.id, student, [p.inc]);
            p.done = true;
            added += 1;
          }
        },
      },
      { label: "Cancel", run: () => undefined },
    ],
  );
  status(`Added ${matched.length + added} paper(s): ${matched.length} matched by name${added ? `, ${added} chosen by you` : ""}.${students ? ` ${students} new student${students === 1 ? "" : "s"} added to the roster.` : ""}`);
}

/** Moves one paper to another student, chosen from a list. */
export async function movePaper(file: WorkFile, label: string, rows: OverviewRow[]): Promise<boolean> {
  const sel = h("select", {}, rows.filter((r) => r.studentId !== file.studentId).map((r) => h("option", { value: String(r.studentId) }, r.name)));
  let moved = false;
  await dialog(
    "Move this paper to another student",
    h("div", {}, h("p", {}, `${label} goes to the student you choose. Scores and comments already entered stay where they are.`), h("label", {}, "Student ", sel)),
    [
      {
        label: "Move",
        primary: true,
        run: async () => {
          if (!sel.value) return;
          await api.workMove(file.id, Number(sel.value));
          moved = true;
        },
      },
      { label: "Cancel", run: () => undefined },
    ],
  );
  return moved;
}
