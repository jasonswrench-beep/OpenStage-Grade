// SPDX-License-Identifier: Apache-2.0
// Comments kept with an assignment: their section on the assignment page, and copying an assignment (settings, rubric and comments) or
// only its comments from another course. The other course is only read, and nothing about its students is read from it.

import { api, type Assignment, type Comment, type CommentsCopied, type OtherAssignments, type Rubric, type RubricSummary } from "../api.ts";
import { plainText } from "../rich.ts";
import { richNodes } from "../richbox.ts";
import { go } from "../state.ts";
import { confirmAction, dialog, fail, field, h, pickFiles, pickFolder, status } from "../ui.ts";
import { editComment } from "./comments.ts";
import { rowOf } from "../logic.ts";

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const nameOf = (c: Comment) => (c.code ? "/" + c.code : c.title || plainText(c.text).trim().slice(0, 40));

/** The assignment page's "Comments for this assignment". It redraws itself, so it stays open and keeps its place while you work in it. */
export function commentsSection(a: Assignment, rubrics: RubricSummary[], first: Comment[]): HTMLElement {
  let comments = first;
  let rubric: Rubric | null = null;
  const summary = h("summary", {});
  const body = h("div", {});
  const el = h("details", { class: "panel", id: "assignment-comments" }, summary, body);

  const rowName = (c: Comment): string => (rubric && rowOf(rubric, c)) || "Any row";
  /** Reads the list again, then puts focus on the named button (or on New comment, if that one is gone). */
  const refresh = async (focus: string) => {
    try {
      comments = await api.assignmentComments(a.id);
      draw();
      (body.querySelector<HTMLElement>(`[data-focus="${focus}"]:not([disabled])`) ?? body.querySelector<HTMLElement>("[data-focus=new]"))?.focus();
    } catch (e) {
      fail(e);
    }
  };
  const blank = (): Comment => ({ id: null, code: "", title: "", text: "", criterionId: null, levelId: null, tags: "", uses: 0, assignmentId: a.id, subrowId: null });

  const move = async (c: Comment, up: boolean) => {
    try {
      await api.commentMove(c.id!, up);
      status(`Moved ${nameOf(c)} ${up ? "up" : "down"}.`);
      const at = comments.findIndex((x) => x.id === c.id) + (up ? -1 : 1);
      // At the end of the list the button just used is switched off, so focus goes to its partner.
      const edge = up ? at <= 0 : at >= comments.length - 1;
      await refresh(`${up === edge ? "down" : "up"}-${c.id}`);
    } catch (e) {
      fail(e);
    }
  };

  const row = (c: Comment, i: number) =>
    h("tr", {},
      h("td", {}, c.code ? h("code", {}, "/" + c.code) : ""),
      h("td", {}, c.title ? h("strong", {}, c.title) : null, h("div", { class: "comment-text" }, richNodes(c.text))),
      h("td", {}, rowName(c)),
      h("td", { class: "num" }, String(c.uses)),
      h("td", { class: "actions" },
        h("button", { type: "button", class: "small", "data-focus": `up-${c.id}`, disabled: i === 0, "aria-label": `Move ${nameOf(c)} up`, onclick: () => move(c, true) }, "Up"),
        h("button", { type: "button", class: "small", "data-focus": `down-${c.id}`, disabled: i === comments.length - 1, "aria-label": `Move ${nameOf(c)} down`, onclick: () => move(c, false) }, "Down"),
        h("button", { type: "button", class: "small", "data-focus": `edit-${c.id}`, "aria-label": `Edit ${nameOf(c)}`, onclick: () => editComment(c, () => void refresh(`edit-${c.id}`)).catch(fail) }, "Edit"),
        h("button", {
          type: "button", class: "small", "aria-label": `Copy ${nameOf(c)} to My library`,
          // Opened to look over first: the library may already use the shortcut.
          onclick: () => editComment({ ...c, id: null, assignmentId: null, criterionId: null, subrowId: null, levelId: null, uses: 0 }, () => undefined).catch(fail),
        }, "Copy to My library…"),
        h("button", {
          type: "button", class: "small danger", "aria-label": `Delete ${nameOf(c)}`,
          onclick: async () => {
            if (!(await confirmAction("Delete this comment from the assignment? Feedback already written keeps its text."))) return;
            try {
              await api.commentDelete(c.id!);
              status("Comment deleted.");
              await refresh("new");
            } catch (e) {
              fail(e);
            }
          },
        }, "Delete"),
      ),
    );

  function draw(): void {
    summary.textContent = `Comments for this assignment (${comments.length})`;
    body.replaceChildren(
      h("p", {}, "Your own comments for this assignment. They come first when you grade it, and they come along when you copy the assignment to another course."),
      h("div", { class: "button-row" },
        h("button", { type: "button", class: "primary", "data-focus": "new", onclick: () => editComment(blank(), () => void refresh("new")).catch(fail) }, "New comment…"),
        h("button", {
          type: "button", "data-focus": "import",
          onclick: async () => {
            const [p] = await pickFiles("Comments file: CSV, Excel or Word (a Text column, and optionally Code, Title, Criterion, Part, Level)", ["csv", "xlsx", "docx"], false);
            if (!p) return;
            try {
              const n = await api.commentImport(p, a.id);
              status(`Imported ${plural(n.comments, "comment")} for ${a.name}. Any already here were skipped.`);
              await refresh("import");
            } catch (e) {
              fail(e);
            }
          },
        }, "Import comments…"),
        h("button", { type: "button", "data-focus": "copy", onclick: () => copyComments(a, null, () => void refresh("copy")).catch(fail) }, "Copy from another assignment…"),
        h("button", {
          type: "button", "data-focus": "copy-course",
          onclick: async () => {
            const dir = await pickFolder("The other course's folder (the one that holds course.osgrade)");
            if (dir) await copyComments(a, dir, () => void refresh("copy-course")).catch(fail);
          },
        }, "Copy from another course…"),
      ),
      comments.length
        ? h("div", { class: "table-wrap" },
            h("table", { class: "data" },
              h("thead", {}, h("tr", {}, ["Code", "Comment", "Goes with", "Uses", ""].map((x) => h("th", { scope: "col" }, x)))),
              h("tbody", {}, comments.map(row)),
            ))
        : h("p", { class: "hint" }, "None yet. Add them here, or choose Save for this assignment under a comment box while you grade."),
    );
  }
  draw();
  if (rubrics.some((r) => r.id === a.rubricId)) {
    api.rubricGet(a.rubricId!).then((r) => {
      rubric = r;
      draw();
    }, fail);
  }
  return el;
}

/** What a copy of comments did, in words. */
function copiedText(n: CommentsCopied): string {
  const parts = [`Copied ${plural(n.copied, "comment")}.`];
  if (n.skipped) parts.push(`Skipped ${n.skipped} already here.`);
  if (n.untied) parts.push(`${n.untied} went with a rubric row this assignment does not have, so ${n.untied === 1 ? "it goes" : "they go"} with any row.`);
  if (n.noCode) parts.push(`${n.noCode} came without ${n.noCode === 1 ? "its" : "their"} shortcut, which is already used here.`);
  return parts.join(" ");
}

/** Copies the comments of another assignment, in this course (`dir` null) or another, to assignment `a`. */
async function copyComments(a: Assignment, dir: string | null, after: () => void): Promise<void> {
  const other = await api.assignmentOtherCourse(dir);
  const from = other.assignments.filter((x) => x.comments > 0 && (dir !== null || x.id !== a.id));
  if (!from.length) return status(dir ? `No assignment in ${other.course || "that course"} has comments of its own.` : "No other assignment in this course has comments of its own.", "error");
  const pick = h("select", {}, from.map((x) => h("option", { value: String(x.id) }, `${x.name} (${plural(x.comments, "comment")})`)));
  await dialog("Copy comments from another assignment", h("div", {},
    field(`Assignment in ${other.course || other.dir}`, pick),
    h("p", { class: "hint" }, "Each comment goes with the same rubric row here when the rubrics match. Comments already here are skipped. Nothing about students is copied."),
  ), [
    {
      label: "Copy the comments",
      primary: true,
      run: async () => {
        status(copiedText(await api.assignmentCommentsCopy(dir, Number(pick.value), a.id)));
        after();
      },
    },
    { label: "Cancel", run: () => undefined },
  ]);
}

/** Copies whole assignments (settings, rubric, comments) from another course into this one. */
export async function copyAssignments(): Promise<void> {
  const dir = await pickFolder("The other course's folder (the one that holds course.osgrade)");
  if (!dir) return;
  await chooseAssignments(await api.assignmentOtherCourse(dir));
}

/** Asks which of another course's assignments to copy, and copies them. */
export async function chooseAssignments(other: OtherAssignments): Promise<void> {
  if (!other.assignments.length) return status(`${other.course || "That course"} has no assignments to copy.`, "error");
  const boxes = other.assignments.map((x) => ({ x, box: h("input", { type: "checkbox", checked: other.assignments.length === 1 }) }));
  await dialog("Copy assignments from another course", h("div", {},
    h("p", {}, `Assignments in ${other.course || other.dir}. Each copy brings the assignment's settings, its rubric and its own comments. Students, papers, scores and feedback are never copied.`),
    h("fieldset", {},
      h("legend", {}, "Assignments to copy"),
      boxes.map(({ x, box }) => h("label", { class: "check" }, box, ` ${x.name} (${x.rubric ?? "no rubric"}, ${plural(x.comments, "comment")})`)),
    ),
  ), [
    {
      label: "Copy the chosen assignments",
      primary: true,
      run: async () => {
        const ids = boxes.filter((b) => b.box.checked).map((b) => b.x.id);
        if (!ids.length) throw new Error("Tick at least one assignment to copy.");
        const made = await api.assignmentCopyFrom(other.dir, ids);
        status(`Copied ${plural(made.length, "assignment")}. Changes you make here leave the other course as it is.`);
        go(made.length === 1 ? { view: "assignment", id: made[0].id } : { view: "assignments" });
      },
    },
    { label: "Cancel", run: () => undefined },
  ]);
}
