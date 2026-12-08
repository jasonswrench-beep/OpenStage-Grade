// SPDX-License-Identifier: Apache-2.0
// The roster: import from CSV with a column-mapping step, add and edit students by hand.

import { api, type Mapping, type Student } from "../api.ts";
import { go } from "../state.ts";
import { confirmAction, dialog, fail, field, h, pickFiles, status } from "../ui.ts";

const FIELDS: [keyof Mapping, string][] = [
  ["name", "Full name"],
  ["firstName", "First name"],
  ["lastName", "Last name"],
  ["sisId", "Student ID (SIS ID, OrgDefinedId)"],
  ["email", "Email"],
  ["username", "Username"],
  ["lmsId", "LMS's own ID (Canvas ID)"],
  ["section", "Section"],
];

async function importRoster(): Promise<void> {
  const [path] = await pickFiles("Roster or gradebook export (CSV)", ["csv", "txt", "tsv"], false);
  if (!path) return;
  try {
    const pv = await api.rosterPreview(path);
    const selects = new Map<keyof Mapping, HTMLSelectElement>();
    const body = h("div", {}, h("p", {}, `${pv.rows} rows found. Check which column holds each piece of information. Rows such as "Points Possible" and test students are skipped.`));
    const grid = h("div", { class: "grid-form" });
    for (const [key, label] of FIELDS) {
      const sel = h("select", {}, h("option", { value: "" }, "(none)"), pv.headers.map((hd, i) => h("option", { value: String(i), selected: pv.mapping[key] === i }, hd || `Column ${i + 1}`)));
      selects.set(key, sel);
      grid.append(field(label, sel));
    }
    body.append(grid);
    if (pv.sample.length) {
      body.append(
        h("div", { class: "table-wrap" },
          h("table", { class: "data compact" },
            h("caption", {}, "First rows of the file"),
            h("thead", {}, h("tr", {}, pv.headers.map((x) => h("th", { scope: "col" }, x)))),
            h("tbody", {}, pv.sample.map((r) => h("tr", {}, r.map((c) => h("td", {}, c))))),
          ),
        ),
      );
    }
    await dialog("Import roster", body, [
      {
        label: "Import",
        primary: true,
        run: async () => {
          const m = {} as Mapping;
          for (const [key] of FIELDS) {
            const v = selects.get(key)!.value;
            m[key] = v === "" ? null : Number(v);
          }
          if (m.name === null && m.firstName === null && m.lastName === null) {
            status("Choose at least one name column.", "error");
            return true;
          }
          const n = await api.rosterImport(path, m);
          status(`Imported ${n} students. Students already in the roster with the same ID or email were updated, not duplicated.`);
          go({ view: "roster" });
        },
      },
      { label: "Cancel", run: () => undefined },
    ]);
  } catch (e) {
    fail(e);
  }
}

async function editStudent(s: Student | null): Promise<void> {
  const st: Student = s ?? { id: null, name: "", sortName: "", firstName: "", lastName: "", sisId: "", email: "", username: "", lmsId: "", section: "" };
  const inputs: [keyof Student, string][] = [
    ["firstName", "First name"],
    ["lastName", "Last name"],
    ["name", "Name as shown (leave empty to use first and last)"],
    ["sisId", "Student ID"],
    ["email", "Email"],
    ["username", "Username"],
    ["lmsId", "LMS's own ID"],
    ["section", "Section"],
  ];
  const els = new Map<keyof Student, HTMLInputElement>();
  const grid = h("div", { class: "grid-form" });
  for (const [k, label] of inputs) {
    const el = h("input", { type: k === "email" ? "email" : "text", value: String(st[k] ?? ""), autocomplete: "off" });
    els.set(k, el);
    grid.append(field(label, el));
  }
  await dialog(s ? `Edit ${s.name}` : "Add student", grid, [
    {
      label: "Save",
      primary: true,
      run: async () => {
        const next = { ...st };
        for (const [k] of inputs) (next as unknown as Record<string, string>)[k] = els.get(k)!.value.trim();
        if (s && next.name === s.name && (next.firstName !== s.firstName || next.lastName !== s.lastName)) next.name = "";
        next.sortName = "";
        await api.studentSave(next);
        status("Saved.");
        go({ view: "roster" });
      },
    },
    { label: "Cancel", run: () => undefined },
  ]);
}

export async function rosterView(main: HTMLElement): Promise<void> {
  const students = await api.studentList();
  main.append(
    h("h1", { tabindex: "-1" }, "Roster"),
    h("div", { class: "button-row" },
      h("button", { type: "button", class: "primary", onclick: importRoster }, "Import roster from CSV…"),
      h("button", { type: "button", onclick: () => editStudent(null) }, "Add student…"),
    ),
    students.length
      ? h("div", { class: "table-wrap" },
          h("table", { class: "data" },
            h("caption", {}, `${students.length} students`),
            h("thead", {}, h("tr", {}, ["Name", "Student ID", "Email", "Username", "Section", ""].map((c) => h("th", { scope: "col" }, c)))),
            h("tbody", {}, students.map((s) =>
              h("tr", {},
                h("th", { scope: "row" }, s.name),
                h("td", {}, s.sisId),
                h("td", {}, s.email),
                h("td", {}, s.username),
                h("td", {}, s.section),
                h("td", { class: "actions" },
                  h("button", { type: "button", class: "small", "aria-label": `Edit ${s.name}`, onclick: () => editStudent(s) }, "Edit"),
                  h("button", {
                    type: "button",
                    class: "small danger",
                    "aria-label": `Remove ${s.name}`,
                    onclick: async () => {
                      if (await confirmAction(`Remove ${s.name} from the course, with their scores, comments and files in every assignment?`, "Remove")) {
                        try {
                          await api.studentDelete(s.id!);
                          status(`Removed ${s.name}.`);
                          go({ view: "roster" });
                        } catch (e) {
                          fail(e);
                        }
                      }
                    },
                  }, "Remove"),
                ),
              ),
            )),
          ),
        )
      : h("p", {}, "No students yet. Import a CSV roster, such as a gradebook export from your learning management system, or add students one at a time."),
  );
}
