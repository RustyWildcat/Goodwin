# Goodwin Design System

> Category: Voice assistants
> Surface: Web and mobile

Goodwin uses this OpenDesign package for the Station and home-server web panels and Goodwin Companion on Android and iOS. The visual index is `system/kit.html`. The catalog, examples and sources work locally. The Russian screen matrix records the product paths and the states that still need mockups.

## Colors

Use the named `color/*` roles in `tokens.css`. The light palette has 21 sRGB primitives and 31 semantic aliases. Canvas is #F7FBF8, cards are white, text is #172820, supporting text is #496456 and the primary action is #176648. Use a label or symbol alongside a status color. The color sheet includes the original contrast results and usage notes.

## Type and layout

Use Inter for interface text and IBM Plex Mono for technical values. The eight styles and 24 dimensions are indexed in `source/foundations.json`. Desktop uses 12 columns, a 200 px sidebar and 12 px gutters. Forms cap at 760 px and the dashboard at 1120 px. At 760 px and below, collapse navigation and use four columns with 16 px outer margins. At 280–319 px, use 12 px margins. Compact navigation also applies in a touch landscape viewport up to 960 × 500. Subtract safe areas before calculating content width.

Use a shared mobile layout for matching web, Android and iOS states. Preserve action order, text scaling and the full readable value of long identifiers. Render narrow layouts at 280 px and large text at 200% when reviewing changes.

## Buttons and action bars

`components.html` contains all five button kinds and six interaction states. Text, icons and focus rings use semantic colors. The focus ring is 2 px with 3 px clearance. Keep short labels on one line including the busy icon. Reserve room for the widest state. Long, multiword labels can wrap at word boundaries as the button grows vertically. The minimum pointer height is 40 px. The shared minimum touch target is 48 × 48 px, including icon-only controls. This applies the RW-41 foundation to the earlier 44 px RW-42 specimen.

Save forms order Save, Cancel and a live status message. A destructive confirmation focuses Cancel first, then offers the named destructive operation. Preserve ordering when stacking on a narrow screen. Disabled and busy actions cannot submit again.

## Source and editing

Edit tokens, HTML, and CSS in the OpenDesign workspace. See `source/screen-matrix.ru.md` for the inventory and `source/colors.ru.md` for the palette evidence. The preserved RW-42 .fig is an import reference. RW-43 through RW-50 cover the remaining design work.
