// SPDX-License-Identifier: Apache-2.0
// Start: create a course folder or open one.

import { api, NEEDS_PASSPHRASE, type CourseInfo } from "../api.ts";
import { app, go, prefs } from "../state.ts";
import { dialog, errorText, fail, field, h, pickFolder, status, empty } from "../ui.ts";

export async function opened(info: CourseInfo): Promise<void> {
  app.course = info;
  prefs.addRecent(info.dir);
  if (info.syncWarning) {
    await dialog("This course folder is synced to the cloud", h("p", {}, info.syncWarning.message), [{ label: "I understand", primary: true, run: () => undefined }]);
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

export async function homeView(main: HTMLElement): Promise<void> {
  const recent = prefs.recent;
  main.append(
    h("h1", { tabindex: "-1" }, "Welcome to OpenStage Grade"),
    h("p", { class: "lede" }, "Grade student work against a rubric. Every file, score and comment stays on this computer."),
    h(
      "div",
      { class: "button-row" },
      h("button", { type: "button", class: "primary", onclick: createCourse }, "New course…"),
      h("button", { type: "button", onclick: () => openCourse() }, "Open course…"),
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
