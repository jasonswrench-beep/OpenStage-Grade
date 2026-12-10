// SPDX-License-Identifier: Apache-2.0
// What the window is showing, and switching between views.

import type { CourseInfo } from "./api.ts";

export type Route =
  | { view: "home" }
  | { view: "assignments" }
  | { view: "assignment"; id: number }
  | { view: "roster" }
  | { view: "rubrics" }
  /** `assignmentId`: the assignment the rubric was opened from, to return to (and, with `attach`, to give a new rubric to). */
  | { view: "rubric"; id: number | null; assignmentId?: number; attach?: boolean }
  | { view: "comments" }
  | { view: "grade"; assignmentId: number; studentId: number }
  | { view: "settings" };

export const app = {
  course: null as CourseInfo | null,
  route: { view: "home" } as Route,
  /** Where Settings and privacy returns to: the last view shown before it. */
  before: { view: "home" } as Route,
};

type Renderer = (route: Route) => Promise<void>;
let renderer: Renderer | null = null;

export function setRenderer(r: Renderer): void {
  renderer = r;
}

export async function go(route: Route): Promise<void> {
  if (route.view === "settings" && app.route.view !== "settings") app.before = app.route;
  app.route = route;
  if (renderer) await renderer(route);
}

/** Preferences that hold no student data, kept in the window's own local storage. */
/** Leaves Settings and privacy for the view it was opened from, or the start page when that needs a course that is no longer open. */
export function leaveSettings(): Promise<void> {
  const back = app.before;
  return go(back.view === "home" || back.view === "settings" || !app.course ? (app.course ? { view: "assignments" } : { view: "home" }) : back);
}

export const prefs = {
  get theme(): string {
    return localStorage.getItem("theme") ?? "system";
  },
  set theme(v: string) {
    localStorage.setItem("theme", v);
    applyPrefs();
  },
  get textSize(): number {
    return Number(localStorage.getItem("textSize") ?? "100");
  },
  set textSize(v: number) {
    localStorage.setItem("textSize", String(v));
    applyPrefs();
  },
  get authorName(): string {
    return localStorage.getItem("authorName") ?? "";
  },
  set authorName(v: string) {
    localStorage.setItem("authorName", v);
  },
  /** Local AI suggestions on the grading screen. Off until the instructor turns them on. */
  get aiAssist(): boolean {
    return localStorage.getItem("aiAssist") === "on";
  },
  set aiAssist(v: boolean) {
    localStorage.setItem("aiAssist", v ? "on" : "off");
  },
  get recent(): string[] {
    try {
      return JSON.parse(localStorage.getItem("recent") ?? "[]");
    } catch {
      return [];
    }
  },
  addRecent(dir: string): void {
    const r = [dir, ...this.recent.filter((d) => d !== dir)].slice(0, 8);
    localStorage.setItem("recent", JSON.stringify(r));
  },
  removeRecent(dir: string): void {
    localStorage.setItem("recent", JSON.stringify(this.recent.filter((d) => d !== dir)));
  },
};

export function applyPrefs(): void {
  const root = document.documentElement;
  root.dataset.theme = prefs.theme;
  root.style.fontSize = `${prefs.textSize}%`;
  // At 150 percent and above, wide side-by-side layouts stack so nothing needs sideways scrolling.
  root.classList.toggle("large-text", prefs.textSize >= 150);
}
