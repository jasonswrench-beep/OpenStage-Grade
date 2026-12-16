// SPDX-License-Identifier: Apache-2.0
// Small DOM helpers: element building, the status line, dialogs that trap and return focus, and file pickers.

export { queued, flushSaves } from "./logic.ts";
import { open, save, ask } from "@tauri-apps/plugin-dialog";

type Attrs = Record<string, string | number | boolean | null | undefined | EventListener>;
type Child = Node | string | null | undefined | false;

/** Builds an element. Attributes starting with "on" become event listeners; true/false toggle boolean attributes. */
// Interface icons from the design package (design/ui-icons, Apache 2.0). They are put inline so they take the text colour, and are
// always hidden from screen readers: every button keeps its words.
const ICONS = import.meta.glob("../design/ui-icons/*.svg", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

/** An interface icon by its file name (without .svg), decorative only. */
export function icon(name: string): HTMLElement {
  const svg = ICONS[`../design/ui-icons/${name}.svg`];
  const el = document.createElement("span");
  el.className = "icon";
  el.setAttribute("aria-hidden", "true");
  if (svg) el.innerHTML = svg.replace(/ width="24" height="24"/, "");
  return el;
}

const PICTURES = import.meta.glob("../design/illustrations/*.svg", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

/** A screen with nothing on it yet: a small decorative picture above the words. */
export function empty(picture: string, ...text: (string | Node)[]): HTMLElement {
  const art = document.createElement("span");
  art.className = "empty-art";
  art.setAttribute("aria-hidden", "true");
  art.innerHTML = PICTURES[`../design/illustrations/${picture}.svg`] ?? "";
  return h("div", { class: "empty" }, art, h("p", {}, ...text));
}

/** Buttons whose whole label is one of these get the matching icon in front of the words. */
const BUTTON_ICONS: Record<string, string> = {
  "New course…": "course-new",
  "Open course…": "course-open",
  "Close course": "course-close",
  "Settings and privacy": "nav-settings",
  "Assignments": "nav-assignments",
  "Roster": "nav-roster",
  "Rubrics": "nav-rubrics",
  "Comment library": "nav-comments",
  "Add assignment": "add",
  "Add papers (files or a .zip)…": "work-add",
  "Add papers, one student per paper…": "work-add",
  "Add a folder of papers…": "work-add",
  "Add file…": "work-add",
  "Quick grade…": "work-add",
  "Import answer-sheet scores from OpenAssess…": "import",
  "Save grade file…": "export",
  "Write PDF forms…": "export",
  "Write annotated copies…": "export",
  "Save class summary…": "export",
  "Save copies without names…": "export",
  "Save graded PDFs…": "export",
  "Back up this course…": "export",
  "Delete assignment…": "delete",
  "New comment…": "add",
  "Import comments…": "import",
  "Export comments…": "export",
  "Edit": "edit",
  "Delete": "delete",
  "Previous": "student-prev",
  "Next student": "student-next",
  "APA 7 review": "apa-review",
  "Comment at current time": "media-timestamp",
  "Save to library": "comment-save",
  "Save for this assignment": "comment-save",
  "Copy assignments from another course…": "import",
  "Add to the note to the student": "comment-insert",
  "Add student…": "add",
  "Import roster from CSV…": "import",
  "Purge student data…": "delete",
  "New rubric": "add",
  "Add criterion": "add",
  "Import from a grading workbook…": "import",
  "Import a rubric from a file…": "import",
  "Save as Excel…": "export",
  "Lock this course": "lock",
  "Remove the lock": "unlock",
};

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Attrs = {}, ...children: (Child | Child[])[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2), v as EventListener);
    else if (k === "class") el.className = String(v);
    else if (k === "value" && "value" in el) (el as HTMLInputElement).value = String(v);
    else if (v === true) el.setAttribute(k, "");
    else el.setAttribute(k, String(v));
  }
  for (const c of children.flat()) {
    if (c === null || c === undefined || c === false) continue;
    el.append(typeof c === "string" ? document.createTextNode(c) : c);
  }
  if (tag === "button" && children.length === 1 && typeof children[0] === "string" && BUTTON_ICONS[children[0]]) {
    el.prepend(icon(BUTTON_ICONS[children[0]]));
    el.classList.add("with-icon");
  }
  return el;
}

let uid = 0;
export function id(prefix = "f"): string {
  uid += 1;
  return `${prefix}${uid}`;
}

/** Joins a label to a comment box, which is not one of the controls a label joins by itself. */
export function labelled(name: HTMLLabelElement, control: HTMLElement): void {
  if (!control.isContentEditable && control.getAttribute("contenteditable") !== "true") return;
  if (!name.id) name.id = id("label");
  control.setAttribute("aria-labelledby", name.id);
  name.addEventListener("click", () => control.focus());
}

/** A label and a control, joined by id. */
export function field(label: string, control: HTMLElement, hint?: string): HTMLElement {
  if (!control.id) control.id = id();
  const name = h("label", { for: control.id }, label);
  labelled(name, control);
  const wrap = h("div", { class: "field" }, name, control);
  if (hint) {
    const hid = id("hint");
    control.setAttribute("aria-describedby", hid);
    wrap.append(h("p", { class: "hint", id: hid }, hint));
  }
  return wrap;
}

/** Says something in the status bar and to screen readers. */
export function status(message: string, kind: "info" | "error" = "info"): void {
  const el = document.getElementById("status-msg");
  if (!el) return;
  el.replaceChildren(...(kind === "error" ? [icon("status-problem"), `Problem: ${message}`] : [message]));
  el.dataset.kind = kind;
}

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

export function fail(e: unknown): void {
  status(errorText(e), "error");
}

/** A modal dialog. Focus moves into it, stays in it, and returns to where it was when it closes (Escape closes it). */
export function dialog(title: string, body: Node, actions: { label: string; primary?: boolean; run: () => boolean | void | Promise<boolean | void> }[]): Promise<void> {
  return new Promise((resolve) => {
    const back = document.activeElement as HTMLElement | null;
    const d = h("dialog", { "aria-labelledby": "dlg-title", class: "dlg" });
    // A problem with the dialog's input is shown inside the dialog, where the eye is, as well as in the status bar.
    const problem = h("p", { class: "dlg-error", role: "alert", hidden: true });
    const close = () => {
      d.close();
      d.remove();
      back?.focus();
      resolve();
    };
    const buttons = actions.map((a) =>
      h("button", {
        type: "button",
        class: a.primary ? "primary" : "",
        onclick: async () => {
          problem.hidden = true;
          try {
            const keep = await a.run();
            if (keep !== true) close();
          } catch (e) {
            problem.textContent = `Not saved: ${errorText(e)}`;
            problem.hidden = false;
            fail(e);
          }
        },
      }, a.label),
    );
    d.append(h("h2", { id: "dlg-title" }, title), h("div", { class: "dlg-body" }, body), problem, h("div", { class: "dlg-actions" }, ...buttons));
    d.addEventListener("cancel", (ev) => {
      ev.preventDefault();
      close();
    });
    document.body.append(d);
    d.showModal();
    const first = d.querySelector<HTMLElement>("input, select, textarea, button, [contenteditable]");
    first?.focus();
  });
}

export async function confirmAction(message: string, okLabel = "Delete"): Promise<boolean> {
  return ask(message, { title: "OpenStage Grade", kind: "warning", okLabel, cancelLabel: "Cancel" });
}

export async function pickFolder(title: string): Promise<string | null> {
  const r = await open({ directory: true, multiple: false, title });
  return typeof r === "string" ? r : null;
}

export async function pickFiles(title: string, extensions: string[], multiple = true): Promise<string[]> {
  const r = await open({ multiple, title, filters: [{ name: "Files", extensions }] });
  if (!r) return [];
  return Array.isArray(r) ? r : [r];
}

export async function pickSave(title: string, defaultPath: string, extensions: string[]): Promise<string | null> {
  const r = await save({ title, defaultPath, filters: [{ name: extensions[0].toUpperCase(), extensions }] });
  return r ?? null;
}


export function clear(el: Element): void {
  while (el.firstChild) el.firstChild.remove();
}
