// SPDX-License-Identifier: Apache-2.0
// Settings and privacy: appearance, the author name for Word exports, course lock, local AI assist, and a plain list of what the app does
// and does not do.

import { api } from "../api.ts";
import { app, leaveSettings, prefs } from "../state.ts";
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
    h("div", { class: "button-row" }, h("button", { type: "button", class: "primary", onclick: () => leaveSettings() }, app.course ? "Done, back to the course" : "Done, back to the start page")),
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
        h("li", {}, "Send student work, names, scores or comments anywhere. The grading features make no network connections at all; the only download is the optional AI model, and only when you choose it."),
        h("li", {}, "Connect to a learning management system. You upload exported grade files yourself."),
        h("li", {}, "Collect usage data, upload crash reports, sync in the background or check for updates on its own."),
        h("li", {}, "Use any online AI service. Optional AI help runs on a model file stored on this computer. The app downloads that file once, only when you choose Download the model, and sends nothing about your courses or students."),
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
  const add = h("button", { type: "button", class: "" }, st.present ? "Replace the model file…" : "Add model file…");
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
  // Download: the app fetches the pinned file itself, once, when asked. A stopped download carries on next time.
  const bar = h("progress", { max: 100, value: st.size ? Math.floor((st.downloaded / st.size) * 100) : 0, "aria-label": "Model download", hidden: !st.downloading });
  const showProgress = (t: string) => {
    progress.textContent = `${t}…`;
    const pct = /\((\d+)%\)/.exec(t);
    if (pct) bar.value = Number(pct[1]);
  };
  const download = h("button", { type: "button", class: "primary", disabled: st.downloading },
    st.downloaded > 0 && !st.downloading ? "Continue the download" : "Download the model");
  let stopped = false; // Stopped by the instructor, not by a problem.
  const stopDl = h("button", { type: "button", hidden: !st.downloading, onclick: () => { stopped = true; void api.aiDownloadCancel(); } }, "Stop the download");
  const running = (on: boolean) => {
    download.disabled = add.disabled = on;
    stopDl.hidden = !on;
    bar.hidden = !on;
  };
  download.addEventListener("click", async () => {
    running(true);
    stopped = false;
    progress.textContent = "Starting the download…";
    const unlisten = await api.onAiProgress(showProgress);
    try {
      await api.aiDownload();
      status(`${st.name} is downloaded, checked and added. Turn on AI suggestions below to use it.`);
      await redraw();
    } catch (e) {
      progress.textContent = "";
      if (stopped) status("The download is stopped. Choose Continue the download to carry on from where it stopped.");
      else status(errorText(e), "error");
      await redraw();
    } finally {
      unlisten();
      running(false);
    }
  });
  if (st.downloading) {
    // Settings was reopened while a download runs: follow it until it ends.
    progress.textContent = "Downloading the model…";
    void (async () => {
      const unlisten = await api.onAiProgress(showProgress);
      while ((await api.aiStatus()).downloading) await new Promise((r) => setTimeout(r, 1500));
      unlisten();
      await redraw();
    })();
  }
  const sizeText = st.downloaded > 0 && !st.downloading ? ` ${gb(st.downloaded)} of ${gb(st.size)} is already downloaded, so it carries on from there.` : "";
  return h("section", { "aria-labelledby": "ai-h" },
    h("h2", { id: "ai-h" }, "Local AI assist (optional)"),
    h("p", {}, `While grading, a model running on this computer can suggest a level for each rubric row with a one-line reason, note what the work seems to lack, and draft a feedback paragraph from the levels you chose. Suggestions are never applied without your click, and nothing is sent anywhere. The model is ${st.name} (${st.licence} licence).`),
    st.present
      ? h("p", {}, h("strong", {}, "Model added: "), `${st.file}, ${gb(st.size)}, fingerprint checked.`)
      : h("div", {},
          h("p", {}, `To add it, choose Download the model. The app downloads ${st.file} (${gb(st.size)}) once from its official page, checks its fingerprint and adds it. Nothing about your courses or students is sent. It can take a while; you can keep working in the app.${sizeText}`),
          h("div", { class: "button-row" }, download, stopDl),
          bar,
          h("p", { class: "hint" },
            "Already have the file, for example on a drive? Choose Add model file. ",
            h("button", { type: "button", class: "link", onclick: () => api.aiOpenPage().catch((e) => status(errorText(e), "error")) }, "See where the file comes from and its licence"),
          ),
        ),
    progress,
    h("div", { class: "button-row" }, add, remove),
    h("label", { class: "check" }, on, st.present ? " Show AI suggestions on the grading screen" : " Show AI suggestions on the grading screen (download the model first)"),
  );
}
