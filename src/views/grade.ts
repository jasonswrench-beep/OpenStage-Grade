// SPDX-License-Identifier: Apache-2.0
// The grading screen: the student's work fills the window, and a toolbar on the right opens one evaluation panel at a time
// (Rubric, Comments, Style check, Citations, Feedback). Every panel works from the keyboard; Escape closes the open one and
// returns focus to its toolbar button. Every pick and keystroke is saved at once.

import { convertFileSrc } from "@tauri-apps/api/core";
import { api, STYLE_PARTS, STYLES, type Para, type Assignment, type Comment, type Criterion, type Finding, type GradeSheet, type Level, type Mark, type CatalogSubject, type Rubric, type Student, type Subrow, type Suggested, type View, type WorkFile } from "../api.ts";
import { altKey, fitOf, codeBeforeCaret, formatClock, formatFixed, formatMilli, matches, parseMilli, timestampsIn } from "../logic.ts";
import { COVER, NameFinder } from "../names.ts";
import { dressed, plainText } from "../rich.ts";
import { forgetCovers, formatButtons, richBox, richNodes, type RichBox } from "../richbox.ts";
import { go } from "../state.ts";
import { dialog, fail, field, flushSaves, h, icon, pickSave, queued, status } from "../ui.ts";
import { editComment } from "./comments.ts";
import { openPages, type Pages } from "./pages.ts";
import { createPaper, type Paper, type Sel } from "./paper.ts";
import { saveWithoutNames } from "./withoutnames.ts";

interface Row {
  key: string;
  criterion: Criterion;
  subrow: Subrow | null;
  levels: Level[];
  max: number;
  label: string;
}

function flatten(r: Rubric): Row[] {
  const rows: Row[] = [];
  r.criteria.forEach((c, i) => {
    if (c.subrows.length === 0) rows.push({ key: `${c.id}:0`, criterion: c, subrow: null, levels: c.levels, max: c.max, label: `${i + 1}. ${c.title}` });
    for (const s of c.subrows) rows.push({ key: `${c.id}:${s.id}`, criterion: c, subrow: s, levels: s.levels, max: s.max, label: `${i + 1}${s.letter}. ${c.title}: ${s.title}` });
  });
  return rows;
}

type ToolId = "rubric" | "comments" | "grammar" | "patterns" | "apa" | "style" | "citations" | "feedback";
/** The panel left open, kept while moving between students in this session; the grading screen first opens with none. */
let openTool: ToolId | null = null;
/** Reading size of the student's work, as a share of the text size. */
let readingScale = 1;
/** Whether papers are shown as their words alone rather than their own pages; kept while moving between students in this session. */
let wordsAlone = false;
/** Citation checks: the APA findings that match in-text citations and reference entries in both directions. */
const CITATION_RULES = new Set([
  "cite.missing-reference", "cite.reference-mismatch", "refs.uncited", "refs.missing-list",
  "mla.cite.missing-entry", "mla.cite.unused-entry", "mla.cite.no-list",
  "cms.cite.no-entry", "cms.cite.year", "cms.list.missing", "cms.list.uncited-bib", "cms.list.uncited-ref", "cms.notes.no-entry",
  "tur.cite.no-entry", "tur.cite.year", "tur.list.missing-bib", "tur.list.missing-ref", "tur.list.uncited-bib", "tur.list.uncited-ref", "tur.notes.no-entry",
]);
/** The styles with an automatic review, by their comments' subject. */
const REVIEWED = new Set(["APA Style", "MLA Style", "Chicago Style", "Turabian"]);
/** What the source list is called in a style: Works Cited, a bibliography, or a reference list. */
function listName(styleId: string): { entry: string; cited: string } {
  if (styleId === "mla9") return { entry: "Works Cited entries", cited: "Every in-text citation found has a Works Cited entry, and every entry is cited or named." };
  if (styleId === "chicago18" || styleId === "turabian10") return { entry: "bibliography entries", cited: "Every source cited in full in a note has a bibliography entry, and every entry is cited." };
  return { entry: "reference entries", cited: "Every in-text citation found has a reference entry, and every reference entry is cited." };
}

function savedState(text: string): void {
  const el = document.getElementById("save-state");
  if (el) el.textContent = text;
}

export async function gradeView(main: HTMLElement, assignmentId: number, studentId: number): Promise<void> {
  const assignments = await api.assignmentList();
  const a = assignments.find((x) => x.id === assignmentId) as Assignment;
  if (!a?.rubricId) {
    go({ view: "assignment", id: assignmentId });
    return;
  }
  const [rubric, students0, files, sheet0, own0, library0, codes, catalog, paletteMap] = await Promise.all([
    api.rubricGet(a.rubricId),
    api.studentList(),
    api.workList(assignmentId),
    api.gradeGet(assignmentId, studentId),
    api.assignmentComments(assignmentId),
    api.commentList(),
    api.blindCodes(assignmentId),
    api.commentCatalog(),
    api.commentPaletteMap(),
  ]);
  /** The assignment's own comments, in their order, then the library: where both use a shortcut, the assignment's comment is found first. */
  const library: Comment[] = [...own0, ...library0];
  const reloadComments = async () => {
    library.splice(0, library.length, ...(await api.assignmentComments(assignmentId)), ...(await api.commentList()));
    drawComments();
  };
  // Blind grading: each student appears as a code, in code order, and file names (which often hold names) are hidden.
  const code = new Map(codes.map((c) => [c.studentId, c.code]));
  const students = a.blind ? students0.map((s) => ({ ...s, name: code.get(s.id!) ?? "S-????" })).sort((x, y) => x.name.localeCompare(y.name)) : students0;
  /** While names are hidden: finds them on the paper and in what is said about it, so they can be covered. */
  const names = a.blind ? new NameFinder(students0.find((s) => s.id === studentId)!, students0) : null;
  forgetCovers();
  const hideIn = (t: string) => (names ? names.mask(t, "note") : t);
  /** A comment as it looks, names covered while they are hidden. */
  const shown = (t: string) => richNodes(dressed(t, hideIn(plainText(t))));
  /** An error can name the student's file. */
  const problemText = (e: unknown) => (names ? names.mask(String(e), "top") : String(e));
  const fileLabel = (w: WorkFile, i: number) => (a.blind ? `Work file ${i + 1}` : w.originalName);
  /** The course's copy of a built-in comment, by catalog ID (any case). */
  const byCatalogId = (id: string) => library.find((c) => c.catalogId?.toLowerCase() === id.toLowerCase()) ?? null;
  /** The reviewed comment a Style check finding resolves to: an APA 7 palette code through the map, an MLA 9, Chicago 18 or Turabian 10 finding by its catalog ID.
   * Null when there is none yet (the finding is for the instructor only). */
  const forFinding = (code: string | null) => (!code ? null : paletteMap[code] ? byCatalogId(paletteMap[code]) : /^(MLA|CHI|TUR)-\d+$/.test(code) ? byCatalogId(code) : null);
  /** The assignment's style. APA 7, MLA 9, Chicago 18 and Turabian 10 have an automatic review; others offer their comments only. */
  const style = STYLES.find((s) => s.id === a.style) ?? STYLES[0];
  /** Comments for a style these papers do not follow are left out of the menus, lists and searches. */
  const otherStyles = new Set(STYLES.filter((s) => s.subject && s.subject !== style.subject).map((s) => s.subject));
  const fits = (subject: string | null | undefined) => !subject || !otherStyles.has(subject);
  let sheet: GradeSheet = sheet0;
  const student = students.find((s) => s.id === studentId) as Student;
  const index = students.findIndex((s) => s.id === studentId);
  const rows = flatten(rubric);
  const mine = files.filter((f) => f.studentId === studentId);
  /** The comment box the instructor last worked in; library comments go there. */
  let target: RichBox | null = null;
  /** The paper shown with its comments and edits, and the words last selected on it: library comments go there instead. */
  let paper: Paper | null = null;
  let toPaper: Sel | null = null;
  let activeRow: Row | null = rows[0] ?? null;

  const moveTo = async (delta: number) => {
    const next = students[index + delta];
    if (!next) {
      status(delta > 0 ? "This is the last student." : "This is the first student.");
      return;
    }
    await flushSaves();
    go({ view: "grade", assignmentId, studentId: next.id! });
  };

  // ------------------------------------------------------------------ total
  const totalEl = h("p", { class: "total" });
  const barTotal = h("span", { class: "bar-total" });
  const showTotal = () => {
    const t = sheet.total;
    if (!t) return;
    const pct = t.weighted ? "%" : "";
    const fmt = (v: number) => `${formatFixed(v, a.decimals)}${pct}`;
    const scored = rows.filter((r) => scoreOf(r)?.score != null).length;
    barTotal.replaceChildren(h("strong", {}, fmt(t.value)), ` of ${formatMilli(t.possible)}${pct}`, h("small", {}, ` ${scored} of ${rows.length} rows scored`));
    const d = sheet.dual;
    if (d) {
      const which = d.useRead === "final" ? (d.finalScore == null ? "final score, not entered yet" : "final score") : `${d.useRead} read`;
      totalEl.textContent = `Strict: ${fmt(d.strict.value)}; liberal: ${fmt(d.liberal.value)}; of ${formatMilli(t.possible)}${pct}. Gradebook: ${fmt(t.value)} (${which})${d.strict.complete ? "" : ", not every row scored yet"}.`;
      showRead();
      return;
    }
    totalEl.textContent = `Total: ${fmt(t.value)} of ${formatMilli(t.possible)}${pct}${t.complete ? "" : " (not every row scored yet)"}`;
  };

  // ------------------------------------------------------------------ dual scoring: which read goes to the gradebook
  const readName = `read-${studentId}`;
  const readRadios = (["default", "strict", "liberal", "final"] as const).map((v) => h("input", { type: "radio", name: readName, value: v }));
  const finalIn = h("input", { type: "text", inputmode: "decimal", class: "num-input", "aria-label": "Final score" });
  const showRead = () => {
    const d = sheet.dual;
    if (!d) return;
    const pick = d.useDefault ? "default" : d.useRead;
    for (const r of readRadios) r.checked = r.value === pick;
    if (document.activeElement !== finalIn) finalIn.value = d.finalScore != null ? formatMilli(d.finalScore) : "";
  };
  const saveRead = () => {
    const pick = readRadios.find((r) => r.checked)?.value ?? "default";
    const typed = finalIn.value.trim();
    const v = typed === "" ? null : parseMilli(typed.replace(/%$/, ""));
    if (typed !== "" && v === null) {
      finalIn.setAttribute("aria-invalid", "true");
      status("Type the final score as a number, for example 86.5.", "error");
      return;
    }
    finalIn.removeAttribute("aria-invalid");
    queued("read", async () => {
      sheet = await api.gradeSetRead(assignmentId, studentId, pick === "default" ? null : pick, v);
      showTotal();
      savedState("Saved");
    }).catch(fail);
  };
  for (const r of readRadios) r.addEventListener("change", saveRead);
  finalIn.addEventListener("change", () => {
    const f = readRadios.find((r) => r.value === "final")!;
    if (finalIn.value.trim() !== "") f.checked = true;
    saveRead();
  });
  const readBox = a.dual
    ? h("fieldset", { class: "read-choice" },
        h("legend", {}, "Score sent to the gradebook"),
        h("label", { class: "check" }, readRadios[0], ` Assignment setting (${a.dualUse === "liberal" ? "liberal" : "strict"} read)`),
        h("label", { class: "check" }, readRadios[1], " Strict read"),
        h("label", { class: "check" }, readRadios[2], " Liberal read"),
        h("label", { class: "check" }, readRadios[3], " Final score typed here: "), finalIn,
      )
    : null;

  // ------------------------------------------------------------------ rubric panel
  const scoreOf = (r: Row) => sheet.rows.find((x) => `${x.criterionId}:${x.subrowId}` === r.key);
  const subId = (r: Row) => r.subrow?.id ?? 0;
  const commentBoxes = new Map<string, RichBox>();

  /** On a level list, the keys 1 to 9 pick that level. */
  const numberKeys = (select: HTMLSelectElement, levels: Level[]) =>
    select.addEventListener("keydown", (e) => {
      if (/^[1-9]$/.test(e.key) && !e.altKey && !e.ctrlKey) {
        const n = Number(e.key);
        if (n <= levels.length) {
          e.preventDefault();
          select.value = String(levels[n - 1].id);
          select.dispatchEvent(new Event("change"));
        }
      }
    });

  const rowEls = rows.map((r) => {
    const s = scoreOf(r);
    const strictWord = a.dual ? "strict " : "";
    const select = h("select", { "aria-label": `${r.label}, ${strictWord}level`, "data-row": r.key },
      h("option", { value: "" }, "Pick a level"),
      r.levels.map((l, i) => h("option", { value: String(l.id), selected: s?.levelId === l.id }, `${i + 1}. ${l.label} (${formatMilli(l.score)})`)),
    );
    const scoreIn = h("input", { type: "text", inputmode: "decimal", class: "num-input", value: s?.score != null ? formatMilli(s.score) : "", "aria-label": `${r.label}, ${strictWord}score out of ${formatMilli(r.max)}` });
    // Dual scoring: the liberal read of the row. Left empty, it counts as the strict read.
    const libSelect = h("select", { "aria-label": `${r.label}, liberal level` },
      h("option", { value: "" }, "Same as strict"),
      r.levels.map((l, i) => h("option", { value: String(l.id), selected: s?.liberalScore != null && s?.liberalLevelId === l.id }, `${i + 1}. ${l.label} (${formatMilli(l.score)})`)),
    );
    const libIn = h("input", { type: "text", inputmode: "decimal", class: "num-input", "aria-label": `${r.label}, liberal score out of ${formatMilli(r.max)}` });
    const showLib = () => {
      const now = scoreOf(r);
      libIn.value = now?.liberalScore != null ? formatMilli(now.liberalScore) : "";
      libIn.placeholder = now?.score != null ? formatMilli(now.score) : "";
    };
    showLib();
    const box = richBox({ rows: 2, "aria-label": `${r.label}, comment`, "data-row": r.key });
    if (names) box.cover(hideIn);
    box.value = s?.comment ?? "";
    commentBoxes.set(r.key, box);
    const desc = h("p", { class: "level-desc", id: `desc-${r.key.replace(":", "-")}` });
    const showDesc = () => {
      const l = r.levels.find((x) => String(x.id) === select.value);
      desc.textContent = l?.description ?? "";
    };
    showDesc();
    select.setAttribute("aria-describedby", desc.id);

    const apply = (g: GradeSheet) => {
      sheet = g;
      const now = scoreOf(r);
      scoreIn.value = now?.score != null ? formatMilli(now.score) : "";
      if (now && box.value !== now.comment) box.value = now.comment;
      showLib();
      showTotal();
      drawOverall();
      savedState("Saved");
    };
    select.addEventListener("change", () => {
      showDesc();
      const levelId = select.value ? Number(select.value) : null;
      queued(`score:${r.key}`, async () => apply(await api.gradeSetScore(assignmentId, studentId, r.criterion.id!, subId(r), levelId, null))).catch(fail);
      drawComments();
    });
    numberKeys(select, r.levels);
    scoreIn.addEventListener("change", () => {
      const v = scoreIn.value.trim() === "" ? null : parseMilli(scoreIn.value);
      if (scoreIn.value.trim() !== "" && v === null) {
        scoreIn.setAttribute("aria-invalid", "true");
        status("Type a score as a number, for example 7.5.", "error");
        return;
      }
      scoreIn.removeAttribute("aria-invalid");
      if (v !== null && v > r.max) status(`${r.label}: ${formatMilli(v)} is more than the maximum of ${formatMilli(r.max)}. Kept as typed.`);
      // A typed score keeps the level only if it matches that level's score.
      const lv = r.levels.find((l) => String(l.id) === select.value);
      const levelId = lv && lv.score === v ? lv.id : null;
      if (!levelId) select.value = "";
      showDesc();
      queued(`score:${r.key}`, async () => apply(await api.gradeSetScore(assignmentId, studentId, r.criterion.id!, subId(r), levelId, v))).catch(fail);
    });
    numberKeys(libSelect, r.levels);
    libSelect.addEventListener("change", () => {
      const levelId = libSelect.value ? Number(libSelect.value) : null;
      queued(`liberal:${r.key}`, async () => apply(await api.gradeSetLiberal(assignmentId, studentId, r.criterion.id!, subId(r), levelId, null))).catch(fail);
    });
    libIn.addEventListener("change", () => {
      const v = libIn.value.trim() === "" ? null : parseMilli(libIn.value);
      if (libIn.value.trim() !== "" && v === null) {
        libIn.setAttribute("aria-invalid", "true");
        status("Type a score as a number, for example 7.5.", "error");
        return;
      }
      libIn.removeAttribute("aria-invalid");
      if (v !== null && v > r.max) status(`${r.label}: ${formatMilli(v)} is more than the maximum of ${formatMilli(r.max)}. Kept as typed.`);
      const lv = r.levels.find((l) => String(l.id) === libSelect.value);
      const levelId = lv && lv.score === v ? lv.id : null;
      if (!levelId) libSelect.value = "";
      queued(`liberal:${r.key}`, async () => apply(await api.gradeSetLiberal(assignmentId, studentId, r.criterion.id!, subId(r), levelId, v))).catch(fail);
    });
    wireCommentBox(box, (text) => api.gradeSetComment(assignmentId, studentId, r.criterion.id!, subId(r), text));
    const onFocus = () => {
      activeRow = r;
      drawComments();
    };
    box.addEventListener("focus", () => {
      target = box;
      toPaper = null;
      onFocus();
    });
    for (const c of [select, scoreIn, libSelect, libIn]) c.addEventListener("focus", onFocus);
    const header = r.subrow && r.criterion.subrows[0] === r.subrow ? h("h3", { class: "crit-head" }, r.criterion.title) : null;
    return { r, select, el: h("div", { class: "grade-row", "data-row": r.key }, header,
      h("div", { class: "row-label" }, r.subrow ? `${r.subrow.letter}. ${r.subrow.title}` : r.label, h("span", { class: "max" }, ` (max ${formatMilli(r.max)})`)),
      a.dual
        ? [
            h("div", { class: "row-controls" }, h("span", { class: "read-label", "aria-hidden": "true" }, "Strict"), select, scoreIn),
            h("div", { class: "row-controls" }, h("span", { class: "read-label", "aria-hidden": "true" }, "Liberal"), libSelect, libIn),
          ]
        : h("div", { class: "row-controls" }, select, scoreIn),
      desc,
      box,
      formatButtons(box),
      h("button", {
        type: "button", class: "small link",
        "aria-label": `Save the ${r.label} comment to the library`,
        onclick: () => {
          if (!box.value) return status("The comment box is empty.");
          const lv = r.levels.find((x) => String(x.id) === select.value);
          editComment({ id: null, code: "", title: "", text: box.value, criterionId: r.criterion.id, levelId: lv?.id ?? null, tags: "", uses: 0 }, () => void reloadComments().catch(fail)).catch(fail);
        },
      }, "Save to library"),
      h("button", {
        type: "button", class: "small link",
        "aria-label": `Save the ${r.label} comment for this assignment`,
        onclick: () => {
          if (!box.value) return status("The comment box is empty.");
          const lv = r.levels.find((x) => String(x.id) === select.value);
          editComment({ id: null, code: "", title: "", text: box.value, criterionId: r.criterion.id, subrowId: r.subrow?.id ?? null, levelId: lv?.id ?? null, tags: "", uses: 0, assignmentId }, () => void reloadComments().catch(fail)).catch(fail);
        },
      }, "Save for this assignment"),
    ) };
  });

  const additional = richBox({ rows: 6, id: "additional" });
  if (names) additional.cover(hideIn);
  additional.value = sheet.additional;
  wireCommentBox(additional, (text) => api.gradeSetAdditional(assignmentId, studentId, text));
  additional.addEventListener("focus", () => {
    target = additional;
    toPaper = null;
    activeRow = null;
    drawComments();
  });

  function wireCommentBox(box: RichBox, saveFn: (text: string) => Promise<void>): void {
    const key = `text:${box.dataset.row ?? box.id}`;
    const persist = () => {
      savedState("Saving…");
      const text = box.value;
      queued(key, () => saveFn(text)).then(() => savedState("Saved"), fail);
    };
    box.addEventListener("input", persist);
    box.addEventListener("input", () => drawOverall());
    box.addEventListener("keydown", (e) => {
      // A slash code followed by Space, Tab or Enter becomes the library comment, exactly as stored.
      if (e.key !== " " && e.key !== "Tab" && e.key !== "Enter") return;
      if (e.ctrlKey || e.altKey || e.shiftKey) return;
      const hit = codeBeforeCaret(box.words, box.selectionStart);
      if (!hit) return;
      const typed = hit.code.toLowerCase();
      // The instructor's own shortcut first, then a catalog ID typed as a shortcut, then an older APA review code mapped to its comment.
      const lib = library.find((c) => c.code.toLowerCase() === typed) ?? byCatalogId(typed) ?? forFinding(typed);
      if (!lib) return;
      e.preventDefault();
      insertInto(box, hit.start, hit.end, lib);
    });
  }

  async function insertInto(box: RichBox, start: number, end: number, lib: Comment): Promise<void> {
    try {
      const text = await api.commentUse(lib.id!);
      box.insert(start, end, text);
      box.dispatchEvent(new Event("input"));
      lib.uses += 1;
      status(`Inserted ${lib.code ? "/" + lib.code : lib.title ? `"${lib.title}"` : "the comment"}.`);
    } catch (e) {
      fail(e);
    }
  }

  /** Where a chosen comment goes: the comment box last worked in, or the note to the student. */
  const boxName = (box: RichBox) => box.getAttribute("aria-label") ?? "Note to the student";
  /** Says, under the comment just chosen, where it went, with a way to see it there. */
  function confirmAdded(item: HTMLElement | null, box: RichBox): void {
    panel.querySelectorAll(".added").forEach((x) => x.remove());
    if (!item) return;
    item.after(h("p", { class: "added", role: "status" }, `Added to ${boxName(box)}. `,
      h("button", { type: "button", class: "small link", onclick: () => reveal(box) }, "Show it")));
  }
  function insertComment(lib: Comment, item: HTMLElement | null = null): void {
    if (toPaper && paper) {
      const on = paper.words(toPaper);
      void paper.commentWith(lib).then((ok) => {
        drawTarget();
        if (!ok) return;
        panel.querySelectorAll(".added").forEach((x) => x.remove());
        item?.after(h("p", { class: "added", role: "status" }, `Put on the paper, beside “${on.length > 50 ? on.slice(0, 50) + "…" : on}”.`));
      });
      return;
    }
    const box = target ?? additional;
    const at = box.selectionStart;
    const atEnd = box.selectionEnd;
    const needsSpace = at > 0 && !/\s$/.test(box.words.slice(0, at));
    // The box usually sits in a panel that is closed while the comment list is open, so focus stays here and the status says where it went.
    const done = () => {
      confirmAdded(item, box);
      if (box.offsetParent !== null) box.focus();
      else status(`Inserted into ${boxName(box)}. Choose Show it to read or tailor it.`);
    };
    if (needsSpace) {
      box.insert(at, at, " ");
      insertInto(box, at + 1, atEnd + 1, lib).then(done);
    } else insertInto(box, at, atEnd, lib).then(done);
  }

  // ------------------------------------------------------------------ comment panel
  const search = h("input", { type: "search", placeholder: "Search comments (Ctrl+K)", id: "comment-search" });
  const source = h("select", { "aria-label": "Comments from" },
    h("option", { value: "own" }, "This assignment"),
    h("option", { value: "all" }, "All comments"),
    h("option", { value: "mine" }, "My library"),
    catalog.filter((sub) => fits(sub.name)).map((sub: CatalogSubject) => h("option", { value: "s:" + sub.name }, sub.pending ? `${sub.name} (${sub.pending.toLowerCase()})` : sub.name)),
  );
  const section = h("select", { "aria-label": "Section", hidden: true });
  const list = h("ul", { class: "comment-list", "aria-label": "Comments" });
  // The assignment's own comments come first, or its style when it has none. Until a subject is picked by hand, a search looks through every comment, and the menu says so.
  let picked = false;
  const firstSource = own0.length ? "own" : style.subject ? "s:" + style.subject : "all";
  source.value = firstSource;
  const targetLines: HTMLElement[] = [];
  const makeTargetLine = () => {
    const line = h("p", { class: "hint target-line" }, "Inserts into: ", h("strong", {}), " ",
      h("button", { type: "button", class: "small link", onclick: () => (toPaper && paper ? paper.show(toPaper.paragraph, toPaper.start, toPaper.end) : reveal(target ?? additional)) }, "Show it"));
    targetLines.push(line);
    return line;
  };
  const targetLine = makeTargetLine();
  const catalogPos = new Map(catalog.flatMap((x) => x.sections.flatMap((y) => y.ids)).map((id, i) => [id, i]));
  const chosenSubject = () => (source.value.startsWith("s:") ? catalog.find((x) => x.name === source.value.slice(2)) ?? null : null);
  function drawSections(): void {
    const sub = chosenSubject();
    section.hidden = !sub || !sub.sections.length;
    section.replaceChildren(h("option", { value: "" }, "All sections"), ...(sub?.sections ?? []).map((x) => h("option", { value: x.name }, x.name)));
  }
  const commentItem = (c: Comment, fit: boolean) =>
    h("li", {},
      h("button", {
        type: "button", class: "comment-item",
        "aria-label": `Insert${c.code ? " /" + c.code : ""}: ${c.title || plainText(c.text).slice(0, 80)}${c.subject ? `, ${c.subject}, ${c.section}` : ""}`,
        onclick: (ev: Event) => insertComment(c, ev.currentTarget as HTMLElement),
      },
        fit ? h("span", { class: "fit" }, "Matches this row") : null,
        c.subject ? h("span", { class: "where" }, `${c.subject} \u203a ${c.section}`) : c.assignmentId ? h("span", { class: "where" }, "This assignment") : null,
        c.code ? h("code", {}, "/" + c.code) : null,
        c.title ? h("strong", {}, " " + c.title) : null,
        h("span", { class: "comment-text" }, richNodes(c.text)),
      ),
    );
  /** Says where a chosen comment will go: the selected words on the paper, or a comment box. */
  function drawTarget(): void {
    const on = toPaper ? paper?.words(toPaper) ?? "" : "";
    const where = toPaper ? `the selected words “${on.length > 50 ? on.slice(0, 50) + "…" : on}”` : boxName(target ?? additional);
    for (const line of targetLines) {
      line.firstChild!.textContent = toPaper ? "Goes on the paper: " : "Inserts into: ";
      line.querySelector("strong")!.textContent = where;
    }
  }
  function drawComments(): void {
    drawTarget();
    const q = search.value;
    const sub = chosenSubject();
    if (sub?.pending) {
      list.replaceChildren(h("li", { class: "notice" }, `${sub.name}: ${sub.pending}. These comments will be added in an update. None can be inserted yet.`));
      return;
    }
    const levelId = activeRow ? Number(commentBoxes.get(activeRow.key) && rowEls.find((x) => x.r === activeRow)?.select.value) || null : null;
    const items = library
      .filter((c) => fits(c.subject))
      .filter((c) => (source.value === "all" ? true : source.value === "own" ? !!c.assignmentId : source.value === "mine" ? !c.catalogId && !c.assignmentId : c.subject === sub?.name && (!section.value || c.section === section.value)))
      .filter((c) => matches(q, plainText(c.text), c.code, c.title, c.tags, c.subject ?? "", c.section ?? "", c.catalogId ?? ""))
      .map((c) => ({ c, fit: fitOf(c, activeRow && { criterionId: activeRow.criterion.id!, subrowId: activeRow.subrow?.id ?? null }, levelId) }))
      // Within a subject, the catalog's own order (section by section); otherwise the assignment's comments in their order, then the most used.
      .sort((x, y) => Number(y.fit) - Number(x.fit) || (sub ? (catalogPos.get(x.c.catalogId ?? "") ?? 0) - (catalogPos.get(y.c.catalogId ?? "") ?? 0) : 0));
    list.replaceChildren(...items.map(({ c, fit }) => commentItem(c, fit > 0)));
    if (!items.length) list.append(h("li", { class: "hint" }, source.value === "own" && !q ? "No comments for this assignment yet. Add some on the assignment page, or choose Save for this assignment under a comment box." : source.value === "mine" && !q ? "No comments of your own yet. Add some in the Comment library, or save one from a row." : "No comments match."));
  }
  search.addEventListener("input", () => {
    const want = search.value.trim() ? "all" : firstSource;
    if (!picked && source.value !== want) {
      source.value = want;
      drawSections();
    }
    drawComments();
  });
  source.addEventListener("change", () => {
    picked = true;
    drawSections();
    drawComments();
  });
  section.addEventListener("change", () => {
    picked = true;
    drawComments();
  });
  drawSections();

  // ------------------------------------------------------------------ viewer
  const viewer = h("div", { class: "viewer", tabindex: "0", role: "region", "aria-label": `Work by ${student.name}, scroll to read` });
  viewer.style.setProperty("--reading-scale", String(readingScale));
  const apaOut = h("div", { class: "apa-findings" });
  const citeOut = h("div", { class: "apa-findings" });
  /** The APA review of the file shown, run once when the Style check or Citations panel first needs it. */
  let findings: Finding[] | null = null;
  const grammarOut = h("div", { class: "grammar-findings" });
  /** The file the grammar suggestions shown are for. */
  let grammarFor: number | null = null;
  const patternsOut = h("div", { class: "grammar-findings patterns-findings" });
  /** The file the writing patterns shown are for. */
  let patternsFor: number | null = null;
  let currentWork: WorkFile | null = mine[0] ?? null;
  let currentView: View | null = null;
  /** For a paper with pages of its own: shows those pages, or its words alone. */
  let pageView: { show: (words: boolean) => Promise<void> } | null = null;
  /** Done when the pages of the paper shown are ready, or known not to be available. */
  let pagesReady: Promise<void> = Promise.resolve();
  const isPdf = () => (currentView?.kind === "file" || currentView?.kind === "data") && currentView.mime === "application/pdf";
  /** Whether the checks can read the file shown. */
  const readable = () => currentView?.kind === "text" || isPdf();
  /** A locked course's PDF or image, held in memory only; released when another file is shown. */
  let blobUrl: string | null = null;
  /** The audio or video player, when the file shown is one. */
  let player: HTMLMediaElement | null = null;
  const stampList = h("ul", { class: "stamp-list", "aria-label": "Comments by time" });
  function drawStamps(): void {
    const stamps = timestampsIn(additional.words);
    stampList.replaceChildren(
      ...stamps.map((t) =>
        h("li", {}, h("button", {
          type: "button", class: "link",
          "aria-label": `Play from ${t.label}${t.text ? ": " + t.text : ""}`,
          onclick: () => {
            if (!player) return;
            player.currentTime = t.seconds;
            void player.play().catch(() => undefined);
            player.focus();
          },
        }, h("code", {}, t.label), t.text ? " " + t.text : "")),
      ),
    );
    if (!stamps.length) stampList.append(h("li", { class: "hint" }, "No timed comments yet. Press Alt+T while playing to add one."));
  }
  additional.addEventListener("input", drawStamps);
  /** Pauses the player and starts a new line in the note to the student with the current time, ready to type or to insert a /code. */
  function stampComment(): void {
    if (!player) return status("Open an audio or video file first.");
    player.pause();
    const stamp = `[${formatClock(player.currentTime)}] `;
    const body = additional.value.replace(/\s+$/, "");
    additional.value = body ? `${body}\n${stamp}` : stamp;
    additional.dispatchEvent(new Event("input"));
    reveal(additional);
    status(`Added ${stamp.trim()} to the note to the student. Type the comment, or a slash and a code.`);
  }
  /** What has been said about the whole paper: each rubric row's level and comment, and the note to the student. Shown above the paper. */
  const overall = h("details", { class: "overall", open: true });
  const onPaper = h("span", { class: "on-paper", role: "group", "aria-label": "Comments on this paper" });
  function drawOverall(): void {
    const told = rowEls.map(({ r, select }) => ({
      label: r.label,
      level: r.levels.find((l) => String(l.id) === select.value)?.label ?? "",
      score: scoreOf(r)?.score ?? null,
      max: r.max,
      text: commentBoxes.get(r.key)!.value,
    })).filter((x) => x.level || x.score !== null || x.text.trim());
    const said = told.filter((x) => x.text.trim()).length;
    const note = additional.value.trim() !== "";
    const s = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
    overall.hidden = !told.length && !note;
    overall.replaceChildren(
      h("summary", {}, `About the whole paper: ${s(said, "rubric comment")}${note ? " and a note to the student" : ""}`),
      h("dl", {}, told.flatMap((x) => [
        h("dt", {}, x.label, " ", h("strong", {}, [x.level, x.score !== null ? `${formatMilli(x.score)} of ${formatMilli(x.max)}` : "not scored"].filter(Boolean).join(", "))),
        x.text.trim() ? h("dd", {}, shown(x.text)) : null,
      ]), note ? [h("dt", {}, "Note to the student"), h("dd", {}, shown(additional.value))] : null),
      h("div", { class: "button-row" },
        h("button", { type: "button", class: "small", onclick: () => setTool("rubric") }, "Change rubric comments"),
        h("button", { type: "button", class: "small", onclick: () => reveal(additional) }, "Change the note")),
    );
    const n = paper?.counts() ?? { comments: 0, edits: 0 };
    const any = n.comments + n.edits > 0;
    onPaper.hidden = !paper;
    onPaper.replaceChildren(
      h("span", {}, any ? `On the paper: ${s(n.comments, "comment")}, ${s(n.edits, "edit")}` : "No comments on the paper yet"),
      any ? h("button", { type: "button", class: "small", onclick: () => step(-1) }, "Previous comment") : "",
      any ? h("button", { type: "button", class: "small", onclick: () => step(1) }, "Next comment") : "",
    );
    drawNames();
  }
  const step = (by: 1 | -1) => paper?.step(by);

  // ------------------------------------------------------------------ hiding names
  const nameCount = h("span", { "aria-live": "polite" });
  const undoHide = h("button", { type: "button", class: "small", hidden: true, title: "Show again the words you hid last with Hide this", onclick: () => void setHidden(api.hiddenWordsUndo, "Showing the words you hid last.") }, "Undo Hide this");
  const hideThis = h("button", { type: "button", class: "small", title: "Cover the selected words everywhere on this paper", onclick: () => void askHide().catch(fail) }, "Hide this");
  const nameTools = h("span", { class: "name-tools", hidden: true, role: "group", "aria-label": "Hidden names" }, nameCount, hideThis, undoHide);
  function drawNames(): void {
    if (!names) return;
    nameTools.hidden = !currentWork;
    hideThis.hidden = !paper;
    const n = paper ? paper.hidden() : 0;
    // The pages are not laid out yet; this runs again when they are.
    if (n === null) return;
    const said = !paper
      ? "Names cannot be found in this kind of file, so it may show or say one."
      : n ? `Names hidden where found (${n} place${n === 1 ? "" : "s"}). Pictures are not checked.` : "No name was found on this paper, so one may still show. Pictures are not checked.";
    if (nameCount.textContent !== said) nameCount.textContent = said;
  }
  async function setHidden(change: (workId: number) => Promise<string[]>, said: string): Promise<void> {
    const w = currentWork;
    if (!w || !names) return;
    try {
      const list = await change(w.id);
      if (currentWork?.id !== w.id) return;
      names.setHidden(list);
      undoHide.hidden = !list.length;
      paper?.rename();
      for (const box of [...commentBoxes.values(), additional]) box.recover();
      drawOverall();
      status(said);
      if (undoHide.hidden && document.activeElement === document.body) hideThis.focus();
    } catch (e) {
      fail(e);
    }
  }
  /** Hides the words selected on the paper, or asks for them when none are. */
  async function askHide(): Promise<void> {
    const s = getSelection();
    const picked = s?.rangeCount && viewer.contains(s.getRangeAt(0).commonAncestorContainer) && !document.activeElement?.closest(".popover") ? s.toString().trim() : "";
    if (picked.includes(COVER)) return status("Those words are hidden already.");
    const hide = async (t: string) => {
      const list = await api.hiddenWordsAdd(currentWork!.id, t);
      await setHidden(async () => list, "Hidden everywhere on this paper. Undo Hide this shows it again.");
    };
    if (picked) {
      s!.removeAllRanges();
      return hide(picked);
    }
    const box = h("input", { type: "text" });
    await dialog("Hide which words?", field("Words to cover everywhere on this paper", box, "You can also select the words on the paper first, then choose Hide this."), [
      { label: "Hide", primary: true, run: () => hide(box.value) },
      { label: "Cancel", run: () => undefined },
    ]);
  }
  /** Hides or shows names for the whole assignment: codes in place of names, and names covered on the papers. */
  async function setNames(hide: boolean): Promise<void> {
    await flushSaves();
    const now = (await api.assignmentList()).find((x) => x.id === assignmentId);
    if (!now) return;
    await api.assignmentUpdate({ ...now, blind: hide });
    await go({ view: "grade", assignmentId, studentId });
    document.querySelector<HTMLElement>(".name-toggle")?.focus();
    status(hide ? "Names are hidden where found, for every student in this assignment. The files, and the feedback you return, keep them." : "Names are showing.");
  }
  const nameToggle = h("button", { type: "button", class: "name-toggle", title: a.blind ? "Show students' names again" : "Show a code in place of each name, and cover names on the papers", onclick: () => {
    if (!a.blind) return void setNames(true).catch(fail);
    let show = false;
    void dialog("Show student names?", h("p", {}, "Names will show again for every student in this assignment, on this screen and on their papers."), [
      { label: "Show names", primary: true, run: () => { show = true; } },
      { label: "Keep them hidden", run: () => undefined },
    ]).then(() => (show ? setNames(false) : undefined)).catch(fail);
  } }, a.blind ? "Show names" : "Hide names");
  function openPaper(w: WorkFile, paragraphs: Para[], marks: Mark[], pages: Pages | null = null): Paper {
    if (marks.length) void api.marksSeen(w.id).catch(fail);
    return createPaper({
      workId: w.id,
      paragraphs,
      marks,
      viewer,
      pages,
      names,
      scale: () => readingScale,
      findCode: (code) => library.find((c) => c.code.toLowerCase() === code) ?? byCatalogId(code) ?? forFinding(code),
      onSelect: (sel) => {
        toPaper = sel;
        drawTarget();
      },
      onChange: () => {
        if (currentWork?.id !== w.id || !paper) return;
        drawOverall();
      },
    });
  }
  async function showWork(w: WorkFile | null): Promise<void> {
    currentWork = w;
    player = null;
    paper?.close();
    paper = null;
    toPaper = null;
    saveNameless.hidden = true;
    paperTools.hidden = true;
    pageTools.hidden = true;
    onPaper.hidden = true;
    pageView = null;
    nameTools.hidden = true;
    pagesReady = Promise.resolve();
    findings = null;
    grammarFor = null;
    grammarOut.replaceChildren();
    patternsFor = null;
    patternsOut.replaceChildren();
    apaOut.replaceChildren();
    citeOut.replaceChildren();
    fileName.replaceChildren(icon(fileIcon(w)), w ? fileLabel(w, mine.indexOf(w)) : "No work file");
    for (const b of fileTabs?.querySelectorAll("button") ?? []) b.setAttribute("aria-pressed", String(b.dataset.work === String(w?.id)));
    if (blobUrl) {
      URL.revokeObjectURL(blobUrl);
      blobUrl = null;
    }
    if (!w) {
      viewer.replaceChildren(h("p", { class: "notice" }, "No work file for this student yet. Add one from the assignment page."));
      return;
    }
    try {
      if (names) {
        const hidden = await api.hiddenWords(w.id);
        if (currentWork?.id !== w.id) return;
        names.setHidden(hidden);
        undoHide.hidden = !hidden.length;
      }
      currentView = await api.workView(w.id);
      const v = currentView;
      if (v.kind === "text") {
        // Comments and edits go on the paper itself, into the graded PDF and, for a Word paper, into the annotated Word copy.
        const marks = await api.markList(w.id);
        if (currentWork?.id !== w.id) return;
        paper = openPaper(w, v.paragraphs, marks);
        const holder = h("div", {}, paper.el);
        const note = h("p", { class: "hint", "aria-live": "polite" });
        viewer.replaceChildren(overall, note, holder);
        paperTools.hidden = false;
        drawOverall();
        if (/\.docx$/i.test(w.originalName)) {
          // Word takes a few seconds, so the words can be read meanwhile.
          note.textContent = "Word is getting this paper's own pages ready. Its words are shown until then.";
          pagesReady = showPages(w, v.paragraphs, holder, note);
          void pagesReady.then(getNextReady);
        } else note.remove();
      } else if ((v.kind === "file" || v.kind === "stream") && /^(audio|video)\//.test(v.mime)) {
        const src = v.kind === "file" ? convertFileSrc(v.path) : convertFileSrc(v.token, "osgmedia");
        const label = fileLabel(w, mine.indexOf(w));
        const isVideo = v.mime.startsWith("video/");
        const el = h(isVideo ? "video" : "audio", { controls: true, preload: "metadata", src, "aria-label": `${label}, ${isVideo ? "video" : "audio"}`, class: "media-player" }) as HTMLMediaElement;
        const problem = h("p", { class: "notice", hidden: true }, "This file cannot be played here: its format or codec is not one the built-in player knows. It is kept in the course folder; convert it to MP4 (H.264) or MP3 to grade it here.");
        el.addEventListener("error", () => (problem.hidden = false));
        player = el;
        viewer.replaceChildren(
          el,
          problem,
          h("div", { class: "button-row" },
            h("button", { type: "button", onclick: stampComment, title: "Alt+T" }, "Comment at current time"),
            h("span", { class: "hint" }, "Alt+K play or pause, Alt+J back 5 seconds, Alt+L forward 5 seconds."),
          ),
          h("h3", {}, "Comments by time"),
          stampList,
        );
        drawStamps();
      } else if (v.kind === "file" || v.kind === "data") {
        let src: string;
        if (v.kind === "file") src = convertFileSrc(v.path);
        else {
          const bin = atob(v.data);
          const bytes = new Uint8Array(bin.length);
          for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
          src = blobUrl = URL.createObjectURL(new Blob([bytes], { type: v.mime }));
        }
        const label = fileLabel(w, mine.indexOf(w));
        if (v.mime !== "application/pdf") return viewer.replaceChildren(h("img", { src, alt: `${label}, submitted image` }));
        const holder = h("div", {});
        const note = h("p", { class: "hint", "aria-live": "polite" }, "Opening the paper's pages…");
        viewer.replaceChildren(overall, note, holder);
        drawOverall();
        let paragraphs: Para[] = [];
        let scan = "";
        try {
          paragraphs = await api.workText(w.id);
        } catch (e) {
          // A scan has no words to comment on; its pages are still shown.
          scan = problemText(e);
        }
        if (currentWork?.id !== w.id) return;
        pagesReady = showPages(w, paragraphs, holder, note, scan);
        await pagesReady;
      } else viewer.replaceChildren(h("p", { class: "notice" }, v.kind === "unsupported" ? problemText(v.message) : "This file cannot be shown here."));
    } catch (e) {
      viewer.replaceChildren(h("p", { class: "notice" }, problemText(e)));
    } finally {
      saveGraded.hidden = !readable();
      saveNameless.hidden = !readable();
      if (currentWork?.id === w.id) drawNames();
    }
  }

  /** Shows the paper's own pages, exactly as they were handed in, with the comments and edits on them. Its words alone stay one button away.
   * When the pages cannot be shown, the words are, and the reason is given. `scan` says why a PDF has no words to mark. */
  async function showPages(w: WorkFile, paragraphs: Para[], holder: HTMLElement, note: HTMLElement, scan = ""): Promise<void> {
    const here = () => currentWork?.id === w.id && holder.isConnected;
    let data: ArrayBuffer | null = null;
    let words: boolean | null = null;
    const show = async (asWords: boolean) => {
      if (!asWords) data ??= await api.workPages(w.id);
      // Never swap the paper from under a comment being typed.
      while (here() && paper?.busy()) await new Promise((r) => setTimeout(r, 400));
      const marks = await api.markList(w.id);
      if (!here()) return;
      const pages = asWords ? null : await openPages(data!.slice(0), paragraphs, names);
      if (!here()) return pages?.close();
      paper?.close();
      toPaper = null;
      drawTarget();
      words = asWords;
      paper = openPaper(w, paragraphs, marks, pages);
      holder.replaceChildren(paper.el);
      paperTools.hidden = scan !== "";
      pageTools.hidden = scan !== "";
      wholePages.setAttribute("aria-pressed", String(!asWords));
      wordsOnly.setAttribute("aria-pressed", String(asWords));
      note.className = "hint";
      note.textContent = scan || (asWords ? "The paper's words alone. Fonts, spacing and page layout are not shown here; Pages shows the paper as it was handed in." : "");
      note.hidden = !note.textContent;
      drawOverall();
    };
    try {
      await show(wordsAlone && !scan);
      if (!here()) return;
      pageView = { show: async (asWords) => {
        if (asWords === words) return;
        await show(asWords);
        wordsAlone = asWords;
      } };
    } catch (e) {
      if (!here()) return;
      if (!paper && paragraphs.length) {
        paper = openPaper(w, paragraphs, await api.markList(w.id));
        holder.replaceChildren(paper.el);
        paperTools.hidden = false;
        drawOverall();
      }
      note.hidden = false;
      note.className = "notice";
      note.textContent = `${problemText(e).replace(/^Error: /, "")} The paper's words are shown instead, without its fonts, spacing and page layout. Open the file in its own program to judge its formatting.`;
    }
  }

  /** While this paper is read, Word gets the next students' papers ready, one at a time, so they open at once. */
  let gettingReady = false;
  async function getNextReady(): Promise<void> {
    if (gettingReady || wordsAlone) return;
    gettingReady = true;
    const next = students.slice(index + 1, index + 21).flatMap((s) => files.filter((f) => f.studentId === s.id && /\.docx$/i.test(f.originalName)));
    let failed = 0;
    for (const f of next) {
      // Another student's page does this for itself.
      if (!viewer.isConnected || failed > 1) return;
      await api.workPagesReady(f.id).catch(() => failed++);
    }
  }

  function highlight(f: Finding): void {
    // The passage is selected, so a comment chosen next goes on it.
    if (!paper || f.paragraph === null) return;
    paper.show(f.paragraph, f.start, f.end);
    status(`Selected in paragraph ${f.paragraph + 1}. Choose a comment to put on it, or type to change it.`);
  }

  function findingList(items: Finding[]): HTMLElement {
    const word = { error: "Error", warning: "Check", note: "Note" } as const;
    return h("ol", { class: "findings" }, items.map((f) => {
      const pc = forFinding(f.palette_code);
      const message = names ? names.mask(f.message, paper?.where(f.paragraph) ?? "top") : f.message;
      return h("li", { class: `sev-${f.severity}` },
        h("span", { class: "sev" }, word[f.severity] + ": "),
        // A finding about the whole paper (its page header, a missing abstract) has no passage to show.
        f.paragraph === null ? h("span", {}, message + " ") : h("button", { type: "button", class: "link", "aria-label": `${message} Show in the work`, onclick: () => highlight(f) }, message),
        pc
          ? h("button", { type: "button", class: "small", "aria-label": `Insert the comment ${pc.title} for: ${message}`, onclick: () => insertComment(pc) }, `Insert ${pc.catalogId ?? "comment"}`)
          : h("span", { class: "hint" }, " For your review: no checked comment for students yet."),
      );
    }));
  }

  /** Puts the comment for each finding on the paper, beside its words, in one go. */
  function placeButton(items: Finding[]): HTMLElement | string {
    const ready = items.flatMap((f) => {
      const comment = forFinding(f.palette_code);
      return comment && f.paragraph !== null ? [{ paragraph: f.paragraph, start: f.start ?? 0, end: f.end ?? f.start ?? 0, comment }] : [];
    });
    if (!ready.length || !paper) return "";
    const rest = items.length - ready.length;
    const n = (k: number, one: string) => `${k} ${one}${k === 1 ? "" : "s"}`;
    const b = h("button", { type: "button", class: "small", onclick: async () => {
      if (!paper) return;
      b.disabled = true;
      try {
        const added = await paper.placeAll(ready);
        status(added ? `Put ${n(added, "comment")} on the paper. Read each one, and delete any you do not agree with.` : "Those comments are already on the paper.");
      } catch (e) {
        fail(e);
      } finally {
        b.disabled = false;
      }
    } }, `Put ${n(ready.length, "comment")} on the paper`);
    return h("div", { class: "button-row" }, b, rest ? h("span", { class: "hint" }, `${n(rest, "item")} stay${rest === 1 ? "s" : ""} in this list only: no passage, or no comment for students yet.`) : "");
  }

  /** What the review did not look at, so a short list of findings is not taken for a full check. */
  function scopeNotes(sources: number | null): HTMLElement[] {
    const out: string[] = [];
    if (sources !== null) {
      out.push(sources
        ? `Read as an annotated bibliography with ${sources} source${sources === 1 ? "" : "s"}. If that is not the number in the paper, a source was not recognized and was not checked.`
        : "No sources could be told from the annotations, so the references were not checked.");
    }
    const off = STYLE_PARTS.filter((p) => a.checksOff.includes(p.id)).map((p) => p.label);
    if (off.length) out.push(`Not checked for this assignment: ${off.join(", ")}.`);
    if (isPdf()) out.push("This is a PDF, so fonts, spacing, margins, indents, italics and the page header were not checked.");
    return out.map((t) => h("p", { class: "hint" }, t));
  }

  /** Whether a check's answer still has a place to go: this page is on screen, with the same paper. The answer can come after the
   * instructor has opened another file, another student or another page, and must not write over what is said there. */
  const stillShown = (w: WorkFile) => main.isConnected && currentWork?.id === w.id;

  /** Runs the style's review (APA 7, MLA 9, Chicago 18 or Turabian 10) once for the file shown and fills both the Style check and the Citations panels. */
  async function runApa(again = false): Promise<void> {
    if (findings && !again) return;
    const w = currentWork;
    const why = !w ? "There is no work file to review." : !readable() ? `The ${style.label} review reads Word, PDF, text and Markdown files. This work file is another kind.` : null;
    if (!w || why) {
      apaOut.replaceChildren(h("p", { class: "hint" }, why));
      citeOut.replaceChildren(h("p", { class: "hint" }, why));
      return;
    }
    apaOut.replaceChildren(h("p", { class: "hint" }, "Reviewing…"));
    citeOut.replaceChildren(h("p", { class: "hint" }, "Checking…"));
    try {
      const review = { "MLA Style": api.mlaReview, "Chicago Style": api.chicagoReview, Turabian: api.turabianReview }[style.subject ?? ""] ?? api.apaReview;
      const [got, sources] = await Promise.all([review(w.id), a.annotated ? api.workSources(w.id) : null]);
      if (!stillShown(w)) return;
      findings = got;
      const own = findings.filter((f) => !CITATION_RULES.has(f.rule));
      const cites = findings.filter((f) => CITATION_RULES.has(f.rule));
      apaOut.replaceChildren(
        h("h3", {}, `${own.length} item${own.length === 1 ? "" : "s"} to review`),
        // Said before the list, so it is not missed below a long one.
        cites.length ? h("p", { class: "hint" }, `Citation and reference matching has ${cites.length} more in Citations.`) : "",
        ...scopeNotes(sources),
        placeButton(own),
        own.length ? findingList(own) : h("p", {}, `No ${style.label} style problems were found by the automatic checks. Some things, such as page breaks, are not checked.`),
      );
      citeOut.replaceChildren(
        h("h3", {}, `${cites.length} item${cites.length === 1 ? "" : "s"} to review`),
        placeButton(cites),
        cites.length ? findingList(cites) : h("p", {}, a.checksOff.includes("citations") ? "This assignment does not check citations." : a.annotated ? "Every source named in the annotations was found in the bibliography." : listName(style.id).cited),
      );
      const n = (k: number) => `${k} item${k === 1 ? "" : "s"}`;
      status(`${style.label} review: ${n(own.length)} in Style check and ${n(cites.length)} in Citations. These are suggestions; you decide.`);
    } catch (e) {
      if (!stillShown(w)) return;
      apaOut.replaceChildren();
      citeOut.replaceChildren();
      fail(e);
    }
  }

  // ------------------------------------------------------------------ grammar check (runs on this computer)
  async function runGrammar(again = false): Promise<void> {
    const w = currentWork;
    if (!w || !readable()) {
      grammarOut.replaceChildren(h("p", { class: "hint" }, w ? "The grammar check reads Word, PDF, text and Markdown files. This work file is another kind." : "There is no work file to check."));
      return;
    }
    if (grammarFor === w.id && !again) return;
    grammarFor = w.id;
    grammarOut.replaceChildren(h("p", { class: "hint" }, "Checking…"));
    try {
      const items = await api.grammarCheck(w.id);
      if (!stillShown(w)) return;
      drawGrammar(w.id, items);
      status(`Grammar check: ${items.length} suggestion${items.length === 1 ? "" : "s"}. You decide on each one.`);
    } catch (e) {
      if (!stillShown(w)) return;
      grammarFor = null;
      grammarOut.replaceChildren();
      fail(e);
    }
  }
  // ------------------------------------------------------------------ writing patterns (not an AI detector; runs on this computer)
  async function runPatterns(again = false): Promise<void> {
    const w = currentWork;
    if (!w || !readable()) {
      patternsOut.replaceChildren(h("p", { class: "hint" }, w ? "Writing patterns reads Word, PDF, text and Markdown files. This work file is another kind." : "There is no work file to read."));
      return;
    }
    if (patternsFor === w.id && !again) return;
    patternsFor = w.id;
    patternsOut.replaceChildren(h("p", { class: "hint" }, "Reading…"));
    try {
      const items = await api.patternsCheck(w.id);
      if (!stillShown(w)) return;
      drawGrammar(w.id, items, patternsOut, true);
      status(`Writing patterns: ${items.length} passage${items.length === 1 ? "" : "s"} to weigh. This is not an AI detector; patterns do not show that AI was used.`);
    } catch (e) {
      if (!stillShown(w)) return;
      patternsFor = null;
      patternsOut.replaceChildren();
      fail(e);
    }
  }
  /** Lists suggestions to decide on one by one: grammar suggestions, or with `patterns`, writing patterns. */
  function drawGrammar(workId: number, items: Suggested[], out: HTMLElement = grammarOut, patterns = false): void {
    let left = items.length;
    const heading = h("h3", { tabindex: "-1" });
    const none = h("p", { hidden: true }, patterns
      ? "No patterns left to weigh. Finding none says nothing either way about AI use."
      : "No suggestions left. The check does not find every problem, so your own reading still matters.");
    const count = () => {
      heading.textContent = patterns ? `${left} passage${left === 1 ? "" : "s"} to weigh` : `${left} suggestion${left === 1 ? "" : "s"}`;
      none.hidden = left > 0;
    };
    const short = (t: string) => (Array.from(t).length > 60 ? Array.from(t).slice(0, 60).join("") + "…" : t);
    /** Takes a settled suggestion off the list; focus goes to the next one, or to the heading after the last. */
    const settle = (li: HTMLElement) => {
      const next = li.nextElementSibling ?? li.previousElementSibling;
      li.remove();
      left--;
      count();
      (next?.querySelector<HTMLElement>("button") ?? heading).focus();
    };
    const item = (s: Suggested): HTMLElement => {
      // A check of the course's own names its comment; the others name a built-in Grammar comment.
      const lib = s.commentId !== null ? library.find((c) => c.id === s.commentId) ?? null : s.catalogId ? byCatalogId(s.catalogId) : null;
      const name = lib ? lib.catalogId ?? (lib.code ? "/" + lib.code : "") : "";
      const quote = paper ? paper.words(s) : hideIn(s.quote);
      const about = short(quote.trim() || "a space");
      let busy = false;
      const act = (f: () => Promise<string>) => async () => {
        if (busy) return;
        busy = true;
        try {
          const said = await f();
          settle(li);
          status(said);
        } catch (e) {
          fail(e);
        } finally {
          busy = false;
        }
      };
      const fix = s.fix;
      // An inserted comma is shown with the word it follows.
      const becomes = fix && (fix.start === fix.end ? quote + hideIn(fix.replacement) : hideIn(fix.replacement));
      const li = h("li", {},
        h("button", { type: "button", class: "link", "aria-label": `“${about}” in paragraph ${s.paragraph + 1}. Show in the work`, onclick: () => highlight({ ...s, severity: "note", palette_code: null }) }, `“${about}”`),
        " ", hideIn(s.message),
        becomes?.trim() ? h("span", { class: "change" }, " Suggested: ", h("strong", {}, short(becomes))) : "",
        h("div", { class: "button-row" },
          fix && paper
            ? h("button", { type: "button", class: "small", "aria-label": `Make the edit to “${about}”`, onclick: act(async () => {
                await paper!.place({ paragraph: s.paragraph, start: fix.start, end: fix.end, quote: fix.quote }, { replacement: fix.replacement });
                return `Edited “${about}” on the paper.`;
              }) }, "Make the edit")
            : "",
          lib && paper
            ? h("button", { type: "button", class: "small", title: lib.title, "aria-label": `Comment on “${about}” with ${name || "a comment"}${lib.title ? ", " + lib.title : ""}`, onclick: act(async () => {
                await paper!.place(s, { note: lib.text, commentId: lib.id });
                lib.uses += 1;
                return `Put ${name || lib.title || "the comment"} beside “${about}”.`;
              }) }, name ? `Comment ${name}` : "Comment")
            : lib
              ? h("button", { type: "button", class: "small", title: lib.title, "aria-label": `Insert the comment ${lib.title || name} for “${about}”`, onclick: () => insertComment(lib) }, name ? `Insert ${name}` : "Insert comment")
              : "",
          // A writing pattern's own comment, which says the pattern does not show AI use.
          !lib && s.note && paper
            ? h("button", { type: "button", class: "small", title: s.note, "aria-label": `Comment on “${about}”: ${s.note}`, onclick: act(async () => {
                await paper!.place(s, { note: s.note! });
                return `Put a comment beside “${about}”.`;
              }) }, "Comment")
            : "",
          h("button", { type: "button", class: "small", "aria-label": `Dismiss the suggestion for “${about}”`, onclick: act(async () => {
            await api.grammarDismiss(workId, s, true);
            return `Dismissed the suggestion for “${about}”.`;
          }) }, "Dismiss"),
        ),
      );
      return li;
    };
    count();
    out.replaceChildren(heading, none, h("ol", { class: "findings" }, items.map(item)));
  }

  // ------------------------------------------------------------------ layout
  const studentPick = h("select", { id: "student-pick" }, students.map((s, i) => h("option", { value: String(s.id), selected: i === index }, s.name)));
  studentPick.addEventListener("change", async () => {
    await flushSaves();
    go({ view: "grade", assignmentId, studentId: Number(studentPick.value) });
  });
  const reviewBar = h("div", { class: "review-bar", role: "group", "aria-label": "Student and grading progress" },
    h("button", { type: "button", class: "link", onclick: async () => { await flushSaves(); go({ view: "assignment", id: assignmentId }); } }, `← ${a.name}`),
    h("h1", { tabindex: "-1", class: "grade-title" }, `Grading: ${student.name}`),
    h("div", { class: "student-nav" },
      h("button", { type: "button", onclick: () => moveTo(-1), title: "Alt+Left", disabled: index === 0 }, "Previous"),
      h("label", { for: "student-pick", class: "quiet-label" }, "Student"),
      studentPick,
      h("span", { class: "student-index" }, `${index + 1} of ${students.length}`),
    ),
    nameToggle,
    h("button", { type: "button", class: "grade-score", "aria-live": "polite", "aria-atomic": "true", title: "Open the rubric", onclick: () => setTool("rubric") }, icon("nav-rubrics"), barTotal),
    h("button", { type: "button", class: "primary", onclick: () => moveTo(1), title: "Alt+Right or Ctrl+Enter", disabled: index === students.length - 1 }, "Next student"),
  );

  // The work: its file name, its files, the reading size and the viewer.
  function fileIcon(w: WorkFile | null): string {
    const n = (w?.originalName ?? "").toLowerCase();
    if (!w) return "file-missing";
    if (/\.(docx?|rtf|odt)$/.test(n)) return "file-word";
    if (/\.pdf$/.test(n)) return "file-pdf";
    if (/\.(mp3|wav|m4a|aac|ogg|flac)$/.test(n)) return "file-audio";
    if (/\.(mp4|mov|webm|m4v|avi|mkv)$/.test(n)) return "file-video";
    return "file-text";
  }
  const fileName = h("span", { class: "filename" });
  const paperTools = h("span", { class: "paper-tools", hidden: true },
    h("button", { type: "button", class: "small with-icon", title: "Ctrl+Alt+M", onclick: () => paper?.openComment() }, icon("nav-comments"), "Comment"),
    h("button", { type: "button", class: "small with-icon", title: "Select words and type, or press Delete", onclick: () => paper?.openEdit() }, icon("edit"), "Edit"),
  );
  const wholePages = h("button", { type: "button", class: "small", "aria-pressed": "true", title: "The paper as it was handed in", onclick: () => void pageView?.show(false).catch(fail) }, "Pages");
  const wordsOnly = h("button", { type: "button", class: "small", "aria-pressed": "false", title: "The paper's words, which can be made larger without scrolling sideways", onclick: () => void pageView?.show(true).catch(fail) }, "Words only");
  const pageTools = h("span", { class: "paper-tools", hidden: true, role: "group", "aria-label": "Show the paper as" }, wholePages, wordsOnly);
  const fileTabs = mine.length > 1
    ? h("div", { class: "file-tabs", role: "group", "aria-label": "Work files" }, mine.map((w, i) => h("button", { type: "button", class: "small", "data-work": String(w.id), "aria-pressed": "false", onclick: async () => { await showWork(w); checkShown(); } }, fileLabel(w, i))))
    : null;
  const sizePick = h("select", { id: "reading-size" }, [1, 1.25, 1.5, 1.75, 2].map((v) => h("option", { value: String(v), selected: v === readingScale }, `${Math.round(v * 100)}%`)));
  sizePick.addEventListener("change", () => {
    readingScale = Number(sizePick.value);
    viewer.style.setProperty("--reading-scale", sizePick.value);
    paper?.fit();
  });
  /** Saves the paper shown, graded, as one PDF. */
  const saveGraded = h("button", { type: "button", class: "small", hidden: true, title: "The paper with its comments and edits, the rubric and the note, in one PDF", onclick: async () => {
    const w = currentWork;
    if (!w) return;
    try {
      await flushSaves();
      const name = `${student.name} - ${a.name}${mine.length > 1 ? ` ${mine.indexOf(w) + 1}` : ""} (graded).pdf`.replace(/[\\/:*?"<>|]/g, "_");
      const path = await pickSave("Save this graded paper as a PDF", name, ["pdf"]);
      if (!path) return;
      status("Writing the PDF…");
      await pagesReady;
      if (currentWork !== w) return status("Another paper is open now, so the PDF was not saved.");
      // The PDF is always made from the paper's own pages when there are any, whichever way the paper is being read.
      const alone = wordsAlone;
      if (pageView && !paper?.places()) {
        await pageView.show(false);
        paper?.fit();
      }
      const places = paper?.places() ?? null;
      try {
        await api.exportGraded(w.id, path, places);
      } finally {
        if (alone && currentWork === w) await pageView?.show(true);
      }
      status((places ? `Saved the graded paper: ${path}` : `Saved the graded paper, as words without its own page layout: ${path}`) + (names ? " Names are covered on this screen only: the saved paper still has any name the student put on it." : ""));
    } catch (e) {
      fail(e);
    }
  } }, "Save graded PDF");
  /** Saves the paper shown as a new PDF without names, to show to someone else. */
  const saveNameless = h("button", { type: "button", class: "small", hidden: true, title: "A new PDF of this paper with names blacked out where found, without comments or scores", onclick: () => {
    const w = currentWork;
    if (!w) return;
    saveNameless.disabled = true;
    void saveWithoutNames([w], () => student.name).catch(fail).finally(() => { saveNameless.disabled = false; });
  } }, "Save copy without names…");
  const workArea = h("section", { class: "work-viewer", "aria-label": "Student work" },
    h("div", { class: "reader-toolbar" }, fileName, fileTabs, paperTools, pageTools, onPaper, nameTools, h("span", { class: "reader-end" }, saveGraded, saveNameless, h("label", { for: "reading-size", class: "quiet-label" }, "Reading size"), sizePick)),
    viewer,
  );

  // The evaluation panels: one open at a time, each built once so nothing typed is lost when another opens.
  const rubricBody = h("div", {},
    h("div", { class: "tool-summary" }, h("h3", {}, rubric.name), totalEl),
    ...rowEls.map((x) => x.el),
    readBox,
    h("p", { class: "shortcuts hint" }, "Keys: Alt+Right or Ctrl+Enter next student, Alt+Left previous, Alt+Down and Alt+Up next and previous row, 1 to 9 on a level list picks that level, Ctrl+K comment search, Escape closes the panel. With audio or video: Alt+T comment at current time, Alt+K play or pause, Alt+J and Alt+L back and forward 5 seconds."),
  );
  const commentsBody = h("div", {},
    h("div", { class: "comment-tools" }, h("label", { for: "comment-search", class: "quiet-label" }, "Search comments (Ctrl+K)"), search, source, section),
    targetLine,
    h("p", { class: "hint" }, "Choose a comment to insert it, or type a slash and its code in any comment box."),
    list,
  );
  const apaBody = h("div", {},
    h("p", { class: "hint" }, "Style findings for the work shown. Choose a finding to see its passage. These are suggestions; you decide."),
    h("button", { type: "button", class: "small", onclick: () => runApa(true) }, "Review again"),
    apaOut,
  );
  const grammarBody = h("div", {},
    h("p", { class: "hint" }, "Suggestions for the work shown, found on this computer. Choose a passage to see it. Nothing goes on the paper until you choose an edit or a comment."),
    h("button", { type: "button", class: "small", onclick: () => runGrammar(true) }, "Check again"),
    grammarOut,
  );
  const patternsBody = h("div", {},
    h("p", { class: "notice" }, h("strong", {}, "This is not an AI detector. "),
      "It points out writing patterns commonly associated with AI writing and AI editing. A pattern can suggest possible AI use; it never shows that a student used AI, and students write this way on their own too. Do not use it as evidence of academic dishonesty."),
    h("p", { class: "hint" }, "Each passage comes with writing advice you can put on the paper as a comment. There is no score. Choose a passage to see it. To switch patterns off or add your own, go to the Comment library page."),
    h("button", { type: "button", class: "small", onclick: () => runPatterns(true) }, "Read again"),
    patternsOut,
  );
  const citationsBody = h("div", {},
    h("p", { class: "hint" }, style.id === "chicago18" || style.id === "turabian10"
      ? "Matches the notes and the bibliography in both directions. Choose a finding to see its passage."
      : `Matches in-text citations and ${listName(style.id).entry} in both directions. Choose a finding to see its passage.`),
    citeOut,
  );
  /** A style without an automatic review yet: says so, and lists that style's comments. */
  const styleList = h("ul", { class: "comment-list", "aria-label": `${style.label} comments` });
  const styleBody = h("div", {},
    h("p", { class: "notice" }, `Grade has no automatic ${style.label} check yet. These are the built-in ${style.label} comments; select words on the paper, then choose one to put it there.`),
    makeTargetLine(),
    styleList,
  );
  const drawStyle = () => {
    drawTarget();
    styleList.replaceChildren(...library.filter((c) => c.subject === style.subject)
      .sort((x, y) => (catalogPos.get(x.catalogId ?? "") ?? 0) - (catalogPos.get(y.catalogId ?? "") ?? 0))
      .map((c) => commentItem(c, false)));
  };
  const feedbackBody = h("div", {},
    formatButtons(additional),
    field("Note to the student", additional, "Ctrl+B is bold and Ctrl+I italic. Your overall message to the student. It is printed as the last page of the PDF form and added to the annotated Word copy. Timed comments from audio and video go here too."),
    h("button", {
      type: "button", class: "small",
      onclick: async () => {
        try {
          await flushSaves();
          const para = await api.feedbackParagraph(assignmentId, studentId);
          if (!para) return status("Pick some levels first; the paragraph is built from them.");
          additional.value = additional.value.trim() === "" ? para : `${additional.value.replace(/\s+$/, "")}\n\n${para}`;
          additional.dispatchEvent(new Event("input"));
          additional.focus();
          status("Added a feedback paragraph to the note to the student. Edit it as you like.");
        } catch (e) {
          fail(e);
        }
      },
    }, "Add feedback paragraph (what worked, what was lacking)"),
  );
  const tools: { id: ToolId; label: string; icon: string; body: HTMLElement }[] = [
    { id: "rubric", label: "Rubric", icon: "nav-rubrics", body: rubricBody },
    { id: "comments", label: "Comments", icon: "nav-comments", body: commentsBody },
    // Matching citations to the source list is part of the APA, MLA, Chicago and Turabian reviews, so it is offered with those styles only.
    ...(REVIEWED.has(style.subject ?? "")
      ? [{ id: "apa" as const, label: "Style check", icon: "apa-review", body: apaBody }, { id: "citations" as const, label: "Citations", icon: "file-text", body: citationsBody }]
      : style.subject ? [{ id: "style" as const, label: "Style check", icon: "apa-review", body: styleBody }] : []),
    { id: "grammar", label: "Grammar check", icon: "file-text", body: grammarBody },
    { id: "patterns", label: "Writing patterns", icon: "file-text", body: patternsBody },
    { id: "feedback", label: "Note to student", icon: "edit", body: feedbackBody },
  ];
  if (openTool && !tools.some((t) => t.id === openTool)) openTool = null;

  const toolHeading = h("h2", { id: "tool-heading", tabindex: "-1" });
  const panel = h("aside", { class: "tool-slot", id: "evaluation-panel", "aria-labelledby": "tool-heading" },
    h("div", { class: "tool-header" }, toolHeading, h("button", { type: "button", class: "small with-icon", title: "Escape", onclick: () => closeTool() }, icon("close"), "Close")),
    h("div", { class: "tool-content" }, tools.map((t) => t.body)),
  );
  const railButtons = new Map(tools.map((t) => [t.id, h("button", {
    type: "button", "aria-expanded": "false", "aria-controls": "evaluation-panel",
    onclick: () => setTool(openTool === t.id ? null : t.id),
  }, icon(t.icon), h("span", {}, t.label))]));
  const rail = h("nav", { class: "evaluation-rail", "aria-label": "Evaluation tools" }, h("div", { class: "rail-heading", "aria-hidden": "true" }, "Evaluate"), [...railButtons.values()]);
  const grid = h("div", { class: "work-grid" }, workArea, panel, rail);

  /** The first paragraph in view and how far down it sits, so the work keeps its place when a panel opens or closes. */
  const anchor = () => {
    const top = viewer.getBoundingClientRect().top;
    const el = [...viewer.querySelectorAll<HTMLElement>("[data-para]")].find((x) => x.getBoundingClientRect().bottom > top + 4);
    return el ? { el, offset: el.getBoundingClientRect().top - top } : null;
  };
  /** Runs the check whose panel is open on the file shown, if it has not been run yet. */
  function checkShown(): void {
    // The page can be left while its paper is still opening.
    if (!main.isConnected) return;
    if (openTool === "apa" || openTool === "citations") void runApa();
    if (openTool === "grammar") void runGrammar();
    if (openTool === "patterns") void runPatterns();
  }
  function setTool(id: ToolId | null, focusHeading = true): void {
    const keep = anchor();
    openTool = id;
    grid.dataset.open = String(id !== null);
    panel.hidden = id === null;
    for (const t of tools) {
      t.body.hidden = t.id !== id;
      railButtons.get(t.id)!.setAttribute("aria-expanded", String(t.id === id));
    }
    toolHeading.textContent = (tools.find((t) => t.id === id)?.label ?? "") + (id === "apa" || id === "style" ? `: ${style.label}` : "");
    if (keep) viewer.scrollTop += keep.el.getBoundingClientRect().top - viewer.getBoundingClientRect().top - keep.offset;
    checkShown();
    if (id === "comments") drawComments();
    if (id === "style") drawStyle();
    if (id && focusHeading) {
      toolHeading.focus({ preventScroll: true });
      // With large text the panel sits under the work; bring it into view.
      if (grid.offsetWidth && panel.getBoundingClientRect().top > window.innerHeight) panel.scrollIntoView({ block: "start" });
    }
  }
  function closeTool(): void {
    const was = openTool;
    setTool(null);
    if (was) railButtons.get(was)?.focus();
  }
  /** Opens the panel holding a control and moves focus to it. */
  function reveal(el: HTMLElement): void {
    const t = tools.find((x) => x.body.contains(el));
    if (t && openTool !== t.id) setTool(t.id, false);
    el.focus();
    el.scrollIntoView({ block: "nearest" });
  }

  main.append(reviewBar, grid);
  setTool(openTool, false);
  showTotal();
  drawComments();
  await showWork(currentWork);
  // A check whose panel stayed open from the last student runs now that the paper is shown.
  checkShown();

  // ------------------------------------------------------------------ keyboard
  const focusRow = (delta: number) => {
    const cur = rowEls.findIndex((x) => x.r === activeRow);
    const n = Math.max(0, Math.min(rowEls.length - 1, (cur < 0 ? -1 : cur) + delta));
    rowEls[n]?.select.focus();
    rowEls[n]?.el.scrollIntoView({ block: "nearest" });
  };
  const onKey = (e: KeyboardEvent) => {
    if (!main.isConnected) {
      document.removeEventListener("keydown", onKey);
      return;
    }
    if ((e.altKey && e.key === "ArrowRight") || (e.ctrlKey && e.key === "Enter")) {
      e.preventDefault();
      moveTo(1);
    } else if (e.altKey && e.key === "ArrowLeft") {
      e.preventDefault();
      moveTo(-1);
    } else if (e.altKey && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      // Opening the panel lands on the current row; once it is open the keys move between rows.
      const opening = openTool !== "rubric";
      if (opening) setTool("rubric", false);
      focusRow(opening ? 0 : e.key === "ArrowDown" ? 1 : -1);
    } else if (e.altKey && !e.ctrlKey && /^[tkjl]$/.test(altKey(e)) && player) {
      e.preventDefault();
      const k = altKey(e);
      if (k === "t") stampComment();
      else if (k === "k") void (player.paused ? player.play().catch(() => undefined) : player.pause());
      else player.currentTime = Math.max(0, player.currentTime + (k === "j" ? -5 : 5));
    } else if (e.ctrlKey && (e.key === "k" || e.key === "K")) {
      e.preventDefault();
      if (openTool !== "comments") setTool("comments", false);
      search.focus();
      search.select();
    } else if (e.key === "Escape" && openTool && !e.defaultPrevented && !document.querySelector("dialog[open]")) {
      e.preventDefault();
      closeTool();
    }
  };
  document.addEventListener("keydown", onKey);
  // With the rubric open, start on its first row as before; otherwise on the heading, which names the student.
  if (openTool === "rubric") rowEls[0]?.select.focus();
  else main.querySelector<HTMLElement>("h1.grade-title")?.focus();
  savedState("");
}
