// SPDX-License-Identifier: Apache-2.0
// Start: create a course folder or open one.

import { api, NEEDS_PASSPHRASE, type CourseInfo } from "../api.ts";
import { app, go, prefs } from "../state.ts";
import { dialog, errorText, fail, field, h, pickFolder, status, empty } from "../ui.ts";
import { pickPapers, skippedList } from "./papers.ts";
import { leftBehindNote } from "./settings.ts";

/** The warning shown when a course folder sits in a folder a cloud service copies. */
async function syncWarningDialog(message: string): Promise<void> {
  await dialog("This course folder is synced to the cloud", h("p", {}, message), [{ label: "I understand", primary: true, run: () => undefined }]);
}

export async function opened(info: CourseInfo): Promise<void> {
  app.course = info;
  prefs.addRecent(info.dir);
  if (info.syncWarning) await syncWarningDialog(info.syncWarning.message);
  if (info.leftBehind.length) {
    await dialog("Some readable files are still in this locked course", leftBehindNote(info.leftBehind), [{ label: "I understand", primary: true, run: () => undefined }]);
  }
  status(`Opened ${info.name}.`);
  await go({ view: "assignments" });
}

export async function openCourse(dir?: string): Promise<void> {
  const folder = dir ?? (await pickFolder("Open a course folder"));
  if (!folder) return;
  try {
    await opened(await api.courseOpen(folder));
  } catch (e) {
    if (errorText(e) === NEEDS_PASSPHRASE) await askPassphrase(folder);
    else fail(e);
  }
}

/** Asks for a locked course's passphrase and opens it; a wrong one keeps the dialog open. */
async function askPassphrase(folder: string): Promise<void> {
  const pass = h("input", { type: "password", autocomplete: "off", spellcheck: "false" });
  // Enter opens the course, as in any sign-in box.
  pass.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      pass.closest("dialog")?.querySelector<HTMLButtonElement>("button.primary")?.click();
    }
  });
  let info: CourseInfo | null = null;
  await dialog("This course is locked", h("div", {},
    empty("locked-course", "Its student data is encrypted. Enter the passphrase that was set when it was locked."),
    field("Passphrase", pass),
  ), [
    {
      label: "Open course",
      primary: true,
      run: async () => {
        try {
          info = await api.courseOpen(folder, pass.value);
        } catch (e) {
          status(errorText(e), "error");
          pass.select();
          return true;
        }
      },
    },
    { label: "Cancel", run: () => undefined },
  ]);
  if (info) await opened(info);
}

async function createCourse(): Promise<void> {
  const name = h("input", { type: "text", required: true, autocomplete: "off" });
  const where = h("input", { type: "text", readonly: true, placeholder: "No folder chosen" });
  const choose = h("button", {
    type: "button",
    onclick: async () => {
      const f = await pickFolder("Choose where to keep the course");
      if (f) where.value = f;
    },
  }, "Choose folder…");
  const body = h(
    "div",
    {},
    field("Course name", name, "For example: COMM 101, Spring 2027"),
    field("Keep it in", where, "A new folder with the course name is made here. Pick a folder that a cloud service does not sync."),
    choose,
  );
  await dialog("New course", body, [
    {
      label: "Create course",
      primary: true,
      run: async () => {
        if (!name.value.trim()) {
          status("Type a course name.", "error");
          name.focus();
          return true;
        }
        if (!where.value) {
          status("Choose a folder for the course.", "error");
          choose.focus();
          return true;
        }
        const safe = name.value.trim().replace(/[\\/:*?"<>|]/g, "_");
        const sep = where.value.includes("\\") ? "\\" : "/";
        await opened(await api.courseCreate(where.value.replace(/[\\/]$/, "") + sep + safe, name.value.trim()));
      },
    },
    { label: "Cancel", run: () => undefined },
  ]);
}

/** Quick grade: pick papers, and grade them with no course name and no roster. */
async function quickGrade(): Promise<void> {
  let paths: string[] = [];
  const pick = (from: "files" | "folder") => async () => {
    paths = await pickPapers(from, from === "folder" ? "A folder of student papers" : "Student papers, or a .zip download from your learning management system");
    if (paths.length) document.querySelector<HTMLButtonElement>("dialog .dlg-actions button.primary")?.click();
  };
  await dialog("Quick grade", h("div", {},
    h("p", {}, "Grade a stack of papers without naming a course or typing a roster. Each paper becomes a student, named from its file name (or the student name a learning management system put in it). You can rename them later, or never."),
    h("p", {}, "The papers are copied into a new folder under Documents, in OpenStage Grade. Your own files are not changed."),
    h("div", { class: "button-row" },
      h("button", { type: "button", onclick: pick("files") }, "Choose papers or a .zip…"),
      h("button", { type: "button", onclick: pick("folder") }, "Choose a folder…"),
    ),
  ), [
    { label: "Start grading", primary: true, run: () => { if (!paths.length) { status("Choose the papers first.", "error"); return true; } } },
    { label: "Cancel", run: () => { paths = []; } },
  ]);
  if (!paths.length) return;
  status("Copying the papers…");
  try {
    const r = await api.quickGrade(paths);
    app.course = r.course;
    prefs.addRecent(r.course.dir);
    if (r.course.syncWarning) await syncWarningDialog(r.course.syncWarning.message);
    status(`Ready: ${r.papers} paper(s) for ${r.students} student(s). Next, choose or build a rubric.`);
    if (r.skipped.length) await dialog("Some files were left out", h("div", {}, skippedList(r.skipped)), [{ label: "OK", primary: true, run: () => undefined }]);
    await go({ view: "assignment", id: r.assignmentId });
  } catch (e) {
    fail(e);
  }
}

export async function homeView(main: HTMLElement): Promise<void> {
  const recent = prefs.recent;
  main.append(
    h("h1", { tabindex: "-1" }, "Welcome to OpenStage Grade"),
    h("p", { class: "lede" }, "Grade student work against a rubric. Every file, score and comment stays on this computer."),
    h("div", { class: "start-choices" },
      h("section", { class: "panel" },
        h("h2", {}, "Grade a stack of papers now"),
        h("p", {}, "No course name, no roster. Pick the papers, choose a rubric, and start."),
        h("button", { type: "button", class: "primary", onclick: quickGrade }, "Quick grade…"),
      ),
      h("section", { class: "panel" },
        h("h2", {}, "Set up a course"),
        h("p", {}, "For a whole term: a roster, several assignments, grade files for your learning management system."),
        h("div", { class: "button-row" },
          h("button", { type: "button", onclick: createCourse }, "New course…"),
          h("button", { type: "button", onclick: () => openCourse() }, "Open course…"),
        ),
      ),
    ),
    recent.length === 0
      ? empty("empty-courses", "No courses yet. Start with New course, or open a course folder you already have.")
      : h(
          "section",
          { "aria-labelledby": "recent-h" },
          h("h2", { id: "recent-h" }, "Recent courses"),
          h(
            "ul",
            { class: "plain-list" },
            recent.map((d) =>
              h(
                "li",
                {},
                h("button", { type: "button", class: "link", onclick: () => openCourse(d) }, d),
                " ",
                h("button", { type: "button", class: "small", "aria-label": `Remove ${d} from recent courses`, onclick: () => { prefs.removeRecent(d); go({ view: "home" }); } }, "Remove"),
              ),
            ),
          ),
        ),
  );
  main.querySelector<HTMLButtonElement>("button.primary")?.focus();
}

export { fail };
