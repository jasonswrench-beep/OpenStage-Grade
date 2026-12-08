# Palette and measured contrast

All values are sRGB. Ratios use relative luminance and are rounded to two decimals; pass/fail uses the unrounded value. The target is 4.5:1 for all text, including small labels, and 3:1 for meaningful non-text graphics and control boundaries.

## Complete token mapping

| CSS variable | Light | Dark | Intended use |
| --- | --- | --- | --- |
| `--bg` | `#F3F5F7` | `#15181D` | Application canvas |
| `--bg-alt` | `#E9EDF1` | `#20252D` | Toolbars, table headings, neutral grouping |
| `--panel` | `#FFFFFF` | `#1B2027` | Cards, controls, dialogs |
| `--text` | `#20242B` | `#EEF1F5` | Primary text and ordinary icons |
| `--muted` | `#505B68` | `#B6C0CD` | Secondary text, helper text, placeholders |
| `--border` | `#74808E` | `#758291` | Interactive control outline |
| `--accent` | `#8F3B29` | `#F3A68E` | Links, selected navigation text, document annotation rule |
| `--accent-bg` | `#F28C70` | `#F28C70` | Primary button fill; always pair with --text-on-accent |
| `--focus` | `#1558BB` | `#9BC0FF` | Keyboard focus, 3 px with 3 px offset |
| `--danger` | `#AE202A` | `#FF9C9F` | Problem text and error icon |
| `--ok` | `#216638` | `#94D5A5` | Graded, saved, local-only status text and icon |
| `--warn` | `#815000` | `#F0C677` | Warning, missing-work or review-needed text and icon |
| `--mark` | `#FFE7DE` | `#512D24` | Document highlight; pair with --text |
| `--paper` | `#FFFEFA` | `#20252B` | Student work surface |
| `--selected` | `#FBE8E1` | `#3D2923` | Selected navigation and shortcode background |
| `--ai-bg` | `#EDF1F6` | `#252D39` | AI suggestion surface and current-row tint |
| `--divider` | `#D9DEE5` | `#39424E` | Decorative separators only; never the sole control boundary |
| `--text-on-accent` | `#000000` | `#000000` | Black text and icon on the coral button |

## Light theme: text contrast on every supported surface

| Text token | --bg | --bg-alt | --panel | --paper | --selected | --ai-bg | --mark |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `--text` | 14.25:1 | 13.23:1 | 15.57:1 | 15.43:1 | 13.15:1 | 13.73:1 | 13.15:1 |
| `--muted` | 6.33:1 | 5.88:1 | 6.91:1 | 6.85:1 | 5.84:1 | 6.10:1 | 5.84:1 |
| `--accent` | 6.80:1 | 6.32:1 | 7.43:1 | 7.36:1 | 6.28:1 | 6.55:1 | 6.28:1 |
| `--danger` | 6.32:1 | 5.87:1 | 6.91:1 | 6.85:1 | 5.83:1 | 6.09:1 | 5.84:1 |
| `--ok` | 6.36:1 | 5.91:1 | 6.95:1 | 6.89:1 | 5.87:1 | 6.13:1 | 5.87:1 |
| `--warn` | 6.24:1 | 5.79:1 | 6.82:1 | 6.75:1 | 5.76:1 | 6.01:1 | 5.76:1 |

Primary button: `--text-on-accent` #000000 on `--accent-bg` #F28C70: **8.76:1**.

## Dark theme: text contrast on every supported surface

| Text token | --bg | --bg-alt | --panel | --paper | --selected | --ai-bg | --mark |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `--text` | 15.70:1 | 13.59:1 | 14.45:1 | 13.62:1 | 12.04:1 | 12.25:1 | 10.59:1 |
| `--muted` | 9.67:1 | 8.37:1 | 8.90:1 | 8.38:1 | 7.41:1 | 7.54:1 | 6.52:1 |
| `--accent` | 9.03:1 | 7.81:1 | 8.31:1 | 7.83:1 | 6.92:1 | 7.04:1 | 6.09:1 |
| `--danger` | 8.90:1 | 7.70:1 | 8.19:1 | 7.72:1 | 6.82:1 | 6.94:1 | 6.00:1 |
| `--ok` | 10.44:1 | 9.03:1 | 9.61:1 | 9.05:1 | 8.00:1 | 8.14:1 | 7.04:1 |
| `--warn` | 11.06:1 | 9.57:1 | 10.17:1 | 9.59:1 | 8.47:1 | 8.62:1 | 7.45:1 |

Primary button: `--text-on-accent` #000000 on `--accent-bg` #F28C70: **8.76:1**.

## Application rules

- Coral on white is not a text pair. On light surfaces, use the darker accent token for links and labels.
- The black/coral app mark has 8.76:1 internal contrast. Its coral outline preserves its silhouette on dark backgrounds.
- Use --text or a measured semantic text token for interface icons. They pass the stricter 4.5:1 text threshold on all listed surfaces.
- The control border passes 3:1 against panel, canvas, alternate, paper, and AI surfaces in both themes. Controls on selected or marked surfaces need a panel-colored backing.
- The focus ring has a 3 px offset so it is compared with the surrounding surface, not the button fill. It passes 3:1 on all listed surfaces.
- Divider lines are decorative and may fall below 3:1. They are not used to identify an interactive control.
- Do not reduce text opacity for disabled controls. Retain measured colors and add an explicit Disabled or Unavailable label when a state needs explanation.
- A status always includes a distinct icon and words. A progress bar is accompanied by a numeric count.
- Placeholder text uses --muted at full opacity.

The machine-readable list of checked pairs is in `contrast-ratios.csv`.

## Official icon identity

The A+ mark uses coral `#F28C70` on the suite’s official navy `#0C1A2E`. This is the background of the app icon and the mark embedded in the course icon and installer artwork. The contrast is **7.28:1** (unrounded: 7.2832968576), meeting the 7:1 AAA text-contrast threshold. The black text used on coral interface buttons remains `#000000` with **8.76:1** contrast.
