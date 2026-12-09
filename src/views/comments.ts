// SPDX-License-Identifier: Apache-2.0
// The comment library: the built-in catalog (Grammar, Argument, APA Style, MLA Style, Turabian) and the instructor's own comments, kept
// exactly as written, with shortcut codes, tags, ties to a criterion level, usage counts, near-duplicate flags, version history, and CSV
// import and export. A course may edit its copy of a built-in comment; the shipped text can always be restored.

import { api, type Comment, type Rubric } from "../api.ts";
import { matches } from "../logic.ts";
import { go } from "../state.ts";
import { confirmAction, dialog, fail, field, h, pickFiles, pickSave, status, empty } from "../ui.ts";
import { saveSampleFile } from "./rubricimport.ts";

/** Every level of every rubric, for tying a comment to one. */
async function levelChoices(): Promise<{ value: string; label: string; criterionId: number; levelId: number }[]> {
  const out: { value: string; label: string; criterionId: number; levelId: number }[] = [];
  for (const r of await api.rubricList()) {
    const rubric: Rubric = await api.rubricGet(r.id);
    for (const c of rubric.criteria) {
      for (const l of c.levels) out.push({ value: `${c.id}:${l.id}`, label: `${rubric.name} / ${c.title} / ${l.label}`, criterionId: c.id!, levelId: l.id! });
      for (const s of c.subrows) for (const l of s.levels) out.push({ value: `${c.id}:${l.id}`, label: `${rubric.name} / ${c.title} ${s.letter} / ${l.label}`, criterionId: c.id!, levelId: l.id! });
    }
  }
  return out;
}

export async function editComment(c: Comment | null, after: () => void, initialText = ""): Promise<void> {
  const cm: Comment = c ?? { id: null, code: "", title: "", text: initialText, criterionId: null, levelId: null, tags: "", uses: 0 };
  const choices = await levelChoices();
  const code = h("input", { type: "text", value: cm.code, autocomplete: "off", spellcheck: "false" });
  const title = h("input", { type: "text", value: cm.title });
  const text = h("textarea", { rows: 6 });
  text.value = cm.text;
  const tags = h("input", { type: "text", value: cm.tags });
  const level = h("select", {}, h("option", { value: "" }, "(not tied to a level)"), choices.map((o) => h("option", { value: o.value, selected: o.levelId === cm.levelId }, o.label)));
  const body = h("div", {},
    cm.catalogId
      ? h("p", { class: "notice" }, `Built-in comment ${cm.catalogId} (${cm.subject} \u203a ${cm.section}). Changes apply to this course only. Restore the built-in text undoes them.`)
      : "",
    field("Comment text", text, "Saved and inserted exactly as typed, including spaces and line breaks."),
    h("div", { class: "grid-form" },
      field("Shortcut code", code, "Type a slash and this code in any comment box to insert the comment, for example /thesis."),
      field("Title (for the list)", title),
      field("Tags", tags, "Separate with commas."),
    ),
    field("Fill in automatically for this level", level, "When this level is picked while grading, the comment fills the row's comment box."),
  );
  type Action = { label: string; primary?: boolean; run: () => boolean | void | Promise<boolean | void> };
  const actions: Action[] = [
    {
      label: "Save",
      primary: true,
      run: async () => {
        const pick = choices.find((o) => o.value === level.value);
        await api.commentSave({ ...cm, code: code.value, title: title.value, text: text.value, tags: tags.value, criterionId: pick?.criterionId ?? null, levelId: pick?.levelId ?? null });
        status("Comment saved.");
        after();
      },
    },
    { label: "Cancel", run: () => undefined },
  ];
  if (cm.id) {
    actions.splice(1, 0, {
      label: "Earlier versions…",
      primary: false,
      run: async () => {
        const hist = await api.commentHistory(cm.id!);
        if (!hist.length) {
          status("This comment has not been edited, so there are no earlier versions.");
          return true;
        }
        await dialog("Earlier versions", h("ol", { class: "history" }, hist.map((v) =>
          h("li", {}, h("pre", { class: "comment-text" }, v.text), h("p", { class: "hint" }, `Saved ${v.saved} (UTC)`),
            h("button", { type: "button", class: "small", onclick: async () => { await api.commentRestore(cm.id!, v.id); status("Earlier version restored. The text it replaced is kept in the history."); after(); document.querySelector<HTMLDialogElement>("dialog.dlg")?.close(); } }, "Restore this version")),
        )), [{ label: "Close", primary: true, run: () => undefined }]);
        return true;
      },
    });
  }
  await dialog(cm.id ? "Edit comment" : "New comment", body, actions);
}

export async function commentsView(main: HTMLElement): Promise<void> {
  const [all, dups, catalog] = await Promise.all([api.commentList(), api.commentDuplicates(), api.commentCatalog()]);
  // The instructor's own comments first (most used first), then the built-in ones in catalog order: subject, section, ID.
  const pos = new Map(catalog.flatMap((s) => s.sections.flatMap((x) => x.ids)).map((id, i) => [id, i]));
  const comments = [...all.filter((c) => !c.catalogId), ...all.filter((c) => c.catalogId).sort((x, y) => (pos.get(x.catalogId!) ?? 0) - (pos.get(y.catalogId!) ?? 0))];
  const dupIds = new Map<number, number>();
  for (const d of dups) {
    dupIds.set(d.a, d.b);
    dupIds.set(d.b, d.a);
  }
  const search = h("input", { type: "search", placeholder: "Search text, codes, tags, subjects and sections" });
  const onlyDups = h("input", { type: "checkbox" });
  const onlyEdited = h("input", { type: "checkbox" });
  const show = h("select", {},
    h("option", { value: "all" }, "All comments"),
    h("option", { value: "mine" }, "My library"),
    catalog.map((sub) => h("option", { value: "s:" + sub.name }, sub.pending ? `${sub.name} (${sub.pending.toLowerCase()})` : sub.name)),
  );
  const section = h("select", { hidden: true });
  const note = h("p", { class: "notice", hidden: true });
  const shownCount = h("p", { class: "hint", "aria-live": "polite" });
  const tbody = h("tbody");
  const refresh = () => go({ view: "comments" });
  const chosen = () => (show.value.startsWith("s:") ? catalog.find((x) => x.name === show.value.slice(2)) ?? null : null);
  const ownCodes = new Set(comments.filter((c) => !c.catalogId && c.code).map((c) => c.code.toLowerCase()));
  const label = (c: Comment) => c.code || c.title || c.text.slice(0, 30);
  const drawSections = () => {
    const sub = chosen();
    section.hidden = !sub || !sub.sections.length;
    if (section.parentElement) section.parentElement.hidden = section.hidden;
    section.replaceChildren(h("option", { value: "" }, "All sections"), ...(sub?.sections ?? []).map((x) => h("option", { value: x.name }, x.name)));
  };
  const draw = () => {
    const sub = chosen();
    note.hidden = !sub?.pending;
    note.textContent = sub?.pending ? `${sub.name}: ${sub.pending}. Its comments will be added when the new edition of the manual is out; until then none can be inserted.` : "";
    const shown = comments.filter((c) =>
      (show.value === "all" ? true : show.value === "mine" ? !c.catalogId : c.subject === sub?.name && (!section.value || c.section === section.value)) &&
      matches(search.value, c.text, c.code, c.title, c.tags, c.subject ?? "", c.section ?? "", c.catalogId ?? "") &&
      (!onlyDups.checked || dupIds.has(c.id!)) && (!onlyEdited.checked || c.edited));
    shownCount.textContent = `Showing ${shown.length} of ${comments.length}.`;
    tbody.replaceChildren(...shown.map((c) => {
      const twin = dupIds.get(c.id!);
      const twinCode = twin ? comments.find((x) => x.id === twin) : undefined;
      const conflict = c.catalogId && !c.code && ownCodes.has(c.catalogId.toLowerCase());
      const actions: HTMLElement[] = [h("button", { type: "button", class: "small", "aria-label": `Edit comment ${label(c)}`, onclick: () => editComment(c, refresh) }, "Edit")];
      if (c.catalogId && c.edited) {
        actions.push(h("button", {
          type: "button", class: "small", "aria-label": `Restore the built-in text of ${label(c)}`,
          onclick: async () => {
            try {
              await api.commentCatalogRestore(c.id!);
              status("Built-in text restored. This course's version is kept in the comment's earlier versions.");
              refresh();
            } catch (e) { fail(e); }
          },
        }, "Restore the built-in text"));
      }
      if (c.updateWaiting) {
        actions.push(h("button", {
          type: "button", class: "small", "aria-label": `Keep this course's text of ${label(c)}`,
          onclick: async () => {
            try {
              await api.commentCatalogKeep(c.id!);
              status("Kept this course's text.");
              refresh();
            } catch (e) { fail(e); }
          },
        }, "Keep mine"));
      }
      return h("tr", {},
        h("td", {}, c.code ? h("code", {}, "/" + c.code) : c.catalogId ? h("span", { class: "hint" }, "(no shortcut)") : ""),
        h("td", {},
          c.catalogId ? h("span", { class: "lib-where" }, `Built-in \u00b7 ${c.subject} \u203a ${c.section} \u00b7 ${c.catalogId}`) : null,
          c.title ? h("strong", {}, c.title) : null, h("div", { class: "comment-text" }, c.text),
          c.edited ? h("p", { class: "state state-partly" }, h("span", { "aria-hidden": "true" }, "\u270e "), "Edited for this course") : null,
          c.updateWaiting ? h("p", { class: "state state-warn" }, h("span", { "aria-hidden": "true" }, "! "), "A newer built-in text is available. Restore the built-in text to take it, or Keep mine.") : null,
          conflict ? h("p", { class: "state state-warn" }, h("span", { "aria-hidden": "true" }, "! "), `Your own comment already uses /${c.catalogId!.toLowerCase()}, so this one has no shortcut. Edit either comment to give it one.`) : null,
          twin ? h("p", { class: "state state-warn" }, h("span", { "aria-hidden": "true" }, "! "), `Nearly the same as ${twinCode?.code ? "/" + twinCode.code : `"${(twinCode?.text ?? "").slice(0, 40)}…"`}`) : null),
        h("td", {}, c.tags),
        h("td", { class: "num" }, String(c.uses)),
        h("td", { class: "actions" }, ...actions, c.catalogId ? null :
          h("button", {
            type: "button", class: "small danger", "aria-label": `Delete comment ${c.code || c.title || c.text.slice(0, 30)}`,
            onclick: async () => {
              if (await confirmAction("Delete this comment from the library? Feedback already written keeps its text.")) {
                await api.commentDelete(c.id!);
                refresh();
              }
            },
          }, "Delete"),
        ),
      );
    }));
  };
  search.addEventListener("input", draw);
  onlyDups.addEventListener("change", draw);
  onlyEdited.addEventListener("change", draw);
  show.addEventListener("change", () => {
    drawSections();
    draw();
  });
  section.addEventListener("change", draw);
  const own = comments.filter((c) => !c.catalogId).length;
  main.append(
    h("h1", { tabindex: "-1" }, "Comment library"),
    own === 0 ? empty("empty-comments", "No comments of your own yet. The built-in comments are ready to use. Add your own with New comment, import a list, add the starter comments, or save one from the grading screen.") : "",
    h("p", {}, `${comments.length - own} built-in and ${own} of your own. Comments are inserted into feedback exactly as stored.${dups.length ? ` ${dups.length} pair(s) look nearly the same.` : ""}`),
    h("div", { class: "button-row" },
      h("button", { type: "button", class: "primary", onclick: () => editComment(null, refresh) }, "New comment…"),
      h("button", {
        type: "button",
        onclick: async () => {
          const [p] = await pickFiles("Comments file: CSV, Excel or Word (a Text column, and optionally Code, Title, Tags)", ["csv", "xlsx", "docx"], false);
          if (!p) return;
          try {
            const n = await api.commentImport(p);
            status(`Imported ${n} comments. Comments already in the library were skipped.`);
            refresh();
          } catch (e) { fail(e); }
        },
      }, "Import comments…"),
      h("button", {
        type: "button",
        onclick: async () => {
          const p = await pickSave("Export the comment library (choose CSV, Excel or Word by the file type)", "comment library.xlsx", ["xlsx", "docx", "csv"]);
          if (!p) return;
          try {
            status(`Exported ${await api.commentExport(p)} comments.`);
          } catch (e) { fail(e); }
        },
      }, "Export comments…"),
      h("button", { type: "button", onclick: () => saveSampleFile("comments") }, "Get a sample comments file…"),
      h("button", {
        type: "button",
        onclick: async () => {
          try {
            const n = await api.commentAddStarters();
            status(n ? `Added ${n} starter comments. Edit or delete any of them; they are yours now.` : "The starter comments are all in the library already.");
            refresh();
          } catch (e) { fail(e); }
        },
      }, "Add the starter comments"),
    ),
    h("p", { class: "hint" }, "Built-in comments cover Grammar, Argument, APA Style and MLA Style, each with a reading pointer to its manual. Turabian is awaiting the new edition. Type a slash and a comment's ID as its shortcut, for example /apa-104. Editing a built-in comment changes it for this course only. The starter comments (about 60 on thesis, organization, evidence, analysis, clarity, mechanics and next steps) are added only when you choose Add the starter comments. To import your own, a file needs a Text, Comment or Student comment column; Code or ID, Title or Issue, Section and Tags are optional, and every sheet of an Excel workbook is read."),
    h("div", { class: "lib-filters" }, field("Show", show), field("Section", section), field("Search", search),
      h("label", { class: "check" }, onlyDups, " Only near-duplicates"), h("label", { class: "check" }, onlyEdited, " Only built-in comments edited for this course")),
    note,
    shownCount,
    h("div", { class: "table-wrap" },
      h("table", { class: "data" },
        h("thead", {}, h("tr", {}, ["Code", "Comment", "Tags", "Uses", ""].map((c) => h("th", { scope: "col" }, c)))),
        tbody,
      ),
    ),
  );
  drawSections();
  draw();
}
