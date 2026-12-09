// SPDX-License-Identifier: Apache-2.0
// Settings and privacy: appearance, the author name for Word exports, course lock, local AI assist, and a plain list of what the app does
// and does not do.

import { api } from "../api.ts";
import { app, prefs } from "../state.ts";
import { errorText, field, h, pickFiles, status } from "../ui.ts";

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
  const pw = () => h("input", { type: "password", autocomplete: "new-password", spellcheck: "false" });
  const run = (btn: HTMLButtonElement, task: () => Promise<void>) => async () => {
    btn.disabled = true;
    status("Working…");
    try {
      await task();
    } catch (e) {
      status(errorText(e), "error");
    } finally {
      btn.disabled = false;
    }
  };
  let lockSection: HTMLElement | null = null;
  if (app.course && !app.course.locked) {
    const a = pw(), b = pw();
    const sure = h("input", { type: "checkbox" });
    const btn = h("button", { type: "button", class: "primary" }, "Lock this course");
    btn.addEventListener("click", run(btn, async () => {
      if (a.value !== b.value) return status("The two passphrases are not the same.", "error");
      if (!sure.checked) return status("Tick the box to confirm you understand a lost passphrase cannot be recovered.", "error");
      app.course = await api.courseLock(a.value);
      status("The course is locked. Its student data and files are now encrypted on disk.");
      main.replaceChildren();
      await settingsView(main);
    }));
    lockSection = h("section", { "aria-labelledby": "lock-h" },
      h("h2", { id: "lock-h" }, `Lock ${app.course.name} with a passphrase`),
      h("p", {}, "Locking encrypts this course's student names, IDs, emails, comments written for students, and the copies of their files, each one separately (AES-256-GCM, with the key made from your passphrase by Argon2id). The passphrase is asked for each time the course is opened. Rubrics, assignments and the comment library stay readable."),
      h("p", { class: "notice" }, h("strong", {}, "Important: "), "if the passphrase is forgotten, nobody can open the course, including the app's makers. Keep it somewhere safe."),
      h("div", { class: "grid-form" }, field("Passphrase (at least 10 characters)", a), field("Type it again", b)),
      h("label", { class: "check" }, sure, " I understand that a forgotten passphrase cannot be recovered"),
      h("div", { class: "button-row" }, btn),
    );
  } else if (app.course?.locked) {
    const old = pw(), n1 = pw(), n2 = pw(), cur = pw();
    const change = h("button", { type: "button" }, "Change passphrase");
    change.addEventListener("click", run(change, async () => {
      if (n1.value !== n2.value) return status("The two new passphrases are not the same.", "error");
      await api.courseChangePassphrase(old.value, n1.value);
      for (const x of [old, n1, n2]) x.value = "";
      status("Passphrase changed. Use the new one next time you open the course.");
    }));
    const remove = h("button", { type: "button", class: "danger" }, "Remove the lock");
    remove.addEventListener("click", run(remove, async () => {
      app.course = await api.courseRemoveLock(cur.value);
      status("The lock is removed. Student data and files are stored unencrypted again.");
      main.replaceChildren();
      await settingsView(main);
    }));
    lockSection = h("section", { "aria-labelledby": "lock-h" },
      h("h2", { id: "lock-h" }, `${app.course.name} is locked`),
      h("p", {}, "Student data and files in this course are encrypted on disk. They are readable only while the course is open in this app."),
      h("h3", {}, "Change the passphrase"),
      h("div", { class: "grid-form" }, field("Current passphrase", old), field("New passphrase", n1), field("Type the new one again", n2)),
      h("div", { class: "button-row" }, change),
      h("h3", {}, "Remove the lock"),
      h("div", { class: "grid-form" }, field("Current passphrase", cur)),
      h("div", { class: "button-row" }, remove),
    );
  }
  const aiSection = await aiPanel(main);
  main.append(
    h("h1", { tabindex: "-1" }, "Settings and privacy"),
    h("section", { "aria-labelledby": "look-h" },
      h("h2", { id: "look-h" }, "Appearance"),
      h("div", { class: "grid-form" }, field("Theme", theme), field("Text size", size)),
    ),
    h("section", { "aria-labelledby": "author-h" },
      h("h2", { id: "author-h" }, "Your name on feedback"),
      field("Author name", author, "Shown on each comment and tracked change in annotated Word copies."),
    ),
    ...(lockSection ? [lockSection] : []),
    aiSection,
    h("section", { "aria-labelledby": "priv-h" },
      h("h2", { id: "priv-h" }, "What OpenStage Grade does with data"),
      ps?.syncWarning ? h("p", { class: "notice" }, h("strong", {}, "Warning: "), ps.syncWarning.message) : null,
      h("h3", {}, "It does"),
      h("ul", {},
        h("li", {}, "Keep each course in the folder you chose: one project file and a copy of each student file. Your original files are never changed."),
        h("li", {}, "Save every score and comment the moment you enter it, so closing the app or a crash loses nothing."),
        h("li", {}, "Write exports (PDF forms, grade files, summaries) only to a place you pick. Exports are not encrypted, even from a locked course."),
        h("li", {}, "Encrypt a course's student data and files on disk if you lock it with a passphrase (see above)."),
        h("li", {}, "Keep your theme, text size and recent course list in this app's own settings on this computer."),
      ),
      h("h3", {}, "It does not"),
      h("ul", {},
        h("li", {}, "Send student work, names, scores or comments anywhere. The grading features make no network connections at all."),
        h("li", {}, "Connect to a learning management system. You upload exported grade files yourself."),
        h("li", {}, "Collect usage data, upload crash reports, sync in the background or check for updates on its own."),
        h("li", {}, "Use any online AI service. Optional AI help runs on a model file stored on this computer, which you add yourself; the app never downloads it."),
      ),
      h("p", {}, "Following FERPA also depends on your institution's policies and on how you handle exported files afterward. If a course folder is inside a folder that a cloud service syncs, that service copies the data, and the app warns you when it sees this."),
    ),
  );
}

/** Local AI assist: the model file (added by the instructor, checked by fingerprint) and the switch for suggestions while grading. */
async function aiPanel(main: HTMLElement): Promise<HTMLElement> {
  const st = await api.aiStatus();
  const gb = (n: number) => `${(n / 1e9).toFixed(1)} GB`;
  const progress = h("p", { "aria-live": "polite", class: "hint" });
  const on = h("input", { type: "checkbox", checked: prefs.aiAssist && st.present, disabled: !st.present });
  on.addEventListener("change", () => {
    prefs.aiAssist = on.checked;
    status(on.checked ? "AI suggestions are on. Use them from the grading screen." : "AI suggestions are off.");
  });
  const redraw = async () => {
    const fresh = await aiPanel(main);
    document.getElementById("ai-h")?.closest("section")?.replaceWith(fresh);
    fresh.querySelector<HTMLElement>("button")?.focus();
  };
  const add = h("button", { type: "button", class: st.present ? "" : "primary" }, st.present ? "Replace the model file…" : "Add model file…");
  add.addEventListener("click", async () => {
    const [path] = await pickFiles(`The model file (${st.file})`, ["gguf"], false);
    if (!path) return;
    add.disabled = true;
    const stop = await api.onAiProgress((t) => (progress.textContent = t));
    try {
      progress.textContent = "Checking the file…";
      await api.aiImport(path);
      status(`${st.name} is added. Turn on AI suggestions below to use it.`);
      await redraw();
    } catch (e) {
      progress.textContent = "";
      status(errorText(e), "error");
    } finally {
      stop();
      add.disabled = false;
    }
  });
  const remove = h("button", { type: "button", class: "danger", hidden: !st.present }, "Remove the model file");
  remove.addEventListener("click", async () => {
    await api.aiRemove();
    prefs.aiAssist = false;
    status("The model file is removed.");
    await redraw();
  });
  const link = h("input", { type: "text", readonly: true, value: st.download, "aria-label": "Download address", class: "wide" });
  return h("section", { "aria-labelledby": "ai-h" },
    h("h2", { id: "ai-h" }, "Local AI assist (optional)"),
    h("p", {}, `While grading, a model running on this computer can suggest a level for each rubric row with a one-line reason, note what the work seems to lack, and draft a feedback paragraph from the levels you chose. Suggestions are never applied without your click, and nothing is sent anywhere. The model is ${st.name} (${st.licence} licence).`),
    st.present
      ? h("p", {}, h("strong", {}, "Model added: "), `${st.file}, ${gb(st.size)}, fingerprint checked.`)
      : h("div", {},
          h("p", {}, `To add it: choose Download the model file. Your browser saves ${st.file} (${gb(st.size)}) to your Downloads folder, which can take a while. Then choose Add model file and pick it. The app checks the file's fingerprint before using it. You can also copy the file from a drive.`),
          h("p", {}, "To see where the file comes from and its licence first, open the model page instead. On that page, the only thing you need is the small download link beside the file size."),
          h("div", { class: "button-row" },
            h("button", { type: "button", class: "primary", onclick: async () => {
              try {
                await api.aiOpenPage(true);
                status(`Your browser is downloading ${st.file}. When it finishes, choose Add model file.`);
              } catch (e) {
                status(errorText(e), "error");
              }
            } }, "Download the model file"),
            h("button", { type: "button", onclick: () => api.aiOpenPage().catch((e) => status(errorText(e), "error")) }, "Open the model page"),
            h("button", { type: "button", onclick: async () => { await navigator.clipboard.writeText(st.download).catch(() => undefined); status("Copied the download address."); } }, "Copy the download address"),
          ),
          field("Download address", link),
        ),
    h("div", { class: "button-row" }, add, remove),
    progress,
    h("label", { class: "check" }, on, st.present ? " Show AI suggestions on the grading screen" : " Show AI suggestions on the grading screen (add the model file first)"),
  );
}
