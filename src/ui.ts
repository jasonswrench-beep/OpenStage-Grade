// SPDX-License-Identifier: Apache-2.0
// Small DOM helpers: element building, the status line, dialogs that trap and return focus, and file pickers.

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
  "Add work files and match to students…": "work-add",
  "Add file…": "work-add",
  "Import answer-sheet scores from OpenAssess…": "import",
  "Save grade file…": "export",
  "Write PDF forms…": "export",
  "Write annotated copies…": "export",
  "Save class summary…": "export",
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
  "Suggest levels with AI": "ai-suggest",
  "Draft feedback with AI": "ai-draft",
  "Stop": "ai-stop",
  "Use this level": "rubric-level",
  "Save to library": "comment-save",
  "Add to Additional comments": "comment-insert",
  "Add student…": "add",
  "Import roster from CSV…": "import",
  "Purge student data…": "delete",
  "New rubric": "add",
  "Add criterion": "add",
  "Import from a grading workbook…": "import",
  "Lock this course": "lock",
  "Remove the lock": "unlock",
  "Add model file…": "ai-model",
  "Replace the model file…": "ai-model",
  "Remove the model file": "delete",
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

/** A label and a control, joined by id. */
export function field(label: string, control: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement, hint?: string): HTMLElement {
  if (!control.id) control.id = id();
  const wrap = h("div", { class: "field" }, h("label", { for: control.id }, label), control);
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
          try {
            const keep = await a.run();
            if (keep !== true) close();
          } catch (e) {
            fail(e);
          }
        },
      }, a.label),
    );
    d.append(h("h2", { id: "dlg-title" }, title), h("div", { class: "dlg-body" }, body), h("div", { class: "dlg-actions" }, ...buttons));
    d.addEventListener("cancel", (ev) => {
      ev.preventDefault();
      close();
    });
    document.body.append(d);
    d.showModal();
    const first = d.querySelector<HTMLElement>("input, select, textarea, button");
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

/** Runs saves for one key in order, so a fast typist's last keystroke is always the one that lands. */
const queues = new Map<string, Promise<unknown>>();
export function queued(key: string, task: () => Promise<unknown>): Promise<unknown> {
  const prev = queues.get(key) ?? Promise.resolve();
  const next = prev.then(task, task);
  queues.set(key, next.catch(() => undefined));
  return next;
}

/** Everything queued so far has been written. */
export async function flushSaves(): Promise<void> {
  await Promise.all([...queues.values()]);
}

export function clear(el: Element): void {
  while (el.firstChild) el.firstChild.remove();
}
