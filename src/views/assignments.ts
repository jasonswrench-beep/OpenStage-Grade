// SPDX-License-Identifier: Apache-2.0
// Assignments: the list, and one assignment's page with who is graded, who is missing, running totals, student files and exports.

import { api, STYLES, STYLE_PARTS, type Assignment, type OverviewRow, type Profile, type RubricSummary, type WorkFile } from "../api.ts";
import { formatFixed, formatMilli, gradingStatus } from "../logic.ts";
import { importAnswerSheet } from "./answers.ts";
import { go, prefs } from "../state.ts";
import { confirmAction, dialog, fail, field, h, icon, pickFiles, pickFolder, pickSave, status, empty } from "../ui.ts";
import { addMatchedPapers, movePaper, pickPapers, skippedList, WORK_EXTS } from "./papers.ts";
import { backupSection } from "./backup.ts";
import { commentsSection, copyAssignments } from "./assignmentcomments.ts";
import { assignmentSteps, courseIntro } from "./guide.ts";
import { copyRubricFromCourse, importRubricFile } from "./rubricimport.ts";
import { classStyleSection } from "./classstyle.ts";
import { saveGradedClass } from "./gradedclass.ts";
import { readyFor, readySection } from "./ready.ts";
import { saveWithoutNames } from "./withoutnames.ts";

export async function assignmentsView(main: HTMLElement): Promise<void> {
  const [list, rubrics] = await Promise.all([api.assignmentList(), api.rubricList()]);
  const name = h("input", { type: "text", autocomplete: "off" });
  const rubric = rubricSelect(rubrics, null);
  const style = styleSelect("apa7");
  const form = h(
    "form",
    {
      class: "inline-form",
      onsubmit: async (e: Event) => {
        e.preventDefault();
        if (!name.value.trim()) return status("Type a name for the assignment.", "error");
        try {
          const a = await api.assignmentCreate(name.value, rubric.value ? Number(rubric.value) : null);
          if (style.value !== a.style) await api.assignmentUpdate({ ...a, style: style.value });
          status(`Added ${a.name}.`);
          go({ view: "assignment", id: a.id });
        } catch (err) {
          fail(err);
        }
      },
    },
    field("New assignment", name),
    field("Rubric", rubric),
    field("Style", style),
    h("button", { type: "submit", class: "primary" }, "Add assignment"),
  );
  main.append(
    h("h1", { tabindex: "-1" }, "Assignments"),
    list.length
      ? h(
          "ul",
          { class: "card-list" },
          list.map((a) =>
            h(
              "li",
              {},
              h("button", { type: "button", class: "card", onclick: () => go({ view: "assignment", id: a.id }) },
                h("span", { class: "card-title" }, a.name),
                h("span", { class: "card-meta" }, rubrics.find((r) => r.id === a.rubricId)?.name ?? "No rubric yet"),
              ),
            ),
          ),
        )
      : h("div", {}, courseIntro(), empty("empty-students", "No assignments yet. Add one below; you can choose its rubric now or later.")),
    form,
    h("div", { class: "button-row" },
      h("button", { type: "button", onclick: () => copyAssignments().catch(fail) }, "Copy assignments from another course…"),
      h("span", { class: "hint" }, "Brings the settings, the rubric and the assignment's own comments. Never students or their work."),
    ),
    await backupSection(),
  );
}

function styleSelect(current: string): HTMLSelectElement {
  return h("select", {}, STYLES.map((s) => h("option", { value: s.id, selected: s.id === current }, s.label)));
}

function rubricSelect(rubrics: RubricSummary[], current: number | null): HTMLSelectElement {
  return h(
    "select",
    {},
    h("option", { value: "" }, "No rubric"),
    rubrics.map((r) => h("option", { value: String(r.id), selected: r.id === current }, `${r.name} (${r.weighted ? "weighted" : formatMilli(r.max) + " points"})`)),
  );
}

function statusCell(row: OverviewRow): HTMLElement {
  const s = gradingStatus(row.scoredRows, row.total?.complete ?? false);
  const label = s === "graded" ? "Graded" : s === "in progress" ? "In progress" : "Not started";
  return h("span", { class: `state state-${s.replace(" ", "-")}` }, icon(`status-${s.replace(" ", "-")}`), label);
}

export async function assignmentView(main: HTMLElement, id: number): Promise<void> {
  const [a, rubrics, rows0, files, profiles, codes, own] = await Promise.all([api.assignmentList().then((l) => l.find((x) => x.id === id)), api.rubricList(), api.overview(id), api.workList(id), api.profileList(), api.blindCodes(id), api.assignmentComments(id)]);
  if (!a) {
    go({ view: "assignments" });
    return;
  }
  // Blind grading: codes in place of names, in code order.
  const code = new Map(codes.map((c) => [c.studentId, c.code]));
  const rows = a.blind ? rows0.map((r) => ({ ...r, name: code.get(r.studentId) ?? "S-????" })).sort((x, y) => x.name.localeCompare(y.name)) : rows0;
  const ready = await readyFor(a, rows);
  const look = ready.rows.filter((r) => r.look.length);
  main.append(
    h("p", { class: "crumbs" }, h("button", { type: "button", class: "link", onclick: () => go({ view: "assignments" }) }, "Assignments"), " / "),
    h("h1", { tabindex: "-1" }, a.name),
    assignmentSteps(a, rubrics, rows, files, () => importRubricFile(a.id).catch(fail), () => copyRubricFromCourse(a.id).catch(fail), look.length),
    settingsSection(a, rubrics),
    commentsSection(a, rubrics, own),
    studentsSection(a, rows, files),
    classStyleSection(a, rows, files) ?? "",
    readySection(a, rows, ready) ?? "",
    exportSection(a, profiles, rows, files, new Set(look.map((r) => r.studentId))),
  );
}

function settingsSection(a: Assignment, rubrics: RubricSummary[]): HTMLElement {
  const name = h("input", { type: "text", value: a.name });
  const rubric = rubricSelect(rubrics, a.rubricId);
  const style = styleSelect(a.style);
  const apaAbstract = h("input", { type: "checkbox", checked: a.apaAbstract });
  const apaRunningHead = h("input", { type: "checkbox", checked: a.apaRunningHead });
  const annotated = h("input", { type: "checkbox", checked: a.annotated });
  const parts = STYLE_PARTS.map((p) => ({ p, box: h("input", { type: "checkbox", checked: !a.checksOff.includes(p.id) }) }));
  const rounding = h(
    "select",
    {},
    [["none", "No rounding (exact total)"], ["tenth", "Round to one decimal"], ["whole", "Round to a whole number"]].map(([v, l]) => h("option", { value: v, selected: a.rounding === v }, l)),
  );
  const decimals = h("select", {}, [0, 1, 2, 3].map((d) => h("option", { value: String(d), selected: a.decimals === d }, String(d))));
  const blind = h("input", { type: "checkbox", checked: a.blind });
  const dual = h("input", { type: "checkbox", checked: a.dual });
  const dualUse = h("select", {}, [["strict", "Strict read"], ["liberal", "Liberal read"]].map(([v, l]) => h("option", { value: v, selected: a.dualUse === v }, l)));
  const saveIt = async () => {
    try {
      await api.assignmentUpdate({ ...a, name: name.value.trim() || a.name, rubricId: rubric.value ? Number(rubric.value) : null, rounding: rounding.value, decimals: Number(decimals.value), blind: blind.checked, dual: dual.checked, dualUse: dualUse.value, style: style.value, apaAbstract: apaAbstract.checked, apaRunningHead: apaRunningHead.checked, annotated: annotated.checked, checksOff: parts.filter((x) => !x.box.checked).map((x) => x.p.id) });
      status("Assignment settings saved.");
      if (blind.checked !== a.blind || dual.checked !== a.dual || style.value !== a.style) go({ view: "assignment", id: a.id });
    } catch (e) {
      fail(e);
    }
  };
  for (const c of [name, rubric, style, apaAbstract, apaRunningHead, annotated, ...parts.map((x) => x.box), rounding, decimals, blind, dual, dualUse]) c.addEventListener("change", saveIt);
  return h(
    "details",
    { class: "panel" },
    h("summary", {}, "Assignment settings"),
    h("div", { class: "grid-form" },
      field("Name", name),
      field("Rubric", rubric, "Changing the rubric keeps scores for criteria the two rubrics share only if they are the same rubric."),
      field("Style", style, "The style manual the papers follow. Style check follows it while grading, and comments for the other styles are hidden. If papers follow it only in part, choose below what to check."),
      field("Rounding of totals", rounding),
      field("Decimals shown", decimals),
    ),
    a.style !== "none" ? [
      h("fieldset", { class: "style-parts" },
        h("legend", {}, "Style check looks at"),
        parts.map(({ p, box }) => h("label", { class: "check" }, box, ` ${p.label}: ${p.detail}`)),
        h("p", { class: "hint" }, "Turn off what your assignment does its own way. If students fill in your template, for example, turn off Page layout and Title page."),
      ),
      h("label", { class: "check" }, annotated, " Annotated bibliography: each source is followed by the student's notes on it"),
    ] : null,
    a.style === "apa7" ? [
      h("label", { class: "check" }, apaAbstract, " Students must include an abstract"),
      h("label", { class: "check" }, apaRunningHead, " Students must include a running head"),
    ] : null,
    h("label", { class: "check" }, blind, " Hide names: show a code in place of each student's name while grading, and cover names where found on the papers (files and exports keep real names)"),
    h("label", { class: "check" }, dual, " Dual scoring: record a strict read and a liberal read of every row, side by side"),
    a.dual ? h("div", { class: "grid-form" }, field("Gradebook uses", dualUse, "For each student you can still choose the other read, or type a final score.")) : null,
    h("button", {
      type: "button",
      class: "danger",
      onclick: async () => {
        if (await confirmAction(`Delete ${a.name} with all its scores, its own comments, the feedback written for it and its copies of student files? The roster and rubric stay.`)) {
          await api.assignmentDelete(a.id);
          status(`Deleted ${a.name}.`);
          go({ view: "assignments" });
        }
      },
    }, "Delete assignment…"),
  );
}

function studentsSection(a: Assignment, rows: OverviewRow[], files: WorkFile[]): HTMLElement {
  const graded = rows.filter((r) => gradingStatus(r.scoredRows, r.total?.complete ?? false) === "graded").length;
  const missing = rows.filter((r) => r.files === 0).length;
  const table = h(
    "table",
    { class: "data" },
    h("caption", {}, `${rows.length} students: ${graded} graded, ${missing} with no work file`),
    h("thead", {}, h("tr", {}, ["Student", "Work", "Status", "Total", ""].map((c) => h("th", { scope: "col" }, c)))),
    h(
      "tbody",
      {},
      rows.map((r) => {
        const mine = files.filter((f) => f.studentId === r.studentId);
        const fileLine = (f: WorkFile, i: number) => {
          const label = a.blind ? `Work file ${i + 1}` : f.originalName;
          return h("li", {},
            h("span", { class: "file-name" }, label), " ",
            h("button", {
              type: "button", class: "small", "aria-label": `Move ${label} to another student`,
              onclick: async () => {
                try {
                  if (await movePaper(f, label, rows)) {
                    status(`Moved ${label}.`);
                    go({ view: "assignment", id: a.id });
                  }
                } catch (e) { fail(e); }
              },
            }, "Move…"),
            h("button", {
              type: "button", class: "small danger", "aria-label": `Remove ${label} from ${r.name}`,
              onclick: async () => {
                if (!(await confirmAction(`Remove ${label} from ${r.name}? The course's copy is deleted; the file you added it from is not touched.`, "Remove"))) return;
                try {
                  await api.workRemove(f.id);
                  status(`Removed ${label}.`);
                  go({ view: "assignment", id: a.id });
                } catch (e) { fail(e); }
              },
            }, "Remove"),
          );
        };
        return h(
          "tr",
          {},
          h("th", { scope: "row" }, r.name),
          h("td", {}, mine.length ? h("ul", { class: "file-list" }, mine.map(fileLine)) : h("span", { class: "state state-missing" }, icon("status-missing"), "Missing")),
          h("td", {}, statusCell(r)),
          h("td", { class: "num" }, r.total && r.scoredRows ? `${formatFixed(r.total.value, a.decimals)}${r.total.weighted ? "%" : ""} / ${formatMilli(r.total.possible)}${r.total.weighted ? "%" : ""}` : "—"),
          h(
            "td",
            { class: "actions" },
            h("button", { type: "button", class: "primary small", "aria-label": `Grade ${r.name}`, disabled: !a.rubricId, onclick: () => go({ view: "grade", assignmentId: a.id, studentId: r.studentId }) }, "Grade"),
            h("button", {
              type: "button",
              class: "small",
              "aria-label": `Add a work file for ${r.name}`,
              onclick: async () => {
                const paths = await pickFiles(`Work by ${r.name}`, WORK_EXTS);
                if (!paths.length) return;
                try {
                  await api.workAdd(a.id, r.studentId, paths);
                  status(`Added ${paths.length} file(s) for ${r.name}.`);
                  go({ view: "assignment", id: a.id });
                } catch (e) {
                  fail(e);
                }
              },
            }, "Add file…"),
          ),
        );
      }),
    ),
  );
  const addBtn = (from: "files" | "folder", label: string) => h("button", {
    type: "button",
    onclick: async () => {
      const paths = await pickPapers(from, from === "folder" ? "A folder of student papers" : "Student papers, or a .zip download from your learning management system");
      if (!paths.length) return;
      try {
        if (rows.length) await addMatchedPapers(a, rows, paths);
        else {
          const r = await api.workAddAsStudents(a.id, paths);
          status(`Added ${r.papers} paper(s) as ${r.students} student(s), named from the file names. Rename them under Roster whenever you like.`);
          if (r.skipped.length) await dialog("Papers added, with some left out", h("div", {}, skippedList(r.skipped)), [{ label: "OK", primary: true, run: () => undefined }]);
        }
        go({ view: "assignment", id: a.id });
      } catch (e) {
        fail(e);
      }
    },
  }, label);
  const matchBtn = h("div", { class: "button-row" },
    addBtn("files", rows.length ? "Add papers (files or a .zip)…" : "Add papers, one student per paper…"),
    addBtn("folder", "Add a folder of papers…"),
  );
  const sheetBtn = a.rubricId
    ? h("button", {
        type: "button",
        onclick: async () => {
          try {
            await importAnswerSheet(a);
          } catch (e) {
            fail(e);
          }
        },
      }, "Import answer-sheet scores from OpenAssess…")
    : null;
  return h(
    "section",
    { "aria-labelledby": "students-h" },
    h("h2", { id: "students-h" }, "Students"),
    !a.rubricId ? h("p", { class: "notice" }, "Choose a rubric in Assignment settings before grading.") : null,
    rows.length
      ? h("div", {},
          h("p", { class: "hint" }, "Papers are matched to students by the name, ID or username in the file or folder name, as learning management system downloads have them. Any that cannot be matched are listed so you can choose the student."),
          matchBtn, sheetBtn)
      : h("div", {},
          empty("empty-students", "No students yet. Import a roster under Roster to match papers to names, or add the papers now and each one becomes a student named from its file name. That works for anonymised downloads too."),
          matchBtn),
    rows.length ? h("div", { class: "table-wrap" }, table) : null,
  );
}

function annotatedPanel(a: Assignment): HTMLElement {
  // The styles with an automatic Style check, whose findings can go into the copies.
  const apaStyle = ["apa7", "apa7pro", "mla9", "chicago18", "chicago18ad", "turabian10", "turabian10ad"].includes(a.style);
  const styleName = a.style === "mla9" ? "MLA 9" : a.style.startsWith("chicago") ? "Chicago 18" : a.style.startsWith("turabian") ? "Turabian 10" : "APA 7";
  const apa = h("input", { type: "checkbox", checked: apaStyle });
  return h(
    "div",
    { class: "panel" },
    h("h3", {}, "Annotated Word copies"),
    h("p", {}, "A copy of each scored student's Word file with the rubric feedback as comments. The students' own files are not changed."),
    apaStyle ? h("label", { class: "check" }, apa, ` Include ${styleName} review comments and suggested fixes (as tracked changes)`) : null,
    h("button", {
      type: "button",
      onclick: async () => {
        const author = prefs.authorName.trim();
        if (!author) {
          await dialog(
            "Your name is needed first",
            h("p", {}, "Comments and tracked changes carry the author name from Settings and privacy. Add your name there, then export again."),
            [
              { label: "Open Settings", primary: true, run: () => go({ view: "settings" }) },
              { label: "Cancel", run: () => undefined },
            ],
          );
          return;
        }
        const folder = await pickFolder("Folder for the annotated Word copies");
        if (!folder) return;
        status("Writing annotated Word copies…");
        try {
          const r = await api.exportAnnotated(a.id, folder, author, apa.checked, null);
          const parts = [`Wrote ${r.files.length} annotated file(s) to ${folder}`, `${r.comments} comment(s)`];
          if (apa.checked) parts.push(`${r.changes} suggested fix(es) as tracked changes`);
          status(parts.join(", ") + ".");
          if (r.skipped.length || r.fixesSkipped || r.apaHeld) {
            const body = h("div", {});
            if (r.skipped.length) body.append(h("p", {}, "Left out:"), h("ul", {}, r.skipped.map((s) => h("li", {}, s))));
            if (r.fixesSkipped) body.append(h("p", {}, `${r.fixesSkipped} suggested fix(es) were added as comments only, because the text spans formatting or a link.`));
            if (r.apaHeld) body.append(h("p", {}, `${r.apaHeld} ${styleName} finding(s) were kept out of the students' copies because no checked comment for students matches them yet. They are still listed in the Style check panel for you.`));
            await dialog("Annotated copies written, with notes", body, [{ label: "OK", primary: true, run: () => undefined }]);
          }
        } catch (e) {
          fail(e);
        }
      },
    }, "Write annotated copies…"),
  );
}

function exportSection(a: Assignment, profiles: Profile[], rows: OverviewRow[], files: WorkFile[], look: Set<number>): HTMLElement {
  const combined = h("input", { type: "checkbox" });
  const profile = h("select", {}, profiles.map((p) => h("option", { value: p.id }, p.name)));
  const hint = h("p", { class: "hint", id: "profile-hint" });
  const column = h("input", { type: "text", value: a.lmsColumn || a.name, "aria-describedby": "profile-hint" });
  const showHint = () => {
    const p = profiles.find((x) => x.id === profile.value);
    hint.textContent = p ? `${p.description} ${p.columnHint}` : "";
  };
  profile.addEventListener("change", showHint);
  showHint();
  const anyScored = rows.some((r) => r.scoredRows > 0);
  return h(
    "section",
    { "aria-labelledby": "export-h" },
    h("h2", { id: "export-h" }, "Export"),
    !anyScored ? h("p", {}, "Exports become useful once some students have scores.") : null,
    h(
      "div",
      { class: "export-grid" },
      h(
        "div",
        { class: "panel" },
        h("h3", {}, "Graded papers"),
        h("p", {}, "One PDF for each student to hand back: the paper with your comments and edits on its own pages, then the rubric and your note."),
        h("button", {
          type: "button",
          class: "primary",
          disabled: !files.length || !a.rubricId,
          onclick: async (ev: Event) => {
            const b = ev.currentTarget as HTMLButtonElement;
            b.disabled = true;
            try {
              await saveGradedClass(a, rows, files, look);
            } catch (e) {
              fail(e);
            } finally {
              b.disabled = false;
            }
          },
        }, "Save graded PDFs…"),
      ),
      h(
        "div",
        { class: "panel" },
        h("h3", {}, "PDF grading forms"),
        h("p", {}, "One form per scored student, in the layout of the grading form template. Forms are tagged for screen readers."),
        h("label", { class: "check" }, combined, " One combined file for the whole class"),
        h("button", {
          type: "button",
          class: "primary",
          onclick: async () => {
            const folder = await pickFolder("Folder for the PDF forms");
            if (!folder) return;
            status("Writing PDF forms…");
            try {
              const r = await api.exportForms(a.id, folder, combined.checked, null);
              status(`Wrote ${r.files.length} PDF file(s) to ${folder}.`);
            } catch (e) {
              fail(e);
            }
          },
        }, "Write PDF forms…"),
      ),
      annotatedPanel(a),
      h(
        "div",
        { class: "panel" },
        h("h3", {}, "Grade file for your learning management system"),
        field("System", profile),
        field("Grade column name", column),
        hint,
        h("button", {
          type: "button",
          class: "primary",
          onclick: async () => {
            const path = await pickSave("Save the grade file", `${a.name} grades (${profile.value}).csv`, ["csv"]);
            if (!path) return;
            try {
              const r = await api.exportGrades(a.id, profile.value, column.value, path);
              const notes: string[] = [];
              if (r.unscored.length) notes.push(`${r.unscored.length} with no score (left blank)`);
              if (r.incomplete.length) notes.push(`${r.incomplete.length} not fully scored`);
              if (r.missingIds.length) notes.push(`${r.missingIds.length} missing the ID this system matches on`);
              status(`Saved grades for ${r.rows} students${notes.length ? ": " + notes.join("; ") : ""}. Upload the file to your system by hand.`);
              if (r.missingIds.length) {
                await dialog("Some students cannot be matched on import", h("div", {}, h("p", {}, "These students have none of the IDs this system uses to match rows. Add the ID in the roster, then export again."), h("ul", {}, r.missingIds.map((n) => h("li", {}, n)))), [{ label: "OK", primary: true, run: () => undefined }]);
              }
            } catch (e) {
              fail(e);
            }
          },
        }, "Save grade file…"),
      ),
      h(
        "div",
        { class: "panel" },
        h("h3", {}, "Class summary"),
        h("p", {}, "Each student's scores, criterion averages and the score distribution: a CSV for a spreadsheet, or a PDF to read or print."),
        h("button", {
          type: "button",
          onclick: async () => {
            const path = await pickSave("Save the class summary (CSV or PDF, by the file type)", `${a.name} summary.pdf`, ["pdf", "csv"]);
            if (!path) return;
            try {
              await api.exportSummary(a.id, path);
              status(`Saved the class summary to ${path}.`);
            } catch (e) {
              fail(e);
            }
          },
        }, "Save class summary…"),
      ),
      h(
        "div",
        { class: "panel" },
        h("h3", {}, "Copies without names"),
        h("p", {}, "A new PDF of each paper with names blacked out where they are found, to show to someone else. No comments or scores are included. Look over each copy before you share it."),
        h("button", {
          type: "button",
          disabled: !files.length,
          onclick: async (ev: Event) => {
            const b = ev.currentTarget as HTMLButtonElement;
            b.disabled = true;
            try {
              const order = new Map(rows.map((r, i) => [r.studentId, i]));
              await saveWithoutNames([...files].sort((x, y) => (order.get(x.studentId) ?? 0) - (order.get(y.studentId) ?? 0)), (id) => rows.find((r) => r.studentId === id)?.name ?? "A student");
            } catch (e) {
              fail(e);
            } finally {
              b.disabled = false;
            }
          },
        }, "Save copies without names…"),
      ),
    ),
  );
}
