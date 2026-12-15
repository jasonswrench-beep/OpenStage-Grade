# OpenStage Grade

A free desktop app for rubric-based grading of student work. Every file, score and comment stays on the instructor's own computer.

An instructor builds a rubric, loads student work, picks a scored level for each criterion, inserts comments from a personal library, and
exports feedback and grades. It covers papers, speeches, outlines, case analyses and similar assignments graded against a rubric. It does not
host courses, collect submissions or connect to any learning management system: grades leave the app only as files the instructor exports
and uploads by hand.

## Privacy

- The grading features make no network calls, and the window may connect only to the app itself. The one network use is the
  optional AI model download, started only from Settings; it fetches one pinned file and sends no student or course data.
- No telemetry, crash upload or background sync.
- A "Local only" badge is always in the status bar.
- The app warns when a course folder is inside a folder a cloud service syncs.
- Exports go only to a folder the instructor picks.

FERPA compliance also depends on institutional policy and on how exported files are handled afterward. The app commits to a local-only
design, not to legal certification.

## What is here

Release history is in `CHANGELOG.md`.

Phase 1:

- Courses as folders: one SQLite project file (`course.osgrade`) plus an `originals` folder of student files, which are never edited.
  Every change is saved at once.
- Rubric builder: criteria, lettered sub-rows, maximum points, levels with scores and descriptions, optional percentage weights.
- Roster import from CSV, including gradebook exports, with a column mapping step.
- Student work: .docx, .pdf, .txt, .md and images, matched to students by file name.
- Comment library: comments inserted exactly as stored, shortcut codes (type `/code`), tags, usage counts, near-duplicate flags, version
  history, CSV import and export.
- Keyboard-first grading screen with the work, the rubric and the comments side by side.
- Tagged PDF grading forms from a template file (`templates/grading-form.json`).
- Grade CSV for Canvas, D2L Brightspace, Blackboard and Moodle, from profile files (`profiles/`).
- Class summary as CSV or tagged PDF.
- Comment library import and export as CSV, Excel or Word.
- Comments kept with an assignment, beside its rubric rows, and copying an assignment with its rubric and comments from another course
  (never students or their work).
- Styles followed in part: each assignment chooses what its style check looks at, and an annotated bibliography's sources are told from
  the notes on them. The checks read Word, PDF, text and Markdown papers; page layout is checked in Word papers only.
- Style check: each assignment has a style (APA 7 student or professional paper, MLA 9, Chicago 18 or Turabian 10 in notes and
  bibliography or author-date, None). Each has an automatic review: APA 7 (`crates/apa7`), MLA 9 (`crates/mla9`), Chicago 18
  (`crates/chicago18`) and Turabian 10 (`crates/turabian10`). The Chicago and Turabian engines read the paper the same way (the shared
  `chicago18::detect` layer, which also reads Word footnotes and endnotes) and apply each manual's own rules, thresholds and sections.
  Each finding offers a built-in comment that names the section of the style manual to look up. Comments for the other styles are
  hidden while grading.
- Grammar check: suggestions found on this computer, each with a correction, a built-in Grammar comment or both, to accept or dismiss one by one.
  `templates/grammar-map.csv` lists the rules it uses and the comment each goes with. It also runs checks of words to look for
  (a sentence that starts with "This" and a verb, or ends with "it", and the course's own), each offering a library comment; they
  are listed on the Comments page and can come from a comments file's Look for and Words columns.
- Writing patterns (`src-tauri/src/patterns.rs`): passages written in ways commonly associated with AI writing and AI editing, such as
  chat-tool leftovers, stock phrases, claims about research with no citation, and sentences all the same length. It is not an AI
  detector: a pattern can suggest possible AI use but never shows it, there is no score, and it must not be used as evidence of
  academic dishonesty. Each passage comes with writing advice the instructor can put on the paper as a comment. On the Comments page
  the instructor can switch any of the nine patterns off, or add words of their own with their own advice; every comment still opens
  by saying the pattern does not show that AI was used.
- Comments and tracked edits on Word papers, right on the page: comments in a margin, edits in the text.

From Phase 2, already in:

- Blind grading: codes in place of names (and file names) while grading; exports use real names.
- Purge: removes all student data from a course, overwriting it in the project file.
- Dual scoring: a strict and a liberal read of every row, side by side, each totalled. The gradebook gets the read chosen for the
  assignment, or per student, or a final score typed by hand.
- Feedback paragraph: "what worked" and "what was lacking", built from the chosen levels and added to Additional comments for editing.
- Grading workbook import: a rubric from one sheet (one row per level, columns mapped on import) and canned comments from another.
- Course lock (encryption at rest): a passphrase seals each piece of student data in the project file and each student file with
  AES-256-GCM, under a course key that Argon2id derives the passphrase key for. A forgotten passphrase cannot be recovered. Exports are
  not encrypted.
- Annotated Word copies: a copy of each student's Word file with the rubric feedback as Word comments at the start and, if chosen,
  the Style check findings (APA 7, MLA 9, Chicago 18 or Turabian 10) as comments on the exact text and the certain fixes as tracked changes, all under the author name from Settings.
  Rejecting every change gives back the student's text. The student's own file is never changed.

From Phase 3, already in:

- Answer-sheet scores from OpenAssess: the Scores sheet of its results workbook (or its scores CSV) goes into one rubric row, each
  sheet's Earned of Possible scaled to that row's maximum. Rows are matched by the name or student ID typed in OpenAssess's Name
  column; rows that match no one, more than one student, or a student another row also matches are settled in a review before
  anything is saved. Rows OpenAssess left unsettled are skipped unless chosen.
- Audio and video work: MP3, M4A, WAV, Ogg, FLAC, MP4 and WebM play in the grading screen (other codecs inside .mov or .mp4 may
  not). Alt+T pauses and starts a line such as "[02:15] " in Additional comments, for typed text or a library comment by code; a
  list of the timed comments jumps the player to each one. Alt+K plays or pauses, Alt+J and Alt+L go back and forward 5 seconds.
  In a locked course the file is unsealed into memory only and played through the app's own address, never written out.
- Local AI assist (optional, off until you turn it on). After you add the model file, the grading screen can suggest a level for
  each rubric row with a one-line reason and what the work seems to lack, and draft a feedback paragraph from the levels and
  comments you chose. Nothing is applied until you click it, and the draft goes into Additional comments only when you add it.
  The model is Qwen3.5 4B (Apache 2.0), the same file OpenStage Studio uses, run on the computer's processor by llama.cpp.
  "Download the model" in Settings fetches the 2.7 GB file once, using the operating system's own curl program, carries on from
  where it stopped if interrupted, and adds it only if its size and SHA-256 fingerprint match. A copy on a drive can be added
  instead with Add model file. Suggestions read Word, PDF, text and Markdown work, always whole: work longer than about 45,000
  words gets no suggestions.

## Building

Needs Node.js 22 or later and Rust. On Windows:

```
npm install
npm run tauri dev
```

Tests: `npm test` (interface logic) and `cargo test` in `src-tauri`, `crates/apa7`, `crates/mla9`, `crates/chicago18` and `crates/turabian10`. `src-tauri/tests/acceptance.rs`
holds the specification's acceptance tests, or says which test covers each one: among them a real process killed mid-grading,
and a check that the app has no network code.

`npm run e2e` runs the real Windows app through a grading session with synthetic students (keyboard grading, comments byte for
byte, comments and edits on the paper, Style check and Citations, audio, exports, force-quit, a locked course and purge). Build the debug app first with
`cargo build` in `src-tauri` from PowerShell. It opens the app on a second screen when there is one and deletes its course after.

The local AI engine (llama.cpp) is compiled from source, which also needs CMake, LLVM (for libclang) and the Visual Studio C++
build tools. Set `LIBCLANG_PATH` to LLVM's `bin` folder (for example `C:\Program Files\LLVM\bin`) and build from PowerShell or
a Developer prompt; the build fails under Git Bash. `src-tauri/.cargo/config.toml` links the C runtime statically so the app needs
no separate Visual C++ runtime. The test that runs a real model is ignored by default; run it with `GRADE_AI_MODEL` set to a
model file and `cargo test -- --ignored`.

On a Mac: install the Xcode command line tools, CMake and Node.js, then `npm run tauri build -- --bundles app,dmg`. Or use the
"Mac build" GitHub Actions workflow (`.github/workflows/mac-build.yml`): run by hand it tests and compiles on a Mac; on a release
tag it also makes the .dmg. The Mac settings and icon are in `src-tauri/tauri.conf.json` and `src-tauri/icons/`.

## Design

`design/` holds the graphics package: the app and course file icons, installer images, the 54 interface icons and five
illustrations the app uses, the palette with its measured contrast (`design/design/PALETTE.md`), mockups of every screen, and an
offline design preview (`design/OpenStage_Grade_Preview.html`). The app uses the coral A+ app icon on navy, the installer header
and sidebar images, the interface icons, illustrations and coral palette. The course file icon waits for a file-association feature. The
grading screen follows the mockups' layout: the work fills the window and a toolbar on the right opens one panel at a time.

## Test material

Real student papers are never committed, included in an installer, uploaded or used as shared sample data. Development with real papers
uses `test-data/private/`, which git ignores. Public test material is synthetic, written for the purpose, in `test-data/synthetic/`.

## Licence

Apache License 2.0. See LICENSE and NOTICE.
