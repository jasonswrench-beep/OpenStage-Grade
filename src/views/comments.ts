// SPDX-License-Identifier: Apache-2.0
// The comment library: comments kept exactly as written, with shortcut codes, tags, ties to a criterion level, usage counts,
// near-duplicate flags, version history, and CSV import and export.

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
  const [comments, dups] = await Promise.all([api.commentList(), api.commentDuplicates()]);
  const dupIds = new Map<number, number>();
  for (const d of dups) {
    dupIds.set(d.a, d.b);
    dupIds.set(d.b, d.a);
  }
  const search = h("input", { type: "search", placeholder: "Search text, codes and tags" });
  const onlyDups = h("input", { type: "checkbox" });
  const tbody = h("tbody");
  const refresh = () => go({ view: "comments" });
  const draw = () => {
    const shown = comments.filter((c) => matches(search.value, c.text, c.code, c.title, c.tags) && (!onlyDups.checked || dupIds.has(c.id!)));
    tbody.replaceChildren(...shown.map((c) => {
      const twin = dupIds.get(c.id!);
      const twinCode = twin ? comments.find((x) => x.id === twin) : undefined;
      return h("tr", {},
        h("td", {}, c.code ? h("code", {}, "/" + c.code) : ""),
        h("td", {}, c.title ? h("strong", {}, c.title) : null, h("div", { class: "comment-text" }, c.text),
          twin ? h("p", { class: "state state-warn" }, h("span", { "aria-hidden": "true" }, "! "), `Nearly the same as ${twinCode?.code ? "/" + twinCode.code : `"${(twinCode?.text ?? "").slice(0, 40)}…"`}`) : null),
        h("td", {}, c.tags),
        h("td", { class: "num" }, String(c.uses)),
        h("td", { class: "actions" },
          h("button", { type: "button", class: "small", "aria-label": `Edit comment ${c.code || c.title || c.text.slice(0, 30)}`, onclick: () => editComment(c, refresh) }, "Edit"),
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
  main.append(
    h("h1", { tabindex: "-1" }, "Comment library"),
    comments.length === 0 ? empty("empty-comments", "No comments yet. Add the starter comments, add one with New comment, import a list, or save one from the grading screen.") : "",
    h("p", {}, `${comments.length} comments. Comments are inserted into feedback exactly as stored.${dups.length ? ` ${dups.length} pair(s) look nearly the same.` : ""}`),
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
    h("p", { class: "hint" }, "New courses start with about 60 starter comments on thesis, organization, evidence, analysis, clarity, mechanics, APA and next steps. Change them to suit you. To import your own, a file needs a Text column; Code, Title and Tags are optional. Get a sample file to see the layout."),
    h("div", { class: "grid-form" }, field("Search", search), h("label", { class: "check" }, onlyDups, " Show only near-duplicates")),
    h("div", { class: "table-wrap" },
      h("table", { class: "data" },
        h("thead", {}, h("tr", {}, ["Code", "Comment", "Tags", "Uses", ""].map((c) => h("th", { scope: "col" }, c)))),
        tbody,
      ),
    ),
  );
  draw();
}
