// SPDX-License-Identifier: Apache-2.0
// Development only: an in-memory stand-in for the Rust commands, with synthetic students and a synthetic paper, so the interface can be
// checked in a plain browser. Totals here are simple sums; the real arithmetic is in src-tauri/src/score.rs and tested there.

type Any = any; // eslint-disable-line @typescript-eslint/no-explicit-any

const db: Any = {
  aiPresent: false,
  course: { name: "COMM 101 (sample)", dir: "C:/Grading/COMM 101", syncWarning: null, locked: false },
  rubrics: [
    {
      id: 1, name: "Informative speech outline", weighted: false,
      criteria: [
        { id: 10, title: "Introduction", description: "Opens the speech and previews it.", max: 0, weight: null, levels: [], subrows: [
          { id: 100, letter: "A", title: "Attention getter", max: 5000, levels: [
            { id: 1000, label: "Exemplary", score: 5000, description: "Vivid and tied to the topic." },
            { id: 1001, label: "Proficient", score: 4000, description: "Clear but loosely tied." },
            { id: 1002, label: "Developing", score: 2500, description: "Present but generic." }] },
          { id: 101, letter: "B", title: "Thesis", max: 5000, levels: [
            { id: 1010, label: "Exemplary", score: 5000, description: "One clear sentence." },
            { id: 1011, label: "Developing", score: 2500, description: "Vague." }] },
        ] },
        { id: 11, title: "Body", description: "", max: 20000, weight: null, subrows: [], levels: [
          { id: 1100, label: "Exemplary", score: 20000, description: "Three well-supported points." },
          { id: 1101, label: "Proficient", score: 16000, description: "Supported, with small gaps." },
          { id: 1102, label: "Developing", score: 12000, description: "Thin support." }] },
      ],
    },
  ],
  assignments: [{ id: 1, name: "Speech outline 1", rubricId: 1, rounding: "none", decimals: 2, lmsColumn: "", blind: true, dual: true, dualUse: "strict", style: "apa7", apaAbstract: false, apaRunningHead: false, checksOff: ["layout", "title"], annotated: true }],
  students: [
    { id: 1, name: "Ada Quill", sortName: "Quill, Ada", firstName: "Ada", lastName: "Quill", sisId: "10042", email: "aquill@example.edu", username: "aquill", lmsId: "501", section: "01" },
    { id: 2, name: "Bo Reyes", sortName: "Reyes, Bo", firstName: "Bo", lastName: "Reyes", sisId: "10043", email: "breyes@example.edu", username: "breyes", lmsId: "502", section: "01" },
    { id: 3, name: "Cy Tran", sortName: "Tran, Cy", firstName: "Cy", lastName: "Tran", sisId: "10044", email: "ctran@example.edu", username: "ctran", lmsId: "503", section: "02" },
  ],
  work: [
    { id: 1, assignmentId: 1, studentId: 1, originalName: "quill_outline.docx", path: "C:/Grading/x.docx" },
    { id: 2, assignmentId: 1, studentId: 2, originalName: "reyes_speech.wav", path: "C:/Grading/reyes_speech.wav" },
  ],
  scores: [] as Any[],
  notes: {} as Record<string, string>,
  reads: {} as Record<string, { useRead: string | null; finalScore: number | null }>,
  comments: [
    { id: 1, code: "thesis", title: "Thesis", text: "State your thesis in one sentence at the end of the introduction.", criterionId: 10, levelId: 1011, tags: "intro", uses: 3 },
    { id: 2, code: "support", title: "Support", text: "Each main point needs at least one cited source.", criterionId: 11, levelId: null, tags: "body, sources", uses: 7 },
    { id: 3, code: "", title: "", text: "Each main point needs at least one cited source!", criterionId: null, levelId: null, tags: "", uses: 0 },
  ],
  own: [
    { id: 101, code: "map", title: "Preview", text: "Name your three main points before you start the first one.", criterionId: 10, subrowId: null, levelId: null, tags: "", uses: 4, assignmentId: 1 },
    { id: 102, code: "", title: "", text: "Cite the source out loud, not only on the outline.", criterionId: 11, subrowId: null, levelId: null, tags: "", uses: 1, assignmentId: 1 },
    { id: 103, code: "practice", title: "Practice", text: "Practice aloud twice, with a timer, before the next speech.", criterionId: null, subrowId: null, levelId: null, tags: "", uses: 0, assignmentId: 1 },
  ],
};

/** A 20-second synthetic tone (a rising beep each second) as a WAV data URL, standing in for a recorded speech. */
function toneWav(): string {
  const rate = 8000, secs = 20, n = rate * secs;
  const buf = new Uint8Array(44 + n);
  const dv = new DataView(buf.buffer);
  const str = (o: number, t: string) => [...t].forEach((c, i) => (buf[o + i] = c.charCodeAt(0)));
  str(0, "RIFF"); dv.setUint32(4, 36 + n, true); str(8, "WAVE"); str(12, "fmt "); dv.setUint32(16, 16, true); dv.setUint16(20, 1, true);
  dv.setUint16(22, 1, true); dv.setUint32(24, rate, true); dv.setUint32(28, rate, true); dv.setUint16(32, 1, true); dv.setUint16(34, 8, true);
  str(36, "data"); dv.setUint32(40, n, true);
  for (let i = 0; i < n; i++) {
    const t = i / rate, sec = Math.floor(t);
    buf[44 + i] = 128 + (t - sec < 0.15 ? Math.round(40 * Math.sin(2 * Math.PI * (300 + 20 * sec) * t)) : 0);
  }
  let bin = "";
  for (let i = 0; i < buf.length; i++) bin += String.fromCharCode(buf[i]);
  return "data:audio/wav;base64," + btoa(bin);
}

function rows(a: number, s: number) {
  return db.scores.filter((x: Any) => x.a === a && x.s === s).map((x: Any) => ({ criterionId: x.c, subrowId: x.sub, levelId: x.levelId, score: x.score, comment: x.comment, liberalLevelId: x.libLevelId ?? null, liberalScore: x.libScore ?? null }));
}
function total(a: number, s: number, liberal = false) {
  const r = db.rubrics[0];
  const rs = rows(a, s).map((x: Any) => (liberal && x.liberalScore != null ? { ...x, score: x.liberalScore } : x));
  let value = 0, possible = 0, complete = true;
  for (const c of r.criteria) {
    const parts = c.subrows.length ? c.subrows.map((x: Any) => [x.id, x.max]) : [[0, c.max]];
    for (const [sub, max] of parts) {
      possible += max;
      const row = rs.find((x: Any) => x.criterionId === c.id && x.subrowId === sub);
      if (row?.score != null) value += row.score; else complete = false;
    }
  }
  return { criteria: [], value, possible, weighted: false, complete };
}
function sheet(a: number, s: number) {
  const asg = db.assignments.find((x: Any) => x.id === a);
  const base = { assignmentId: a, studentId: s, rows: rows(a, s), additional: db.notes[`${a}:${s}`] ?? "", total: total(a, s), dual: null as Any };
  if (!asg?.dual) return base;
  const rd = db.reads[`${a}:${s}`] ?? { useRead: null, finalScore: null };
  const useRead = rd.useRead ?? asg.dualUse;
  const strict = total(a, s), liberal = total(a, s, true);
  const chosen = useRead === "liberal" ? liberal : useRead === "final" ? { ...strict, value: rd.finalScore ?? strict.value, complete: rd.finalScore != null } : strict;
  return { ...base, total: chosen, dual: { strict, liberal, useRead, useDefault: rd.useRead == null, finalScore: rd.finalScore } };
}
function upsert(a: number, s: number, c: number, sub: number) {
  let x = db.scores.find((y: Any) => y.a === a && y.s === s && y.c === c && y.sub === sub);
  if (!x) db.scores.push((x = { a, s, c, sub, levelId: null, score: null, comment: "", auto: "" }));
  return x;
}
const paper = [
  { text: "The Quiet Power of Sleep", headingLevel: null, alignment: "center", bold: true },
  { text: "Sleep shapes memory (Lark & Oduya, 2021). Short sleepers recall less, as Hale et al. (2019) found.", firstLineIndentTwips: 720 },
  { text: "Students who nap \"remember more words\" (Ibarra, 2020).", firstLineIndentTwips: 720 },
  { text: "References", headingLevel: 1, alignment: "center", bold: true },
  { text: "Lark, P., & Oduya, T. (2021). Sleep and recall. Journal of Invented Studies, 4(2), 1-9. https://doi.org/10.5555/abc", hangingIndentTwips: 720 },
].map((p) => ({ style: null, headingLevel: null, alignment: "left", firstLineIndentTwips: 0, hangingIndentTwips: 0, lineSpacing: 2, font: "Times New Roman", fontSizePt: 12, bold: false, italic: false, ...p }));

const handlers: Record<string, (args: Any) => Any> = {
  course_info: () => db.course,
  course_close: () => null,
  // The sample course is locked after "Lock this course"; reopening it asks for the passphrase.
  course_open: ({ passphrase }) => {
    if (db.course.locked && passphrase == null) throw "This course is locked. Enter its passphrase to open it.";
    if (db.course.locked && passphrase !== db.pass) throw "That passphrase does not open this course. Check it and try again.";
    return db.course;
  },
  course_lock: ({ passphrase }) => {
    if (passphrase.length < 10) throw "Use a passphrase of at least 10 characters. A short sentence works well.";
    db.pass = passphrase;
    db.course.locked = true;
    return db.course;
  },
  course_change_passphrase: ({ old, new: n }) => { if (old !== db.pass) throw "That passphrase does not open this course. Check it and try again."; db.pass = n; },
  course_remove_lock: ({ passphrase }) => { if (passphrase !== db.pass) throw "That passphrase does not open this course. Check it and try again."; db.course.locked = false; return db.course; },
  privacy_status: () => ({ localOnly: true, syncWarning: null }),
  rubric_list: () => db.rubrics.map((r: Any) => ({ id: r.id, name: r.name, criteria: r.criteria.length, max: 30000, weighted: r.weighted })),
  rubric_get: ({ id }) => structuredClone(db.rubrics.find((r: Any) => r.id === id)),
  rubric_save: ({ rubric }) => {
    let n = 5000;
    const fix = (o: Any) => { if (o.id == null) o.id = n++; };
    fix(rubric);
    for (const c of rubric.criteria) { fix(c); c.levels.forEach(fix); for (const s of c.subrows) { fix(s); s.levels.forEach(fix); } }
    db.rubrics = db.rubrics.filter((r: Any) => r.id !== rubric.id).concat([structuredClone(rubric)]);
    return rubric;
  },
  assignment_list: () => db.assignments,
  assignment_update: ({ assignment }) => { db.assignments = [assignment]; return assignment; },
  blind_codes: ({ assignmentId }) => (db.assignments.find((a: Any) => a.id === assignmentId)?.blind ? [{ studentId: 1, code: "S-7302" }, { studentId: 2, code: "S-0418" }, { studentId: 3, code: "S-5561" }] : []),
  student_list: () => db.students,
  work_list: ({ assignmentId }) => db.work.filter((w: Any) => w.assignmentId === assignmentId),
  work_view: ({ id }) => (id === 2 ? { kind: "file", path: toneWav(), mime: "audio/wav" } : { kind: "text", paragraphs: paper, formatted: true }),
  overview: ({ assignmentId }) => db.students.map((s: Any) => {
    const t = total(assignmentId, s.id);
    return { studentId: s.id, name: s.name, files: db.work.filter((w: Any) => w.studentId === s.id).length, scoredRows: rows(assignmentId, s.id).filter((r: Any) => r.score != null).length, total: t };
  }),
  grade_get: ({ assignmentId, studentId }) => sheet(assignmentId, studentId),
  grade_set_score: ({ assignmentId, studentId, criterionId, subrowId, levelId, score }) => {
    const x = upsert(assignmentId, studentId, criterionId, subrowId);
    const r = db.rubrics[0];
    const all = r.criteria.flatMap((c: Any) => c.levels.concat(c.subrows.flatMap((s: Any) => s.levels)));
    x.levelId = levelId;
    x.score = levelId != null && score == null ? all.find((l: Any) => l.id === levelId).score : score;
    const fill = db.comments.find((c: Any) => c.levelId === levelId);
    if (levelId != null && (x.comment === "" || x.comment === x.auto)) { x.comment = fill?.text ?? ""; x.auto = x.comment; }
    return sheet(assignmentId, studentId);
  },
  grade_set_liberal: ({ assignmentId, studentId, criterionId, subrowId, levelId, score }) => {
    const x = upsert(assignmentId, studentId, criterionId, subrowId);
    const all = db.rubrics[0].criteria.flatMap((c: Any) => c.levels.concat(c.subrows.flatMap((s: Any) => s.levels)));
    x.libLevelId = levelId;
    x.libScore = levelId != null && score == null ? all.find((l: Any) => l.id === levelId).score : score;
    return sheet(assignmentId, studentId);
  },
  grade_set_read: ({ assignmentId, studentId, useRead, finalScore }) => { db.reads[`${assignmentId}:${studentId}`] = { useRead, finalScore }; return sheet(assignmentId, studentId); },
  answer_sheet_preview: () => ({
    targets: [
      { criterionId: 10, subrowId: 100, label: "Introduction: A. Attention getter", max: 5000 },
      { criterionId: 10, subrowId: 101, label: "Introduction: B. Thesis", max: 5000 },
      { criterionId: 11, subrowId: 0, label: "Body", max: 20000 },
    ],
    rows: [
      { sheet: "1", name: "Ada Quill", earned: 17500, possible: 20000, settled: true, note: "", studentId: 1, candidates: [] },
      { sheet: "2", name: "10043", earned: 9000, possible: 20000, settled: false, note: "No: 1 question not settled", studentId: 2, candidates: [] },
      { sheet: "3", name: "", earned: 20000, possible: 20000, settled: true, note: "", studentId: null, candidates: [] },
    ],
  }),
  answer_sheet_existing: ({ assignmentId, criterionId, subrowId }) =>
    db.scores.filter((x: Any) => x.a === assignmentId && x.c === criterionId && x.sub === subrowId && x.score != null).map((x: Any) => x.s),
  answer_sheet_apply: ({ assignmentId, criterionId, subrowId, picks }) => {
    const max = criterionId === 11 ? 20000 : 5000;
    for (const p of picks) {
      const r = upsert(assignmentId, p.studentId, criterionId, subrowId);
      r.levelId = null;
      r.score = Math.floor((2 * p.earned * max + p.possible) / (2 * p.possible));
    }
    return picks.length;
  },
  export_annotated: ({ author }) => {
    if (!String(author).trim()) throw "Set your name in Settings and privacy first. It is shown on each comment and change.";
    return { files: ["Ada Park - essay (annotated).docx"], skipped: ["Ben Ortiz: no Word file"], comments: 7, changes: 2, fixesSkipped: 1 };
  },
  feedback_paragraph: () => "What worked: Introduction (Thesis).\nWhat was lacking: Body: Thin support.",
  grade_set_comment: ({ assignmentId, studentId, criterionId, subrowId, text }) => { upsert(assignmentId, studentId, criterionId, subrowId).comment = text; },
  grade_set_additional: ({ assignmentId, studentId, text }) => { db.notes[`${assignmentId}:${studentId}`] = text; },
  comment_list: () => db.comments,
  assignment_comments: () => db.own,
  comment_catalog: () => [],
  comment_palette_map: () => ({}),
  comment_use: ({ id }) => { const c = db.comments.find((x: Any) => x.id === id); c.uses++; return c.text; },
  comment_save: ({ comment }) => { if (comment.id == null) { comment.id = db.comments.length + 1; db.comments.push(comment); } else db.comments = db.comments.map((c: Any) => (c.id === comment.id ? comment : c)); return comment; },
  comment_duplicates: () => [{ a: 2, b: 3, similarity: 90 }],
  comment_history: () => [],
  profile_list: () => [
    { id: "canvas", name: "Canvas", description: "Canvas gradebook columns.", columnHint: "Use the column heading from a Canvas export." },
    { id: "moodle", name: "Moodle", description: "Moodle import with feedback.", columnHint: "Any heading works." },
  ],
  apa_palette: () => [
    { code: "apa-amp", title: "Ampersand in narrative citations", text: "In a narrative citation, write \"and\" between the authors; use \"&\" only inside parentheses.", tags: ["citations"] },
    { code: "apa-missing-ref", title: "Citation missing from references", text: "Every source you cite in the text needs an entry in the reference list.", tags: ["references"] },
  ],
  "plugin:dialog|open": () => "C:/Grading/Sample grading workbook.xlsx",
  workbook_sheets: () => [
    { name: "Rubric", rows: 5, headers: ["Criterion", "Part", "Max Pts", "Rating", "Points", "Descriptor"], kind: "rubric",
      mapping: { criterion: 0, subrow: 1, max: 2, level: 3, score: 4, description: 5 },
      preview: [["Introduction", "A. Attention getter", "5", "Strong", "5", "Vivid."], ["", "", "", "Weak", "2.5", "Generic."]] },
    { name: "Canned comments", rows: 12, headers: ["Code", "Text", "Criterion", "Level"], kind: "comments", mapping: { criterion: 2, subrow: null, max: null, level: 3, score: null, description: null }, preview: [] },
    { name: "Notes", rows: 2, headers: ["Anything"], kind: "", mapping: { criterion: null, subrow: null, max: null, level: null, score: null, description: null }, preview: [] },
  ],
  workbook_import: () => ({ rubricId: 1, criteria: 2, levels: 7, comments: 12 }),
  apa_review: () => [
    { rule: "cite.missing-reference", severity: "error", paragraph: 1, start: 59, end: 77, message: "Hale et al. (2019) is cited but has no entry in the reference list.", palette_code: "apa-missing-ref" },
    { rule: "cite.quote-locator", severity: "warning", paragraph: 2, start: 39, end: 52, message: "A direct quotation needs a page or paragraph number.", palette_code: null },
    { rule: "refs.uncited", severity: "warning", paragraph: null, start: null, end: null, message: "Walker (2017) is in the reference list but is not cited in the text.", palette_code: null },
  ],
};

const callbacks: ((x: Any) => void)[] = [];
const listeners: { event: string; handler: number }[] = [];
function emit(event: string, payload: Any) {
  for (const l of listeners) if (l.event === event) callbacks[l.handler]?.({ event, payload, id: 0 });
}
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const aiStatus = () => ({ present: db.aiPresent, name: "Qwen3.5 4B", file: "Qwen3.5-4B-Q4_K_M.gguf", size: 2740937888, licence: "Apache 2.0", page: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/blob/e87f176479d0855a907a41277aca2f8ee7a09523/Qwen3.5-4B-Q4_K_M.gguf", downloading: false, downloaded: 0, download: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/e87f176479d0855a907a41277aca2f8ee7a09523/Qwen3.5-4B-Q4_K_M.gguf", sha256: "00fe7986" });
Object.assign(handlers, {
  "plugin:event|listen": ({ event, handler }: Any) => { listeners.push({ event, handler }); return listeners.length; },
  "plugin:event|unlisten": () => undefined,
  ai_status: aiStatus,
  ai_open_page: () => undefined,
  ai_download: async () => { db.aiPresent = true; return aiStatus(); },
  ai_download_cancel: () => undefined,
  ai_import: async () => { for (const p of [10, 50, 90]) { emit("ai-progress", `Checking and copying the model (${p}%)`); await wait(150); } db.aiPresent = true; return aiStatus(); },
  ai_remove: () => { db.aiPresent = false; return aiStatus(); },
  ai_cancel: () => undefined,
  ai_suggest: async () => {
    for (const t of ["Loading the model", "Reading (40%)", "Writing (16 words so far)"]) { emit("ai-progress", t); await wait(200); }
    return { clipped: false, suggestions: [
      { criterionId: 10, subrowId: 100, levelId: 1001, reason: "The opening question is clear but only loosely tied to sleep and memory.", missing: "" },
      { criterionId: 10, subrowId: 101, levelId: 1011, reason: "The thesis is spread over two sentences and never states the claim plainly.", missing: "A one-sentence thesis" },
      { criterionId: 11, subrowId: 0, levelId: null, reason: "The body is not in the file shown.", missing: "The body of the outline" },
    ] };
  },
  ai_feedback: async () => { emit("ai-progress", "Writing"); await wait(300); return "Your opening question caught attention, though it could connect more directly to your topic. Your thesis needs to be one clear sentence that states your claim. Revise the introduction so the question leads straight into that sentence."; },
});

(window as Any).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => undefined };
(window as Any).__TAURI_INTERNALS__ = {
  invoke: async (cmd: string, args: Any) => {
    const f = handlers[cmd];
    if (!f) throw `The preview has no stand-in for ${cmd}.`;
    return structuredClone(await f(args ?? {}));
  },
  transformCallback: (fn: (x: Any) => void) => {
    const id = callbacks.length;
    callbacks.push(fn);
    return id;
  },
  convertFileSrc: (p: string) => p,
};
