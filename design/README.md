# OpenStage Grade: design handoff

Prepared 8 December 2026 for Jason S. Wrench.

## Design direction

The mark combines an open arch, rubric lines, and an affirmative check. Black and #D4AF37 retain the family colors. The workspace uses cool neutral surfaces; a slightly warmer paper surface separates the student document from the grading controls. Dark mode uses layered near-black surfaces and softer accent text.

The brief supplied the family colors and an arch concept, but no existing suite master SVG. This is newly drawn, family-inspired geometry, not a verified reproduction of an existing suite mark.

## Package contents

- `app-icon/`: SVG master; separate optical SVG masters for 16 and 32 pixels; transparent PNGs at 16, 24, 32, 48, 64, 128, 256, 512, and 1024; explicit 128@2x PNG; Windows ICO; macOS ICNS and complete iconset; light and dark background demonstrations.
- `file-icon/`: the same formats and sizes for the .osgrade course document icon, with separately tuned 16 and 32 pixel masters.
- `installer/`: WiX banner 493×58, WiX welcome 493×312, NSIS header 150×57, and NSIS sidebar 164×314. Each has light and dark variants in SVG, PNG, and 24-bit BMP. All installer art is text-free.
- `ui-icons/`: all 54 requested filenames, one SVG each. Every file uses a 24×24 viewBox, 2 px currentColor stroke, rounded line ends and joins, and no embedded text.
- `illustrations/`: all five requested empty/locked states, text-free currentColor SVGs on a 128×96 viewBox.
- `mockups/`: eight screens in each theme at exactly 1400×900; 200% grading view in both themes at 1400×900 and at full scrolling height. Additional minimum-window captures are identified separately.
- `design/`: tokens in CSS and JSON, palette tables, full contrast CSV, icon and illustration contact sheets, and validation results.
- `OpenStage_Grade_Preview.html`: self-contained offline design preview. Open it in a browser. The Design review controls switch screens, themes, and text size. Hide them for an unobstructed view; Ctrl+Shift+D restores them. No external assets or web fonts are required.
- `source/`: path definitions for the original line icons and illustrations. Editable master artwork is also in each asset folder.

## Screen notes

| Mockup | Layout and behavior decisions |
| --- | --- |
| 01 Welcome | A short introduction sits beside the recent-course list. New course is the only gold action. A locked recent course has a lock icon and a passphrase label. Recent course names are fictional. |
| 02 Assignment | Student ID, file type, status, grade, and action stay in separate columns. Completed grading is 1 of 3, matching the progress bar. Missing work is explicit and is not automatically assigned zero. Export defaults to completed grades only. |
| 03 Grading: paper | Three columns prioritize student work, then rubric, then the comment library. The document can scroll within its pane at the standard window size. Rubric controls remain visible. Two criteria are scored 8/10 each; the third is empty. The running total is 16/30. The AI suggestion is labeled Not applied and does not enter the total until Use this level is chosen. |
| 04 Grading: audio | The document area becomes a player and a timed-comment list, retaining the same rubric and comment panes. The waveform is supplemental to labeled playback controls, elapsed/total times, and a keyboard-accessible seek control. The prototype has no real recording. |
| 05 Rubric editor | Criteria occupy rows and performance levels occupy columns, with explicit point values. Sub-rows remain an available editing action. A sidebar records rubric usage and explains the consequence of changing an in-use rubric. The main action is Save rubric. |
| 06 Comment library | Categories, comment list, and editing form are distinct regions. Short codes are text, not icon-only controls. The four displayed comments are invented examples. New comment is the gold action; Save changes stays neutral in the editing region. |
| 07 Settings and privacy | Course encryption and local AI are separate cards. The local model is a fictional sample configuration, not a model recommendation. No model downloads automatically. Theme and text size controls remain together. Keyboard focus is demonstrated on View all shortcuts. |
| 08 Import review dialog | A modal review blocks background interaction. Matched and unresolved rows have icon-and-text statuses. An unresolved ID is never silently guessed. Existing grades require a deliberate replacement choice. The preview prevents applying until the unresolved row is matched or skipped and the replacement checkbox is checked. |
| 09 Grading at 200% | Base text changes from 16 to 32 px. Navigation wraps and all three grading regions stack in document order: work, rubric, comments. The page scrolls vertically without shrinking the text. The 1400×900 files show the viewport; the full-height files demonstrate that the rubric and library remain available below the work. |

## Typography and layout

Use Segoe UI on Windows, the system UI font on macOS, and a locally available sans-serif fallback. No font is bundled. The sample document uses the local Georgia/Times New Roman/serif stack to distinguish student content; an actual imported document should retain its original typography unless the instructor changes reading preferences. PNGs were rendered on Linux with locally installed fallback fonts, so line wrapping can vary slightly on Windows and macOS.

The default body size is 16 px. Compact helper text is 12–14 px at 100%, and scales with the same root size. Spacing uses rem units, mostly 8, 12, 16, 24, and 28 px equivalents. The standard window uses a wide paper pane and narrower utility panes. At 1150 px and below, comments move underneath the first two panes. At larger text settings, all grading panes stack. At narrower widths the remaining layouts also collapse or contain their data table within its own scroll area.

Keep the 16 and 32 pixel optical masters in their corresponding platform slots. Do not create those two sizes from the 1024 PNG. At intermediate sizes use the scalable master. All raster canvases retain transparent outside pixels; the black rounded tile is part of the app mark.

## Accessibility implementation notes

The preview includes semantic landmarks, labels for inputs, a skip link, real buttons and selects, visible focus outlines, decorative SVGs hidden from assistive technology, and a keyboard-focusable paper scroll region. The review dialog traps Tab and makes the background inert. Buttons retain text labels. No status depends on color alone.

For an in-app icon, use the SVG inline or as a mask so currentColor inherits the intended text token. An SVG used through an img element does not inherit CSS color from its parent. Keep decorative icon markup aria-hidden and give the adjacent control its full visible label. An app icon shown without adjacent product text should have the accessible name OpenStage Grade.

Strict and liberal totals are preserved as separate labels. They are equal in the sample because both completed criteria use exact point values. This package does not redefine the application's scoring rules. Incomplete work is labeled In progress, and applying an AI suggestion does not itself mark the student graded.

The measured contrast and browser layout checks are evidence for these mockups, not a certification of the finished desktop application. Verify the integrated application with its native accessibility tree, high-contrast/forced-colors mode, Windows and macOS screen readers, real imported documents, and platform file dialogs.

## Preview scope

This is an interface prototype and asset handoff. Navigation, theme/text-size changes, student selection, comment insertion/search, rubric point changes, AI-suggestion acceptance, and the import-decision gate demonstrate the design. File import/export, encryption, AI inference, model loading, APA checking, and real media playback are illustrative controls, not production features. Preview changes are in memory and reset when the page reloads. No student data or credentials are present.

## Originality and licensing

All app marks, course icons, interface glyphs, illustrations, installer shapes, sample prose, and interface layouts were newly authored for this package. No stock images, copied product icons, traced logos, external icon sets, or bundled fonts are included. The supplied artifacts and source are offered under Apache-2.0 as requested. See LICENSE and NOTICE. Build/render tools are not redistributed in the package.
