// SPDX-License-Identifier: Apache-2.0
// Rubrics: the list, and the builder (criteria, lettered sub-rows, maximum points, levels with scores and descriptions, optional weights).
// The builder saves each change at once.

import { api, type Criterion, type Level, type Rubric, type Subrow } from "../api.ts";
import { evenLevels, formatMilli, letterFor, parseMilli } from "../logic.ts";
import { go } from "../state.ts";
import { confirmAction, fail, field, h, pickSave, queued, status, empty } from "../ui.ts";
import { copyRubricFromCourse, importRubricFile, saveSampleFile } from "./rubricimport.ts";
import { importWorkbook } from "./workbook.ts";

export async function rubricsView(main: HTMLElement): Promise<void> {
  const list = await api.rubricList();
  main.append(
    h("h1", { tabindex: "-1" }, "Rubrics"),
    h("div", { class: "button-row" },
      h("button", { type: "button", class: "primary", onclick: () => go({ view: "rubric", id: null }) }, "New rubric"),
      h("button", { type: "button", onclick: () => importRubricFile().catch(fail) }, "Import a rubric from a file…"),
      h("button", { type: "button", onclick: () => copyRubricFromCourse().catch(fail) }, "Copy from another course…"),
      h("button", { type: "button", onclick: () => importWorkbook().catch(fail) }, "Import from a grading workbook…"),
      h("button", { type: "button", onclick: () => saveSampleFile("rubric") }, "Get a sample rubric file…"),
    ),
    h("p", { class: "hint" }, "A rubric file can be Excel, CSV, Word or PDF, laid out as most rubrics are printed: criteria down the left, levels across the top. To use a rubric in another course or share it, open it and choose Save as Excel."),
    list.length
      ? h("div", { class: "table-wrap" },
          h("table", { class: "data" },
            h("thead", {}, h("tr", {}, ["Rubric", "Criteria", "Scored as", ""].map((c) => h("th", { scope: "col" }, c)))),
            h("tbody", {}, list.map((r) =>
              h("tr", {},
                h("th", { scope: "row" }, h("button", { type: "button", class: "link", onclick: () => go({ view: "rubric", id: r.id }) }, r.name)),
                h("td", { class: "num" }, String(r.criteria)),
                h("td", {}, r.weighted ? "Percentage weights" : `${formatMilli(r.max)} points`),
                h("td", { class: "actions" },
                  h("button", {
                    type: "button", class: "small", "aria-label": `Duplicate ${r.name}`,
                    onclick: async () => {
                      try {
                        const copy = await api.rubricDuplicate(r.id, `${r.name} (copy)`);
                        go({ view: "rubric", id: copy.id });
                      } catch (e) { fail(e); }
                    },
                  }, "Duplicate"),
                  h("button", {
                    type: "button", class: "small danger", "aria-label": `Delete ${r.name}`,
                    onclick: async () => {
                      if (await confirmAction(`Delete the rubric ${r.name}? Assignments that use it lose their scores.`)) {
                        await api.rubricDelete(r.id);
                        go({ view: "rubrics" });
                      }
                    },
                  }, "Delete"),
                ),
              ),
            )),
          ),
        )
      : empty("empty-rubric", "No rubrics yet. A rubric is a list of criteria; each has a maximum score and levels such as Exemplary, Proficient and Developing, each with a score and a description."),
  );
}

const DEFAULT_LABELS = ["Exemplary", "Proficient", "Developing", "Beginning"];

function newLevels(max: number): Level[] {
  return evenLevels(max, 4).map((score, i) => ({ id: null, label: DEFAULT_LABELS[i], score, description: "" }));
}

/** Copies the ids the server gave back onto the model being edited, in the same order, so the next save updates instead of adding. */
function adoptIds(model: Rubric, saved: Rubric): void {
  model.id = saved.id;
  model.criteria.forEach((c, i) => {
    const s = saved.criteria[i];
    if (!s) return;
    c.id = s.id;
    c.levels.forEach((l, j) => (l.id = s.levels[j]?.id ?? l.id));
    c.subrows.forEach((r, j) => {
      const sr = s.subrows[j];
      if (!sr) return;
      r.id = sr.id;
      r.levels.forEach((l, k) => (l.id = sr.levels[k]?.id ?? l.id));
    });
  });
}

export async function rubricView(main: HTMLElement, id: number | null, assignmentId?: number, attach = false): Promise<void> {
  const model: Rubric = id ? await api.rubricGet(id) : { id: null, name: "New rubric", weighted: false, criteria: [] };
  const assignment = assignmentId ? (await api.assignmentList()).find((a) => a.id === assignmentId) ?? null : null;
  let timer: number | undefined;
  let saveFailed = false;
  // Said on the page, beside the heading, and to screen readers: whether every change so far is safely saved.
  const saveNote = h("p", { class: "save-note", role: "status" }, id ? "All changes saved." : "");
  const setNote = (text: string, problem = false) => {
    saveNote.textContent = text;
    saveNote.classList.toggle("problem", problem);
  };
  const totalEl = h("p", { class: "rubric-total", "aria-live": "polite" });
  const updateTotal = () => {
    if (model.weighted) {
      const w = model.criteria.reduce((a, c) => a + (c.weight ?? 0), 0);
      totalEl.textContent = `Weights add up to ${formatMilli(w)}%${w === 100000 ? "." : ". They should add up to 100%."}`;
    } else {
      totalEl.textContent = `Total possible: ${formatMilli(model.criteria.reduce((a, c) => a + critMax(c), 0))} points.`;
    }
  };
  const save = (now = false) => {
    updateTotal();
    window.clearTimeout(timer);
    setNote("Saving…");
    const run = () =>
      queued("rubric", async () => {
        try {
          const saved = await api.rubricSave(structuredClone(model));
          adoptIds(model, saved);
          saveFailed = false;
          setNote("All changes saved.");
        } catch (e) {
          saveFailed = true;
          setNote("Not saved. The last change could not be saved; see the message below.", true);
          fail(e);
        }
      });
    if (now) return run();
    timer = window.setTimeout(run, 300);
    return Promise.resolve();
  };
  const body = h("div", { class: "rubric-builder" });
  const redraw = (focusSel?: string) => {
    body.replaceChildren(...model.criteria.map((c, i) => criterionCard(c, i)), addCriterionBtn());
    updateTotal();
    if (focusSel) body.querySelector<HTMLElement>(focusSel)?.focus();
  };

  function critMax(c: Criterion): number {
    return c.max === 0 && c.subrows.length ? c.subrows.reduce((a, s) => a + s.max, 0) : c.max;
  }

  function numberInput(value: number | null, label: string, onSet: (v: number) => void): HTMLElement {
    const el = h("input", { type: "text", inputmode: "decimal", value: value === null ? "" : formatMilli(value), class: "num-input" });
    el.addEventListener("change", () => {
      const v = parseMilli(el.value);
      if (v === null) {
        el.setAttribute("aria-invalid", "true");
        status(`${label}: type a number with up to three decimals.`, "error");
        return;
      }
      el.removeAttribute("aria-invalid");
      el.value = formatMilli(v);
      onSet(v);
      save();
    });
    return field(label, el);
  }

  function textInput(value: string, label: string, onSet: (v: string) => void, multiline = false): HTMLElement {
    const el = multiline ? h("textarea", { rows: 2 }) : h("input", { type: "text", value });
    if (multiline) (el as HTMLTextAreaElement).value = value;
    el.addEventListener("input", () => {
      onSet(el.value);
      save();
    });
    return field(label, el as HTMLInputElement);
  }

  function levelsTable(levels: Level[], owner: string, max: number): HTMLElement {
    const rows = levels.map((l, i) =>
      h("tr", {},
        h("td", {}, h("input", { type: "text", value: l.label, "aria-label": `${owner}, level ${i + 1} name`, oninput: (e: Event) => { l.label = (e.target as HTMLInputElement).value; save(); } })),
        h("td", {}, h("input", {
          type: "text", inputmode: "decimal", class: "num-input", value: formatMilli(l.score), "aria-label": `${owner}, level ${i + 1} score`,
          onchange: (e: Event) => {
            const el = e.target as HTMLInputElement;
            const v = parseMilli(el.value);
            if (v === null) { el.setAttribute("aria-invalid", "true"); status("Type a number for the level's score.", "error"); return; }
            el.removeAttribute("aria-invalid");
            l.score = v;
            if (v > max && max > 0) status(`${owner}: a level scores more than the maximum (${formatMilli(max)}).`, "error");
            save();
          },
        })),
        h("td", {}, h("textarea", { rows: 1, "aria-label": `${owner}, level ${i + 1} description`, oninput: (e: Event) => { l.description = (e.target as HTMLTextAreaElement).value; save(); } }, l.description)),
        h("td", { class: "actions" },
          h("button", { type: "button", class: "small", "aria-label": `Remove level ${l.label || i + 1} from ${owner}`, onclick: () => { levels.splice(i, 1); save(); redraw(); } }, "Remove"),
        ),
      ),
    );
    return h("table", { class: "levels" },
      h("caption", {}, `Levels for ${owner}`),
      h("thead", {}, h("tr", {}, ["Level", "Score", "Description", ""].map((c) => h("th", { scope: "col" }, c)))),
      h("tbody", {}, rows),
    );
  }

  function levelButtons(levels: Level[], max: number, owner: string): HTMLElement {
    return h("div", { class: "button-row" },
      h("button", { type: "button", class: "small", onclick: () => { levels.push({ id: null, label: "", score: 0, description: "" }); save(); redraw(); } }, `Add level to ${owner}`),
      levels.length === 0 ? h("button", { type: "button", class: "small", onclick: () => { levels.push(...newLevels(max)); save(); redraw(); } }, "Add four standard levels") : null,
    );
  }

  function subrowCard(c: Criterion, s: Subrow, j: number): HTMLElement {
    const owner = `${c.title || "criterion"} ${s.letter}`;
    return h("fieldset", { class: "subrow" },
      h("legend", {}, `Sub-row ${s.letter}`),
      h("div", { class: "grid-form" },
        textInput(s.letter, "Letter", (v) => (s.letter = v)),
        textInput(s.title, "Title", (v) => (s.title = v)),
        numberInput(s.max, "Max points", (v) => (s.max = v)),
      ),
      levelsTable(s.levels, owner, s.max),
      levelButtons(s.levels, s.max, owner),
      h("button", { type: "button", class: "small danger", onclick: () => { c.subrows.splice(j, 1); save(); redraw(); } }, `Remove sub-row ${s.letter}`),
    );
  }

  function criterionCard(c: Criterion, i: number): HTMLElement {
    const owner = c.title || `criterion ${i + 1}`;
    return h("section", { class: "criterion panel", "aria-label": `Criterion ${i + 1}: ${c.title}`, "data-index": String(i) },
      h("h2", {}, `Criterion ${i + 1}`),
      h("div", { class: "grid-form" },
        textInput(c.title, "Title", (v) => (c.title = v)),
        numberInput(c.max, c.subrows.length ? "Max points (0 = sum of sub-rows)" : "Max points", (v) => (c.max = v)),
        model.weighted ? numberInput(c.weight ?? 0, "Weight (%)", (v) => (c.weight = v)) : null,
      ),
      textInput(c.description, "Description (optional; shown on the form)", (v) => (c.description = v), true),
      c.subrows.length
        ? h("div", {}, c.subrows.map((s, j) => subrowCard(c, s, j)))
        : h("div", {}, levelsTable(c.levels, owner, c.max), levelButtons(c.levels, c.max, owner)),
      h("div", { class: "button-row" },
        h("button", {
          type: "button", class: "small",
          onclick: () => {
            if (!c.subrows.length && c.levels.length) status("The criterion's own levels were moved to its first sub-row.");
            const first = c.subrows.length === 0;
            const max = first ? c.max : 0;
            c.subrows.push({ id: null, letter: letterFor(c.subrows.length), title: "", max, levels: first ? c.levels.splice(0) : [] });
            if (first) c.max = 0;
            save();
            redraw(`[data-index="${i}"] fieldset:last-of-type input`);
          },
        }, "Add lettered sub-row"),
        h("button", { type: "button", class: "small", disabled: i === 0, "aria-label": `Move ${owner} up`, onclick: () => { [model.criteria[i - 1], model.criteria[i]] = [model.criteria[i], model.criteria[i - 1]]; save(); redraw(); } }, "Move up"),
        h("button", { type: "button", class: "small", disabled: i === model.criteria.length - 1, "aria-label": `Move ${owner} down`, onclick: () => { [model.criteria[i + 1], model.criteria[i]] = [model.criteria[i], model.criteria[i + 1]]; save(); redraw(); } }, "Move down"),
        h("button", {
          type: "button", class: "small danger", "aria-label": `Remove ${owner}`,
          onclick: async () => {
            if (c.id && !(await confirmAction(`Remove ${owner}? Scores already given for it are deleted.`, "Remove"))) return;
            model.criteria.splice(i, 1);
            save();
            redraw();
          },
        }, "Remove criterion"),
      ),
    );
  }

  function addCriterionBtn(): HTMLElement {
    return h("button", {
      type: "button", class: "primary",
      onclick: () => {
        model.criteria.push({ id: null, title: "", description: "", max: 10000, weight: model.weighted ? 0 : null, levels: newLevels(10000), subrows: [] });
        save();
        redraw(`[data-index="${model.criteria.length - 1}"] input`);
      },
    }, "Add criterion");
  }

  const nameEl = h("input", { type: "text", value: model.name });
  nameEl.addEventListener("input", () => { model.name = nameEl.value || "Untitled rubric"; save(); });
  const weighted = h("input", { type: "checkbox", checked: model.weighted });
  weighted.addEventListener("change", () => {
    model.weighted = weighted.checked;
    if (model.weighted) {
      const even = Math.floor(100000 / Math.max(1, model.criteria.length));
      model.criteria.forEach((c) => (c.weight = c.weight ?? even));
    }
    save();
    redraw();
  });
  /** Saves anything waiting, then goes back where the rubric was opened from, saying so. A rubric built for an assignment is given to it. */
  const finish = async () => {
    await save(true);
    if (saveFailed) return;
    if (assignment && attach && model.id && assignment.rubricId !== model.id) {
      try {
        await api.assignmentUpdate({ ...assignment, rubricId: model.id });
      } catch (e) {
        fail(e);
        return;
      }
    }
    status(assignment ? `Rubric "${model.name}" saved${attach ? ` and chosen for ${assignment.name}` : ""}.` : `Rubric "${model.name}" saved.`);
    go(assignment ? { view: "assignment", id: assignment.id } : { view: "rubrics" });
  };
  const doneLabel = assignment ? `Save and return to ${assignment.name}` : "Save and return to Rubrics";
  const doneBtn = () => h("button", { type: "button", class: "primary", onclick: finish }, doneLabel);
  main.append(
    h("p", { class: "crumbs" },
      assignment
        ? [h("button", { type: "button", class: "link", onclick: finish }, assignment.name), " / "]
        : [h("button", { type: "button", class: "link", onclick: finish }, "Rubrics"), " / "],
    ),
    h("div", { class: "title-row" }, h("h1", { tabindex: "-1" }, "Rubric builder"), doneBtn()),
    saveNote,
    h("p", { class: "hint" }, "Every change is saved as you type. Use the button when you are done to go back."),
    h("div", { class: "grid-form" }, field("Rubric name", nameEl)),
    h("label", { class: "check" }, weighted, " Score with percentage weights (each criterion counts for a share of 100%) instead of points"),
    totalEl,
    body,
    h("div", { class: "button-row finish-row" },
      doneBtn(),
      h("button", {
        type: "button",
        onclick: async () => {
          try {
            await save(true);
            if (saveFailed || !model.id) return;
            const path = await pickSave("Save the rubric as an Excel file", `${model.name.replace(/[\\/:*?"<>|]/g, "")}.xlsx`, ["xlsx"]);
            if (!path) return;
            await api.rubricExportXlsx(model.id, path);
            status(`Saved ${path}. Import it into another course with Rubrics, Import a rubric from a file.`);
          } catch (e) { fail(e); }
        },
      }, "Save as Excel…"),
    ),
  );
  redraw();
  if (!id) await save(true);
  nameEl.focus();
}
