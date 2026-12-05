# Goodwin in OpenPencil

Open [Goodwin Design System.fig](<Goodwin Design System.fig>) with **File → Open**. The component library, Station and home-server panels, and Companion layouts share this document. Start on **00 · Библиотека** to open a component level or the screen matrix.

The browser panel exposes the library's atoms as custom elements. Plugin pages and dashboard cards use the host's button variants, mark, icons, type roles, surfaces, divider, navigation marker, switch, range parts, amplitude, caret and sheet graphics. Native controls inside the field, slider and disclosure elements keep their keyboard and form behavior. The [plugin UI kit](../../../plugins/README.md#web-entry-point) lists the tags and their attributes.

## Editing a component

| Page | What belongs here | Example |
| --- | --- | --- |
| **01 · Атомы** | Individual controls, text, icons and visual indicators | Button variants, the Goodwin mark, a divider |
| **02 · Молекулы** | A small group of elements that performs one task | A labelled field, a navigation item, an action row |
| **03 · Организмы** | A complete part of a screen assembled from controls and smaller groups | A sidebar, a form, a section card |
| **04 · Шаблоны** | The arrangement of screen regions at a given viewport size | Desktop panel or phone shell |
| **Product pages** | A template populated with real content for a named state | **Station / Вход в Goodwin** |

Use **Go to main component** on an instance to find the master that owns its appearance. For example, edit **Goodwin / Button → Kind=Primary, State=Default** to change primary actions in desktop and phone layouts. The label belongs to the instance. Its width follows the surrounding layout. Edit a named color in the **Goodwin** variable collection to change every component bound to that role.

To design a new window, open the page for the user task and place the desktop and mobile templates there. Both mobile entry points use the same screen. The home-server navigation organism provides Homes and Menu in the mobile template’s navigation slot. Fill the content and navigation slots with library instances. Use component properties for labels and variants. Create a new control at the lowest applicable level.

After saving, run `node guides/design/openpencil/verify.mjs` with `@open-pencil/core` available to Node. If you use the global OpenPencil MCP package, pass its installation directory as the first argument. The check opens the saved file, verifies links, shared mobile shells and viewport pairs, then edits a master at each level in memory to check propagation.

## Finding a screen

| Page prefix | Contents |
| --- | --- |
| **Station** | Dashboard, speaker control, chat, voice requests, sign-in, setup and pairing |
| **Settings** | Assistants, models, wake words, audio, network and panel access |
| **Plugins** | Packages, connections, settings and the bundled plugin pages, including Alarms |
| **Maintenance** | Diagnostics, Goodwin updates and ESP32 firmware |
| **Установщик** | Station selection, connection, installation progress and result, Wi-Fi editor, and advanced settings at both desktop window sizes |
| **Home Server** | Homes, rooms, invitations, speaker access, timers and home chat |
| **Профили** | Profile selection, discovery, editing and handoff to speaker or server controls |

Open **Матрица экранов → Проверенные макеты** and select a width to jump to the state. Each product page holds its desktop (1440 and 720 px) and mobile (390 and 280 px) layouts where available. For example, **Station / Вход в Goodwin** contains both sizes of each layout. **Системные области и диалоги** holds reference examples for keyboards, system bars and native dialogs.

The [UX evaluation](evaluation-goodwin.md) records the findings, their severity, and the changes exercised in the panel. The [screen inventory](screen-matrix.ru.md) maps routes, states and platform-specific behavior. The [design rules](DESIGN.md) cover validation, keyboard navigation and voice transitions. The [color reference](colors.ru.md) records contrast checks. The [source references](../reference/) include the original action sheet, palette, typography, dimensions and licensed fonts.

The [pre-migration archive](<../reference/Goodwin before atomic design.zip>) preserves the nine original documents and their review notes.
