// SPDX-License-Identifier: Apache-2.0
// The style check's comments on a whole class's papers in one go. Every paper is checked first and the comments are listed by kind, so
// the instructor can leave out any kind that does not suit the class before anything goes on a paper. What was put on can be taken back.

import { api, STYLES, type Assignment, type Mark, type OverviewRow, type Student, type WorkFile } from "../api.ts";
import { richNodes } from "../richbox.ts";
import { gradingStatus } from "../logic.ts";
import { NameFinder } from "../names.ts";
import { go } from "../state.ts";
import { confirmAction, dialog, errorText, fail, h, status } from "../ui.ts";

/** The styles with an automatic check. */
const CHECKED = ["apa7", "apa7pro", "mla9", "chicago18", "chicago18ad", "turabian10", "turabian10ad"];
const many = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** What was put on last, for each assignment, while the app is open. */
const lastPut = new Map<string, Mark[]>();
const keyOf = (dir: string, a: Assignment) => `${dir}|${a.id}`;

export function classStyleSection(a: Assignment, rows: OverviewRow[], files: WorkFile[]): HTMLElement | null {
  if (!CHECKED.includes(a.style) || !files.length) return null;
  const style = STYLES.find((s) => s.id === a.style)?.label ?? "Style";
  const scored = new Set(rows.filter((r) => gradingStatus(r.scoredRows, r.total?.complete ?? false) === "graded").map((r) => r.studentId));
  const done = files.filter((f) => scored.has(f.studentId)).length;
  const skip = h("input", { type: "checkbox", checked: true });
  const put = h("button", { type: "button", onclick: async () => {
    put.disabled = true;
    try {
      await putOnAll(a, rows, done && skip.checked ? files.filter((f) => !scored.has(f.studentId)) : files);
    } catch (e) {
      fail(e);
    } finally {
      put.disabled = false;
    }
  } }, "Check every paper\u2026");
  const back = h("button", { type: "button", hidden: true }, "");
  void api.courseInfo().then((c) => {
    const key = keyOf(c?.dir ?? "", a);
    const marks = lastPut.get(key);
    if (!marks?.length) return;
    back.textContent = `Take back the ${many(marks.length, "comment")} put on last`;
    back.hidden = false;
    back.onclick = async () => {
      try {
        if (!(await confirmAction(`Take the ${many(marks.length, "style comment")} put on last off the papers? Any you changed since will stay, and so will comments you made yourself.`, "Take back"))) return;
        const n = await api.marksTakeBack(marks);
        lastPut.delete(key);
        await go({ view: "assignment", id: a.id });
        status(`Took back ${many(n, "comment")}.${n < marks.length ? ` ${marks.length - n} had been changed or deleted since, and ${marks.length - n === 1 ? "was" : "were"} left alone.` : ""}`);
      } catch (e) {
        fail(e);
      }
    };
  }).catch(fail);
  return h("section", { "aria-labelledby": "class-style-h" },
    h("h2", { id: "class-style-h" }, "Style comments for the whole class"),
    h("p", {}, `Runs the ${style} style check on every paper, then lists the comments it would add so you can choose which to use. Nothing goes on a paper until you say so.`),
    done ? h("label", { class: "check" }, skip, ` Leave out papers already fully scored (${done})`) : null,
    h("div", { class: "button-row" }, put, back),
  );
}

async function putOnAll(a: Assignment, rows: OverviewRow[], files: WorkFile[]): Promise<void> {
  if (!files.length) return status("Every paper is fully scored already. Untick the box to check them anyway.");
  const order = new Map(rows.map((r, i) => [r.studentId, i]));
  const works = [...files].sort((x, y) => (order.get(x.studentId) ?? 0) - (order.get(y.studentId) ?? 0));
  const dir = (await api.courseInfo())?.dir ?? "";
  const sameCourse = async () => {
    if ((await api.courseInfo())?.dir !== dir) throw new Error("The course was closed, so this stopped.");
  };
  const students: Student[] = a.blind ? await api.studentList() : [];
  const who = (w: WorkFile) => {
    const mine = works.filter((x) => x.studentId === w.studentId);
    return (rows.find((r) => r.studentId === w.studentId)?.name ?? "A student") + (mine.length > 1 ? `, file ${mine.indexOf(w) + 1}` : "");
  };
  /** An error can name the student's file. */
  const problem = (w: WorkFile, e: unknown) => {
    const s = students.find((x) => x.id === w.studentId);
    return `${who(w)}: ${s ? new NameFinder(s, students).mask(errorText(e), "top") : errorText(e)}`;
  };

  const ready = new Map<number, Mark[]>();
  const out: string[] = [];
  let already = 0;
  let rest = 0;
  for (const [i, w] of works.entries()) {
    status(`Checking paper ${i + 1} of ${works.length}\u2026`);
    await sameCourse();
    try {
      const r = await api.styleComments(w.id);
      ready.set(w.id, r.marks);
      already += r.already;
      rest += r.rest;
    } catch (e) {
      out.push(problem(w, e));
    }
  }
  const leftOut = out.length ? h("details", {}, h("summary", {}, `${many(out.length, "paper")} could not be checked`), h("ul", {}, out.map((t) => h("li", {}, t)))) : null;

  // By comment: how many papers and places it would go on.
  const library = new Map((await api.commentList()).map((c) => [c.id, c]));
  const kinds = new Map<number, { papers: Set<number>; places: number }>();
  for (const [id, marks] of ready) for (const m of marks) {
    const k = kinds.get(m.commentId!) ?? { papers: new Set(), places: 0 };
    k.papers.add(id);
    k.places++;
    kinds.set(m.commentId!, k);
  }
  const total = [...kinds.values()].reduce((n, k) => n + k.places, 0);
  status(`Checked ${many(ready.size, "paper")}: ${many(total, "comment")} could be added.`);
  const notes = [
    already ? `${many(already, "comment")} ${already === 1 ? "is" : "are"} on the papers already and will not be added twice.` : "",
    rest ? `${many(rest, "other finding")} ${rest === 1 ? "has" : "have"} no passage, or no comment for students yet. See Style check on each paper.` : "",
  ].filter(Boolean).map((t) => h("p", { class: "hint" }, t));
  if (!total) {
    await dialog("No style comments to add", h("div", {}, h("p", {}, ready.size ? "The check found nothing new to comment on." : "No paper could be checked."), ...notes, leftOut), [{ label: "OK", primary: true, run: () => undefined }]);
    return;
  }

  const picks = [...kinds].sort((x, y) => y[1].papers.size - x[1].papers.size || y[1].places - x[1].places).map(([id, k]) => {
    const c = library.get(id);
    const title = c?.title || c?.catalogId || "Comment";
    return { id, k, title, text: c?.text ?? "", name: c?.catalogId ?? "", box: h("input", { type: "checkbox", checked: true, "aria-label": `Use: ${title}` }) };
  });
  const sum = h("p", { "aria-live": "polite" });
  const chosen = () => new Set(picks.filter((p) => p.box.checked).map((p) => p.id));
  const count = () => {
    const ids = chosen();
    const per = [...ready.values()].map((marks) => marks.filter((m) => ids.has(m.commentId!)).length).filter(Boolean);
    sum.textContent = per.length ? `Chosen: ${many(per.reduce((x, y) => x + y, 0), "comment")} on ${many(per.length, "paper")}, at most ${Math.max(...per)} on one paper.` : "Nothing chosen.";
  };
  for (const p of picks) p.box.addEventListener("change", count);
  const setAll = (on: boolean) => {
    for (const p of picks) p.box.checked = on;
    count();
  };
  count();
  let yes = false;
  await dialog("Choose the style comments to add", h("div", {},
    h("p", {}, "Untick any that do not suit this class. The check makes mistakes, more often on PDFs, so one that turns up on nearly every paper is worth a look first."),
    h("div", { class: "button-row" }, h("button", { type: "button", class: "small", onclick: () => setAll(true) }, "Tick all"), h("button", { type: "button", class: "small", onclick: () => setAll(false) }, "Untick all")),
    h("div", { class: "table-wrap class-style" }, h("table", { class: "data" },
      h("caption", {}, `${many(picks.length, "comment")} for ${many(ready.size, "paper")}`),
      h("thead", {}, h("tr", {}, ["Use", "Comment", "Papers", "Places"].map((c) => h("th", { scope: "col" }, c)))),
      h("tbody", {}, picks.map((p) => h("tr", {}, h("td", {}, p.box),
        h("th", { scope: "row" }, h("details", {}, h("summary", {}, p.title, p.name ? h("span", { class: "hint" }, ` ${p.name}`) : ""), h("p", { class: "comment-words" }, richNodes(p.text)))),
        h("td", { class: "num" }, String(p.k.papers.size)), h("td", { class: "num" }, String(p.k.places))))))),
    sum, ...notes, leftOut), [
    { label: "Put them on the papers", primary: true, run: () => {
      if (!chosen().size) throw new Error("Tick at least one comment first.");
      yes = true;
    } },
    { label: "Cancel", run: () => undefined },
  ]);
  if (!yes) return status("No comments were added.");

  const ids = chosen();
  const saved: Mark[] = [];
  const failed: string[] = [];
  let papers = 0;
  try {
    for (const w of works) {
      const marks = (ready.get(w.id) ?? []).filter((m) => ids.has(m.commentId!));
      if (!marks.length) continue;
      status(`Adding comments: ${many(saved.length, "comment")} so far\u2026`);
      await sameCourse();
      try {
        const got = await api.marksPut(w.id, marks);
        saved.push(...got);
        if (got.length) papers++;
      } catch (e) {
        failed.push(problem(w, e));
      }
    }
  } finally {
    if (saved.length) lastPut.set(keyOf(dir, a), saved);
  }
  await go({ view: "assignment", id: a.id });
  status(`Put ${many(saved.length, "style comment")} on ${many(papers, "paper")}. Read them as you grade, and delete any you do not agree with.`);
  if (failed.length) await dialog("Some papers got no comments", h("ul", {}, failed.map((t) => h("li", {}, t))), [{ label: "OK", primary: true, run: () => undefined }]);
}
