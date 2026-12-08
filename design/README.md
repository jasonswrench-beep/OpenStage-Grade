# OpenStage Grade: revised design handoff

Version 2.1 · 8 December 2026 · Prepared for Jason S. Wrench

## Selected direction

The student’s work is the main workspace. A compact toolbar on the right opens one evaluation panel at a time: Rubric, Comments, APA 7, Citations, Feedback, or AI assist. All panels start closed. The document keeps its place when a panel opens, changes, or closes.

The app mark is a bold **A+**, drawn as vector shapes rather than a font. The official icon background is navy **#0C1A2E**, with coral **#F28C70** lettering and border. Coral on this navy measures **7.28:1**, exceeding the 7:1 AAA text-contrast threshold. This replaces the arch/check symbol that could resemble a padlock. The 16 and 32 pixel versions have separately tuned lettering and plus signs.

Coral **#F28C70** replaces the original gold accent. It appears in the app mark, course file icon, installer artwork, primary buttons, selected controls, and document highlights. Black text on the coral fill measures **8.76:1**. The neutral reading surfaces and semantic status colors remain available in both themes. The color comparison labels coral as the selected direction.

At 1400×900, the work viewer uses 1312 pixels of width with tools closed, about 94% of the workspace. Opening a tool gives the viewer 962 pixels, the tool 350 pixels, and the toolbar 88 pixels. Student work therefore keeps about 69% of the width with a tool open. The paper itself has a readable maximum width and generous margins.

The interaction takes its cue from the document-and-tools layout shown on page 15 of the supplied OpenStage Guide user guide. This is newly authored Grade interface code and artwork; the Guide screenshots and other suite marks are not redistributed in this package.

## Open the preview

Open **OpenStage_Grade_Preview.html** in a browser. It is a self-contained offline design prototype with no external assets or fonts. Select a tool on the right to open it. Select that tool again, use Close, or press Escape to close it. Ctrl+K opens the comment library search. The Course menu returns to assignment management and the other screens. Paper and Audio switch the work view. Text size is in the status bar.

The Preview button opens the design review controls for all eight application screens. These controls are hidden initially. Ctrl+Shift+D also toggles them. An example URL for capturing a panel state is `OpenStage_Grade_Preview.html?screen=grading&tool=rubric&theme=dark&review=0`.

## Screens and interaction notes

| Image set | What it demonstrates |
| --- | --- |
| 01 Welcome | Recent courses, new/open course actions, and a locked sample course. |
| 02 Assignment | Student status, 1 of 3 graded, missing-work handling, and export choices. |
| 03 Grading: paper | The default reading view. Tools are closed and the document occupies the main workspace. Student selection, score, and navigation remain in a compact top bar. |
| 04 Grading: audio | The recording and timed comments occupy the same large work area. Evaluation tools use the same right toolbar. |
| 05 Rubric editor | Criteria, levels, scores, and rubric management. This is separate from the rubric panel used while grading. |
| 06 Comment library | Categories, reusable comment text, and short codes. |
| 07 Settings and privacy | Local processing, encryption, optional AI, appearance, and keyboard access. |
| 08 Import review | A modal decision gate for unmatched rows and replacement of existing grades. |
| 09 Grading at 200% | Text grows from 16 to 32 px. The toolbar stays available and the open evaluation panel moves below the work. The full-height PNGs show the complete reflow; the 1400×900 PNGs show the initial viewport. |
| 10 Minimum window | Grading at 900×600, with 100% and 200% text in both themes. |
| 11 Rubric panel | Two criteria are scored and one is pending. Comments expand within each criterion. Mark graded remains unavailable until all criteria have scores. |
| 12 Comments panel | Comments attached to this work and a composer for feedback. Draft text survives switching tools. |
| 13 APA 7 panel | Illustrative style findings, navigation to the relevant passage, and a sample heading-format action. |
| 14 Citations panel | Both matching directions: a citation without a reference, a reference without a citation, and a matched pair. Show citation/reference moves the document to that passage. |
| 15 Feedback panel | An overall feedback editor, completion reminder, and export entry point. |
| 16 AI panel | An explicitly requested sample suggestion and draft. Suggestions remain separate until Use this level or Use in feedback is chosen. Accepting a level does not mark the work graded. |
| 17 Audio with rubric | The same on-demand rubric beside a recording. Alt+T opens the timed-comment composer. |
| 18 Comment library panel | Reusable comments can be searched, inserted into a draft, tailored, and added to the work. |

Every standard screen and panel state is provided in light and dark at 1400×900. Additional viewport dimensions are stated in their filenames.

## Assets

- **app-icon/**: master SVG, separately tuned 16 and 32 pixel SVGs, transparent PNGs at 16, 24, 32, 48, 64, 128, 256, 512, and 1024, explicit 128@2x, Windows ICO, macOS ICNS, a complete iconset, and light/dark demonstrations.
- **file-icon/**: matching assets for a course.osgrade document, including tuned small versions.
- **installer/**: text-free artwork in both themes for WiX 493×58 and 493×312, and NSIS 150×57 and 164×314, supplied as SVG, PNG, and 24-bit BMP.
- **ui-icons/**: all 54 requested SVG filenames, 24×24 viewBox, 2 px currentColor strokes, and rounded line ends and joins.
- **illustrations/**: all five empty/locked state illustrations, with currentColor strokes and no embedded text.
- **design/**: CSS and JSON tokens, complete contrast tables and CSV, icon/illustration sheets, color study, and validation evidence.
- **source/**: icon/illustration path definitions and the revised workspace CSS/JavaScript. The complete runnable source is the HTML preview.

Use the optical 16 and 32 pixel masters in their matching platform slots. Other sizes derive from the scalable master. The transparent area is outside the official navy app tile; the tile is part of the mark. Render currentColor icons inline or as CSS masks, since an SVG img does not inherit its parent’s text color.

## Accessibility and typography

Use Segoe UI on Windows, the system UI font on macOS, and a local sans-serif fallback. No font is bundled. Student work uses the local Georgia/Times New Roman/serif stack in this sample. The preview was rendered on Linux using locally installed fallback fonts, so platform line wrapping can differ slightly.

The default interface text is 16 px. Compact toolbar/status labels are smaller and grow with the same text-size setting. The document starts at 18 px and has its own reading-size control. At 150% and 200% interface text, the layout uses vertical document flow rather than squeezing the work and a panel into narrow columns.

The preview includes a skip link, semantic landmarks, labeled controls, visible focus, a keyboard-accessible document scroll region, and icon-plus-text statuses. Panel buttons expose their expanded state. Escape returns focus to the panel’s toolbar button. The import dialog makes background content inert and traps keyboard focus. All documented text pairs meet 4.5:1 and meaningful control boundaries meet 3:1. See design/PALETTE.md and design/VALIDATION.md for exact results and test scope.

## Prototype scope

This package is a design handoff, not a working desktop grading application. Tool switching, document-position retention, comments and drafts, rubric scores, AI acceptance, citation navigation, theme/text-size controls, and import review demonstrate intended behavior. File operations, real APA/citation analysis, encryption, model loading/inference, media playback, and exports are not implemented. Preview edits are in memory and reset when the page reloads.

All student IDs come from the brief. Course titles, student text, comments, and source names in the sample document are fictional. The citation findings illustrate matching behavior and do not describe actual research publications.

## License

All supplied marks, interface glyphs, illustrations, installer shapes, sample prose, and layouts were newly authored for this package. No stock artwork, copied product icons, external icon sets, or font files are included. The artifacts and source are offered under Apache-2.0 as requested. See LICENSE and NOTICE. Build and render tools are not redistributed.
