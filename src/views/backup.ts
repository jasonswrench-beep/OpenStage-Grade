// SPDX-License-Identifier: Apache-2.0
// Back up this course: a dated copy of the whole course in a folder the instructor picks.

import { api } from "../api.ts";
import { backupDay, backupStamp, flushSaves } from "../logic.ts";
import { app, go } from "../state.ts";
import { dialog, fail, field, h, pickFolder, status } from "../ui.ts";

export async function backupSection(): Promise<HTMLElement> {
  const last = await api.courseLastBackup();
  return h("div", { class: "button-row" },
    h("button", { type: "button", onclick: () => backUp(last.folder).catch(fail) }, "Back up this course…"),
    h("span", { class: "hint" }, last.when ? `Last backed up ${backupDay(last.when)}.` : "Not backed up yet."),
  );
}

async function backUp(folder: string | null): Promise<void> {
  const where = h("input", { type: "text", readonly: true, placeholder: "No folder chosen", value: folder ?? "" });
  const synced = h("p", { class: "notice", role: "status", hidden: true });
  const look = async () => {
    const service = where.value ? await api.syncService(where.value) : null;
    synced.hidden = !service;
    synced.replaceChildren(...(service ? [
      h("strong", {}, "Warning: "),
      `this folder appears to be synced by ${service}, which would copy the backup to its servers${app.course?.locked ? ". The student data in it is encrypted." : ", student names and work included. To keep it off them, choose a folder that is not synced."}`,
    ] : []));
  };
  const choose = h("button", {
    type: "button",
    onclick: async () => {
      const f = await pickFolder("Choose where to put the backup");
      if (!f) return;
      where.value = f;
      await look().catch(fail);
    },
  }, "Choose folder…");
  await look();
  let work: Promise<{ path: string; files: number }> | null = null;
  await dialog("Back up this course", h("div", {},
    h("p", {}, "This makes a dated copy of the whole course: the roster, rubrics, scores, comments and student files. Your course is not changed, and earlier backups are kept."),
    field("Put it in", where, "A USB drive or a second disk also protects you if this computer fails."),
    choose,
    synced,
    h("p", {}, app.course?.locked
      ? "The backup is locked too, and opens with the passphrase the course has now."
      : "The backup holds student names and work and is not encrypted, so keep it somewhere only you can reach."),
    h("p", {}, "To go back to a backup, choose Open course on the start page and pick its folder."),
  ), [
    {
      label: "Back up",
      primary: true,
      run: async () => {
        if (work) return true;
        if (!where.value) {
          status("Choose a folder for the backup.", "error");
          choose.focus();
          return true;
        }
        status("Backing up the course…");
        work = flushSaves().then(() => api.courseBackup(where.value, backupStamp(new Date())));
        try {
          await work;
        } catch (e) {
          work = null;
          throw e;
        }
      },
    },
    { label: "Cancel", run: () => (work ? true : undefined) },
  ]);
  if (!work) return;
  // Escape closes the dialog but does not stop a backup that has begun, so what became of it is still told.
  const done = await (work as Promise<{ path: string; files: number }>);
  await go({ view: "assignments" });
  status(`Backed up, with ${done.files} student ${done.files === 1 ? "file" : "files"}, to ${done.path}`);
}
