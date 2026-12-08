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
| `--accent` | `#705300` | `#E6C45C` | Links, selected navigation text, document annotation rule |
| `--accent-bg` | `#D4AF37` | `#D4AF37` | Primary button fill; always pair with --text-on-accent |
| `--focus` | `#1558BB` | `#9BC0FF` | Keyboard focus, 3 px with 3 px offset |
| `--danger` | `#AE202A` | `#FF9C9F` | Problem text and error icon |
| `--ok` | `#216638` | `#94D5A5` | Graded, saved, local-only status text and icon |
| `--warn` | `#815000` | `#F0C677` | Warning, missing-work or review-needed text and icon |
| `--mark` | `#FFF0AB` | `#514313` | Document highlight; pair with --text |
| `--paper` | `#FFFEFA` | `#20252B` | Student work surface |
| `--selected` | `#F3E8BE` | `#39331F` | Selected navigation and shortcode background |
| `--ai-bg` | `#EDF1F6` | `#252D39` | AI suggestion surface and current-row tint |
| `--divider` | `#D9DEE5` | `#39424E` | Decorative separators only; never the sole control boundary |
| `--text-on-accent` | `#000000` | `#000000` | Black text and icon on the gold button |

## Light theme: text contrast on every supported surface

| Text token | --bg | --bg-alt | --panel | --paper | --selected | --ai-bg | --mark |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `--text` | 14.25:1 | 13.23:1 | 15.57:1 | 15.43:1 | 12.68:1 | 13.73:1 | 13.57:1 |
| `--muted` | 6.33:1 | 5.88:1 | 6.91:1 | 6.85:1 | 5.63:1 | 6.10:1 | 6.03:1 |
| `--accent` | 6.57:1 | 6.10:1 | 7.18:1 | 7.11:1 | 5.84:1 | 6.33:1 | 6.26:1 |
| `--danger` | 6.32:1 | 5.87:1 | 6.91:1 | 6.85:1 | 5.62:1 | 6.09:1 | 6.02:1 |
| `--ok` | 6.36:1 | 5.91:1 | 6.95:1 | 6.89:1 | 5.66:1 | 6.13:1 | 6.06:1 |
| `--warn` | 6.24:1 | 5.79:1 | 6.82:1 | 6.75:1 | 5.55:1 | 6.01:1 | 5.94:1 |

Primary button: `--text-on-accent` #000000 on `--accent-bg` #D4AF37: **9.99:1**.

## Dark theme: text contrast on every supported surface

| Text token | --bg | --bg-alt | --panel | --paper | --selected | --ai-bg | --mark |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `--text` | 15.70:1 | 13.59:1 | 14.45:1 | 13.62:1 | 11.12:1 | 12.25:1 | 8.57:1 |
| `--muted` | 9.67:1 | 8.37:1 | 8.90:1 | 8.38:1 | 6.84:1 | 7.54:1 | 5.28:1 |
| `--accent` | 10.52:1 | 9.10:1 | 9.68:1 | 9.12:1 | 7.45:1 | 8.21:1 | 5.74:1 |
| `--danger` | 8.90:1 | 7.70:1 | 8.19:1 | 7.72:1 | 6.30:1 | 6.94:1 | 4.86:1 |
| `--ok` | 10.44:1 | 9.03:1 | 9.61:1 | 9.05:1 | 7.39:1 | 8.14:1 | 5.70:1 |
| `--warn` | 11.06:1 | 9.57:1 | 10.17:1 | 9.59:1 | 7.83:1 | 8.62:1 | 6.04:1 |

Primary button: `--text-on-accent` #000000 on `--accent-bg` #D4AF37: **9.99:1**.

## Application rules

- Gold on white is not a text pair. On light surfaces, use the darker accent token for links and labels.
- The black/gold app mark has 9.99:1 internal contrast. Its gold outline preserves its silhouette on dark backgrounds.
- Use --text or a measured semantic text token for interface icons. They pass the stricter 4.5:1 text threshold on all listed surfaces.
- The control border passes 3:1 against panel, canvas, alternate, paper, and AI surfaces in both themes. Controls on selected or marked surfaces need a panel-colored backing.
- The focus ring has a 3 px offset so it is compared with the surrounding surface, not the button fill. It passes 3:1 on all listed surfaces.
- Divider lines are decorative and may fall below 3:1. They are not used to identify an interactive control.
- Do not reduce text opacity for disabled controls. Retain measured colors and add an explicit Disabled or Unavailable label when a state needs explanation.
- A status always includes a distinct icon and words. A progress bar is accompanied by a numeric count.
- Placeholder text uses --muted at full opacity.

The machine-readable list of checked pairs is in `contrast-ratios.csv`.
