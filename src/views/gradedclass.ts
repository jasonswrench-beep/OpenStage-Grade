// SPDX-License-Identifier: Apache-2.0
// Graded PDFs for a whole class, to hand back: each paper on its own pages with its comments and edits, then the rubric and the note to
// the student, the same PDF the grading page saves for one paper. A list afterwards says what to look at.

import { api, type Assignment, type OverviewRow, type Place, type WorkFile } from "../api.ts";
import { flushSaves } from "../logic.ts";
import { dialog, errorText, h, pickFolder, status } from "../ui.ts";
import { withPages } from "./pages.ts";

const many = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const READABLE = ["pdf", "docx", "txt", "md"];

/** `unsure`: the students listed under Ready to return. `rows` are in the order of the page, and name students as the page does: by code while names are hidden. */
export async function saveGradedClass(a: Assignment, rows: OverviewRow[], files: WorkFile[], unsure: Set<number>): Promise<void> {
  const row = new Map(rows.map((r, i) => [r.studentId, { ...r, at: i }]));
  const works = files.filter((w) => row.has(w.studentId)).sort((x, y) => row.get(x.studentId)!.at - row.get(y.studentId)!.at);
  const full = (w: WorkFile) => row.get(w.studentId)?.total?.complete ?? false;
  const done = works.filter(full).length;
  const part = works.length - done;
  const flagged = new Set(works.filter((w) => full(w) && unsure.has(w.studentId)).map((w) => w.studentId)).size;
  if (!works.length) return status("There are no papers to save yet.");

  const all = h("input", { type: "checkbox" });
  let ok = false;
  await dialog("Save graded PDFs for the class", h("div", {},
    h("p", {}, "Makes one PDF for each paper: the student's own pages with your comments and edits, then the rubric and your note. Each file is named for the student, ready to hand back."),
    h("p", {}, done ? `${many(done, "paper")} fully scored.` : "No paper is fully scored yet."),
    part ? h("label", { class: "check" }, all, part === 1 ? " Include the 1 paper that is not fully scored" : ` Include the ${part} papers that are not fully scored`) : null,
    flagged ? h("p", { class: "notice" }, h("strong", {}, "Before you return them: "), `${many(flagged, "fully scored student")} ${flagged === 1 ? "has" : "have"} something to look at under Ready to return, on this page.`) : null,
    a.blind ? h("p", { class: "notice" }, h("strong", {}, "Names: "), "they are hidden on this screen, but these PDFs and their file names show each student's real name, since they go back to the students.") : null,
    h("p", { class: "hint" }, "A graded PDF saved earlier in the same folder is replaced. The PDFs are not encrypted.")), [
    {
      label: "Choose a folder\u2026",
      primary: true,
      run: () => {
        if (!done && !all.checked) {
          status("No paper is fully scored yet. Tick the box to include the others.", "error");
          all.focus();
          return true;
        }
        ok = true;
      },
    },
    { label: "Cancel", run: () => undefined },
  ]);
  if (!ok) return;
  const folder = await pickFolder("Folder for the graded PDFs");
  if (!folder) return;

  await flushSaves();
  const course = (await api.courseInfo())?.dir;
  const list = all.checked ? works : works.filter(full);
  const saved: { who: string; marks: number; check: string[] }[] = [];
  const out: string[] = [];
  for (const [i, w] of list.entries()) {
    status(`Making graded PDF ${i + 1} of ${list.length}\u2026`);
    const nth = works.filter((x) => x.studentId === w.studentId);
    const who = (row.get(w.studentId)?.name ?? "A student") + (nth.length > 1 ? `, file ${nth.indexOf(w) + 1}` : "");
    try {
      const kind = w.originalName.split(".").pop()?.toLowerCase() ?? "";
      if (!READABLE.includes(kind)) throw new Error("this kind of file cannot be put in a PDF. Use Write PDF forms for its rubric and comments.");
      const marks = await api.markList(w.id);
      const check: string[] = [];
      if (!full(w)) check.push("Not fully scored.");
      const paragraphs = await api.workText(w.id).catch((e) => {
        // A scan is handed back on its own pages, with no words to set comments beside.
        if (kind === "pdf" && !marks.length && /no text to read/.test(errorText(e))) return [];
        throw e;
      });
      // Word may be missing, or the course locked; then the words are used.
      const data = kind === "pdf" ? await api.workPages(w.id) : kind === "docx" ? await api.workPages(w.id).catch(() => null) : null;
      let places: Place[] | null = null;
      if (data) {
        places = await withPages(data, paragraphs, null, (pages) => pages.places(marks));
        const found = new Set(places.filter((p) => p.boxes.length).map((p) => p.markId));
        const lost = marks.filter((m) => !found.has(m.id!)).length;
        if (lost) check.push(`The words for ${lost === 1 ? "1 comment or edit" : `${lost} comments or edits`} could not be found on the page.`);
      } else if (kind === "docx") check.push("Made from the paper's words, without its own page layout.");
      // The numbers of papers mean nothing in another course.
      if ((await api.courseInfo())?.dir !== course) throw new Error("the course was closed before this PDF was made.");
      await api.exportGradedClass(w.id, folder, places);
      if (!marks.length) check.push("No comments on the paper itself.");
      saved.push({ who, marks: marks.length, check });
    } catch (e) {
      out.push(`${who}: ${errorText(e)}`);
    }
  }

  const left = out.length ? ` ${out.length} could not be made.` : "";
  status(`Saved ${many(saved.length, "graded PDF")} to ${folder}.${left}`, saved.length ? "info" : "error");
  const look = saved.filter((s) => s.check.length);
  const skipped = all.checked ? 0 : part;
  await dialog(saved.length ? `${many(saved.length, "graded PDF")} saved` : "No graded PDFs were saved", h("div", {},
    saved.length ? h("p", {}, `They are in ${folder}.`) : null,
    out.length ? h("div", {}, h("p", {}, "Not made:"), h("ul", {}, out.map((t) => h("li", {}, t)))) : null,
    skipped ? h("p", {}, `${many(skipped, "paper")} left out, not fully scored yet.`) : null,
    look.length ? h("div", { class: "table-wrap" }, h("table", { class: "data" },
      h("caption", {}, "Worth a look before you hand them back"),
      h("thead", {}, h("tr", {}, ["Paper", "Comments and edits", "Look at"].map((c) => h("th", { scope: "col" }, c)))),
      h("tbody", {}, look.map((s) => h("tr", {}, h("th", { scope: "row" }, s.who), h("td", { class: "num" }, String(s.marks)), h("td", {}, s.check.join(" "))))))) : null),
  [{ label: "OK", primary: true, run: () => undefined }]);
}
