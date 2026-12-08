# Validation record

Version 2.1 · 8 December 2026 · Coral A+ and revised evaluation workspace

- All 54 UI SVGs meet the 24x24 viewBox, 2 px currentColor stroke, and rounded-stroke requirements.
- Coral A+ app and course PNG dimensions and transparency verified. ICO and ICNS containers include the current artwork, and both macOS iconsets contain ten PNG slots.
- All four installer artwork sizes verified in both themes, as PNG and 24-bit RGB BMP.
- All 16 standard screen images and 16 evaluation-tool images are 1400x900; enlarged-text and minimum-window images are included for both themes.
- All 110 documented contrast pairs pass their specified text or non-text thresholds. Black text on coral #F28C70 measures 8.76:1.
- No em dashes in application copy or source, and no obsolete gold brand values outside the intentional color comparison.

## Browser and accessibility checks

- axe-core 4.14.1 using WCAG 2 A/AA and WCAG 2.1 A/AA rule tags: no violations or incomplete checks in 14 grading states (tools closed and six evaluation panels in each theme).
- No JavaScript errors or external HTTP/HTTPS requests observed during the browser checks.
- Layout checked at 1400x900 and 900x600 with 90%, 100%, 125%, 150%, and 200% text in the light theme, with tools closed and the rubric open. No horizontal document overflow or controls extending past the viewport.
- Both themes rendered at 100% and 200%, including the minimum window. At 200%, body text is 32 px and the open evaluation panel follows the work vertically.
- All eight standard screens in both themes fit within 1400x900 after the final A+ replacement.
- Visually reviewed the coral A+ master and small-size artwork, and the final reading and rubric views.
- Native desktop screen-reader, forced-colors, actual installer, and platform icon integration testing remain for the implementation phase.

## Interaction checks

- Panels open one at a time, preserve the document DOM and reading position, and close with Escape returning focus to the tool button.
- Ctrl+K opens comment search; library insertion and draft text survive tool switching; adding a comment updates the count.
- AI remains separate until Use this level; scores recalculate; finalization requires an explicit Mark graded action.
- Citation findings navigate to the relevant passage inside the document viewer.
- Audio uses the same tool rail and Alt+T opens the timed-comment composer.

The full check data is in validation.json and render-metrics.json. Automated checks do not establish complete accessibility conformance.

## Official navy correction

- Replaced the icon tile background with official navy #0C1A2E in SVG masters, platform icons, installer artwork, the preview, and all rendered mockups.
- Recalculated coral #F28C70 on navy #0C1A2E at 7.2832968576:1, exceeding the 7:1 AAA text-contrast threshold.
- Existing interaction checks above apply to the unchanged interface behavior; the final render check covers this artwork correction.
