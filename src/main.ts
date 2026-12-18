// SPDX-License-Identifier: Apache-2.0
// The window: a header with the course and its sections, the view, and a status bar with the "Local only" badge.

import "./style.css";
import { api } from "./api.ts";
import { altKey } from "./logic.ts";
import { app, applyPrefs, go, setRenderer, type Route } from "./state.ts";
import { fail, flushSaves, h, icon, status } from "./ui.ts";
import { homeView } from "./views/home.ts";
import { assignmentsView, assignmentView } from "./views/assignments.ts";
import { rosterView } from "./views/roster.ts";
import { rubricsView, rubricView } from "./views/rubrics.ts";
import { commentsView } from "./views/comments.ts";
import { gradeView } from "./views/grade.ts";
import { settingsView } from "./views/settings.ts";

const sections: { route: Route; label: string; key: string }[] = [
  { route: { view: "assignments" }, label: "Assignments", key: "1" },
  { route: { view: "roster" }, label: "Roster", key: "2" },
  { route: { view: "rubrics" }, label: "Rubrics", key: "3" },
  { route: { view: "comments" }, label: "Comment library", key: "4" },
];

function header(): HTMLElement {
  const nav = h("nav", { "aria-label": app.course ? "Course sections" : "Main" });
  if (!app.course) {
    const home = app.route.view === "home";
    nav.append(h("button", { type: "button", class: home ? "tab active" : "tab", "aria-current": home ? "page" : null, onclick: () => go({ view: "home" }) }, "Start page"));
  } else {
    const current = app.route.view;
    for (const s of sections) {
      const active = current === s.route.view || (s.route.view === "assignments" && (current === "assignment" || current === "grade")) || (s.route.view === "rubrics" && current === "rubric");
      nav.append(h("button", { type: "button", class: active ? "tab active" : "tab", "aria-current": active ? "page" : null, title: `Alt+${s.key}`, onclick: () => go(s.route) }, s.label));
    }
  }
  const settingsActive = app.route.view === "settings";
  return h(
    "header",
    { class: "app-header" },
    h("div", { class: "brand" }, h("span", { class: "app-name" }, "OpenStage Grade"), app.course ? h("span", { class: "course-name" }, app.course.name) : null),
    nav,
    h(
      "div",
      { class: "header-actions" },
      app.course ? h("button", { type: "button", onclick: async () => { await flushSaves(); await api.courseClose(); app.course = null; go({ view: "home" }); } }, "Close course") : null,
      h("button", { type: "button", class: settingsActive ? "tab active" : "tab", "aria-current": settingsActive ? "page" : null, onclick: () => go({ view: "settings" }) }, "Settings and privacy"),
    ),
  );
}

async function render(route: Route): Promise<void> {
  const root = document.getElementById("app")!;
  // Each render gets a fresh main element. A slower render that an earlier key press or click started then fills the old,
  // detached element, never the page, and a view's document listeners see their element is gone and remove themselves.
  const old = document.getElementById("main")!;
  old.querySelectorAll("audio, video").forEach((m) => (m as HTMLMediaElement).pause());
  const main = old.cloneNode(false) as HTMLElement;
  old.replaceWith(main);
  root.querySelector("header")?.replaceWith(header());
  main.dataset.view = route.view;
  try {
    switch (route.view) {
      case "home": await homeView(main); break;
      case "assignments": await assignmentsView(main); break;
      case "assignment": await assignmentView(main, route.id); break;
      case "roster": await rosterView(main); break;
      case "rubrics": await rubricsView(main); break;
      case "rubric": await rubricView(main, route.id, route.assignmentId, route.attach ?? false); break;
      case "comments": await commentsView(main); break;
      case "grade": await gradeView(main, route.assignmentId, route.studentId); break;
      case "settings": await settingsView(main); break;
    }
  } catch (e) {
    fail(e);
  }
  // Move focus to the new view's heading so screen readers announce it, unless the view placed focus itself.
  if (main.isConnected && !main.contains(document.activeElement)) main.querySelector<HTMLElement>("h1")?.focus();
}

function statusBar(): HTMLElement {
  return h(
    "footer",
    { class: "status-bar" },
    h("span", { class: "badge-local", title: "Nothing in this app sends student data anywhere. Open Settings and privacy for details." }, icon("local-only"), "Local only"),
    h("span", { id: "status-msg", role: "status", "aria-live": "polite" }),
    h("span", { id: "save-state", "aria-live": "off" }),
  );
}

async function start(): Promise<void> {
  applyPrefs();
  const root = document.getElementById("app")!;
  root.append(h("header"), h("main", { id: "main", tabindex: "-1" }), statusBar());
  setRenderer(render);
  document.addEventListener("keydown", (e) => {
    if (e.altKey && !e.ctrlKey && app.course) {
      const k = altKey(e);
      const s = sections.find((x) => x.key === k);
      if (s) {
        e.preventDefault();
        go(s.route);
      }
    }
  });
  try {
    app.course = await api.courseInfo();
  } catch {
    app.course = null;
  }
  await go(app.course ? { view: "assignments" } : { view: "home" });
  status("Ready.");
}

start();
