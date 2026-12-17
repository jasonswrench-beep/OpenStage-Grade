// SPDX-License-Identifier: Apache-2.0
// Typed calls into the Rust side. Every call stays on this computer (Tauri's local IPC).

import { invoke } from "@tauri-apps/api/core";

export type Milli = number;

export interface CourseInfo { name: string; dir: string; syncWarning: SyncWarning | null; locked: boolean; leftBehind: string[] }
/** The error a locked course gives when opened without its passphrase (crypto.rs NEEDS_PASSPHRASE). */
export const NEEDS_PASSPHRASE = "This course is locked. Enter its passphrase to open it.";
export interface SyncWarning { service: string; message: string }
/** What one student's grading has and lacks (ready.rs). `marks` is null for a file that cannot carry comments, such as a recording. */
export interface ReadyRow { studentId: number; scored: boolean; unscored: string[]; noFinal: boolean; papers: { workId: number; marks: number | null; unread: number }[]; said: { place: string; text: string }[] }
export interface Level { id: number | null; label: string; score: Milli; description: string }
export interface Subrow { id: number | null; letter: string; title: string; max: Milli; levels: Level[] }
export interface Criterion { id: number | null; title: string; description: string; max: Milli; weight: Milli | null; levels: Level[]; subrows: Subrow[] }
export interface Rubric { id: number | null; name: string; weighted: boolean; criteria: Criterion[] }
export interface RubricSummary { id: number; name: string; criteria: number; max: Milli; weighted: boolean }
export interface Assignment { id: number; name: string; rubricId: number | null; rounding: string; decimals: number; lmsColumn: string; blind: boolean; dual: boolean; dualUse: string; style: string; apaAbstract: boolean; apaRunningHead: boolean;
  /** Parts of the style left out of the review (ids from STYLE_PARTS), and whether each source is followed by an annotation. */
  checksOff: string[]; annotated: boolean }
/** The styles an assignment can have, with the subject of their built-in comments. Chicago and Turabian come in both citation systems. */
/** The parts of a style an assignment can check or leave out. */
export const STYLE_PARTS: { id: string; label: string; detail: string }[] = [
  { id: "references", label: "References", detail: "how each source is written, the order of the list, links and DOIs" },
  { id: "citations", label: "Citations and quotations", detail: "their form, and matching them to the list" },
  { id: "layout", label: "Page layout", detail: "font, spacing, margins, indents, headings and page header" },
  { id: "title", label: "Title page and abstract", detail: "what they give and where" },
  { id: "numbers", label: "Numbers and dashes", detail: "numbers that open a sentence, and ranges" },
];
export const STYLES: { id: string; label: string; subject: string | null }[] = [
  { id: "apa7", label: "APA 7, student paper", subject: "APA Style" },
  { id: "apa7pro", label: "APA 7, professional paper", subject: "APA Style" },
  { id: "mla9", label: "MLA 9", subject: "MLA Style" },
  { id: "chicago18", label: "Chicago 18, notes and bibliography", subject: "Chicago Style" },
  { id: "chicago18ad", label: "Chicago 18, author-date", subject: "Chicago Style" },
  { id: "turabian10", label: "Turabian 10, notes and bibliography", subject: "Turabian" },
  { id: "turabian10ad", label: "Turabian 10, author-date", subject: "Turabian" },
  { id: "none", label: "None", subject: null },
];
export interface Student {
  id: number | null; name: string; sortName: string; firstName: string; lastName: string;
  sisId: string; email: string; username: string; lmsId: string; section: string;
}
export interface WorkFile { id: number; assignmentId: number; studentId: number; originalName: string; path: string }
/** A paper found in picked files, folders or .zip files, not yet added. `label` is what the instructor sees. */
export interface Incoming { path: string; entry: string | null; label: string }
export interface QuickResult { course: CourseInfo; assignmentId: number; papers: number; students: number; skipped: string[] }
export interface Para {
  text: string; style: string | null; headingLevel: number | null; alignment: string | null;
  firstLineIndentTwips: number | null; hangingIndentTwips: number | null; lineSpacing: number | null;
  font: string | null; fontSizePt: number | null; bold: boolean | null; italic: boolean | null;
}
/** A comment or edit on a span of one paragraph of a Word paper. `replacement` null: a comment alone; empty: a deletion. */
export interface Mark {
  id: number | null; workFileId: number; paragraph: number; start: number; end: number;
  quote: string; note: string; replacement: string | null; commentId: number | null;
}
export type View =
  | { kind: "text"; paragraphs: Para[]; formatted: boolean }
  | { kind: "file"; path: string; mime: string }
  | { kind: "data"; data: string; mime: string }
  | { kind: "stream"; token: string; mime: string }
  | { kind: "unsupported"; message: string };
/** One line of words on a page of a copy without names. Its place is a share of the page; `paragraph` is -1 when it is in none. */
export interface CleanLine { text: string; paragraph: number; x: number; y: number; w: number; h: number }
/** One page of a copy without names: its size in points, its picture (with that size in pixels) and its words. */
export interface CleanPage { width: number; height: number; across: number; down: number; picture: boolean; jpeg: string; lines: CleanLine[] }
/** Where a mark stands on a page of the paper: boxes as shares of the page, from its top left. */
export interface Place { markId: number; page: number; boxes: [number, number, number, number][] }
export interface ScoreRow { criterionId: number; subrowId: number; levelId: number | null; score: Milli | null; comment: string; liberalLevelId: number | null; liberalScore: Milli | null }
export interface CriterionResult { score: Milli | null; complete: boolean }
export interface Total { criteria: CriterionResult[]; value: Milli; possible: Milli; weighted: boolean; complete: boolean }
/** Column numbers (0-based) on a workbook's rubric sheet. */
export interface RubricMapping { criterion: number | null; subrow: number | null; max: number | null; level: number | null; score: number | null; description: number | null }
export interface SheetInfo { name: string; rows: number; headers: string[]; preview: string[][]; kind: string; mapping: RubricMapping }
/** One table found in a rubric file. */
export interface RubricSource { name: string; rows: number }
/** What a table in a rubric file reads as: the rubric, the layout found, and notes on anything guessed. */
export interface RubricReading { rubric: Rubric; layout: "grid" | "rows"; notes: string[] }
export interface OtherCourse { course: string; dir: string; rubrics: RubricSummary[] }
export interface WorkbookReport { rubricId: number | null; criteria: number; levels: number; comments: number }
/** Dual scoring: both reads and which one goes to the gradebook ("strict", "liberal" or "final"). */
export interface DualTotals { strict: Total; liberal: Total; useRead: string; useDefault: boolean; finalScore: Milli | null }
export interface GradeSheet { assignmentId: number; studentId: number; rows: ScoreRow[]; additional: string; total: Total | null; dual: DualTotals | null }
export interface OverviewRow { studentId: number; name: string; files: number; scoredRows: number; total: Total | null }
export interface Comment {
  id: number | null; code: string; title: string; text: string; criterionId: number | null; levelId: number | null; tags: string; uses: number;
  /** Built-in catalog comments only: the catalog ID (never shown to students), subject, section, and whether the course changed it. */
  catalogId?: string | null; subject?: string; section?: string; edited?: boolean; updateWaiting?: boolean;
  /** A comment kept with one assignment (null or absent: the library), and the part of its criterion it goes with. */
  assignmentId?: number | null; subrowId?: number | null;
}
export interface OtherAssignments { course: string; dir: string; assignments: { id: number; name: string; rubric: string | null; comments: number }[] }
/** Comments copied to an assignment; skipped as already there; left without their rubric row; left without their shortcut. */
export interface CommentsCopied { copied: number; skipped: number; untied: number; noCode: number }
export interface CatalogSubject { name: string; pending: string | null; sections: { name: string; ids: string[] }[] }
export interface CommentVersion { id: number; text: string; saved: string }
export interface Mapping {
  name: number | null; firstName: number | null; lastName: number | null; sisId: number | null;
  email: number | null; username: number | null; lmsId: number | null; section: number | null;
}
export interface Preview { headers: string[]; sample: string[][]; rows: number; mapping: Mapping }
export interface Profile { id: string; name: string; description: string; columnHint: string }
export interface ExportReport { path: string; rows: number; unscored: string[]; incomplete: string[]; missingIds: string[] }
export interface AnswerProposal { sheet: string; name: string; earned: number; possible: number; settled: boolean; note: string; studentId: number | null; candidates: number[] }
export interface ScoreTarget { criterionId: number; subrowId: number; label: string; max: number }
export interface AnswerPreview { rows: AnswerProposal[]; targets: ScoreTarget[] }
export interface AnnotatedReport { files: string[]; skipped: string[]; comments: number; changes: number; fixesSkipped: number; apaHeld: number }
export interface Finding { rule: string; severity: "error" | "warning" | "note"; paragraph: number | null; start: number | null; end: number | null; message: string; palette_code: string | null }
/** A grammar suggestion: a passage, what may be wrong, and a correction, a Grammar comment or both. Offsets count characters. */
export interface Suggested { rule: string; paragraph: number; start: number; end: number; quote: string; message: string; fix: { start: number; end: number; quote: string; replacement: string } | null; catalogId: string | null; commentId: number | null; note: string | null }
/** A check the grammar check runs: words to look for, and the library comment it suggests. Built-in ones can be switched off, not deleted. */
export interface Check { id: number | null; kind: string; words: string; commentId: number | null; builtin: string | null; enabled: boolean }
/** A writing pattern: one of the nine that come with Grade (switch off only), or one of the course's own with its advice for the student. */
export interface Pattern { id: number | null; builtin: string | null; words: string; advice: string; enabled: boolean }
/** What a check looks for, worded as in the comments template's Look for column. */
export const CHECK_KINDS: { id: string; label: string }[] = [
  { id: "starts", label: "Sentence starts with" },
  { id: "starts-verb", label: "Sentence starts with, then a verb" },
  { id: "ends", label: "Sentence ends with" },
  { id: "phrase", label: "Word or phrase" },
];
export interface PaletteComment { code: string; title: string; text: string; tags: string[] }

export const api = {
  courseCreate: (dir: string, name: string) => invoke<CourseInfo>("course_create", { dir, name }),
  courseOpen: (dir: string, passphrase: string | null = null) => invoke<CourseInfo>("course_open", { dir, passphrase }),
  courseLock: (passphrase: string) => invoke<CourseInfo>("course_lock", { passphrase }),
  courseChangePassphrase: (old: string, newPassphrase: string) => invoke<void>("course_change_passphrase", { old, new: newPassphrase }),
  courseRemoveLock: (passphrase: string) => invoke<CourseInfo>("course_remove_lock", { passphrase }),
  courseClose: () => invoke<void>("course_close"),
  courseInfo: () => invoke<CourseInfo | null>("course_info"),
  courseRename: (name: string) => invoke<void>("course_rename", { name }),

  rubricList: () => invoke<RubricSummary[]>("rubric_list"),
  rubricGet: (id: number) => invoke<Rubric>("rubric_get", { id }),
  rubricSave: (rubric: Rubric) => invoke<Rubric>("rubric_save", { rubric }),
  rubricDuplicate: (id: number, name: string) => invoke<Rubric>("rubric_duplicate", { id, name }),
  rubricDelete: (id: number) => invoke<void>("rubric_delete", { id }),
  rubricOtherCourse: (path: string) => invoke<OtherCourse>("rubric_other_course", { path }),
  rubricCopyFrom: (path: string, ids: number[]) => invoke<Rubric[]>("rubric_copy_from", { path, ids }),
  rubricExportXlsx: (id: number, path: string) => invoke<void>("rubric_export_xlsx", { id, path }),
  rubricFileTables: (path: string) => invoke<RubricSource[]>("rubric_file_tables", { path }),
  rubricFileRead: (path: string, index: number, transpose: boolean, name: string) => invoke<RubricReading>("rubric_file_read", { path, index, transpose, name }),

  assignmentList: () => invoke<Assignment[]>("assignment_list"),
  assignmentCreate: (name: string, rubricId: number | null) => invoke<Assignment>("assignment_create", { name, rubricId }),
  assignmentUpdate: (assignment: Assignment) => invoke<Assignment>("assignment_update", { assignment }),
  assignmentDelete: (id: number) => invoke<void>("assignment_delete", { id }),
  /** The assignments of the course in folder `path`, or of this course when null. */
  assignmentOtherCourse: (path: string | null) => invoke<OtherAssignments>("assignment_other_course", { path }),
  assignmentCopyFrom: (path: string, ids: number[]) => invoke<Assignment[]>("assignment_copy_from", { path, ids }),
  assignmentComments: (assignmentId: number) => invoke<Comment[]>("assignment_comments", { assignmentId }),
  assignmentCommentsCopy: (path: string | null, from: number, to: number) => invoke<CommentsCopied>("assignment_comments_copy", { path, from, to }),
  commentMove: (id: number, up: boolean) => invoke<void>("comment_move", { id, up }),

  studentList: () => invoke<Student[]>("student_list"),
  studentSave: (student: Student) => invoke<number>("student_save", { student }),
  studentDelete: (id: number) => invoke<void>("student_delete", { id }),
  rosterPreview: (path: string) => invoke<Preview>("roster_preview", { path }),
  rosterImport: (path: string, mapping: Mapping) => invoke<number>("roster_import", { path, mapping }),

  workList: (assignmentId: number) => invoke<WorkFile[]>("work_list", { assignmentId }),
  workAdd: (assignmentId: number, studentId: number, paths: string[]) => invoke<WorkFile[]>("work_add", { assignmentId, studentId, paths }),
  /** Files, folders or .zip downloads; papers are matched to students by the names in them. */
  workMatch: (assignmentId: number, paths: string[]) => invoke<{ matched: WorkFile[]; unmatched: Incoming[]; names: string[]; skipped: string[] }>("work_match", { assignmentId, paths }),
  workAddIncoming: (assignmentId: number, studentId: number, items: Incoming[]) => invoke<WorkFile[]>("work_add_incoming", { assignmentId, studentId, items }),
  workMove: (id: number, studentId: number) => invoke<WorkFile>("work_move", { id, studentId }),
  workRemove: (id: number) => invoke<void>("work_remove", { id }),
  /** No roster: each paper becomes a student, labelled from its file name (or the name a learning management system gave it). */
  workAddAsStudents: (assignmentId: number, paths: string[]) => invoke<{ papers: number; students: number; skipped: string[] }>("work_add_as_students", { assignmentId, paths }),
  /** Quick grade: a course in Documents/OpenStage Grade with one assignment and a student for each paper (no roster needed). */
  quickGrade: (paths: string[]) => invoke<QuickResult>("quick_grade", { paths }),
  workView: (id: number) => invoke<View>("work_view", { id }),
  /** A file's text as the checks read it. For a PDF, worked out from where the words stand on its pages. */
  workText: (workId: number) => invoke<Para[]>("work_text", { workId }),
  /** How many sources were found in an annotated bibliography. */
  workSources: (workId: number) => invoke<number>("work_sources", { workId }),
  markList: (workId: number) => invoke<Mark[]>("mark_list", { workId }),
  markSave: (mark: Mark) => invoke<Mark>("mark_save", { mark }),
  markDelete: (id: number) => invoke<void>("mark_delete", { id }),
  /** The words the instructor chose to cover on a paper while names are hidden. */
  /** The style check's comments for one paper, each on its words, and how many are on it already or cannot go on it. Nothing is changed. */
  styleComments: (workId: number) => invoke<{ marks: Mark[]; already: number; rest: number }>("style_comments", { workId }),
  /** Puts several comments on one paper, all or none. Returns them as saved. */
  marksPut: (workId: number, marks: Mark[]) => invoke<Mark[]>("marks_put", { workId, marks }),
  /** Takes back comments put on together, except any changed since. Returns how many. */
  marksTakeBack: (marks: Mark[]) => invoke<number>("marks_take_back", { marks }),
  /** The paper is on the screen with its comments, so those put on with the whole class's count as seen. */
  marksSeen: (workId: number) => invoke<void>("marks_seen", { workId }),
  /** What is unfinished for each student of an assignment. */
  readyCheck: (assignmentId: number) => invoke<ReadyRow[]>("ready_check", { assignmentId }),
  hiddenWords: (workId: number) => invoke<string[]>("hidden_words", { workId }),
  hiddenWordsAdd: (workId: number, words: string) => invoke<string[]>("hidden_words_add", { workId, words }),
  hiddenWordsUndo: (workId: number) => invoke<string[]>("hidden_words_undo", { workId }),

  gradeGet: (assignmentId: number, studentId: number) => invoke<GradeSheet>("grade_get", { assignmentId, studentId }),
  gradeSetScore: (assignmentId: number, studentId: number, criterionId: number, subrowId: number, levelId: number | null, score: Milli | null) =>
    invoke<GradeSheet>("grade_set_score", { assignmentId, studentId, criterionId, subrowId, levelId, score }),
  gradeSetComment: (assignmentId: number, studentId: number, criterionId: number, subrowId: number, text: string) =>
    invoke<void>("grade_set_comment", { assignmentId, studentId, criterionId, subrowId, text }),
  gradeSetAdditional: (assignmentId: number, studentId: number, text: string) => invoke<void>("grade_set_additional", { assignmentId, studentId, text }),
  gradeSetLiberal: (assignmentId: number, studentId: number, criterionId: number, subrowId: number, levelId: number | null, score: Milli | null) =>
    invoke<GradeSheet>("grade_set_liberal", { assignmentId, studentId, criterionId, subrowId, levelId, score }),
  /** useRead: "strict", "liberal", "final", or null to follow the assignment. */
  gradeSetRead: (assignmentId: number, studentId: number, useRead: string | null, finalScore: Milli | null) =>
    invoke<GradeSheet>("grade_set_read", { assignmentId, studentId, useRead, finalScore }),
  workbookSheets: (path: string) => invoke<SheetInfo[]>("workbook_sheets", { path }),
  workbookImport: (path: string, rubricSheet: string | null, mapping: RubricMapping | null, rubricName: string, commentSheet: string | null) =>
    invoke<WorkbookReport>("workbook_import", { path, rubricSheet, mapping, rubricName, commentSheet }),
  answerSheetPreview: (assignmentId: number, path: string) => invoke<AnswerPreview>("answer_sheet_preview", { assignmentId, path }),
  answerSheetExisting: (assignmentId: number, criterionId: number, subrowId: number) =>
    invoke<number[]>("answer_sheet_existing", { assignmentId, criterionId, subrowId }),
  answerSheetApply: (assignmentId: number, criterionId: number, subrowId: number, picks: { studentId: number; earned: number; possible: number }[]) =>
    invoke<number>("answer_sheet_apply", { assignmentId, criterionId, subrowId, picks }),
  feedbackParagraph: (assignmentId: number, studentId: number) => invoke<string>("feedback_paragraph", { assignmentId, studentId }),
  overview: (assignmentId: number) => invoke<OverviewRow[]>("overview", { assignmentId }),

  /** The library, without the comments kept with an assignment. */
  commentList: () => invoke<Comment[]>("comment_list"),
  commentSave: (comment: Comment) => invoke<Comment>("comment_save", { comment }),
  commentDelete: (id: number) => invoke<void>("comment_delete", { id }),
  commentUse: (id: number) => invoke<string>("comment_use", { id }),
  commentHistory: (id: number) => invoke<CommentVersion[]>("comment_history", { id }),
  commentRestore: (id: number, versionId: number) => invoke<Comment>("comment_restore", { id, versionId }),
  commentDuplicates: () => invoke<{ a: number; b: number; similarity: number }[]>("comment_duplicates"),
  commentImport: (path: string, assignmentId: number | null = null) => invoke<{ comments: number; checks: number }>("comment_import", { path, assignmentId }),
  checkList: () => invoke<Check[]>("check_list"),
  checkSave: (check: Check) => invoke<Check>("check_save", { check }),
  checkDelete: (id: number) => invoke<void>("check_delete", { id }),
  /** The opening Grade puts before the advice in every pattern comment, and the patterns: the nine, then the course's own. */
  patternList: () => invoke<[string, Pattern[]]>("pattern_list"),
  patternSave: (pattern: Pattern) => invoke<Pattern>("pattern_save", { pattern }),
  patternDelete: (id: number) => invoke<void>("pattern_delete", { id }),
  commentCatalog: () => invoke<CatalogSubject[]>("comment_catalog"),
  commentPaletteMap: () => invoke<Record<string, string>>("comment_palette_map"),
  commentCatalogRestore: (id: number) => invoke<Comment>("comment_catalog_restore", { id }),
  commentCatalogKeep: (id: number) => invoke<Comment>("comment_catalog_keep", { id }),
  sampleFile: (kind: "comments" | "rubric", path: string) => invoke<void>("sample_file", { kind, path }),
  commentExport: (path: string) => invoke<number>("comment_export", { path }),

  profileList: () => invoke<Profile[]>("profile_list"),
  exportGrades: (assignmentId: number, profileId: string, column: string, path: string) =>
    invoke<ExportReport>("export_grades", { assignmentId, profileId, column, path }),
  exportSummary: (assignmentId: number, path: string) => invoke<void>("export_summary", { assignmentId, path }),
  exportForms: (assignmentId: number, folder: string, combined: boolean, studentIds: number[] | null) =>
    invoke<{ files: string[] }>("export_forms", { assignmentId, folder, combined, studentIds }),
  /** One graded paper as one PDF: the paper with its comments and edits, the grading form and the note to the student. */
  /** The graded PDF of one paper of a class, into `folder` under the student's name. Returns the file's name. */
  exportGradedClass: (workId: number, folder: string, places: Place[] | null) => invoke<string>("export_graded_class", { workId, folder, places }),
  exportGraded: (workId: number, path: string, places: Place[] | null) => invoke<void>("export_graded", { workId, path, places }),
  /** Writes a copy of one paper without names into a folder, named by the student's code: its cleaned pages, or its words alone when it has
   * no pages. Returns the code and the file's name. */
  saveWithoutNames: (workId: number, folder: string, pages: CleanPage[], words: string[]) => invoke<{ code: string; file: string }>("save_without_names", { workId, folder, pages, words }),
  /** The paper's own pages as a PDF: the file itself, or pages made by Word on this computer. */
  workPages: (workId: number) => invoke<ArrayBuffer>("work_pages", { workId }),
  /** Gets those pages ready ahead of time. */
  workPagesReady: (workId: number) => invoke<void>("work_pages_ready", { workId }),
  exportAnnotated: (assignmentId: number, folder: string, author: string, includeApa: boolean, studentIds: number[] | null) =>
    invoke<AnnotatedReport>("export_annotated", { assignmentId, folder, author, includeApa, studentIds }),

  apaReview: (workId: number) => invoke<Finding[]>("apa_review", { workId }),
  mlaReview: (workId: number) => invoke<Finding[]>("mla_review", { workId }),
  /** The Chicago 18 and Turabian 10 reviews, in the citation system the assignment's style names. */
  chicagoReview: (workId: number) => invoke<Finding[]>("chicago_review", { workId }),
  turabianReview: (workId: number) => invoke<Finding[]>("turabian_review", { workId }),
  grammarCheck: (workId: number) => invoke<Suggested[]>("grammar_check", { workId }),
  /** Writing patterns commonly associated with AI writing and AI editing. Not an AI detector: patterns suggest, never show, AI use. */
  patternsCheck: (workId: number) => invoke<Suggested[]>("patterns_check", { workId }),
  grammarDismiss: (workId: number, s: Suggested, on: boolean) => invoke<void>("grammar_dismiss", { workId, rule: s.rule, paragraph: s.paragraph, start: s.start, end: s.end, on }),
  apaPalette: () => invoke<PaletteComment[]>("apa_palette"),

  blindCodes: (assignmentId: number) => invoke<{ studentId: number; code: string }[]>("blind_codes", { assignmentId }),
  /** A dated copy of the whole course in a new folder inside `folder`. */
  courseBackup: (folder: string, stamp: string) => invoke<{ path: string; files: number }>("course_backup", { folder, stamp }),
  courseLastBackup: () => invoke<{ when: string; folder: string | null }>("course_last_backup"),
  syncService: (folder: string) => invoke<string | null>("sync_service", { folder }),
  coursePurge: (confirmName: string) => invoke<number>("course_purge", { confirmName }),

  privacyStatus: () => invoke<{ localOnly: boolean; syncWarning: SyncWarning | null }>("privacy_status"),
};
