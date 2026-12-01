# ClickUp UI parity

Goal: match the ClickUp 3.x desktop layout, density, and behaviour as closely as
the local Markdown model allows. The exceptions are ClickUp's AI features,
accounts, and its database/auth layer; tasks stay as Markdown files in
`<workspace>/tasks/`.

Reference: ClickUp 3.5.402 on Windows, dark theme, List view with the task panel
open. The window is 1936×1056 at 100% scaling. Screenshots and crops used during
the port live under `target/clickup/` (not committed).

## How to capture ClickUp without stealing the cursor

ClickUp hides to the tray when closed. `PrintWindow` on a hidden window returns
black, so show it at the bottom of the z-order without activating it, capture,
then hide it again:

```powershell
$SWP_NOSIZE=0x1; $SWP_NOMOVE=0x2; $SWP_NOACTIVATE=0x10; $SWP_SHOWWINDOW=0x40
[Cap]::SetWindowPos($hwnd, [IntPtr]1, 0,0,0,0, ($SWP_NOSIZE -bor $SWP_NOMOVE -bor $SWP_NOACTIVATE -bor $SWP_SHOWWINDOW))
[Cap]::PrintWindow($hwnd, $hdc, 2)
[Cap]::ShowWindow($hwnd, 0)
```

`GetForegroundWindow()` before and after confirms focus never changes. Use
`=== 0x` with the `Cap` P/Invoke from the earlier capture script.

For Maham, use the headless lab:

```sh
cargo run -p maham-ui --features ui-lab --example ui_lab -- \
  --size 1600x900 --scale 1.2 --shot target/ui-lab/clickup/current.png
```

The lab reads the real desktop preferences, so theme, accent, and scale match
the installed app.

## Reference tokens

Sampled from the reference screenshot (dark theme):

| Token | Value |
| --- | --- |
| canvas / table / panel | `#111111` |
| sidebar / rail | `#191919` |
| menu bar | `#1F1F1F` |
| custom title bar | `#2B2B2B` |
| hover surface | `#222222` / `#292929` |
| search field | `#2A2A2A` |
| border | `#222222` |
| primary text | `#EEEEEE` |
| secondary text | `#B4B4B4` |
| faint text | `#7B7B7B` |
| brand / accent | `#7B68EE` |
| notification badge | `#E93D82` |
| category chips | `#F9D900`, `#FFFA90`, `#FF9E49`, `#7B9CFF`, `#E65100`, `#1BBC9C`, `#898989` |

Reference measurements at 100% scale:

| Region | Size |
| --- | --- |
| title bar | 22 px |
| menu bar | 24 px |
| workspace bar | 50 px |
| icon rail | 70 px |
| sidebar | 270 px |
| task panel | 600 px |
| view tabs | 40 px |
| table header | 40 px |
| group header | 50 px |
| task row | 36 px |
| sidebar row | 30 px |

Typeface: ClickUp uses the platform UI stack (`Segoe UI Variable Text` /
`Segoe UI` on Windows). Maham now loads Segoe UI regular + semibold from
`C:/Windows/Fonts` at runtime and falls back to IBM Plex on other platforms.
Symbols fall back to Segoe UI Symbol and Segoe UI Emoji.

Icons: Lucide, embedded as a TTF and tinted per state. Attribution is in
`docs/credits.md`; no ClickUp icon files are used.

## Implemented

- Frameless window with custom title bar, drag, double-click maximize, resize
  edges, and minimize/maximize/close controls.
- ClickUp menu strip: File, Edit, View, History, Window, Help with working
  actions (open folder, new task/list, save, find, palette, theme, settings,
  sync, close).
- Workspace bar: workspace switcher, centered search with `Ctrl J`, inbox,
  today, palette, git sync, theme, avatar.
- 70 px icon rail with labels, colored icons, active glow, and open-task badge:
  Home, Spaces, Planner, Teams, Docs, Dashboard, Forms, Goals, More, Labs,
  Install, Settings, Help.
- 270 px sidebar: 20 px "Home" heading, split new-list control, Favorites,
  Spaces tree with colored squares, Statuses, and Tags. Rows are 30 px and
  follow ClickUp hover/selection styling.
- List header: breadcrumb with list icon and star, `...` actions, add task.
- View tabs: By Status, All, Board, and a `+ View` popup with the white active
  underline and a bottom rule.
- Filter row: purple `Status` group-by chip with layers glyph, filter popup, and
  removable tag token.
- ClickUp table: 40 px transparent header labelled `Name`, 50 px group headers
  with colored 24 px chips and hover-only add buttons, borderless 36 px rows,
  hover-only checkboxes, tinted status pills, priority flags, colored due dates,
  and a quiet quick-add row.
- Task panel: up to 600 px wide (half of the space left of the rail/sidebar,
  minimum 360), ClickUp header with list switcher, task-type pill,
  generated `MAHAM-xxxx` id, 28 px title, property rows (Status, Assignees,
  Dates, Priority, Time estimate, Track time, Tags), compact value pills with
  popup menus, Description, custom fields, and the right-hand tool rail.

## Next

1. **Statuses and priorities.** ClickUp uses per-space custom statuses and
   four priority levels (Urgent/High/Normal/Low) plus unset. Maham has three
   fixed statuses and three priorities. Decide whether to extend the engine
   model or keep the mapping.
2. **Views.** Add saved views (`By Department`, `By Status`, `Form`,
   `Calendar`, `Board`, `+ View`). This needs a view model in
   `tasks/.maham.yaml`, not just UI.
3. **Spaces/folders.** ClickUp nests spaces → folders → lists with per-space
   icons and members. Maham lists are flat folders. Consider a folder tree.
4. **Task panel completeness.** Comments, activity, assignees, dependencies,
   subtasks, checklists, attachments, time tracking, and watchers are not in the
   Markdown model. Add frontmatter fields and UI only where the local-first
   promise still holds.
5. **Row and cell interactions.** Inline status/priority/due editing from the
   table, multi-select, drag handles, column resize affordances, and ClickUp's
   exact context menus.
6. **Board view.** Match ClickUp's lanes, card anatomy, add-card row, and drag
   ghost.
7. **Command palette and settings.** Restyle to ClickUp's command bar and
   settings pages; add shortcuts (`Ctrl J`, `Ctrl K`, `Ctrl N`, `Esc`).
8. **Iconography.** Lucide is now the icon set (see `docs/credits.md`). ClickUp's
   rail uses 3D-style artwork; keep the Lucide glyphs but tune per-item colour
   and weight until the rail reads the same without copying ClickUp assets.
9. **Light theme.** Capture ClickUp's light theme and update the light tokens
   and chart/status colors.
10. **Motion and states.** Hover/press transitions, focus rings, toasts, empty
    states, loading, and error surfaces.

## Rules

- Never copy ClickUp binaries, fonts, or icon files into the repository. The app
  keeps the Maham name and brand; only layout, spacing, colour, and interaction
  patterns are replicated.
- Keep engine boundaries: all mutations go through `Engine::execute`.
- Use the headless lab for visual checks; never take over the user's cursor.
