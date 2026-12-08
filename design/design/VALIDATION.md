# Validation record

Validation date: 8 December 2026. The checks apply to the delivered design assets and HTML preview.

- All 54 UI SVGs meet the 24x24 / 2 px / currentColor / rounded-stroke contract.
- App and course PNG dimensions and transparency verified; ICO contains all six required sizes; ICNS headers and 1024 px decoder output verified; both macOS iconsets contain ten PNG slots.
- All four installer sizes verified in both themes, as PNG and 24-bit RGB BMP.
- All 16 standard mockups and both 200% viewport mockups are exactly 1400x900; both full-height 200% mockups are included.
- No em dash characters in application copy, notes, or vector sources.
- All 110 documented contrast pairs pass their specified text or non-text threshold.

## Browser and accessibility checks

- axe-core 4.14.1, WCAG 2 A/AA and WCAG 2.1 A/AA rule tags: no violations in the 16 standard screen/theme combinations; no incomplete checks.
- No JavaScript errors or external HTTP/HTTPS requests observed.
- Grading layout checked at 1400×900 and 900×600, in both themes, with text sizes 90%, 100%, 125%, 150%, and 200%. No horizontal document overflow or controls outside the viewport.
- At 200%, body text is 32 px and the grading regions stack in one column.
- All eight standard screens fit inside 1400×900 after final spacing adjustments.
- Native desktop screen-reader, forced-colors, actual installer, and platform icon integration testing remain for the implementation phase.

## Interaction checks

- AI acceptance updates 16 to 24 points and keeps In progress until explicit Mark graded.
- Changing a rubric level recalculates the sample total.
- Ctrl+K, comment filtering, and comment insertion operate.
- Import gate requires a row decision and confirmation of grade replacement.
- Modal Tab wraps and Escape dismisses the review dialog.

The full check data is in validation.json and render-metrics.json. Automated checks do not establish complete accessibility conformance.
