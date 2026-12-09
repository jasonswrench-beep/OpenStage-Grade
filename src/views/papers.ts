// SPDX-License-Identifier: Apache-2.0
// Adding student papers in bulk: files, a folder, or the .zip a learning management system makes. Papers are matched to students by
// the names in them; any that match no one are listed with a student picker beside each, so nothing is left to guesswork.

import { api, type Assignment, type Incoming, type OverviewRow, type WorkFile } from "../api.ts";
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
  await assignUnmatched(a, rows, r.matched, r.unmatched, r.skipped);
}

async function assignUnmatched(a: Assignment, rows: OverviewRow[], matched: WorkFile[], unmatched: Incoming[], skipped: string[]): Promise<void> {
  const sorted = [...rows].sort((x, y) => x.name.localeCompare(y.name));
  const picks = unmatched.map((inc) => {
    const sel = h("select", { "aria-label": `Student who wrote ${inc.label}` },
      h("option", { value: "" }, "Leave it out"),
      sorted.map((r) => h("option", { value: String(r.studentId) }, r.name)),
    );
    return { inc, sel };
  });
  const table = h("table", { class: "data" },
    h("caption", {}, "Pick the student for each paper"),
    h("thead", {}, h("tr", {}, h("th", { scope: "col" }, "Paper"), h("th", { scope: "col" }, "Student"))),
    h("tbody", {}, picks.map(({ inc, sel }) => h("tr", {}, h("th", { scope: "row" }, inc.label), h("td", {}, sel)))),
  );
  let added = 0;
  await dialog(
    "Who wrote these papers?",
    h("div", {},
      h("p", {}, `${matched.length} paper(s) were matched by the names in them. ${unmatched.length} could not be, because their names point to no student or to more than one (anonymised downloads do this). Choose the student for each one, or leave it out.`),
      h("div", { class: "table-wrap" }, table),
      skippedList(skipped),
    ),
    [
      {
        label: "Add the chosen papers",
        primary: true,
        run: async () => {
          for (const { inc, sel } of picks) {
            if (!sel.value) continue;
            await api.workAddIncoming(a.id, Number(sel.value), [inc]);
            added += 1;
          }
        },
      },
      { label: "Cancel", run: () => undefined },
    ],
  );
  status(`Added ${matched.length + added} paper(s): ${matched.length} matched by name${added ? `, ${added} chosen by you` : ""}.`);
}

/** Moves one paper to another student, chosen from a list. */
export async function movePaper(file: WorkFile, label: string, rows: OverviewRow[]): Promise<boolean> {
  const sel = h("select", {}, [...rows].sort((x, y) => x.name.localeCompare(y.name)).filter((r) => r.studentId !== file.studentId).map((r) => h("option", { value: String(r.studentId) }, r.name)));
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
