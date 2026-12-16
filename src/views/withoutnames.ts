// SPDX-License-Identifier: Apache-2.0
// Saving copies of papers without names, to show to someone else. Each copy is a new PDF made from pictures of the paper's pages with the
// names painted out, so a name that was found is gone from the file and not only covered. Comments and scores are not in it.
//
// Finding names is never certain, so the list shown afterwards says what to look at on each paper before it is shared.

import { api, type Student, type WorkFile } from "../api.ts";
import { NameFinder, opening } from "../names.ts";
import { dialog, errorText, h, pickFolder, status } from "../ui.ts";
import { openPages, type Clean } from "./pages.ts";

const many = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const onPages = (ns: number[]) => `${ns.length === 1 ? "page" : "pages"} ${ns.join(", ")}`;

const SCAN = "This paper is a scan or a picture, with no words the computer can read, so names cannot be found.";

/** The paper's pages with the names gone. They are laid out out of sight, because the place of each word is read from the layout. */
async function cleanPages(data: ArrayBuffer, paragraphs: Parameters<typeof openPages>[1], names: NameFinder): Promise<Clean> {
  const stage = h("div", { class: "offstage", "aria-hidden": "true", inert: true });
  document.body.append(stage);
  const pages = await openPages(data, paragraphs, names).catch((e) => {
    stage.remove();
    throw e;
  });
  try {
    stage.append(pages.el);
    pages.fit(1);
    return await pages.clean();
  } finally {
    pages.close();
    stage.remove();
  }
}

/** Asks for a folder and writes a copy without names for each paper, then says what to check. `shown` is how the screen names a student. */
export async function saveWithoutNames(works: WorkFile[], shown: (studentId: number) => string): Promise<void> {
  if (!works.length) return status("There are no papers to copy yet.");
  let go = false;
  await dialog(works.length === 1 ? "Save a copy without names?" : "Save copies without names?", h("div", {},
    h("p", {}, "Makes a new PDF of each paper, with names blacked out where they are found. Each file is named with the student's code. Your comments, the scores and the file's hidden details are not included, and the papers themselves are not changed."),
    h("p", {}, "Some names may be missed: nicknames, misspellings, and names in pictures. Look over every copy before you share it. What a student wrote about can also show who they are."),
    h("p", { class: "hint" }, "A copy saved earlier in the same folder is replaced.")), [
    { label: "Choose a folder\u2026", primary: true, run: () => { go = true; } },
    { label: "Cancel", run: () => undefined },
  ]);
  if (!go) return;
  const folder = await pickFolder("Folder for the copies without names");
  if (!folder) return;

  const course = (await api.courseInfo())?.dir;
  const students: Student[] = await api.studentList();
  const saved: { who: string; file: string; removed: number; check: string[] }[] = [];
  const out: string[] = [];
  for (const [i, w] of works.entries()) {
    status(works.length === 1 ? "Making the copy\u2026" : `Making copy ${i + 1} of ${works.length}\u2026`);
    const student = students.find((s) => s.id === w.studentId);
    const nth = works.filter((x) => x.studentId === w.studentId);
    const who = shown(w.studentId) + (nth.length > 1 ? `, file ${nth.indexOf(w) + 1}` : "");
    try {
      if (!student) throw new Error("This student is no longer in the course.");
      const names = new NameFinder(student, students, await api.hiddenWords(w.id));
      const kind = w.originalName.split(".").pop()?.toLowerCase() ?? "";
      if (!["pdf", "docx", "txt", "md"].includes(kind)) throw new Error("Names cannot be found in this kind of file.");
      const paragraphs = await api.workText(w.id).catch((e) => {
        throw /no text to read/.test(String(e)) ? new Error(SCAN) : e;
      });
      const check: string[] = [];
      let clean: Clean | null = null;
      let words: string[] = [];
      let removed = 0;
      let left = 0;
      let data: ArrayBuffer | null = null;
      if (kind === "pdf") data = await api.workPages(w.id);
      // Word may be missing, or the course locked; then the words are used.
      else if (kind === "docx") data = await api.workPages(w.id).catch(() => null);
      if (data) {
        clean = await cleanPages(data, paragraphs, names);
        if (clean.unread.length === clean.pages.length) throw new Error(SCAN);
        ({ removed, left } = clean);
        if (clean.pictures.length) check.push(`Pictures are not checked: look at ${onPages(clean.pictures)}.`);
        if (clean.unread.length) check.push(`No words could be read on ${onPages(clean.unread)}.`);
        if (clean.notes.length) check.push(`Notes or form answers added on top of ${onPages(clean.notes)} are left out.`);
      } else {
        const lead = opening(paragraphs.map((p) => p.text));
        words = paragraphs.map((p, k) => {
          const r = names.strip(p.text, k < lead ? "top" : "body");
          removed += r.removed;
          left += r.left;
          return r.text;
        });
        if (!words.some((t) => t.trim())) throw new Error("There are no words in this file.");
        check.push("Made from the paper's words only, without its layout or pictures.");
      }
      if (!removed) check.unshift("No name was found, so one may still show.");
      if (left) check.push(`Part of the student's name is left in ${many(left, "place")}, where it may be an author the paper cites.`);
      // The numbers of papers mean nothing in another course.
      if ((await api.courseInfo())?.dir !== course) throw new Error("The course was closed before this copy was made.");
      const r = await api.saveWithoutNames(w.id, folder, clean?.pages ?? [], words);
      saved.push({ who: who === r.code ? r.code : `${r.code} (${who})`, file: r.file, removed, check });
    } catch (e) {
      out.push(`${who}: ${student ? new NameFinder(student, students).mask(errorText(e), "top") : errorText(e)}`);
    }
  }

  status(`Saved ${many(saved.length, "copy").replace("copys", "copies")} without names to ${folder}.${out.length ? ` ${out.length} left out.` : ""} Look over each one before you share it.`);
  await dialog(saved.length ? "Look these over before you share them" : "No copies were saved", h("div", {},
    saved.length ? h("p", {}, "Open each copy and read it through. If a name still shows, go to that paper, choose Hide names, select the name and choose Hide this. Then save the copy again.") : null,
    saved.length ? h("div", { class: "table-wrap" }, h("table", { class: "data" },
      h("caption", {}, `Copies in ${folder}`),
      h("thead", {}, h("tr", {}, ["Paper", "Places removed", "Look at"].map((c) => h("th", { scope: "col" }, c)))),
      h("tbody", {}, saved.map((s) => h("tr", {}, h("th", { scope: "row" }, s.who), h("td", { class: "num" }, String(s.removed)), h("td", {}, s.check.length ? s.check.join(" ") : "The whole paper, as always")))))) : null,
    out.length ? h("div", {}, h("p", {}, "Left out, with no copy made:"), h("ul", {}, out.map((t) => h("li", {}, t)))) : null),
  [{ label: "OK", primary: true, run: () => undefined }]);
}
