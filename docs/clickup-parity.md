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

Reference measurements at 100% scale, in the 1920×1040 client area (the
PrintWindow capture has an 8 px black border; crop it before comparing):

| Region | Size |
| --- | --- |
| title bar | 23 px |
| menu bar | 26 px |
| workspace bar | 42 px |
| icon rail | 64 px |
| sidebar | 256 px |
| task panel | 600 px |
| main content starts | y = 91 |
| task panel top | y = 119 (below the sidebar breadcrumb row) |
| task panel header | 45 px tall; content 134–149, bottom rule 164 |
| breadcrumb block | 32 px top pad + 37 px row |
| view tabs | 33 px |
| filter row | 32 px (4 px gap above) |
| table header | 39 px |
| group header | 36 px |
| task row | 36 px |
| sidebar row | 30 px |
| rail item | 62 px |
| rail icon | 18 px |
| panel property row | 35 px |
| panel icon | 14 px |
| panel label offset | 28 px from body edge; control column at 172 px |
| panel body inset | 42 px (properties), 17 px (comments) |
| panel tool rail top | y = 177 |
| comments header | 49 px to its rule |
| comment composer | 118 px outer fill, 23 px tabs, 80 px input, 3 px bottom pad |
| comment input width | full panel width minus 18 px on the right |
| rail divider | vertical rule at the content/tool-rail boundary |

Measured anchors from the reference: workspace search 63–74, breadcrumb text
135–148, tab text 166–183, tab underline 192–193, filter text 208–221, table
header labels 248–256 (Name at x = 374–404), group text 278–297, panel header
134–149, panel title 247–273, Status row 296–314, Assignees 333–346,
Dates 369–381, Priority 405–415, Tags 441–452, divider 493, description 512.

Current alignment against the latest ClickUp list capture
(`target/clickup/ref-list-client.png`): breadcrumb, tabs, filter, table header,
group header and 36 px rows are within 2–3 px; the task panel header, task-type
row, title, Status, Assignees, Dates, Priority, Tags and the section divider are
within 1–2 px. Property rows are a constant 35 px, values are inline chips/text
rather than boxed inputs, icons are 14 px, and the task panel has no footer. The
right-hand tool rail starts at y = 177 with 28 px buttons. Rail items are 62 px
with 18 px icons; sidebar rows are 30 px; group headers are 36 px. The Comments
tab matches the live capture's header rule (y = 213), feed date rule (y = 790),
composer rule (y = 996), and 901–980 px input box within 1 px.

## Pixel diff

For the task panel, compare equal panel crops, not the full windows: ClickUp
`(1319, 96)–(1919, 1010)` and Maham `(1320, 119)–(1920, 1033)` are both
600×914 and start at the panel's top-left border. The current diff is a mean
of 2.3/255; 97.5% of pixels are within 10 levels. Both crops place the left
panel border at x=0, the content/rail divider at x=542, and the right panel
border at x=594. The remaining differences are text content, font
rasterization (ClickUp's bundled variable Segoe vs the installed Segoe UI), and
icon artwork rather than layout.

The reference and current top 320 px are stacked in
`target/ui-lab/clickup/parity-compare.png`, with a 50 % overlay in
`parity-blend.png`. Regenerate both with `target/clickup/panel_drift.py`-style
Pillow scripts after any layout change.

Typeface: ClickUp uses the platform UI stack (`Segoe UI Variable Text` /
`Segoe UI` on Windows). Maham now loads Segoe UI regular + semibold from
`C:/Windows/Fonts` at runtime and falls back to IBM Plex on other platforms.
Symbols fall back to Segoe UI Symbol and Segoe UI Emoji.

Icons: Lucide, embedded as a TTF and tinted per state. Icons are drawn at the
same optical sizes as the live capture: 14 px property, comment-header, and
composer icons; 18 px left-rail icons; 14 px tool-rail icons; and a 12 px close
glyph. Attribution is in `docs/credits.md`; no ClickUp icon files are used.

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
- Sidebar: ClickUp's Home structure at 30 px rows — Home heading, New, Inbox,
  Replies, Assigned Comments, Posts, All Spaces, All Tasks, My Tasks, Assigned
  to me, Today & Overdue, Personal List, More, then Energy, Favorites, Spaces,
  and People. Replies/Assigned Comments/Posts/Assigned to me are real rows that
  explain they are not part of Maham yet; everything else is wired to the
  engine.
- List header: breadcrumb with list icon and star, `...` actions, add task.
- View tabs: By Status, All, Board, and a `+ View` popup with the white active
  underline and a bottom rule.
- Filter row: purple `Status` group-by chip with layers glyph, filter popup, and
  removable tag token.
- ClickUp table: 40 px transparent header labelled `Name`, 50 px group headers
  with colored 24 px chips and hover-only add buttons, borderless 36 px rows,
  hover-only checkboxes, tinted status pills, priority flags, colored due dates,
  and a quiet quick-add row.
- Task comments: stored in each task's YAML frontmatter (`comments:`), in a
  separate **Comments** tab of the task panel (right-rail tab switch), exactly
  like ClickUp. The tab has a `Comments / Created …` header with the same
  14 px search/notification/filter icons, a 17 px body inset, a date separator
  and activity row above the composer, and ClickUp's composer: 23 px
  `Comment / Post` pills, an 80 px rounded input with the add/emoji/attach/
  sticker/GIF/mention/@/card toolbar, microphone, and split send button at the
  bottom, plus the five-slot tool rail (properties, comments, activity, expand,
  apps).
  Clicking the list's comment count opens that tab. Add/delete are engine
  commands; no account or database.
  Reference: `target/clickup/comments-tab3.png` (real ClickUp) and
  `target/ui-lab/clickup/comments-tab/00-comments-tab.png` (Maham).
- Removed at the user's request: Teams and Forms rail sections, the Form and
  Google Sheets views, and the separate task Activity view. The Activity rail
  slot remains and jumps to the activity shown in the Comments feed; the
  Expand rail slot explains that the expanded task view is not part of Maham
  yet.
- Task panel header: 45 px tall, floating 28 px below the workspace chrome —
  previous/next task chevrons, workspace mark, list switcher, new task, open in
  a new window, Share, Integrate, external link, timer, more, expand, and close
  actions in the ClickUp order (features Maham does not have explain themselves
  with a toast).
- Task panel: up to 600 px wide (half of the space left of the rail/sidebar,
  minimum 360), ClickUp header with list switcher, task-type pill,
  generated `MAHAM-xxxx` id, 24 px title, five 35 px property rows (Status,
  Assignees, Dates, Priority, Tags) with inline values and popup menus,
  Description, custom fields, and the right-hand tool rail. There is no
  autosave/created/delete footer; Delete lives in the `...` menu and only shows
  a bottom confirmation bar when invoked.

## Data and state parity

Pixel-identical screenshots also require identical data and state. The reference
capture shows 13 spaces, 9 category groups with 103 tasks, members, and every
group collapsed. Maham's demo shows 3 lists, 3 category groups, and expanded
groups. Those cells cannot match pixel-for-pixel without the same content.
When comparing, either point the lab at a workspace seeded with the same data
(`--workspace`), or compare the chrome regions (title/menu/workspace bars,
rail, sidebar frame, view tabs, table header, panel frame).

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
4. **Task panel completeness.** Assignees, dependencies, subtasks, attachments,
   and watchers are not in the Markdown model. Comments are implemented;
   activity was removed at the user's request. Add frontmatter fields and UI
   only where the local-first promise still holds.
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
