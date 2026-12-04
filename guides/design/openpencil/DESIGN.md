# Goodwin Design System

> Category: Voice assistants
> Surface: Web and mobile

The Station and home-server web panels share this design system with Goodwin Companion on Android and iOS. Their editable layouts live in [Goodwin Design System.fig](<Goodwin Design System.fig>). The [screen inventory](screen-matrix.ru.md) records product routes, states and the matching sets of reviewed frames.

## Colors

Use the named `color/*` roles in the **Goodwin** variable collection. Canvas is #F7FBF8, cards are white, text is #172820, supporting text is #496456 and the primary action is #176648. Use a label or symbol alongside a status color. The color sheet includes the original contrast results and usage notes.

## Type and layout

Use Inter for interface text and IBM Plex Mono for technical values. The **Типографика** and **Размеры и сетка** pages document the eight text styles and 24 dimensions. Desktop uses 12 columns, a 200 px sidebar and 12 px gutters. Forms cap at 760 px and the dashboard at 1120 px. At 760 px and below, collapse navigation and use four columns with 16 px outer margins. At 280–319 px, use 12 px margins. Compact navigation also applies in a touch landscape viewport up to 960 × 500. Subtract safe areas before calculating content width.

Use a shared mobile layout for matching web, Android and iOS states. Preserve action order, text scaling and the full readable value of long identifiers. Render narrow layouts at 280 px and large text at 200% when reviewing changes.

## Buttons and action bars

The **Кнопки и панели действий** page contains all five button kinds and six interaction states. Text, icons and focus rings use semantic colors. The focus ring is 2 px with 3 px clearance. Keep short labels on one line including the busy icon. Reserve room for the widest state. Long, multiword labels can wrap at word boundaries as the button grows vertically. The minimum pointer height is 40 px. The shared minimum touch target is 48 × 48 px, including icon-only controls. This applies the RW-41 foundation to the earlier 44 px RW-42 specimen.

Save forms order Save, Cancel and a live status message. A destructive confirmation focuses Cancel first, then offers the named destructive operation. Preserve ordering when stacking on a narrow screen. Disabled and busy actions cannot submit again.

## Fields, choices and sliders

The **Варианты полей** page shows seven controls in their default, focused, disabled and invalid states. A field keeps its visible label when filled. Associate its hint and active error with the control. On submit, retain the draft and focus the first invalid field. Place units in the label or next to the adjustable value. Keep read-only values selectable and explain disabled controls beside the field.

The examples cover panel login, provider connection settings and microphone recognition gain. The login specimen reserves space for the system keyboard and scrolls the form inside the remaining viewport. The same geometry applies to mobile web and Companion. The gain switch represents the existing automatic (unset) setting. Manual entry retains the full 0.1–64 multiplier range and supports precise values alongside the slider.

## Navigation and page shells

The **Каркас страниц** page contains the shared Station shell. On **Навигация**, compare the mobile web, Android and iOS frames with the same page, draft and content width. The 390 px and 280 px presets show the typical and narrow layouts. Use actual host insets when composing a screen.

On desktop, place primary and secondary destinations in the sidebar. On compact screens, expose the primary destinations in the bottom bar and open the remaining sections from Menu. Mark the current page or its owning section with weight, an edge marker and `aria-current`. A nested page includes a labelled back link and a wrapping title. Return to the opening row when possible and use the parent list for direct entries.

Place the scrollable content and the optional action bar in separate rows. In an edit form the bar stays above compact navigation and shows the draft status beside Save and Cancel. Read-only pages reclaim the space.

## Cards, lists, status and confirmation

The **Карточки и статусы** and **Варианты обратной связи** pages include an installed plugin card, an empty list, loading and retry states, diagnostic rows, an update tracker and a destructive confirmation. Use the same markup at desktop and mobile widths. Let rows wrap their status below long labels and keep each stage's result beside its name.

Use the feedback color roles with an explicit status label. Keep the affected section visible when showing a notification. In the update tracker, show the phase that the Station reports. Mark success after the running version matches the requested version. Use a labelled indeterminate progress indicator when only activity is known.

In the plugin removal dialog, the confirmation names the package and explains what happens to its saved data. Focus Cancel on entry. Cancel and Escape return to the opener. After removal, announce the result and move focus to the next available list action.

## Chat and voice

The Station chat on **Чат и голос** uses an ordered conversation feed. Label each message with its author and identify voice transcripts beside the user label. Keep the latest transcript's correction action next to its message. Opening it fills the composer with the recognized command. Cancel restores the original draft. Submitting the correction adds a new turn and keeps the original transcript in the history.

The request indicator pairs each phase with an icon and text. During recording, processing and playback, the microphone control becomes Stop. An assistant timeout keeps the transcript and offers Retry. Use **Состояния чата** to inspect the individual phases.

Use the same mobile chat layout for mobile web and Companion. Keep the composer below the scrolling feed. In the 280 px frame with the keyboard visible, the textarea takes its own row and the two action buttons retain their 48 px targets above the reserved system keyboard area.

## Source and editing

Build functional states from instances of the shared templates. Place reusable content inside their named slots. Apply common visual changes to the owning atom, molecule or organism. Keep the scenario's text, selected variant and viewport geometry on the instance. The [OpenPencil catalog](README.md) describes the library levels and the editing workflow.

Keep desktop (1440 and 720 px) and mobile (390 and 280 px) states on their task page. Browser and Companion entry routes share one mobile layout. Use the system-area reference to check keyboard clearance. The [screen inventory](screen-matrix.ru.md) maps screens to routes. The [palette reference](colors.ru.md) records color usage and contrast checks.
