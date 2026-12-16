// SPDX-License-Identifier: Apache-2.0
// The comment library: the built-in catalog (Grammar, Argument, APA Style, MLA Style, Chicago Style, Turabian, General) and the instructor's own comments, kept
// exactly as written, with shortcut codes, tags, ties to a criterion level, usage counts, near-duplicate flags, version history, and CSV
// import and export. A course may edit its copy of a built-in comment; the shipped text can always be restored.

import { api, CHECK_KINDS, type Check, type Comment, type Pattern, type Rubric } from "../api.ts";
import { matches, namesIn } from "../logic.ts";
import { plainText } from "../rich.ts";
import { formatButtons, richBox, richNodes } from "../richbox.ts";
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

/** Every row of an assignment's rubric, whole and by level, for saying where one of its comments goes. */
async function rowChoices(assignmentId: number): Promise<{ label: string; criterionId: number; subrowId: number | null; levelId: number | null }[]> {
  const a = (await api.assignmentList()).find((x) => x.id === assignmentId);
  if (!a?.rubricId) return [];
  const rubric = await api.rubricGet(a.rubricId);
  return rubric.criteria.flatMap((c) => {
    const part = (label: string, subrowId: number | null, levels: Rubric["criteria"][0]["levels"]) => [
      { label, criterionId: c.id!, subrowId, levelId: null },
      ...levels.map((l) => ({ label: `${label} / ${l.label}`, criterionId: c.id!, subrowId, levelId: l.id! })),
    ];
    return [...part(c.title, null, c.subrows.length ? [] : c.levels), ...c.subrows.flatMap((s) => part(`${c.title} ${s.letter}. ${s.title}`, s.id!, s.levels))];
  });
}

/** Edits a comment, or makes one. One with an assignmentId is kept with that assignment; any other is in the library. */
export async function editComment(c: Comment | null, after: () => void, initialText = ""): Promise<void> {
  const cm: Comment = c ?? { id: null, code: "", title: "", text: initialText, criterionId: null, levelId: null, tags: "", uses: 0 };
  const own = cm.assignmentId ?? null;
  const choices = own === null ? await levelChoices() : [];
  const rows = own === null ? [] : await rowChoices(own);
  const tied = rows.findIndex((r) => r.criterionId === cm.criterionId && r.levelId === cm.levelId && (r.subrowId === (cm.subrowId ?? null) || cm.levelId !== null));
  const code = h("input", { type: "text", value: cm.code, autocomplete: "off", spellcheck: "false" });
  const title = h("input", { type: "text", value: cm.title });
  const text = richBox({ rows: 6 });
  text.value = cm.text;
  const tags = h("input", { type: "text", value: cm.tags });
  const level = h("select", {}, h("option", { value: "" }, "(not tied to a level)"), choices.map((o) => h("option", { value: o.value, selected: o.levelId === cm.levelId }, o.label)));
  const goesWith = h("select", {}, h("option", { value: "" }, "Any row"),
    cm.criterionId !== null && tied < 0 ? h("option", { value: "keep", selected: true }, "(a row this rubric does not have)") : null,
    rows.map((r, i) => h("option", { value: String(i), selected: i === tied }, r.label)));
  const warning = h("p", { class: "notice", role: "alert", hidden: true });
  let warnedFor: string | null = null;
  const body = h("div", {},
    cm.catalogId
      ? h("p", { class: "notice" }, `Built-in comment ${cm.catalogId} (${cm.subject} \u203a ${cm.section}). Changes apply to this course only. Restore the built-in text undoes them.`)
      : "",
    field("Comment text", text, "Saved and inserted exactly as typed, including spaces and line breaks. Ctrl+B is bold and Ctrl+I italic."),
    formatButtons(text),
    h("div", { class: "grid-form" },
      field("Shortcut code", code, "Type a slash and this code in any comment box to insert the comment, for example /thesis."),
      field("Title (for the list)", title),
      own === null ? field("Tags", tags, "Separate with commas.") : null,
    ),
    own === null
      ? field("Fill in automatically for this level", level, "When this level is picked while grading, the comment fills the row's comment box.")
      : field("Goes with", goesWith, "While you grade this row or level, the comment is at the top of the list. It is never put in by itself."),
    warning,
  );
  type Action = { label: string; primary?: boolean; run: () => boolean | void | Promise<boolean | void> };
  const actions: Action[] = [
    {
      label: "Save",
      primary: true,
      run: async () => {
        if (!cm.id || text.value !== cm.text) {
          const names = text.value === warnedFor ? [] : namesIn(text.words, await api.studentList());
          if (names.length) {
            warnedFor = text.value;
            warning.textContent = `Not saved yet. This may name a student on the roster: ${names.join(", ")}. A saved comment can be used for other students and in later courses. Change it, or choose Save again to keep it as it is.`;
            warning.hidden = false;
            warning.scrollIntoView({ block: "nearest" });
            return true;
          }
        }
        warning.hidden = true;
        const pick = choices.find((o) => o.value === level.value);
        const at = goesWith.value === "keep" ? cm : rows[goesWith.value === "" ? -1 : Number(goesWith.value)];
        const tie = own === null
          ? { criterionId: pick?.criterionId ?? null, levelId: pick?.levelId ?? null }
          : { criterionId: at?.criterionId ?? null, subrowId: at?.subrowId ?? null, levelId: at?.levelId ?? null };
        await api.commentSave({ ...cm, code: code.value, title: title.value, text: text.value, tags: tags.value, ...tie });
        status(own === null ? "Comment saved." : "Comment saved for this assignment.");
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
          h("li", {}, h("pre", { class: "comment-text" }, richNodes(v.text)), h("p", { class: "hint" }, `Saved ${v.saved} (UTC)`),
            h("button", { type: "button", class: "small", onclick: async () => { await api.commentRestore(cm.id!, v.id); status("Earlier version restored. The text it replaced is kept in the history."); after(); document.querySelector<HTMLDialogElement>("dialog.dlg")?.close(); } }, "Restore this version")),
        )), [{ label: "Close", primary: true, run: () => undefined }]);
        return true;
      },
    });
  }
  await dialog(`${cm.id ? "Edit comment" : "New comment"}${own === null ? "" : " for this assignment"}`, body, actions);
}

/** How a comment is named in the checks list: its ID or shortcut, then its title or opening words. */
const commentName = (c: Comment) => `${c.catalogId ?? (c.code ? "/" + c.code : "")} ${c.title || plainText(c.text).slice(0, 50)}`.trim();

/** The checks the grammar check runs, each tied to a comment: the built-in ones (switch off, not delete) and the course's own. */
function checksSection(checks: Check[], comments: Comment[], refresh: () => void): HTMLElement {
  const commentSelect = (chosen: number | null, label: string) =>
    h("select", { "aria-label": label },
      h("option", { value: "" }, "(no comment)"),
      comments.map((c) => h("option", { value: String(c.id), selected: c.id === chosen }, commentName(c))));
  const kindSelect = (chosen: string, label: string) =>
    h("select", { "aria-label": label }, CHECK_KINDS.map((k) => h("option", { value: k.id, selected: k.id === chosen }, k.label)));
  const save = async (c: Check, said: string) => {
    try {
      await api.checkSave(c);
      status(said);
    } catch (e) {
      fail(e);
      refresh();
    }
  };
  const rows = checks.map((c, i) => {
    const n = `check ${i + 1}`;
    const on = h("input", { type: "checkbox", checked: c.enabled, "aria-label": `Use ${n}` });
    const kind = kindSelect(c.kind, `Looks for, ${n}`);
    const words = h("input", { type: "text", value: c.words, "aria-label": `Words, ${n}`, spellcheck: "false" });
    const comment = commentSelect(c.commentId, `Comment to suggest, ${n}`);
    const now = (): Check => ({ ...c, enabled: on.checked, kind: kind.value, words: words.value, commentId: comment.value ? Number(comment.value) : null });
    on.addEventListener("change", () => save(now(), on.checked ? `Check ${i + 1} is on.` : `Check ${i + 1} is off.`));
    kind.addEventListener("change", () => save(now(), `Check ${i + 1} saved.`));
    words.addEventListener("change", () => save(now(), `Check ${i + 1} saved.`));
    comment.addEventListener("change", () => save(now(), `Check ${i + 1} saved.`));
    return h("tr", {},
      h("td", {}, on),
      h("td", {}, kind, c.builtin ? h("span", { class: "hint" }, " Comes with Grade") : ""),
      h("td", {}, words),
      h("td", {}, comment),
      h("td", { class: "actions" }, c.builtin ? "" : h("button", {
        type: "button", class: "small danger", "aria-label": `Delete ${n}`,
        onclick: async () => {
          if (!(await confirmAction("Delete this check? Its comment stays in the library."))) return;
          try {
            await api.checkDelete(c.id!);
            status("Check deleted.");
            refresh();
          } catch (e) { fail(e); }
        },
      }, "Delete")),
    );
  });
  const add = async () => {
    const kind = kindSelect("phrase", "Looks for");
    const words = h("input", { type: "text", spellcheck: "false" });
    const comment = commentSelect(null, "Comment to suggest");
    await dialog("New check", h("div", {},
      field("Looks for", kind),
      field("Words", words, "Separate several with semicolons, for example: in conclusion; utilize. Case does not matter."),
      field("Comment to suggest", comment, "Grammar check offers this comment where the words are found."),
    ), [
      { label: "Save", primary: true, run: async () => {
        await api.checkSave({ id: null, kind: kind.value, words: words.value, commentId: comment.value ? Number(comment.value) : null, builtin: null, enabled: true });
        status("Check added. Grammar check uses it from now on.");
        refresh();
      } },
      { label: "Cancel", run: () => undefined },
    ]);
  };
  return h("section", { "aria-labelledby": "checks-heading" },
    h("h2", { id: "checks-heading" }, "Checks for Grammar check"),
    h("p", { class: "hint" }, "Grammar check also looks for these words in each paper and offers the comment beside them. Switch off any you do not want. A comments file can add checks too: fill in its Look for and Words columns."),
    h("div", { class: "table-wrap" },
      h("table", { class: "data" },
        h("thead", {}, h("tr", {}, ["On", "Looks for", "Words", "Comment to suggest", ""].map((x) => h("th", { scope: "col" }, x)))),
        h("tbody", {}, rows),
      ),
    ),
    h("div", { class: "button-row" }, h("button", { type: "button", onclick: add }, "New check…")),
  );
}

/** Writing patterns: the nine that come with Grade (switch off, not change or delete) and the course's own, each with its advice. */
function patternsSection(lead: string, patterns: Pattern[], refresh: () => void): HTMLElement {
  const save = async (p: Pattern, said: string) => {
    try {
      await api.patternSave(p);
      status(said);
    } catch (e) {
      fail(e);
      refresh();
    }
  };
  const rows = patterns.map((p, i) => {
    const n = `pattern ${i + 1}`;
    const on = h("input", { type: "checkbox", checked: p.enabled, "aria-label": `Use ${n}` });
    if (p.builtin) {
      on.addEventListener("change", () => save({ ...p, enabled: on.checked }, on.checked ? `Pattern ${i + 1} is on.` : `Pattern ${i + 1} is off.`));
      return h("tr", {},
        h("td", {}, on),
        h("td", {}, p.words, h("span", { class: "hint" }, " Comes with Grade")),
        h("td", {}, h("p", { class: "comment-text" }, p.advice)),
        h("td", { class: "actions" }, ""),
      );
    }
    const words = h("input", { type: "text", value: p.words, "aria-label": `Words, ${n}`, spellcheck: "false" });
    const advice = h("textarea", { rows: 2, "aria-label": `Advice for the student, ${n}` }, p.advice) as HTMLTextAreaElement;
    const now = (): Pattern => ({ ...p, enabled: on.checked, words: words.value, advice: advice.value });
    on.addEventListener("change", () => save(now(), on.checked ? `Pattern ${i + 1} is on.` : `Pattern ${i + 1} is off.`));
    words.addEventListener("change", () => save(now(), `Pattern ${i + 1} saved.`));
    advice.addEventListener("change", () => save(now(), `Pattern ${i + 1} saved.`));
    return h("tr", {},
      h("td", {}, on),
      h("td", {}, words),
      h("td", {}, advice),
      h("td", { class: "actions" }, h("button", {
        type: "button", class: "small danger", "aria-label": `Delete ${n}`,
        onclick: async () => {
          if (!(await confirmAction("Delete this pattern of your own?"))) return;
          try {
            await api.patternDelete(p.id!);
            status("Pattern deleted.");
            refresh();
          } catch (e) { fail(e); }
        },
      }, "Delete")),
    );
  });
  const add = async () => {
    const words = h("input", { type: "text", spellcheck: "false" });
    const advice = h("textarea", { rows: 3 }) as HTMLTextAreaElement;
    await dialog("New writing pattern", h("div", {},
      field("Words", words, "Separate several with semicolons, for example: tapestry; in the realm of. Case does not matter."),
      field("Advice for the student", advice, `The comment always opens with: “${lead}” Your advice follows.`),
    ), [
      { label: "Save", primary: true, run: async () => {
        await api.patternSave({ id: null, builtin: null, words: words.value, advice: advice.value, enabled: true });
        status("Pattern added. Writing patterns uses it from now on.");
        refresh();
      } },
      { label: "Cancel", run: () => undefined },
    ]);
  };
  return h("section", { "aria-labelledby": "patterns-heading" },
    h("h2", { id: "patterns-heading" }, "Patterns for Writing patterns"),
    h("p", { class: "hint" }, h("strong", {}, "This is not an AI detector. "),
      `Writing patterns points out writing commonly associated with AI writing and AI editing; a pattern never shows that a student used AI. Switch off any pattern you do not want, or add words of your own with advice for the student. Every comment opens with: “${lead}”`),
    h("div", { class: "table-wrap" },
      h("table", { class: "data" },
        h("thead", {}, h("tr", {}, ["On", "Looks for", "Advice for the student", ""].map((x) => h("th", { scope: "col" }, x)))),
        h("tbody", {}, rows),
      ),
    ),
    h("div", { class: "button-row" }, h("button", { type: "button", onclick: add }, "New pattern…")),
  );
}

export async function commentsView(main: HTMLElement): Promise<void> {
  const [all, dups, catalog, checks, [lead, patterns]] = await Promise.all([api.commentList(), api.commentDuplicates(), api.commentCatalog(), api.checkList(), api.patternList()]);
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
  const label = (c: Comment) => c.code || c.title || plainText(c.text).slice(0, 30);
  const drawSections = () => {
    const sub = chosen();
    section.hidden = !sub || !sub.sections.length;
    if (section.parentElement) section.parentElement.hidden = section.hidden;
    section.replaceChildren(h("option", { value: "" }, "All sections"), ...(sub?.sections ?? []).map((x) => h("option", { value: x.name }, x.name)));
  };
  const draw = () => {
    const sub = chosen();
    note.hidden = !sub?.pending;
    note.textContent = sub?.pending ? `${sub.name}: ${sub.pending}. Its comments will be added in an update; until then none can be inserted.` : "";
    const shown = comments.filter((c) =>
      (show.value === "all" ? true : show.value === "mine" ? !c.catalogId : c.subject === sub?.name && (!section.value || c.section === section.value)) &&
      matches(search.value, plainText(c.text), c.code, c.title, c.tags, c.subject ?? "", c.section ?? "", c.catalogId ?? "") &&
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
          c.title ? h("strong", {}, c.title) : null, h("div", { class: "comment-text" }, richNodes(c.text)),
          c.edited ? h("p", { class: "state state-partly" }, h("span", { "aria-hidden": "true" }, "\u270e "), "Edited for this course") : null,
          c.updateWaiting ? h("p", { class: "state state-warn" }, h("span", { "aria-hidden": "true" }, "! "), "A newer built-in text is available. Restore the built-in text to take it, or Keep mine.") : null,
          conflict ? h("p", { class: "state state-warn" }, h("span", { "aria-hidden": "true" }, "! "), `Your own comment already uses /${c.catalogId!.toLowerCase()}, so this one has no shortcut. Edit either comment to give it one.`) : null,
          twin ? h("p", { class: "state state-warn" }, h("span", { "aria-hidden": "true" }, "! "), `Nearly the same as ${twinCode?.code ? "/" + twinCode.code : `"${plainText(twinCode?.text ?? "").slice(0, 40)}…"`}`) : null),
        h("td", {}, c.tags),
        h("td", { class: "num" }, String(c.uses)),
        h("td", { class: "actions" }, ...actions, c.catalogId ? null :
          h("button", {
            type: "button", class: "small danger", "aria-label": `Delete comment ${c.code || c.title || plainText(c.text).slice(0, 30)}`,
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
    own === 0 ? empty("empty-comments", "No comments of your own yet. The built-in comments are ready to use. Add your own with New comment, import a list, or save one from the grading screen.") : "",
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
            status(`Imported ${n.comments} comment${n.comments === 1 ? "" : "s"}${n.checks ? ` and ${n.checks} check${n.checks === 1 ? "" : "s"} for Grammar check` : ""}. Comments already in the library were skipped.`);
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
    ),
    h("p", { class: "hint" }, "Built-in comments cover Grammar, Argument, APA Style (7th edition), MLA Style (9th edition), Chicago Style (18th edition) and Turabian (10th edition), each with a reading pointer to its manual, and General: shorter comments for praise, next steps, course policy, speeches and common problems. Type a slash and a comment's ID as its shortcut, for example /apa-104. Editing a built-in comment changes it for this course only. To import your own, a file needs a Text, Comment or Student comment column; Code or ID, Title or Issue, Section, Tags, Look for and Words are optional, and every sheet of an Excel workbook is read."),
    checksSection(checks, comments, refresh),
    patternsSection(lead, patterns, refresh),
    h("h2", {}, "Comments"),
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
