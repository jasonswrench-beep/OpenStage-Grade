# OpenStage Grade

A local-only desktop grading app (rubrics, comment library, PDF forms, LMS grade CSVs, APA 7 review). Apache 2.0. The design is the
OpenStage Grade Specification (Jason's file, 2026-12-07, kept outside the repository); anything not in it is agreed with Jason first.

## Non-negotiable rules

### Student data never leaves the computer

- No network code in grading features: no HTTP crate, no fetch, no telemetry, no crash upload. The CSP allows only the app itself.
- An optional local AI model may be downloaded once at the user's request (Phase 3); that download sends no student or course data.
- Real student papers are never committed, bundled or uploaded. `test-data/private/` is ignored; public tests use synthetic papers only.
- Library comments are inserted byte for byte as stored. Never trim, reword or normalise them.
- Student originals are copied into the course folder and never edited.

### Accessibility

- Every control works by keyboard in reading order; dialogs close with Escape and return focus.
- Status is never shown by colour alone. Text meets contrast in light and dark. Works at 200 percent.
- Exported PDF forms are always tagged.

### Architecture

- Tauri: Rust shell, TypeScript page, no framework. Rust holds data, scoring, file reading and exports; the page is the interface.
- Scores are whole numbers in thousandths of a point (`score.rs`); never floats.
- The project file carries `PRAGMA user_version`; bump `FORMAT_VERSION` and add a migration step for any schema change.

### Licensing

Permissive licences only (MIT, BSD, Apache 2.0, ISC). GPL and AGPL are refused. Record anything adopted in `NOTICE`.

## Commits and releases

- Commit as `jasonswrench-beep <324576087+jasonswrench-beep@users.noreply.github.com>` (set in this repository's git config); check before
  every commit.
- No `Co-Authored-By` lines and no "Generated with" lines in any commit, tag or pull request.
- Commit everything and tag before building any installer; never sign an untagged build.

## Working style

- Explain changes in plain language. No em dashes in prose written for this project.
- When a decision could reasonably go either way, ask rather than pick silently.
