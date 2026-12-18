// SPDX-License-Identifier: Apache-2.0
// Importing a grading workbook: a rubric from one sheet (one row per level, columns mapped by the instructor) and canned comments from
// another. The file is only read; nothing in it changes.

import { api, type RubricMapping, type SheetInfo } from "../api.ts";
import { go } from "../state.ts";
import { dialog, field, h, pickFiles, status } from "../ui.ts";
import { fileStem } from "../logic.ts";

const PARTS: [keyof RubricMapping, string, boolean][] = [
  ["criterion", "Criterion", true],
  ["subrow", "Sub-row (A, B, C)", false],
  ["max", "Maximum points", false],
  ["level", "Level name", true],
  ["score", "Level score", true],
  ["description", "Level description", false],
];

export async function importWorkbook(): Promise<void> {
  const [path] = await pickFiles("Grading workbook (Excel .xlsx)", ["xlsx"], false);
  if (!path) return;
  const sheets: SheetInfo[] = await api.workbookSheets(path);
  if (!sheets.length) return status("That workbook has no sheets.", "error");
  const base = fileStem(path, /\.xlsx$/i);

  const sheetSelect = (label: string, kind: string) =>
    h("select", { "aria-label": label },
      h("option", { value: "" }, "None"),
      sheets.map((s) => h("option", { value: s.name, selected: s.kind === kind && sheets.find((x) => x.kind === kind) === s }, `${s.name} (${s.rows} row${s.rows === 1 ? "" : "s"})`)),
    );
  const rubricSheet = sheetSelect("Rubric sheet", "rubric");
  const commentSheet = sheetSelect("Comments sheet", "comments");
  const name = h("input", { type: "text", value: base });
  const mapBox = h("div", { class: "grid-form" });
  const preview = h("div", { class: "table-wrap" });
  const selects = new Map<keyof RubricMapping, HTMLSelectElement>();

  const drawMapping = () => {
    mapBox.replaceChildren();
    preview.replaceChildren();
    selects.clear();
    const s = sheets.find((x) => x.name === rubricSheet.value);
    if (!s) return;
    for (const [key, label, required] of PARTS) {
      const sel = h("select", {},
        h("option", { value: "" }, required ? "Choose a column" : "Not in this sheet"),
        s.headers.map((hd, i) => h("option", { value: String(i), selected: s.mapping[key] === i }, hd || `Column ${i + 1}`)),
      );
      selects.set(key, sel);
      mapBox.append(field(required ? `${label} (needed)` : label, sel));
    }
    preview.append(
      h("table", { class: "data" },
        h("caption", {}, `First rows of ${s.name}`),
        h("thead", {}, h("tr", {}, s.headers.map((x) => h("th", { scope: "col" }, x)))),
        h("tbody", {}, s.preview.map((r) => h("tr", {}, s.headers.map((_, i) => h("td", {}, r[i] ?? ""))))),
      ),
    );
  };
  rubricSheet.addEventListener("change", drawMapping);
  drawMapping();

  const body = h("div", {},
    h("p", {}, "The rubric sheet is read one row per level. A blank Criterion or Sub-row cell repeats the one above it. Comments use a Text column, with Code, Title and Tags if present; Criterion and Level columns tie them to the imported rubric. Comment text is kept exactly as written."),
    field("Rubric sheet", rubricSheet),
    field("Rubric name", name),
    mapBox,
    preview,
    field("Comments sheet", commentSheet),
  );
  await dialog("Import a grading workbook", body, [
    {
      label: "Import",
      primary: true,
      run: async () => {
        const mapping = Object.fromEntries(PARTS.map(([k]) => [k, selects.get(k)?.value ? Number(selects.get(k)!.value) : null])) as unknown as RubricMapping;
        if (!rubricSheet.value && !commentSheet.value) {
          status("Choose a rubric sheet, a comments sheet, or both.", "error");
          return true;
        }
        const missing = rubricSheet.value ? PARTS.filter(([k, , req]) => req && mapping[k] === null).map(([, l]) => l) : [];
        if (missing.length) {
          status(`Choose the column for ${missing.join(", ")}.`, "error");
          return true;
        }
        const r = await api.workbookImport(path, rubricSheet.value || null, rubricSheet.value ? mapping : null, name.value, commentSheet.value || null);
        const parts = [];
        if (r.rubricId !== null) parts.push(`a rubric with ${r.criteria} criteria and ${r.levels} levels`);
        if (commentSheet.value) parts.push(`${r.comments} comment${r.comments === 1 ? "" : "s"}`);
        status(`Imported ${parts.join(" and ")}.`);
        if (r.rubricId !== null) go({ view: "rubric", id: r.rubricId });
      },
    },
    { label: "Cancel", run: () => {} },
  ]);
}
