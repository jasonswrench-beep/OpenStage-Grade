// SPDX-License-Identifier: Apache-2.0
// Settings and privacy: appearance, the author name for later Word exports, and a plain list of what the app does and does not do.

import { api } from "../api.ts";
import { app, prefs } from "../state.ts";
import { field, h, status } from "../ui.ts";

export async function settingsView(main: HTMLElement): Promise<void> {
  const theme = h("select", {}, [["system", "Match the computer"], ["light", "Light"], ["dark", "Dark"]].map(([v, l]) => h("option", { value: v, selected: prefs.theme === v }, l)));
  theme.addEventListener("change", () => (prefs.theme = theme.value));
  const size = h("select", {}, [90, 100, 112, 125, 150, 175, 200].map((s) => h("option", { value: String(s), selected: prefs.textSize === s }, `${s}%`)));
  size.addEventListener("change", () => (prefs.textSize = Number(size.value)));
  const author = h("input", { type: "text", value: prefs.authorName });
  author.addEventListener("change", () => {
    prefs.authorName = author.value.trim();
    status("Author name saved.");
  });
  const ps = app.course ? await api.privacyStatus() : null;
  main.append(
    h("h1", { tabindex: "-1" }, "Settings and privacy"),
    h("section", { "aria-labelledby": "look-h" },
      h("h2", { id: "look-h" }, "Appearance"),
      h("div", { class: "grid-form" }, field("Theme", theme), field("Text size", size)),
    ),
    h("section", { "aria-labelledby": "author-h" },
      h("h2", { id: "author-h" }, "Your name on feedback"),
      field("Author name", author, "Used for comments and tracked changes in annotated Word files (coming in a later release)."),
    ),
    h("section", { "aria-labelledby": "priv-h" },
      h("h2", { id: "priv-h" }, "What OpenStage Grade does with data"),
      ps?.syncWarning ? h("p", { class: "notice" }, h("strong", {}, "Warning: "), ps.syncWarning.message) : null,
      h("h3", {}, "It does"),
      h("ul", {},
        h("li", {}, "Keep each course in the folder you chose: one project file and a copy of each student file. Your original files are never changed."),
        h("li", {}, "Save every score and comment the moment you enter it, so closing the app or a crash loses nothing."),
        h("li", {}, "Write exports (PDF forms, grade files, summaries) only to a place you pick."),
        h("li", {}, "Keep your theme, text size and recent course list in this app's own settings on this computer."),
      ),
      h("h3", {}, "It does not"),
      h("ul", {},
        h("li", {}, "Send student work, names, scores or comments anywhere. The grading features make no network connections at all."),
        h("li", {}, "Connect to a learning management system. You upload exported grade files yourself."),
        h("li", {}, "Collect usage data, upload crash reports, sync in the background or check for updates on its own."),
        h("li", {}, "Use any online AI service. Optional AI help, in a later release, will run on a model stored on this computer."),
      ),
      h("p", {}, "Following FERPA also depends on your institution's policies and on how you handle exported files afterward. If a course folder is inside a folder that a cloud service syncs, that service copies the data, and the app warns you when it sees this."),
    ),
  );
}
