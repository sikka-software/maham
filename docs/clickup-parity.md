# ClickUp UI parity

Goal: match the ClickUp 3.x desktop layout, density, and behaviour as closely as
the local Markdown model allows. The exceptions are ClickUp's AI features,
accounts, and its database/auth layer; tasks stay as Markdown files in
`<workspace>/tasks/<Space>/<List>/`.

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
| recent-item strip | 28 px (workspace bar ends at 91; panels start at 119) |
| rail slot / painted rail | 64 px / 52 px (6 px canvas gutter each side) |
| task panel top | y = 119, level with the rail, sidebar, and list header |
| task panel header | 45 px tall; content 134–149, bottom rule 164 |
| breadcrumb block | 32 px top pad + 37 px row |
| view tabs | 33 px |
| filter row | 32 px (4 px gap above) |
| table header | 39 px |
| group header | 36 px |
| task row | 36 px |
| sidebar row | 30 px |
| rail item | 62 px |
| rail icon | 20 px |
| panel property row | 35 px |
| panel icon | 14 px |
| panel label offset | 28 px from body edge; control column at 172 px |
| panel body inset | 42 px (properties), 17 px (comments) |
| panel tool rail top | y = 177 |
| comments header | 49 px to its rule |
| comment composer | 118 px outer fill, 23 px tabs, 80 px input, 3 px bottom pad |
| comment input width | full panel width minus 18 px on the right |

Measured anchors from the reference: workspace search 63–74, breadcrumb text
135–148, tab text 166–183, tab underline 192–193, filter text 208–221, table
header labels 248–256 (Name at x = 374–404), group text 278–297, panel header
134–149, panel title 247–273, Status row 296–314, Assignees 333–346,
Dates 369–381, Priority 405–415, Tags 441–452, divider 493, description 512.

Current alignment against the active ClickUp captures
(`target/clickup/ref-list-client.png` for Chrome, `ref-client.png` for the
panel): the menu baseline, workspace pill, recent chips, rail items, sidebar
labels, tabs (170–183), tab underline (193–194), filter chip (202–225), table
rule (238), header labels (248–259), and sidebar rows are at the same pixel
coordinates. The task panel header row, task-type row, title, Status, Assignees,
Dates, Priority and Tags sit within 1–2 px; property rows are a constant 35 px,
values are inline chips/text rather than boxed inputs, icons are 14 px, and the
task panel has no footer. The right-hand tool rail starts at y = 177 with 28 px
buttons and 14 px glyphs. Rail items are 62 px with 18 px icons; sidebar rows are
30 px with 14 px labels; group headers are 36 px. The Comments tab matches the
live capture's header rule (y = 213), feed date rule (y = 790), composer rule
(y = 996), and 901–980 px input box within 1 px.

Measured mean absolute diff over the fixed chrome against the active capture
(0–255 scale): menu 1.9, recent strip 2.0, workspace bar 4.7, title bar 5.3,
rail 8.2, sidebar top 8.9, task panel top 6.6. The task list area is excluded
from these numbers because the demo data differs. Rail labels, the bottom
Labs/Install/Invite group, sidebar labels, tabs, filter chip, table header, and
footer rule all land on the same rows as the capture within 1 px.

## Pixel diff

For the task panel, compare equal panel crops, not the full windows: ClickUp
`(1319, 96)–(1919, 1010)` and Maham `(1320, 119)–(1920, 1033)` are both
600×914 and start at the panel's top-left border. The current diff is a mean
of 2.3/255; 97.5% of pixels are within 10 levels. Both crops place the left
panel border at x=0 and the right panel border at x=594. ClickUp draws no
full-height rule between the task content and its tool rail, so Maham does not
draw one either. The remaining differences are text content, font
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
same optical sizes as the live capture: 14 px property, comment-header,
composer, and top-bar icons; 18 px left-rail icons; 14 px tool-rail icons;
and a 12 px close glyph. Attribution is in `docs/credits.md`; no ClickUp icon
files are used.

## Live A/B verification loop

A 1:1 comparison needs both apps captured in the same state, not two
eyeballed screenshots from different workspaces.

1. Maximize both windows. ClickUp's 1936x1056 window has a 1920x1040 client
   area after the 8 px border; crop both captures by 8 px before comparing.
2. Put ClickUp and Maham on the same view, theme, scale, and data. If the data
   differs, compare only the chrome regions, or seed an identical fixture.
3. Capture with `PrintWindow` without activating either window. Never use a
   screen grab that can catch overlapping windows.
4. Compare fixed anchors, not a mean colour diff: text runs, horizontal rules,
   vertical borders, row pitch, and control bounds. A missing 1 px line is
   invisible to a mean-diff metric but obvious to a human.
5. Rebuild before comparing. A running desktop app locks
   `target/debug/maham.exe`, so the binary must be closed or built into another
   target directory first. The live app is stale if its menu bar still shows
   `Help`; current source has File, Edit, View, History, Window only.

Verified anchors at 1920x1040, dark theme, 100% scale (2026-12-03):

| Anchor | ClickUp | Maham |
| --- | --- | --- |
| Sidebar panel top rule | y = 119 | y = 119 |
| `Home` header text | y = 137-147 | y = 137-147 |
| First sidebar row text (`New`) | y = 178-186 | y = 178-186 |
| Sidebar row pitch | 30 px | 30 px |
| Header capsule border | x = 267/312, y = 126/158 | x = 267/312, y = 126/158 |
| Central table header rule | y = 238 | y = 238 |
| Task panel left border | x = 1319 | x = 1319 |

Computed CSS anchors read from ClickUp web on 2026-12-03 (shared components;
the desktop shell adds the title/menu/recent chrome):

| Component | ClickUp value | Maham value |
| --- | --- | --- |
| Sidebar row | 30 px pitch, 229 px inner row, 8 px side margin | 30 px pitch, 229 px inner row |
| Sidebar row icon/text | 16 px icon at x = 81, 14 px text at x = 107 | same |
| Sidebar row colours | icon `#7B7B7B`, text `#B4B4B4` | same |
| Tree indent | folder/direct list 20 px, nested list 38 px | same |
| Tree inner widths | 209 px folder/direct list, 191 px nested list | same |
| Section header | 30 px row, 12 px/500 `#B4B4B4`, 20 px add button at x = 278 | same geometry |
| Table header | 36 px, label text y = 251-256 | same |
| Group header | 36 px, 20 px chip at x = 381, 16 px caret at x = 361 | same |
| Filter chip | 24 px pill, radius 12, `#221B53`/`#352386`/`#A89FFF` | same |
| Task title | 40 px indent from the Name cell, x = 413 | same |
| Task row selection checkbox | 14 px at x = 344 | same |
| Task row hover actions | 24 px buttons at the Name-cell right edge | same |
| Bulk bar | 48 px tall, radius 12, `#2A2A2A` | same |
| Bulk bar controls | 32 px tall, 14 px text, radius 8 | same |
| Bulk count control | 32 px, white text, 1 px 13% white border | same |
| Task panel | 601 px outer width, border x = 1319 | same |

The web build and 3.5.402 desktop build differ in a few shell details: the
web header capsule is 44x28 with a search icon, while the desktop capsule is
46x33 with a border; the web has no title/menu bars. Use the desktop capture
for shell chrome and the web computed styles for shared components.

Recertified 2026-12-10 at 1920×1040 (`docs/ui-lab/parity-certification.txt`):
fixed-chrome MAD vs the references is menu 4.55, workspace bar 4.12, rail
9.69, sidebar top 12.80, tabs 9.77, and table header 2.71; the equal-size
panel crop is 6.40 MAD with 89.93% of pixels within 10 levels. Stacked and
heat-map artifacts are under `target/ui-lab/parity-certification/`; the
remaining differences are workspace data, ClickUp promotional/update chrome,
font rasterization, and icon artwork, not fixed-region geometry.

Refreshed 2026-12-18 after the shell follow-up (location-header actions,
configurable quick actions, Tray, custom sections, customizer live preview,
and the 6 px status strip): List/panel fixed-chrome MAD is menu 4.56,
workspace bar 3.87, rail 10.34, sidebar top 11.25, tabs 10.21, table header
2.71, and the equal-size panel crop 6.78 (89.62% within 10 levels). The
Calendar capture in `certify_1920.py` remains the 2026-12-10 baseline because
its fixture workspace is not checked in; regenerate it when the fixture is
recreated.

The remaining structural gaps are missing components, not pixel nudges:
Replies, Assigned Comments, Posts, Assigned to me, Planner/Teams/Forms, and
the task-panel Subtasks/dependencies/checklist/attach sections. Those are
tracked in `docs/clickup-parity-todo.md`; do not claim pixel parity for them
until they exist.

Assignees are now real data: `assignees: [...]` in frontmatter, a table
column, an inline cell editor, and a task-panel property. A local people
registry stores names, titles, email addresses, and avatar colours; teams are
still TODO.

## Implemented

- Frameless window with a black 23 px title bar, drag, double-click maximize,
  resize edges, and minimize/maximize/close controls.
- ClickUp menu strip: plain File, Edit, View, History, Window labels with a 6 px
  inset and no resting button boxes, matching the live capture; folder, task,
  list, save, find, palette, theme, sync, and window actions still work.
- Title bar uses ClickUp's `View | Location | Workspace (Kind)` title
  (for example `List View | Sikka Pay | Sikka (List)`), with the brand glyph at
  15 px and a regular 12 px title at x = 27.
- Workspace bar (parity pass 2026-12-18): neutral 27 px workspace pill sized to
  the name, the pinned Planner shortcut with today's day number beside it,
  back/forward arrows, and a 360×28 centred search pill with the magnifier,
  `Search`, and the inline `Ctrl J` hint right after the label. The
  top-right cluster matches ClickUp 3.5.452 order on a 26 px grid: Create
  (check + plus, opens the shared create menu), Inbox, Calendar, Record a Clip,
  Talk to Text, Reminders, then the 24 px avatar with contrast initial, status
  dot and chevron. The old workspace-bar Create split chip is gone. Reference:
  `target/clickup/bar-left-4x.png`, `bar-center-2x.png`, `bar-right-2x.png`.
  Clip/Talk to Text show honest local placeholder toasts.
- 28 px recent strip between the workspace bar and the content, always
  allocated so the rail, sidebar, central pane, and task panel start at
  y = 119 even with no chips; chips inset 10 px, 26 px tall, overlapping the
  bar by 3 px, with 16 px icons.
- 64 px rail slot with a floating 52 px rail panel (6 px gutter), 62 px top
  items and a tighter 56 px bottom group (12 px bottom margin):
  - Top: Home (open-task badge), Spaces, Planner (calendar glyph with today's
    date), Teams (People directory), Docs, Dashboard, Forms, Goals, More.
  - Bottom: Labs (Settings → Labs), Install (releases page), Invite (People →
    Add person).
  - More opens a popover with Whiteboards, Automations, Chat, Sprints, Command
    bar, and Edit navigation rail; the old extra rail buttons are no longer
    drawn directly. Labels are 10.5 px, active tiles 35 px, and badges use a
    dynamic 17 px pill (`99+` caps).
  - The rail customizer now lists only the nine ClickUp rail items. Reference:
    `target/ui-lab/shell-pass2b.png`, `target/clickup/rail-top-4x.png`, and
    `rail-bottom-4x.png`.
- Location-header actions (2026-12-18 follow-up): workspace, Space, and Folder
  breadcrumbs are clickable jump targets; the right side adds ClickUp's compact
  `SyncUp`, `Automate`, `Ask`, `Share`, and bordered `Manage` controls before the
  overflow and Add-task buttons. `Share` copies a `maham://` link and `Manage`
  opens the scoped List, Folder, or Space settings dialog.
- Workspace switcher: clicking the workspace pill opens a popover with the
  current workspace, recent local workspace folders (up to eight, persisted),
  `Open folder`, `Reveal workspace folder`, and the `Ctrl/Cmd+Shift+O` binding.
  The shortcut opens the same switcher from anywhere. Reference:
  `target/ui-lab/shell-sidebar-parity/workspace-switcher.png`.
- Configurable top-bar quick actions: `Profile and settings` → `Customize quick
  actions` (or right-click any top-bar action) toggles Create, Inbox, Calendar,
  Record a Clip, Talk to Text, and Reminders with Reset/Done; enabled icons stay
  flush against the avatar. Reference:
  `target/ui-lab/shell-sidebar-parity/quick-actions-dialog.png` and
  `quick-actions-changed.png`.
- Pinned Tray block above the sidebar footer: task and Doc context menus expose
  `Add to Tray` / `Remove from Tray`, entries persist in preferences, the Tray
  header collapses/reopens, clicking opens the task or Doc, and right-clicking a
  row removes it. Shows up to four rows in both Home and Spaces sidebars.
  Reference: `target/ui-lab/shell-sidebar-parity/task-row-menu.png` and
  `tray-pinned.png`.
- Custom sidebar sections after Favorites: create from the sidebar contextual
  menu or Customize navigation → Sections, rename, reorder, collapse, hide/show,
  delete, and drop dragged Lists, table tasks, or Doc-tree rows onto a section
  header. The Customize navigation dialog now has Sidebar / Sections / Rail tabs,
  a live preview of visible items, section controls, visibility switches, and
  Show all reset. Reference:
  `target/ui-lab/shell-sidebar-parity/sidebar-context.png`,
  `customizer-sidebar.png`, `section-rename.png`, and
  `custom-section-created.png`.
- Window status footer: a 6 px bottom strip with a rule, sync-state dot, and an
  accessible hover summary of sync state, current workspace, local-workspace
  mode, and the Ctrl+K / Ctrl+J shortcuts.
- Sidebar footer: a dark 40 px strip with a top rule and an 8 px rounded pill
  with a flag icon: `Priorities` when nothing is pinned, `1 Priority` or
  `N Priorities` otherwise. It opens a popover of the priority tasks and
  Manage priorities on Home. The old Customize sidebar footer button is gone;
  the customizer remains on sidebar right-click and in the rail's More menu.
- Sidebar: ClickUp's Home structure at 30 px rows with a 40 px header - 16 px
  semibold title; the resting header is one 46 x 33 outlined capsule with a
  26 px Create half and a 20 px Collapse half. Search lives in the workspace
  bar, the customizer opens from sidebar right-click and the rail's More menu,
  and the footer holds the dark Priorities pill strip. Rows are New, Inbox,
  Replies, Assigned Comments, All Spaces, Everything, All Tasks, My Tasks,
  Today & Overdue, Personal List, More, then a group rule, Favorites, a second
  group, and the space tree. **Everything** opens every task, **My Tasks** is a
  real assigned-to-me page grouped by due date with an assigned
  comments/checklist summary, and **All Spaces** opens Spaces Home.
  Reference: `target/ui-lab/workspace-pages/spaces-home.png`.
  Nav icons are 16 px with an 8 px inset and 8 px icon gap; row hover/selection
  is the same 7% white ClickUp uses. The tree adds a bordered `All Tasks –
  workspace` tile aligned to the same icon centre and label inset as the Space
  rows (both sidebars), coloured Space initials, and `+ New Space`. Expanded
  Spaces and Folders draw one 2 px `#222222` guide at the parent's icon centre
  down to the bottom of their last visible descendant; collapsed containers and
  empty folders draw no guide, and the two sidebars share the same deferred
  guide painter. Space, folder, and list privacy locks sit after the label the
  way ClickUp shows them. `+` / `...` hover actions open the ClickUp-style create and
  rename/delete menus. Right-click a space for New list / New folder / Rename /
  Delete, a folder for New list / Rename / Delete, or a list for Rename / Delete.
  The collapse action hides the panel; the rail reopens it. Drag a list onto a
  space or folder to move it there, and drag a task row onto a list to file it
  there; both show an accent drop outline. Dragging a folder onto another Space
  moves the folder tree, lists, tasks, and saved metadata together and reports
  the new identity. Reference: `target/ui-lab/folder-move/folder-moved.png`.
- Home cards: My Work groups assigned tasks into Overdue, Today, Next, and
  Unscheduled with an inline completion circle. Assigned Comments lists assigned
  threads with Resolve/Open. Personal List creates a list named Personal when
  missing and offers a quick-add field. Reminders lists task reminders with
  Open/Snooze/Done. Priorities is a hand-picked, reorderable task list whose top
  three appear in the profile menu. Recents records recently opened tasks, Docs,
  views, and Dashboards. Manage cards adds, removes, and reorders all cards, and
  each card has a bottom-right grip for vertical drag-resize. Reference:
  `target/ui-lab/home-cards-tall/home-cards-tall.png`,
  `target/ui-lab/card-resize/card-resized.png`,
  `target/ui-lab/recents-history/recents-history.png`, and
  `target/ui-lab/profile-priorities/profile-priorities.png`.
- Task clipboard: Ctrl/Cmd+C copies the selected task or bulk selection;
  Ctrl/Cmd+V duplicates it into the current List; Ctrl/Cmd+Shift+V duplicates it
  under the selected task. The row context menu exposes Copy task, Paste as
  task, and Paste as subtask. Reference:
  `target/ui-lab/clipboard-paste/clipboard-paste.png`.
- Creation dialogs match ClickUp's structure: `Create a Space`, `Create a
  Folder`, and `Create List` are wide modal sheets with an icon tile, name
  field, space/folder selector, and a right-aligned primary action in a divided
  footer. The list row's `+` opens New task with that list preselected; the
  space/folder `+` and the top-bar **Create** chip open the shared create menu.
  Reference: `target/ui-lab/create-menu/create-menu.png`.
- `Create a Space` follows ClickUp's Details step exactly: 580 px sheet, 12 px
  radius, 24 px body padding, semibold `Create a Space` title, the ClickUp
  description sentence, an `Icon & name` label with a 34 px coloured initial
  tile and the `e.g. Marketing, Engineering, HR` placeholder, a `Description
  (optional)` field capped at 350 characters, and a divided footer with `Use
  Templates` on the left and a disabled-until-named `Continue` on the right.
  Privacy, default visibility, permissions, and owner controls are intentionally
  omitted.
- Popup menus use ClickUp's own surface metrics: a 220 px menu with a 12 px
  radius and 8 px vertical padding, 30 px rows with 16 px coloured type icons,
  14 px/400 labels, 6 px row radius, a 7% white hover, inset rules, and
  `#ff8589` destructive actions. Selection is shown with a trailing check.
- The rail's **Spaces** item opens ClickUp's hierarchy-only Spaces sidebar:
  a `Spaces` header with a bordered split create button, an `All Tasks -
  workspace` row in a bordered hierarchy tile, coloured Space initial tiles,
  folder and list rows with indent guides, and a `New Space` footer. `Home`
  switches back to the Home sidebar; the active mode persists.
- The always-visible **Favorites** strip is 28 px tall and the top chrome ends
  in a 1 px `#2A2A2A` rule across the full window width, with the sidebar and
  content starting below it, exactly as in ClickUp. There is no rule above the
  strip. It lists only explicitly starred items — favorite Lists (in
  `favorite_lists` order), favorite Docs (title order), and favorite tasks
  (title order, stored as `favorite: true` in the task frontmatter) — so
  navigating around never reorders, adds, or removes chips. Clicking a chip
  opens the List, Doc, or task; right-clicking removes only that favorite
  explicitly. The sidebar has square corners and 1 px left/right rules.
  Reference: `target/ui-lab/favorites-bar/favorites-strip.png`,
  `favorites-menu.png`, and `favorites-removed.png`.
- Workspace storage: `tasks/<Space>/<List>/<task>.md`,
  `tasks/<Space>/<Folder>/<List>/<task>.md`, or
  `tasks/<Space>/<Folder>/<Subfolder>/<List>/<task>.md`. Spaces are top-level
  directories, folders group lists, one nested subfolder level groups more
  lists, and lists hold the task Markdown. Legacy flat lists
  (`tasks/<List>/`) are moved into `tasks/My Space/` on open; hidden
  `.maham-space` and `.maham-folder` markers keep empty containers alive. The
  sidebar renders subfolders indented between their parent folder and its direct
  lists; folder menus create and rename subfolders, and list create/move/rename/
  duplicate keep the full subfolder path. Subfolder rows open the same colour,
  icon, privacy, settings, archive, and restore flows as top-level folders, and
  dragging a subfolder onto another top-level folder moves its whole tree.
  Reference: `target/ui-lab/subfolder/subfolder-list-created.png` and
  `target/ui-lab/subfolder-drag/subfolder-drag-after.png`.
- List header: breadcrumb with list icon and star, `...` actions, add task.
- View tabs: saved views from `views` in `tasks/.maham.yaml`. The default set is
  Board, Calendar, and List. Right click a tab for Duplicate, Move left/right,
  Pin to front, Protect, Make private, Require, Set as default, Rename, and
  Delete (the last view cannot be deleted and protected views disable
  Rename/Delete). Drag a tab onto another tab to reorder it; an accent line
  marks the insertion point. Pinned views sort first with a star; private views
  show a lock. Reference: `target/ui-lab/view-menu/view-menu.png` and
  `target/ui-lab/view-reorder5/view-reordered.png`. The settings for grouping, filters, sort,
  columns, row height, subtasks, and closed-task visibility stored on each view.
  The strip uses a 2 px white active underline flush on the full-width rule
  across the central pane below the tabs, spanning the full active tab. Tabs
  use 16 px icon boxes with 4 px horizontal padding, a 2 px gap before the
  label, 2 px between tabs, and a 28 px rounded hover pill. The first tab
  starts on the content edge. The breadcrumb, tabs, and view-specific
  toolbar stay visible on Calendar, Workload, Gantt, Timeline, and Activity,
  matching ClickUp's chrome. Private views show a small lock on their tab.
  Channel was removed at the user's request.
  Reference: `target/ui-lab/view-state/list-restored.png`,
  `target/ui-lab/view-filter/list-filter-restored.png`,
  `target/ui-lab/view-columns2/list-no-priority-restored.png`, and
  `target/ui-lab/picker-create/calendar-tabs.png`.
- The view `...` menu sorts by any visible column and adds any number of
  **Then by** tie-breakers; each level keeps its own direction. The full chain
  persists in `sort.then_by` and in saved view settings, and clearing the
  primary sort clears the chain.
- `+ View` opens ClickUp's full picker sheet in the central pane instead of a
  small menu: a 668 x 40 px capsule search field with a 34 px Private/Pin bar,
  and a 690 px three-column grid of view tiles (List, Gantt, Calendar / Board,
  Dashboard, Table / Timeline, Activity, Workload / Mind Map, Team, Map /
  Gallery) plus Files (Doc, Whiteboard, Sheet / Form, Embed, Collection).
  Dashboard, Sheet, Form, Embed, and Collection stay visible but disabled. The
  sheet starts 52 px below the tab rule; the section label sits
  38 px below the bar; tiles are 30 px rows on
  a 32 px pitch with 230 px columns. Private and pinned views persist in the
  workspace config, and search filters both sections. Reference:
  `target/ui-lab/view-picker/view-picker.png`,
  `target/ui-lab/picker-search/picker-search.png`, and
  `target/clickup/clickup-new-view.png`.
- Milestone tasks toggle from the task panel More menu. They persist as
  `milestone: true` in frontmatter and render as warning-coloured diamonds in
  List rows, Calendar chips, Board cards, and Gantt rows. Reference:
  `target/ui-lab/milestone2/milestone-list.png`.
- The **Timeline** view is available from `+ View` and the View menu. It reuses
  the Gantt renderer over a 14-day window with status-coloured bars, a task
  column, day headers, a today line, and previous/next 14-day navigation.
  Reference: `target/ui-lab/timeline/timeline-view.png`.
- The **Activity** view is available from `+ View` and the View menu. It shows a
  newest-first live feed of task changes for the current view, grouped by date,
  with author initials, change text, task title, time, hover rows, and
  click-to-open tasks. Reference: `target/ui-lab/activity/activity-view.png`.
- The **Gantt** view is available from `+ View` and the View menu. It renders
  dated tasks as status-coloured bars across the current month using start and
  due dates, with a task column, day header, today line, month navigation, and
  click-to-open rows. Bars drag horizontally to shift start and due dates
  together (live preview while dragging, one undoable task update on release).
  Dragging within 4 px of a non-milestone bar edge resizes that edge instead:
  the left edge changes only the start, the right edge only the due, with a
  one-day minimum span, a resize cursor, and a subtle edge highlight. A missing
  start or due date is created when the drag adds a span, while milestones stay
  fixed-width. Waiting-on dependencies draw elbow arrows between bars.
  Reference: `target/ui-lab/gantt-drag/gantt-after-drag.png`,
  `gantt-arrows.png`, and `target/ui-lab/gantt-resize/gantt-resize-after.png`.
- The **Workload** view is available from `+ View` and the View menu. It shows
  each person plus Unassigned across the current week, counts tasks due per day
  with tinted cells, shows weekly task totals and estimate rollups, and supports
  Today/previous/next week. Dragging a non-empty day cell onto another day moves
  every task in that cell to the target date, with an accent drop outline and a
  moved-count toast. Reference: `target/ui-lab/workload2/workload-status.png`
  and `target/ui-lab/workload-drag2/workload-after.png`.
- The **Board** view shows status columns with draggable cards and a sticky
  add-card row that opens an inline title field in place. Enter creates the card
  at the bottom of the column with that column's status and keeps the field open
  for the next card; Escape cancels. Dragging a card within its own column shows
  a 2 px accent insertion line before the first card, between cards, or after
  the last, and the drop writes a midpoint `order` so the position survives
  reloads. While an explicit sort is active the line is disabled and the board
  shows a "Sorted by …" hint instead of ignoring the manual order.
  Each column header opens a WIP menu with a
  custom maximum and 1/2/3/5/10 presets; the header count switches to
  `count/limit`, turns amber one task before the limit, and the column turns red
  when over capacity. WIP limits persist per saved board view. Cards use the
  same relative due labels as the table (`Today`, `Tomorrow`, weekday), keeping
  danger/warning colours for overdue and today. Every card also shows its
  workspace task-type glyph in the type colour on the title row. Board card
  density is saved per view: Customize view offers Small/Medium/Large, which
  change padding, title size, and avatar scale while keeping the type glyph,
  priority, due chip, and assignees visible. The **Swimlanes** menu groups cards
  inside each status column by Assignee, Priority, Tag, or Task type, with a
  lane label and count; the choice persists in preferences. Dropping a card on
  another lane header rewrites that lane field (assignee, priority, tag, or task
  type). Within-column reordering pauses while lanes are active so the visible
  group order cannot write a misleading `order`. Reference:
  `target/ui-lab/board-swimlanes/board-swimlanes-priority.png` and
  `target/ui-lab/board-lane-drag4/board-lane-after.png`.
  An empty status column shows a
  compact filled panel with a muted status glyph, "No tasks", a short hint, and
  an inline Add task link that opens the same draft row; the panel gives way to
  the draft while it is open. Reference:
  `target/ui-lab/wip/board-wip-limit.png`,
  `target/ui-lab/board-relative-dates.png`,
  `target/ui-lab/board-types/board-types.png`,
  `target/ui-lab/board-inline/board-inline-created.png`,
  `target/ui-lab/board-reorder/board-reorder-insertion.png`,
  `target/ui-lab/board-reorder/board-reorder-after.png`,
  `target/ui-lab/board-reorder/board-reorder-sorted-hint.png`,
  `target/ui-lab/board-cards-density/board-cards-compact.png`,
  `target/ui-lab/board-cards-density/board-cards-large.png`,
  `target/ui-lab/board-empty-column/board-empty.png`, and
  `target/ui-lab/board-empty-column/board-empty-created.png`.
- The **Gallery** view is a saved view kind available from `+ View` and the
  View menu. It renders a responsive card grid with Small, Medium, and Large
  sizes persisted per view in `gallery_size`. Cards have a cover, title,
  status pill, due date, up to three tags with a `+N` overflow pill, assignee
  initials, and a direct-subtask progress bar with a done/total label. The
  panel Subtasks section supports grip-drag reorder among siblings
  (persisted via the manual `order`), a Promote to task menu action, and
  searching by custom id matches the task directly. A cover
  uses the task's local asset cover, a
  Markdown image in the description, or a bare http(s) image URL; other tasks
  get a status-tinted theme-aware cover with the task-type glyph and list
  name. The local-first build decodes workspace images but never downloads a
  remote cover: a remote URL instead contributes a deterministic tint and an
  external-link badge. Hover actions open, complete, or show a more menu for
  the card; click, double-click, and Enter all open the task panel. Gallery
  supports status section headers when `Group` is Status and a flat grid for
  every other group field, because cards have no column axis. Reference:
  `target/ui-lab/gallery/gallery-medium.png`,
  `target/ui-lab/gallery/gallery-large.png`, and
  `target/ui-lab/gallery/gallery-empty.png`.
- The **Mind Map** view is a saved view kind available from `+ View` and the
  View menu. It turns the current filtered task set into a left-to-right tree:
  tasks without a visible parent become roots, visible subtasks nest under
  their parent, and children filtered out of the set are promoted to roots.
  Mind Map is the one view that keeps subtasks visible even when the saved view
  hides them: the parent/child links are the content it draws, so it always
  builds its tree from the full filtered set.
  Rounded cards show a status dot and pill, title, assignee initials, and a
  direct subtask count, joined by curved status-coloured connectors. Drag
  empty canvas to pan, Ctrl/Cmd + scroll to zoom (40–200%), and use Fit or
  Reset with the live zoom percentage. Click selects a node, double-click or
  the node menu opens the task panel, and the chevron badge collapses a branch
  and reports the number of hidden descendants for the session. Every node is
  a real task and the menu can add a subtask, rename in a small dialog, or
  request the inspector's existing delete confirmation. Reference:
  `target/ui-lab/mind-map/mind-map-expanded.png`,
  `target/ui-lab/mind-map/mind-map-collapsed.png`, and
  `target/ui-lab/mind-map/mind-map-empty.png`.
- The **Team** view is a saved view kind available from `+ View` and the View
  menu. It shows one box per active person, in the People registry order; ad-hoc
  assignee names follow alphabetically and the Unassigned box is always last.
  Each box has the person's initials in their registry colour, name, title,
  open/completed counts, a capacity line, and a completion bar. Capacity sums
  the open tasks' time estimates against the same 40-hour week for everyone
  (`Xh of 40h estimated`), because Maham does not invent per-person working
  hours; open tasks without an estimate are counted separately. Boxes show up to
  six task rows ordered by due date then creation, and `+N more` opens the
  filtered task list for that person or Unassigned. Tasks with several
  assignees appear in every relevant box. Show completed starts off and is
  stored in the view's existing `show_closed` setting, so filters, search, task
  type, and closed visibility all drive the rows and counts. The Group control
  stays available, but Team is inherently assignee-grouped: changing the saved
  group field never replaces the person boxes. With no tasks the view shows an
  empty state and Add task; when the registry has no active people it points to
  the People page. Reference:
  `target/ui-lab/team/team.png`, `target/ui-lab/team/team-more.png`, and
  `target/ui-lab/team/team-empty.png`.
- The **Map** view is a saved view kind available from `+ View` and the View
  menu. It plots every visible task that has a readable Location custom field
  once per value, so a task with two Location fields contributes two markers.
  Marker colour follows the task status. The basemap is drawn locally with an
  equirectangular projection, a graticule, and a small embedded continent
  outline; there are no tiles, geocoding calls, or network requests. Wheel zoom
  and drag-to-pan cover 1×–8×, with Reset and Fit controls and a zoom label.
  Nearby markers collapse into count bubbles at low zoom; clicking a bubble
  zooms in. Clicking a marker opens a compact preview with title, list, status,
  location, and Open task. The toolbar reports `N pinned · M without location`
  and lists unlocated visible tasks in a dialog. With no coordinates the view
  explains how to add a Location field. Reference:
  `target/ui-lab/map/map-cluster.png`, `target/ui-lab/map/map-preview.png`, and
  `target/ui-lab/map/map-empty.png`.
- The **Table** view is a saved view kind that reuses the full-width task grid
  without group headers, so tasks read as one spreadsheet-like table. It has its
  own tab, active underline, and window title. A 36 px gutter before the
  checkbox/Name column shows muted 1-based row numbers, counting visible subtask
  rows; List and Board stay gutter-free. The row-number gutter, selection cell,
  and Name column stay frozen while other columns scroll horizontally, with a
  divider/shadow only while scrolled and synchronized vertical scrolling.
  Multi-cell ranges work in the shared grid (List and Table): drag across
  cells or Shift+click / Shift+arrow to select, Ctrl+C copies tab-separated
  values to the OS clipboard and an internal range clipboard, Ctrl+V pastes
  from the range anchor reusing per-column parsing (computed
  Formula/Rollup and read-only columns are counted as skipped), and Ctrl+D
  (or the cell menu's Fill down) fills the top row down. The cell context
  menu also offers Copy range / Paste range / Fill down. Plain clicks still
  open the inline cell editor and re-anchor the range. Reference:
  `target/ui-lab/table-range/table-range-selected.png`,
  `table-range-filled.png`, and `table-range-pasted.png`.
  `target/ui-lab/row-numbers/row-numbers-list.png`,
  `target/ui-lab/row-numbers/row-numbers-table.png`,
  `target/ui-lab/table-view/table-view.png`,
  `target/ui-lab/frozen-columns/frozen-name-row-numbers.png`, and
  `frozen-name-no-row-numbers.png`.
- List toolbar: `Group: <field>` purple pill with layers glyph, `Subtasks`,
  `Me Mode` quick assignee toggle with the current user, then Columns / Filter /
  Closed / Assignee / Customize / Add Task on the right. Me Mode uses the normal
  assignee filter, so it persists per saved view and clears with the chip. The
  group builder is a compact 374 px panel with Group by and Subgroup by field
  selects, an Ascending/Descending select, delete controls, and a field menu for
  Status, Assignee, Priority, Tags, Due date, custom fields, and None. The
  secondary field renders muted subgroup headers with counts inside each
  primary group, saved per view. Each group header's options menu can move the
  group up or down; the custom order is saved per view. Dropping a task row on a
  group header moves it
  to that status, task type, priority, assignee, tag, due bucket, or custom-field
  value, matching Board column drops. Reference:
  `target/ui-lab/subgroups/subgroups.png` and
  `target/ui-lab/group-drag/after-drag.png`.
  Reference: `target/clickup/clickup-group-menu.png`,
  `target/ui-lab/group-builder.png`, `group-priority.png`, and
  `target/ui-lab/me-mode/me-mode.png`.
- ClickUp table: grouped List with 36 px group headers (14 px checkbox at +23,
  20 px caret at +40, coloured group pill at +60, count, options, add task),
  48 px between groups, 36 px rows separated by a 1 px rule, 12 px/500 header
  labels, sortable header menus (Sort, Group, Move to start/end, Hide column),
  resizable columns, and an add-column circle at the table edge. The footer row
  carries `+ Add Task` with its options menu and a per-column `Calculate`
  control. Reference: `target/clickup/clickup-list-current.png` and
  `target/ui-lab/list-footer.png`.
- A built-in **Task type** column is off by default, so saved List and Table
  layouts keep their exact column anchors until it is enabled from Fields.
  Cells show the workspace type's 12 px icon and name in its catalogue colour;
  a task pointing at a removed type falls back to "Task" and a muted list
  glyph. Clicking a cell opens the status picker on its Task Type tab, and the
  column sorts by catalogue order. Normalizing an older configuration adds the
  column hidden without moving existing columns. Reference:
  `target/ui-lab/task-type-column/01-list-default.png`,
  `target/ui-lab/task-type-column/03-list-task-type.png`,
  `target/ui-lab/task-type-column/04-task-type-picker.png`, and
  `target/ui-lab/task-type-column/05-list-task-types.png`.
- Creator and audit date columns (all hidden by default): **Creator**
  (`created_by:` frontmatter, stamped from the current person at creation;
  legacy files stay empty and render "—"), **Created**, **Updated**
  (newest of creation, activity, comments), and **Closed** (`closed_at:`
  stamped on the transition into a done status across update/toggle/
  advance paths and cleared on reopen; automations run before stamping so
  their effects are reflected). All four sort, copy as `YYYY-MM-DD`,
  paste as read-only, and Creator groups List columns and subgroups. The
  comments header shows "Created by <name> · <date>" when recorded.
  Reference: `target/ui-lab/creator-columns/creator-columns-menu.png` and
  `creator-column-on.png`.
- Custom task IDs are stamped at creation as `PREFIX-N` in `custom_id:`
  frontmatter: the prefix resolves List → Space → `MAHAM`, and the number
  comes from a per-Space sequence persisted in `id_sequences:` (never
  reused after deletes, unchanged by moves, survives reloads). Legacy
  files without the field stay empty. The panel badge shows the real id
  (click to copy; legacy tasks fall back to the old hash code), and the **ID**
  column shows it after Name in every List and saved view by default (schema
  v3 migrates older workspaces) with (prefix, number) sorting. Table views now
  also render grouped rows by the active Group by field. Reference:
  `target/ui-lab/custom-id/custom-id-panel.png`.
- **Rank** is a built-in numeric importance/order field on every task
  (`rank: 25.5` in frontmatter; higher = more important, blank = unranked).
  It has an editable column after Priority, a Rank property in the task
  panel, CLI `--rank` / `--clear-rank`, MCP `rank` (number or null), is
  included in JSON task output, and sorts with missing values last.
- The Task type manager keeps the workspace catalogue: icon, name, colour, and
  task count per type, with up/down reorder, an inline add/edit form (name,
  twelve swatches or a hex field, and sixteen built-in Lucide icons), and a
  delete confirmation. The built-in `task` type stays available and cannot be
  deleted; deleting another type reassigns its tasks to `task` in the same
  command, clears matching filters, and refreshes every picker, column, board,
  grouping, and modal immediately. Reference:
  `target/ui-lab/task-type-manager/task-types-manager.png`,
  `task-types-add-form.png`, `task-types-edit.png`, and
  `task-types-delete.png`.
- Grouping works by Status, Assignee, Priority, Due date (Overdue / Today /
  Tomorrow / This week / Next week / Later / No due date), Tags, and custom
  fields. Status groups use filled status-coloured pills; assignee groups use
  avatars; priority, date, tag, and field groups use their type glyph. Group
  menus support collapse/expand, collapse all, expand all, select all, and add
  task. `Group: None` renders the flat list.
- Every group ends with its own **Add Task** row. Clicking it opens a real draft
  row at the end of that group; typing never overlaps the footer, Enter creates
  the task with the group's value pre-filled (status, priority, assignee, due
  bucket, tag, or custom-field option), and the draft stays open for the next
  task. New tasks persist an `order` value in frontmatter so they stay at the
  bottom of their group instead of jumping to the top. The group header `+`
  and group menu `Add task` open the same draft. Ungrouped lists keep one Add
  Task footer row.
- The **New task** dialog follows ClickUp's create modal: a header with Task,
  Doc, Reminder, Whiteboard, and Dashboard tabs (Task active with an underline),
  an expand button, and a circular close button; list and task-type selector
  chips; a large title input with a warm focus ring and the placeholder
  `Task Name or type '/' for commands`; a description area; and a pill toolbar
  for Status, Assignee, Due date, Priority, Tags, and + More. The Fields section
  toggles Show/Hide custom fields, renders per-kind inputs for the selected
  List's custom fields, and offers + Create new field (which opens the Fields
  panel on its Create new tab). The footer holds Templates, attachment and
  watch controls, and a Create task split button whose menu offers Create & add
  another. Creating a task applies the typed custom-field values and
  attachments after creation, and "Create & add another" preserves the chosen
  properties while clearing the text. Doc, Reminder, Whiteboard, and Dashboard
  tabs open their create flows directly. Creating a Bug/Feature/Idea writes the
  matching `task_type` in the same update as the other chosen properties.
  Opening the dialog prefills the fields from the active filters: a concrete
  Status, Priority, Assignee, Tag, Task type, and Today's due date. Board
  columns and grouped List drafts keep their own status or group value.
  Keyboard submit (Enter in the title, Ctrl/Cmd+Enter anywhere) and Esc still
  work. Reference: `target/ui-lab/new-task-redesign/01-default.png`,
  `target/ui-lab/new-task-redesign/03-fields-open.png`, and
  `target/ui-lab/new-task-redesign/27-required-error.png`.
- The **Fields** panel is ClickUp's right-side 320 px surface: search, Create
  new / Add existing tabs, a `Shown` section with accent switches, a
  `Properties` section for hidden fields, and custom-field edit/delete context
  menus. Field definitions support text, long text, number, currency, date,
  dropdown, labels, checkbox, email, phone, website, rating, progress, percent,
  date range, location, and people, with descriptions, required flags,
  palette-backed option colours, and default values. Percent is bounded 0-100
  and renders as a bar with a `%` value; date ranges store canonical
  `YYYY-MM-DD..YYYY-MM-DD` text and display collapsed (`Dec 1–5, 2026`); people
  fields store de-duplicated names and pick from the people registry in the
  task panel. Formula fields evaluate arithmetic over other fields by id in
  braces (`{estimate} * {rate} + 1`) and Rollup fields aggregate a source
  field over direct subtasks (sum/average/min/max/count); both resolve in
  the engine for tables, sorting, grouping, filtering, and export, render
  read-only in the panel, and reject direct writes. Relationship fields
  store linked task keys (picked from a task checklist in the cell editor
  and task panel, displayed as titles), and a Rollup can traverse a
  Relationship field to aggregate over linked tasks instead of subtasks;
  dangling keys are ignored. Reference:
  `target/ui-lab/formula-rollup/formula-rollup-list.png` and
  `target/ui-lab/fields6/create-field-form.png`,
  `target/ui-lab/fields2/fields-panel.png`, and
  `target/ui-lab/field-kinds/field-kinds-list.png`.
  The **Customize view** panel adds Show empty statuses, Show task
  locations, Show closed tasks, Compact/Medium/Tall row height, and link rows
  for Fields, Filter, Group, and Subtasks. Reference:
  `target/clickup/clickup-columns-panel.png`,
  `target/clickup/clickup-customize.png`, `target/ui-lab/fields-panel.png`, and
  `customize-panel.png`.
- The task priority model now matches ClickUp's five levels: Urgent, High,
  Normal, Low, and No priority. Legacy `medium` files read as Normal; new tasks
  default to No priority. Filters, grouping, board badges, the task panel, CLI
  values, colours, and sorting all use the same five-level order. Reference:
  `target/ui-lab/priority-groups.png`.
- Column calculations persist in `tasks/.maham.yaml`: None, Count, Filled,
  Empty, Sum, Average, Min, and Max, with duration formatting for time fields.
- List rows support drag reorder with an accent drop indicator. The new order is
  persisted to task frontmatter through `SetTaskOrder`, and tasks created inline
  stay at the end of their group. Reference: `target/ui-lab/list-drag-reorder.png`.
- Task panel adds Activity, Files, and Time tools beside Properties and
  Comments. Activity is persisted in task frontmatter and records creation,
  status/priority/due/assignee/tag/estimate changes, comments, attachments, and
  logged time. Files owns attachments and Time owns estimates and entries.
  Reference: `target/ui-lab/editor-activity-filled.png`, `editor-files.png`, and
  `editor-time.png`.
- Recurring tasks: the task panel Repeat row sets daily, weekly, monthly, or
  yearly rules and an interval. Weekly rules can select weekdays (Sun-Sat
  chips); monthly rules can repeat on the first/second/third/fourth/last
  weekday of the month; rules end never, on a date, or after a number of
  further occurrences (the count decrements along the series and the start
  date shifts with the due date). Completing a recurring task with a due date
  writes the next occurrence as a new Markdown task with an advanced due date,
  reset status and checklists, and cleared comments and time entries, unless
  the series has ended. Calendar continues to project future occurrences,
  honouring end conditions. Rules carry a series id (stamped on first set,
  inherited by spawned occurrences, persisted in frontmatter along with
  weekdays/monthly mode/end conditions); the Repeat page's This occurrence /
  Future occurrences / All occurrences scopes edit the whole series through
  `UpdateRecurrenceSeries`, preserving each occurrence's remaining count;
  Future/All scopes also offer a two-step confirmed delete of those
  occurrences to trash (`DeleteRecurrenceSeries`); **Detach this
  occurrence** clears only that task's series link (`DetachRecurrence`),
  leaving its rule intact so series edits skip it.
  Reference: `target/ui-lab/recurrence2/recurrence-set.png`,
  `recurrence-created.png`,
  `target/ui-lab/recurrence-depth/recurrence-repeat-page.png`, and
  `target/ui-lab/recurrence-series/recurrence-scope-all.png`.
- List header star toggles a list in the sidebar **Favorites** section. Favorites
  are stored under `favorite_lists:` in `tasks/.maham.yaml`, render with the
  list icon and task count, and open the list on click. The top Favorites bar
  shows favorite Lists, Docs, and tasks together without changing order as the
  user navigates; task favorites are stored as `favorite: true` in task
  frontmatter and toggle from the task row menu or task-panel header star.
  Reference: `target/ui-lab/favorites/favorite-after.png` and
  `target/ui-lab/favorites-bar/favorites-strip.png`.
- Task templates save a task's title, priority, tags, assignees, watchers, body,
  checklists, fields, and estimate into `task_templates:` in
  `tasks/.maham.yaml`. The New task dialog offers a Templates menu that creates
  a task from the blueprint in the chosen list, resetting checklist state, and
  Settings lists templates with delete. Reference:
  `target/ui-lab/task-templates/template-menu.png` and
  `target/ui-lab/templates-settings2/settings-templates-scrolled.png`.
- List templates snapshot a list's task tree into `list_templates:` in
  `tasks/.maham.yaml`. Settings → **List templates** saves the selected list
  (name, description, optional date shifting) and applies it into a space with
  a new name, recreating tasks and nested subtasks with fresh ids and remapped
  parents. Comments, tracked time, attachments, activity, and links outside the
  list are not captured; space templates remain. Reference:
  `target/ui-lab/list-templates/list-template-save.png`,
  `list-template-saved.png`, `list-template-apply.png`, and
  `list-template-created.png`.
- Folder templates capture a folder's direct lists, its one-level subfolders, and
  their task trees into `folder_templates:` in the workspace config. Settings →
  **Folder templates** saves a folder and recreates it in a space with a unique
  name, fresh folder/list directories, and remapped tasks; comments,
  attachments, time, and automations are not copied. **Duplicate folder** uses
  the same path-aware copying so subfolders and their lists stay under the
  copied tree. Reference:
  `target/ui-lab/folder-templates/folder-template-save.png`,
  `folder-template-apply.png`, and `folder-template-created.png`.
- Space templates capture a space's status catalogue, direct lists, folders,
  and task trees into `space_templates:`. Settings → **Space templates** saves a
  space and recreates it with a unique name, its scoped statuses, folders, lists,
  and remapped tasks. Comments, attachments, time, automations, and custom
  fields are not copied. Reference:
  `target/ui-lab/space-templates/space-template-save.png`,
  `space-template-apply.png`, and `space-template-created.png`.
- The sidebar **New** menu adds **New from template**, opening a picker with
  List/Folder/Space tabs, per-kind template counts, and empty states. Choosing a
  template opens the same destination/name/date-shift dialog used from Settings.
  Reference: `target/ui-lab/template-picker/template-picker-space.png`,
  `template-picker-apply.png`, and `template-picker-created.png`.
- Task dates: the Dates popup is a compact 300 px popover anchored to the Dates
  value. It shows Start and Due as full-width formatted fields (`Empty` when
  unset), clears both, and has Repeat and Remind rows that drill in to their own
  300 px pages (with a back row). Clicking Start or Due opens a month grid with
  previous/next month, weekdays that follow the start-of-week preference, a
  today outline, an accent
  selected day, Today/Clear actions, and a manual `YYYY-MM-DD` fallback.
  Selecting a day applies it immediately and returns to the main page. The
  popover keeps its content inside one layer so selecting a repeat, reminder, or
  date never dismisses it. Outside the popover, due dates use relative labels:
  Today, Tomorrow, Yesterday, or the weekday for the near week, then
  `Dec 8` / `Dec 8, 2027`; ranges read like `Today – Tomorrow`. The
  “Use absolute due dates” preference forces the absolute form everywhere.
  Reference: `target/ui-lab/date-calendar/date-main.png`,
  `date-calendar.png`, and `date-applied.png`,
  `target/ui-lab/relative-dates-panel-range.png`,
  `target/ui-lab/absolute-dates/absolute-dates-list.png`.
- Task reminders live in the Dates popup: no reminder, at 09:00 local on the
  due date, 1 hour, 1 day, or 1 week before, or a custom absolute local
  date-time. While the app is open, due reminders show a toast and persist a
  fired flag; changing the due date re-arms relative reminders.
  Reference: `target/ui-lab/reminder/reminder-set.png` and
  `target/ui-lab/custom-reminder2/custom-reminder.png`.
- Home/sidebar now has Replies and Assigned Comments pages backed by task comment
  threads. Each feed shows author, body, task/list context, timestamps, and the
  assigned person; clicking opens the task panel on its Comments tab. Reference:
  `target/ui-lab/replies-page.png` and `assigned-comments-page.png`.
- The Goals rail opens a Goals page with create/delete, persisted
  `tasks/.maham-goals.yaml` storage, measurable targets, manual progress values,
  percent bars, descriptions, owners, folders, start/due dates, and an editor
  for metadata and target names/values/current progress. Goals group under
  folder headings, Add target and the row pencil open the editor, targets can be
  added or removed, and the dashboard Goals card summarises progress and folders.
  Search filters by name, description, folder, or owner; Archived toggles a
  separate archived section, and each card can archive or restore the goal.
  Goal updates open in a modal with a progress-over-time chart built from saved
  update snapshots plus the current progress. Reference:
  `target/ui-lab/goal-chart/goal-chart.png`.
  Goals can name a parent goal, render active sub-goals with progress, and a
  parent without its own targets rolls up child progress; targets act as key
  results.
  Targets support number, currency, true/false, and task-completion kinds; a
  task-completion target tracks all tasks or one list and its progress updates
  live as tasks are completed. Each goal card opens an updates feed where
  updates store the author, timestamp, text, and a progress snapshot and can be
  posted or deleted.
  Reference: `target/ui-lab/goals-target.png`,
  `target/ui-lab/dashboard-goals3/goal-edit.png`,
  `target/ui-lab/dashboard-goals5/goals-folders.png`,
  `target/ui-lab/dashboard-goals6/goals-archived-one.png`,
  `target/ui-lab/dashboard-goals8/goal-task-saved.png`,
  `target/ui-lab/goal-updates/goal-updates-posted.png`, and
  `target/ui-lab/goal-subgoals/goal-subgoals.png`.
- The nav rail Docs opens a working Docs hub backed by
  `tasks/.maham-docs/*.md`: searchable nested page tree, Markdown editor,
  Create/Save/Delete, Ctrl+S, titles, and persisted timestamps. The tree nests
  pages through the `parent` frontmatter field, indents children under their
  parent, shows expand/collapse carets with session collapse state, and treats
  unknown parents as roots. A row's plus action or context menu creates a child
  page under that row, selects it, and focuses the title; the editor breadcrumb
  shows the parent trail and clicking an ancestor opens it. The editor adds
  a Markdown formatting toolbar (bold, italic, underline, strike, inline code,
  code block, headings, lists, checklists, quotes, dividers, links), an
  Edit/Preview toggle
  with rendered headings, emphasis, code, links, task lists, quotes, rules, and
  simple tables, a word count, and 700 ms autosave. Each Doc row has a persisted
  favorite star that toggles in place. Pages carry emoji icons from a searchable
  60-emoji picker (shown in the tree, breadcrumb, and Home rows) and covers from
  8 gradients, 6 solids, or existing `.maham/assets` images, rendered as a
  140 px scroll-with-page banner. Every successful title or body save keeps the
  previous page in `tasks/.maham-docs/.history/<doc-id>/`, newest first and
  capped at 20. The header **History** button opens a right-side drawer with
  relative timestamps, titles, word counts, rendered version preview, a
  line-by-line compare against the current page with added/removed colours, and
  an inline restore confirmation that explains the current page becomes a new
  version first. History is local Markdown (frontmatter included), hidden from
  the task scanner and Docs listing, and can be cleared after confirmation.
  Reference:
  `target/ui-lab/docs-empty.png`, `docs-editor.png`, `docs-saved.png`,
  `target/ui-lab/docs-format/docs-preview.png`,
  `target/ui-lab/docs-format5/docs-select-all-preview.png`,
  `target/ui-lab/docs-nested/docs-tree.png`,
  `target/ui-lab/docs-nested/docs-child-created.png`,
  `target/ui-lab/docs-nested/docs-collapsed.png`,
  `target/ui-lab/docs-icons-covers/docs-icon-cover.png`,
  `docs-icon-picker.png`,
  `target/ui-lab/docs-history/docs-history-versions.png`,
  `docs-history-preview.png`, `docs-history-compare.png`, and
  `docs-history-empty.png`.
- Docs **Image** and **File** toolbar pickers search workspace assets and insert
  Markdown at the cursor; absolute paths pasted from inside `.maham/assets`
  become relative, and other paths explain the restriction. Preview renders
  rounded local images with captions, missing-file placeholders, safe
  remote-image cards, media/file cards with native Open externally, and
  whole-paragraph bookmark/provider cards (YouTube, Vimeo, Figma, Google
  Docs/Sheets/Slides, Loom, Miro, Airtable) that never load remote embeds.
  Reference: `target/ui-lab/docs-media/docs-media-preview.png` and
  `docs-media-image-picker.png`.
- The Docs hub sorts by Updated, Created, or Title, filters favorites (flat,
  with starred children promoted), and has an Archived mode with muted rows and
  Restore. Row actions add Duplicate (fresh id, “copy” suffix, body/icon/cover/
  parent kept, comments and history cleared) and Archive/Unarchive. Reference:
  `target/ui-lab/docs-management/docs-favorites-sorted.png`,
  `docs-archived.png`, and `docs-duplicate.png`.
- The Docs tree search matches page titles and body text. The open page's
  **Export** menu writes Markdown with frontmatter or a standalone styled HTML
  document (headings, emphasis, lists, task lists, code fences, tables, links,
  images) into the folder chosen in the native picker, adding ` (2)`, ` (3)` to
  avoid overwriting. Reference: `target/ui-lab/doc-export/doc-export.png`,
  `doc-search-body.png`, and
  `target/ui-lab/doc-html-export/doc-export-menu.png`.
- A page's **Backlinks (N)** header menu lists every non-archived page whose
  body links to it with `[[Title]]` or `[[Title|alias]]`, resolving titles
  case-insensitively and opening the source page on click. A parallel
  **Mentions (N)** menu lists pages that name the title in plain text without a
  wiki link. Reference: `target/ui-lab/doc-backlinks/doc-backlinks-button.png`,
  `doc-backlinks.png`, and `target/ui-lab/doc-mentions/doc-mentions.png`.
- **Templates** in the Docs header saves the current page as a named page
  template (the title becomes `<name> template`) with its body, tags, and icon,
  creates a new page from any saved template, and deletes templates from
  **Manage templates**. Reference: `target/ui-lab/doc-template/doc-template-saved.png`
  and `doc-from-template.png`.
- Docs pages carry tags in frontmatter. The page header shows removable
  `#tag` pills and a **+ Add tag** input; Enter saves the normalized list. The
  Docs tree and global search match tags. Reference:
  `target/ui-lab/doc-tags/doc-tags.png` and `doc-tags-filter.png`.
- Docs pages can be marked **Wiki page**. The flag lives in frontmatter, copies
  through page templates, and the Docs hub **Wiki** filter narrows the tree to
  wiki pages. Reference: `target/ui-lab/doc-wiki/doc-wiki.png`.
- The view picker's **Doc** tile adds a Docs view tab to the active Space,
  Folder, or List. The view lists non-archived pages whose `location:`
  frontmatter matches the location (or a narrower child location), creates new
  pages with that location, and opens a page in the Docs hub. Reference:
  `target/ui-lab/docs-view/docs-view-empty.png`, `docs-view-created.png`, and
  `docs-view-filled.png`.
- Docs has a floating slash menu at the start of a line or after whitespace.
  Typing filters the sixteen block and inline commands, arrow keys navigate,
  Enter or a click inserts, and Esc closes. The menu never opens inside a code
  fence, inline code, a URL, or mid-word. Insertion edits the Markdown source:
  headings, lists, checklists, quotes, fenced code, dividers, a 3×3 table,
  `> [!NOTE]` callouts, links, today's date in the configured format, and the
  Image/File pickers. Preview renders Note, Tip, Important, and Warning callouts
  with tinted backgrounds and icons. The Mention command opens the local people
  picker and inserts `@Full Name`; Preview colours known people by avatar colour
  and leaves unknown `@text` plain. Typing shortcuts normalise `[] ` to
  `- [ ] `, `* ` to `- `, and a typed triple backtick to a closed fenced block.
  Selecting text and typing an inline delimiter (or Ctrl/Cmd+B/I) toggles
  emphasis without leaving Markdown. A floating selection toolbar (Bold,
  Italic, Strikethrough, Inline code, Link) appears above the selection in
  both Docs and task descriptions, applying through the same toggle/wrap
  helpers and restoring focus and selection afterwards. Task descriptions share the same
  floating slash menu (all sixteen commands, arrow-key navigation, caret
  anchor), mention picker, and line shortcuts as Docs; Image/File commands
  there open the existing attachment picker instead of inserting a link.
  Task descriptions also gain a full-screen editor (expand button in the
  format row) with Edit/Preview modes — Preview renders through the Docs
  media renderer over the shared workspace assets, and preview link/asset
  actions route back through the app's external-open handlers.
  Reference: `target/ui-lab/description-fullscreen/description-fullscreen-edit.png`,
  `description-fullscreen-preview.png`, and
  `target/ui-lab/docs-slash/docs-slash-filtered.png`,
  `target/ui-lab/task-slash/task-slash-menu.png`, and
  `target/ui-lab/task-slash/task-slash-heading.png`.
  `docs-slash-block-menu.png`, `docs-slash-mention.png`, and
  `docs-slash-preview.png`.
- Docs blocks (blank-line-separated paragraphs and lists) have gutter drag
  handles at their first line: drag to reorder with an accent insertion
  line, or click for Turn into (heading 1-3, bulleted/numbered/checklist,
  quote, paragraph), Duplicate block, and Delete block. Block moves and
  transforms are pure Markdown edits shared via `markdown_format`.
  Ctrl/Cmd+Shift+Up/Down selects whole blocks, growing one block at a time
  (collapsed caret selects its block first), which also drives the floating
  selection toolbar.
  Reference: `target/ui-lab/doc-block-handles/doc-block-menu.png`,
  `doc-block-moved.png`, and
  `target/ui-lab/doc-block-selection/doc-block-selected-grown.png`.
- Docs pages carry a **Follow** button in the header (accent **Following**
  while active) backed by `watchers:` frontmatter via `ToggleDocWatcher`;
  following also works through `DocPatch.watchers`. A **Followers (N)**
  popover manages the full list: remove existing followers, add active
  registry people, or add an arbitrary typed name.
  Reference: `target/ui-lab/doc-follow/doc-following.png`,
  `doc-followers-menu.png`, `doc-follower-added.png`, and
  `doc-follower-removed.png`.
- Docs pages carry local comments in the same `comments:` frontmatter block as
  tasks. The header **Comments** button shows a count pill and opens a right-side
  drawer with an oldest-first thread, person-coloured initials, relative times,
  inline Markdown links and `@Full Name` highlights, hover Edit/Delete for the
  current person, an inline edit field, and a delete confirmation. The compose
  box sends with its button or Ctrl/Cmd+Enter, cancels cleanly, and has a people
  picker that inserts a mention at the caret. Comment-only changes refresh the
  page's `updated_at` but never create history versions, and opening Comments
  closes History. Reference:
  `target/ui-lab/docs-comments/docs-comments-thread.png`,
  `docs-comments-mention-picker.png`, and `docs-comments-empty.png`.
- The nav rail Dashboard now opens a live workspace dashboard with
  total/open/completed/overdue cards, status and priority bars, assignee
  workload, recent activity, and a Goals card. **Manage cards** adds, removes,
  and reorders Summary, Status, Priority, Tag usage, Weekly completion,
  Workload-by-status, Goals, Workload, and Activity cards, persisted in
  preferences; the page scrolls when enough cards are enabled. Utility cards add
  assigned and unassigned counts with a proportion bar, a local plain-text note,
  and a titled bookmark that opens http/https links, all persisted in
  preferences and available through **Manage cards**.
  Filter narrows every card by status, priority, assignee, or list, shows
  removable filter tokens with a Clear action, and reports "N of M tasks match".
  Summary stats and status/priority/workload bars open a task drill-down modal
  listing the matching tasks, and choosing one opens it in the list view.
  Templates applies Overview, Delivery, Team workload, or Goals card presets,
  Export copies either CSV or a self-contained HTML snapshot of the currently
  filtered tasks with key, title, status, priority, assignee, due date, and
  list, and the header shows a live indicator because cards recompute from the
  task store every frame.
  Chart cards add a status donut, priority bars, stacked tasks-by-assignee
  bars, a 30-day status-over-time line, and time tracked vs estimated with
  billable amount using the currency preference and an editable rate. They share
  a frame with Remove, responsive two/one-column layout, hover tooltips,
  legend drill-down, and honest sparse-data/empty states.
  Cards are per-instance configs (`DashboardCardConfig` in preferences;
  legacy kind-string lists migrate on load): Manage cards sets each
  instance's own status/priority/assignee/list filter, Wide span, and
  Duplicate, applied on top of the dashboard filters including drill-downs.
  A bottom-right grip drags card height (clamped 120-900, persisted), a
  top-left grip (on hover) drags cards to new positions with an accent
  drop outline (before/after by drop half), and chart-card menus offer
  Duplicate/Wide/Remove.
  Reference: `target/ui-lab/dashboard-cards/dashboard-manage-cards.png` and
  `target/ui-lab/dashboard-cards/dashboard-resized.png`, plus
  `target/ui-lab/dashboard-goals2/dashboard-goals-visible.png`,
  `target/ui-lab/dashboard-goals/dashboard-default.png`,
  `target/ui-lab/dashboard-filter/dashboard-filtered.png`,
  `target/ui-lab/dashboard-drill/dashboard-drill-open.png`,
  `target/ui-lab/dashboard-templates/dashboard-templates.png`,
  `target/ui-lab/dashboard-new-cards/dashboard-new-cards.png`, and
  `target/ui-lab/dashboard-utility-cards/dashboard-utility-cards.png`.
- The nav rail **Automations** opens a local manager backed by `automations:`
  in `tasks/.maham.yaml`. Each rule has one trigger, optional conditions, and
  one or more actions applied in order (up to 10), an enable switch,
  edit/duplicate/delete, and activity attribution. Legacy single-action
  `action:` configs still load. Triggers: task created, status changed
  (optionally to a status), priority changed (optionally to a priority),
  assignee added, due date set, comment added, task updated, attachment
  added, checklist completed, task archived, task restored, and on a
  schedule (every N minutes; the persisted clock fires the rule against
  every task passing its conditions at the start of the next command once
  due), and dependency resolved (fires on a task when its last waiting-on
  dependency completes — via update, toggle, or advance-status paths;
  cascades when an automation completes the dependent in turn). Conditions
  gate on status, status group, priority, assignee, creator, tag, task type,
  due-within-days, and custom fields (equals, not equals, contains, empty,
  not empty), combined with match-all or match-any. Actions: set status, set
  priority, assign or unassign someone, add or remove a tag, add a watcher,
  set a due or start date N days from today, set a custom field, post a
  comment, and **Wait (delay)** — a delay stops the run and persists the
  remaining actions as a pending run (`pending_automations`) that the
  engine processes at the start of the next command once due; the manager
  shows a "Scheduled delay pending" line with the countdown. Rules run in
  the engine and never overwrite fields the user explicitly set in the
  new-task dialog. Each rule keeps up to 20 recent runs (trigger, task,
  actions, and success or error) in `tasks/.maham.yaml`, with a Recent runs
  disclosure and Clear history action. Reference:
  `target/ui-lab/automations/automations-list.png`,
  `target/ui-lab/automations3/automation-created2.png`,
  `target/ui-lab/automation-runs/automation-run-history.png`,
  `target/ui-lab/automation-conditions/automation-conditions.png`, and
  `target/ui-lab/automation-delay/automation-delay-pending.png`.
- The nav rail **People** opens a local member directory backed by `people:`
  in `tasks/.maham.yaml`: add, edit, and remove people with a title, email,
  avatar colour, and per-person task count. Assignee avatars, chips, filter and
  group menus, workload, and the Home "Assigned to me" card resolve names and
  colours from the same registry, and the panel picker offers Assign to me.
  Reference: `target/ui-lab/people/people-added.png` and
  `target/ui-lab/people4/assignee-single.png`.
- The nav rail **Whiteboards** opens a local hub and infinite canvas. Boards
  persist under `whiteboards:` in `tasks/.maham.yaml`; the hub adds, opens, and
  deletes boards with scaled node previews, item counts, and dates. The editor
  pans with the hand tool or wheel, zooms from 25% to 250%, switches between
  dot, grid, and plain backgrounds, and has a six-tool rail (select, hand,
  sticky note, rectangle, ellipse, text, and connector). Items drag, select,
  recolour, resize from the bottom-right handle, edit text inline (double-click
  or Enter), and delete with Delete/Backspace. Connectors are directed edges
  that follow their nodes and are removed with them; undo/redo covers adds,
  moves, resizes, colours, text edits, connectors, backgrounds, and deletions.
  Reference: `target/ui-lab/whiteboards3/wb-hub-preview.png`,
  `target/ui-lab/whiteboards11/wb-two-cards.png`,
  `target/ui-lab/whiteboards10/wb-grid.png`, and
  `target/ui-lab/whiteboards13/wb-connector.png`.
- The Board has status columns with counts, header add buttons, draggable cards,
  cross-column status drops, within-column drag reordering with an accent
  insertion line, card status/list/tag/priority/due data, comment and attachment
  counts, assignee avatars, and a sticky per-column Add task row with inline
  title entry. Reference: `target/ui-lab/board-enhanced.png`,
  `target/ui-lab/board-inline/board-inline-created.png`,
  `target/ui-lab/board-reorder/board-reorder-insertion.png`,
  `target/ui-lab/board-reorder/board-reorder-after.png`, and
  `target/ui-lab/board-reorder/board-reorder-sorted-hint.png`.
- The sidebar/top-bar Inbox now opens a notification feed instead of unfiled
  tasks. It has All/Assigned/Comments/Updates tabs, unread dots and counts,
  relative timestamps, task/list context, Mark all read, per-item Mark
  read / Mark unread (when read) / Snooze (1 day) / Priority / Clear hover
  actions, Restore cleared and Unsnooze all bulk buttons, checkbox bulk
  selection with bulk read/unread/snooze/clear/high-priority/normal-priority
  actions, high-priority flags sorted first, and a persisted last-seen
  timestamp (read/cleared/snoozed/high-priority entry ids live in
  preferences).
  Reference: `target/ui-lab/inbox-feed.png`, `inbox-empty.png`, and
  `inbox-actions/inbox-item-actions.png`, `inbox-bulk-selected.png`,
  `inbox-bulk-priority.png`.
- Settings → **Notifications** controls in-app delivery per event (assignments,
  comments, status changes, due dates and reminders) plus a mentions-only
  filter. Quiet hours wrap across midnight and pause unread emphasis without
  hiding or delaying updates. The desktop-alerts switch stays disabled and is
  normalized to off because a local build has no delivery service. Reference:
  `target/ui-lab/notifications/notifications-default.png`,
  `notifications-filtered.png`, `notifications-quiet-hours.png`,
  `notifications-off.png`, `inbox-filtered.png`, `inbox-quiet-hours.png`, and
  `inbox-disabled.png`.
- Settings → **Keyboard shortcuts** lists eleven actions (palette, search, new
  task, settings, workspace folder, save doc, theme, sidebar, Inbox, Docs,
  Calendar) with click-to-capture, Esc cancel, Backspace unbind, per-row reset,
  and Reset all with confirmation. Duplicates block the change; hand-edited
  invalid or duplicate bindings fall back to defaults per action. Reference:
  `target/ui-lab/keyboard-shortcuts/shortcuts-table.png`,
  `shortcuts-capture.png`, and `shortcuts-duplicate.png`.
- Settings → **About** shows version, debug/release build, OS/arch, workspace
  path, the local-first guarantee, guide/release links, and Copy diagnostics.
  **What's new** embeds the last three releases and auto-opens once per version
  with a persisted dismissal. **Help** holds six topics and a shortcut reference
  read from the live registry. **Report a bug** builds a redacted diagnostic
  report (workspace path opt-in, logs explicitly not collected) with preview,
  clipboard copy, and native save. Reference: `target/ui-lab/help/about.png`,
  `about-and-whats-new.png`, and `bug-report-preview.png`.
- Settings → **App lock** stores a salted, iterated SHA-256 hash of a local
  passcode and can lock on startup or after 5/15/30/60 idle minutes, with
  **Lock now** in Settings and the palette. The full-window lock screen accepts
  Enter, shakes on a wrong passcode, and cannot be dismissed with Escape. Copy
  states plainly that this is a local screen, not file encryption; recovery
  uses the shown preferences path after quitting. Reference:
  `target/ui-lab/app-lock/`.
- Mutating commands append to a bounded JSONL audit log at
  `tasks/.maham-audit.jsonl` with UTC time, command, summary, task key, and
  actor; no-ops and reads are skipped and audit failures never fail a command.
  Settings → **Audit log** browses it newest-first with filter, Load more,
  Clear, and native export; the CLI adds `audit list` and `audit clear --yes`.
  The **API and webhooks** section states there is no hosted API and points to
  the CLI `--json` mode instead of fake tokens. Reference:
  `target/ui-lab/audit-log/audit-log.png`.
- Settings → **Labs** gates three default-off experiments: natural-language
  Dates input (`today`, `tomorrow`, `next week`, `next monday`, `+3d`, `+2w`),
  an 18% wider task inspector, and theme-aware weekend tinting in Calendar week
  view, with Reset Labs. Reference: `target/ui-lab/labs/labs-on.png`,
  `task-panel-wide.png`, and `calendar-weekends.png`.
- Settings → Appearance exposes **List density** (Compact/Medium/Tall) and
  **Board card density** (Compact/Medium/Large) with descriptions, plus
  persisted **High contrast** and **Reduce motion** switches. High contrast
  strengthens text, borders, panel separation, selection fills, overlays, and
  focus outlines through theme tokens in both light and dark palettes; Reduce
  motion sets the animation time to zero. Custom-painted view tabs, group and
  subgroup headers, Workload cells, board lanes, Home resize grips, and the goal
  chart expose accessible names. Reference:
  `target/ui-lab/density-and-contrast/appearance-density.png`,
  `rows-compact.png`, `rows-tall.png`,
  `high-contrast-dark-list.png`, and `high-contrast-light-list.png`.
- List keyboard navigation: arrow keys move the selected row, Shift+arrow
  extends the bulk selection, and editors/menus keep their own keys.
- Assignees are real: `assignees` in frontmatter, a built-in Assignee column
  with initial avatars, an inline cell editor, and a task-panel property with
  add/remove chips. The People page manages the local registry that supplies
  names and avatar colours, and now includes a person profile: avatar/name/
  title/email/colour, inline edit, assigned/open/completed counts, five recent
  tasks with click-to-open, View tasks, and delete. Inactive people are muted
  with a badge, excluded from new assignee/watcher choices and workload rows,
  while existing assignments still resolve; Deactivate/Reactivate is in the
  profile. Teams remain TODO. People can be marked as a person or an **AI
  agent** from the profile; the flag persists in the local registry and is
  intended for agent-backed teammates. People rows, profiles, Workload rows,
  and task-panel assignee/checklist-assignee pickers label agent-backed people
  with **AI**.
  Reference: `target/ui-lab/people-profile/people-profile.png`,
  `people-profile-edit.png`, and `people-profile-empty.png`.
- Watchers are real: `watchers` in frontmatter, a built-in Watchers table column,
  a task-panel property with avatar chips and a one-click **Watch**, and
  automatic watching when a task is assigned or a comment is posted. Doc
  comments auto-follow their author and every mentioned active registry person.
  Removing a watcher chip stops following. Reference:
  `target/ui-lab/watchers/watchers-watching.png`,
  `target/ui-lab/watchers-column/columns-watchers.png`, and
  `target/ui-lab/doc-comment-watchers/doc-comment-after.png`.
- Multi-select: each row has ClickUp's selection checkbox, each group header
  has a select-all checkbox, Ctrl/Cmd-click toggles rows, selected rows are
  highlighted, and the bottom bulk bar has status, priority, assignee, date,
  tag, move/add, copy, duplicate, archive, delete, and clear actions. Bulk
  status changes use the chosen id where a task's catalogue has it and otherwise
  map by status kind, then that catalogue's default and first status. The
  **Custom Fields** menu can also copy the first selected task's value for a
  field down to the rest of the selection. Right-clicking any table cell offers
  **Copy value** and **Paste value**; copy also writes the OS clipboard, and
  paste parses the text for that column (title, status, priority, due date,
  tags, people, list, estimate, and custom fields). Reference:
  `target/ui-lab/cell-paste/cell-before-paste.png` and `cell-after-paste.png`.
- Duplicate now has a chooser. The task panel's More menu opens **Duplicate…**
  with a destination picker grouped by Space and folder and checkboxes for
  subtasks (recursive), comments, attachments, checklists, custom fields, and
  time entries. The palette keeps the quick **Duplicate task** command and adds
  **Duplicate task…** for the selected task. Copies keep their status, priority,
  tags, assignees, dates, estimate, selected fields/checklists, and nested
  subtask parent links; waiting-on links are remapped inside the copied set and
  external dependencies are dropped. Attachments are re-stored as independent
  assets and the cover follows the copy. All copies are written with the main
  task last so a failure leaves nothing half-created. Reference:
  `target/ui-lab/duplicate-task/duplicate-dialog-default.png`,
  `duplicate-dialog-all-options.png`, and `duplicate-result.png`.
- **Merge into…** in the same menu combines a source task into a target chosen
  from a task picker, with toggles for comments, attachments, checklists,
  tracked time, description append, and source-field precedence. Tags,
  assignees, watchers, dependencies, and related links are unioned; subtasks are
  reparented to the survivor and the source is moved to Trash.
  Reference: `target/ui-lab/merge-tasks/merge-task-dialog.png`.
- Right-clicking a List/Table row opens a context menu with **Open task**, **Copy
  task ID**, **Copy task link**, **Duplicate**, **Archive/Restore**, and **Complete
  task/Reopen task**. Reference:
  `target/ui-lab/task-context-menu/task-context-menu.png`.
- Undo/redo stores up to 50 previous task snapshots for field/property updates.
  The task panel More menu restores the prior snapshot or reapplies the undone
  one; `Ctrl/Cmd+Z`, `Ctrl/Cmd+Shift+Z`, and `Ctrl+Y` do the same when no text
  field is focused. **Undo last delete** restores the newest trashed task, and
  pasted-asset attachment additions and checklist edits participate in undo,
  and list moves move the Markdown file back to its old path. Task creation can
  be undone/redone through the trash; a history panel remains.
- Task-row hover reveals ClickUp's quick actions at the right edge of the Name
  cell: add subtask, edit tags, rename, and assign, plus the far-right more
  menu. The status icon before the title opens ClickUp's status picker (210 px
  panel, 28 px segmented Status / Task Type tabs, 28 px search field, section
  headings, 28 px option rows with 16 px status icons, and a selected-row
  check). The picker now reads the task's Space status catalogue, so custom
  names, colours, order, kinds, and defaults flow through list groups, board
  columns, dashboard bars, bulk actions, and the task panel. The Task Type tab
  lists the workspace types (Task, Bug, Feature, Idea) with coloured icons and
  writes the chosen type to frontmatter; the panel header pill shows the type
  name and icon. Reference: `target/ui-lab/task-type/task-type-menu.png` and
  `task-type-pill.png`.
- **Statuses** opens from the status picker footer or the command palette, and
  Space/Folder settings add **Manage statuses**. The manager edits names,
  colours, kinds, order, and the default status for the workspace, a Space, a
  Folder, or a List, deletes a status by reassigning its tasks to the default,
  and resets a scope to inheritance. **Save as template** stores the current
  catalogue; **Templates** applies one to the current scope and remaps tasks to
  the nearest status, with a Manage templates submenu for deletion. The scope
  picker labels the scope. Reference:
  `target/ui-lab/space-status/engineering-manager.png`,
  `target/ui-lab/status-catalogue/catalogue-manager.png`, and
  `target/ui-lab/status-template/status-template-saved.png` and
  `status-template-applied.png`.
- Unknown status strings from external task files are preserved: the status id
  stays in the file, the row and panel show its raw name in a muted pill, and a
  status-grouped view adds a muted fallback group so the task never disappears.
  A status written as a display name is matched back to the catalogue.
  Reference: `target/ui-lab/unknown-status/unknown-status.png`.
- **Advance status** in the task row context menu and command palette moves a
  task to the next status in its effective catalogue, wraps at the end, and
  starts from the first status when the current id is unknown. Completing into a
  closed status still spawns the next recurring occurrence. Reference:
  `target/ui-lab/advance-status/advance-status-menu.png` and
  `advanced-status.png`.
- Tasks with subtasks draw a progress ring around their status glyph showing the
  nested completed/total ratio; hovering reports `done/total subtasks complete`.
  Reference: `target/ui-lab/subtask-progress/subtask-progress.png`.
- Home now opens a ClickUp-style **My Tasks** dashboard instead of the raw
  All Tasks list: `My Tasks` header with Manage cards/settings, a time-based
  greeting, and a configurable two-column card grid. Recents, Agenda, My Work,
  Assigned to me, Docs, Goals, and Time tracked cards can be added, removed,
  and reordered from Manage cards. Reference:
  `target/ui-lab/home-cards/manage-cards.png` and
  `target/ui-lab/home-cards/home-three-cards.png`. The task inspector is
  closed on Home and only opens when a recent task is chosen. Reference:
  `target/clickup/clickup-home.png` and `target/ui-lab/home.png`.
- Calendar is now a working day/week/month/year/agenda view: Today and a mode
  menu, previous/next period, range label, Filter/Closed/Customize, weekday
  headers, today marker, status-coloured task chips, overflow counts, task
  opening, and drag-to-reschedule in month and week views. Year shows twelve
  mini months with a compact seven-column grid, up to three status-coloured
  task dots per day, a today outline, and click-through to Day mode. Agenda
  lists the next 30 days grouped by date with weekday, status, priority, and
  due metadata, and steps by 30 days. Unfinished recurring tasks project future
  occurrences for every calendar mode with a repeat glyph.
  Reference: `target/clickup/clickup-calendar.png`, `target/ui-lab/calendar2.png`,
  `calendar-week.png`, `calendar-day.png`,
  `target/ui-lab/calendar-year-agenda/year.png`,
  `target/ui-lab/calendar-year-agenda/agenda.png`, and
  `target/ui-lab/calendar-recurring3/calendar-recurring2.png`.
- The list toolbar has a **Filter** pill that opens a 640 px ClickUp-style panel
  with a `Filters` header, Saved filters, a `Select filter` dropdown, and
  condition rows. The dropdown opens a floating 220 px searchable field menu
  with Status, Priority, Due date, Assignee, Tag, Task type, Watcher, and
  every custom field. Each condition is one compact row: field icon and name,
  a value button showing the current option, and a remove control. Clicking
  the value button opens a floating option menu with a check on the current
  value; picking an option applies it and closes the menu, and the menu is
  part of the panel's outside-click area so the panel stays open. Status
  conditions de-duplicate custom statuses against the built-in To do / In
  progress / Done labels, so the row stays one compact line. Conditions stack
  in one engine-owned list (`FilterCondition`, persisted per view and in
  saved filters) combined match-all (default) or match-any via the panel's
  "Match any condition" toggle, with a hint line naming the active mode.
  Custom-field rows carry an operator menu (is / is not / contains / is empty
  / is not empty) and a value input, and computed Formula/Rollup values
  participate. Status, Priority, Due date, Assignee, Tag, Task type, Watcher,
  and custom-field conditions are supported, with chips in the toolbar and a
  Clear all action. The task-type filter is captured in the saved view's
  settings with the other conditions, so switching tabs restores it and a
  view without one clears it. Legacy single-value view settings convert to
  the condition list during normalization. **Saved filters** opens an inline
  260 px panel that saves the current combination, lists saved snapshots,
  applies one on click, renames inline with the pencil control, and deletes
  with its trash control; snapshots persist in `tasks/.maham.yaml`.
  Remaining: nested OR groups and personal vs workspace saved-filter scope.
  Reference captures: `target/ui-lab/filter-conditions/filter-match-any.png`,
  `target/ui-lab/filter-audit/filter-add-current.png`,
  `target/ui-lab/filter-value-menu/filter-value-closed.png`,
  `target/ui-lab/filter-value-menu/filter-value-open.png`,
  `target/ui-lab/saved-filter/saved-filter-list.png`, and
  `target/clickup/clickup-filter-menu.png`.
- The task toolbar also has a transient **Search view** field. It narrows the
  current List/Board/Table results by title, description, status, assignee, or
  tag without touching workspace filters, and its clear control restores the
  full view. Reference: `target/ui-lab/view-search/view-search.png`.
- The unified Command Bar offers create, navigation, and action commands
  alongside task results. Matching commands appear under the Commands heading
  (up to six for an ordinary query; `/` or `>` lists every command). Commands
  cover new task/subtask/space/folder/list/doc/whiteboard/dashboard/goal/
  person/automation; Home, Inbox, Docs, Whiteboards, Dashboards, Goals, People,
  Automations, Settings; toggle theme, sync Git, search, open workspace,
  refresh, custom commands, and manage statuses. Arrow keys traverse results
  and commands and Enter runs the selection. When a task is selected, its task
  commands cover complete/reopen, advance status, assign to me, due
  today/tomorrow, watch/unwatch, duplicate, duplicate with options, archive,
  copy key, delete through the inspector confirmation, **New subtask**,
  **Set status: …** for every effective catalogue status, **Set priority: …**
  for all five levels, and **Move to …** for every List. Reference:
  `target/ui-lab/search-command-bar/search-command-bar-commands.png`,
  `target/ui-lab/search-test/search-commands-slash.png`, and
  `target/ui-lab/palette-task-actions/palette-task-actions.png`.
- The rail has no **Search** button, matching ClickUp 3.5.452: the top-centre
  search pill (magnifier, `Search`, inline `Ctrl J` hint, full 14 px radius) is
  a button that opens ClickUp's Command Bar dialog,
  as do `Ctrl/Cmd + J`, `Ctrl/Cmd + F`, `Ctrl/Cmd + K` (unified with the old
  command palette), `/`, the sidebar More row, the More popover's Command bar
  item, and the window menu's Find item. The old small command-palette surface
  is no longer opened anywhere; task actions, status/priority choices, and Move
  to List entries for the selected task are appended to the Command Bar's
  Commands section.
  The dialog is an 800 × 542 modal at 16% viewport height with a 1 px `#484848`
  border, 12 px radius and `#191919` surface: a 40 px header with the 16 px
  medium input, a 20 px clear button, and the Ask AI button; a 40 px source-tab
  row (`All`, `Maham`) with a 2 px active underline; a 40 px chip row with
  24 px kind pills (Tasks, Docs, Lists, Spaces by default, plus the `...` pin
  menu), 1 px divider, active-count `Filter` pill, and `Sort` pill; a 384 px
  results region; and a 36 px footer with search-history arrows, keycap tips
  and a Settings popover. Pinned kind chips are multi-select and paint the
  ClickUp active fill (`#2A2A2A`) and border (`#313131`). The Filter popover
  (`240 px`, 12 px radius) exposes Assignee, Creator, Location, Status, Task
  types and Archived with searchable sub-pages, per-row subtitles, checkmarks
  and a switch; the Filter pill reports `N Filter` and offers Clear filters.
  Sort offers Relevance, Last Updated, Last Created, Trending In Workspace and
  Trending For You (the trending modes keep relevance order locally). The `...`
  popover pins or hides kind chips with checkboxes and its own search field.
  Results are 34 px rows with 10 px radius, 16 px leading icon, 14 px title,
  muted `in List · Type` context, right-aligned relative age, and on
  hover/focus a white primary Enter button plus Preview, Copy link and Open in
  new window icon buttons. Empty queries show Saved searches, Recent searches
  and recent items before the workspace fill, while `/` or `>` shows every
  command and ordinary queries include up to six matching commands under a
  Commands heading. Arrow keys wrap through hits and commands, Enter opens or
  runs the selection, Ctrl+Enter opens a task/File in a second window, Escape
  closes popups first and then the dialog, and the footer history arrows step
  through committed searches. The Settings popover saves the current search,
  toggles Show commands and Include archived items, and clears recent searches.
  Saved and recent search persistence, query operators, preview strip,
  Clear search filters, and every result type's open behaviour remain intact.
  Reference:
  `target/clickup/pw-search-dialog.png`, `pw-search-typed.png`,
  `pw-search-filter.png`, `pw-search-sort.png`, `pw-search-more-chips.png`,
  `target/ui-lab/search-test/search-empty.png`, `search-typed.png`,
  `search-filter.png`, `search-commands-slash.png`,
  `target/ui-lab/search-test2/search-preview.png`, `search-kinds.png`,
  `search-sort.png`, `search-gear.png`,
  `target/ui-lab/search-test3/filter-assignee.png`,
  `filter-task-types.png`, `chip-tasks.png`, and
  `target/ui-lab/search-test4/filter-applied.png`, `saved-recents.png`.
  Sidebar evidence: `target/ui-lab/review-new.png`,
  `target/ui-lab/spaces-test/spaces-sidebar.png`,
  `target/ui-lab/shell-pass2b.png`, `target/ui-lab/shell-test/more-menu.png`,
  `planner-page.png`, `ctrl-k-command-bar.png`, and
  `docs/ui-lab/clickup-shell.txt`. Operator evidence:
  `target/ui-lab/search-operators/search-operators.png`,
  `search-operators-assignee.png`, and `search-operators-due.png`. People
  evidence: `target/ui-lab/search-people/search-people.png` and
  `search-person-profile.png`. View evidence:
  `target/ui-lab/search-views/search-views.png` and `view-opened.png`.
  Dashboard evidence: `target/ui-lab/search-dashboard/search-dashboard.png` and
  `dashboard-opened.png`.
- Settings → **Custom commands** stores up to twenty named command entries.
  Each opens an external `https://`, `http://`, or `mailto:` link, or copies
  saved text to the clipboard. Matching entries appear in the Command Bar's
  Commands heading; running one opens the link or shows a copied toast.
  Reference: `target/ui-lab/custom-commands/custom-command-added.png` and
  `custom-command-run.png`.
- Task names rename in place from the row pencil. The static and editable text
  share the same 500-weight 14 px face and baseline, and the editor is rendered
  in a child UI that cannot advance the row cursor, so row height and text
  position stay fixed entering and leaving edit mode.
- Checklists are stored in frontmatter (`checklists:`), shown in the task panel
  with collapse/expand, inline checklist and item rename, done/total progress,
  up/down reordering, delete confirmation, and per-item checkboxes. Item rows
  also carry an assignee menu (active people), a compact ISO due-date popover,
  and a More menu with reorder and delete actions. Items convert to subtasks
  (assignee, due date, and completion move across) and direct subtasks convert
  back into checklist items after an inline confirmation; created subtasks
  report their key in a toast, and reverse conversions move the child to the
  trash. Any checklist can be saved as a reusable template from its header and
  added later from the checklist menu. Reference:
  `target/ui-lab/checklists/checklist-rename.png`,
  `target/ui-lab/checklists/checklist-assignee-due.png`,
  `target/ui-lab/checklists/checklist-item-menu.png`,
  `target/ui-lab/checklists/checklist-convert-confirm.png`, and
  `target/ui-lab/checklists/subtask-to-checklist-confirm.png`.
- Subtasks are real child tasks in the same list (`parent:` in frontmatter).
  The list nests them recursively with 22 px per level, expand/collapse
  chevrons, a direct-subtask progress bar with a done/total label, and a
  **Subtasks** toolbar toggle. Board cards and Gallery cards show the same
  direct progress in their footer. The panel also lists the full recursive
  tree, shows "N of M complete" with a progress bar and an "including nested"
  secondary line, opens tasks, toggles done, and adds new ones. Its header
  shows a clickable parent breadcrumb; a missing parent becomes a muted "Parent
  unavailable" note. The row **+** action opens a persistent inline subtask
  input and expands the parent. Deleting a parent deletes all descendants.
- Verified table row metrics match ClickUp: 36 px rows, 40 px system cell,
  14 px selection box at +23, status icon at +64 (16 px), title at +92,
  22 px subtask indent, and a 52 px header label indent. Titles use 500-weight
  14 px text. The row pencil action opens an in-place, borderless rename input
  spanning the name column; Enter/blur commits, Escape cancels.
- Attachments are copied into `tasks/.maham/assets/`, stored as
  `attachments:` frontmatter, and listed in the panel with size, remove, and
  cover-assignment actions. Native file picking and drag/drop are supported.
- Time tracking stores `time_estimate:` seconds, optional per-assignee
  shares in `assignee_estimates:` (person + seconds; an explicit share
  wins, otherwise the total splits equally across assignees — see
  `Task::effective_time_estimate`/`assignee_estimate`), and `time_entries:`
  with `start`, `end`, `duration`, `description`, `billable`, and `tags`.
  The panel has an inline estimate editor with per-assignee rows (blank
  inherits the equal split; invalid rows block the apply), a start/stop
  timer, progress against the estimate, an "incl. subtasks" tracked-time
  rollup plus an "Estimate incl. subtasks" line, per-assignee share lines,
  sprint points (`sprint_points:` with per-assignee `assignee_points:`
  shares — explicit share or equal split, zero kept as a real estimate)
  editable from a **Sprint points** property row and a hidden-by-default
  table column with a "Points incl. subtasks" rollup line, and
  editable/deletable entries. The Time estimate column, sorting,
  footer totals, dashboard totals, and the Workload per-assignee sums all
  use the effective estimate. Entries
  are grouped into a timesheet by local calendar day, newest first, with
  Today/Yesterday headers, per-day totals, clock ranges, and a summary of total,
  billable, non-billable, and this week's time, plus a Week/Month calendar
  grid of daily totals above the list (clicking a tracked day filters the
  list to that day; month navigation arrows). Manual entries use a centered
  dialog. The list has **Time estimate** (inline editable) and **Tracked**
  columns; both are off by default in the column manager. Reference:
  `target/ui-lab/timesheet/timesheet.png` and
  `target/ui-lab/timesheet-grid/timesheet-month.png`.
  Images get thumbnails and a full-width cover banner; image and text
  attachments open in a preview window. The task panel adds an **Add cover**
  action, a picker over attached images with upload, replace/remove controls,
  and drag-to-reposition persisted as `cover_position` in frontmatter. Each
  attachment row copies its workspace-relative asset path; the Files header
  shows total size, copies every path, exports all attachments to
  `<workspace>/exports/<task>/` on native, and can attach an image pasted from
  the desktop clipboard. Image previews add Fit, zoom out/in from 25% to 400%,
  a live percentage, clockwise 90° rotation, horizontal/vertical flip,
  scroll-to-zoom, a center-square crop, 50% resize, and JPEG compression that
  attach new copies. Derived copies with the same stem are grouped as
  **Versions** (Original, Cropped, Half size, Compressed) in the preview, with
  **Restore as copy** and a **Compare original** thumbnail. Other attachment types show a file card with native Open
  externally. The task header shows “Saving…” while
  the debounced autosave is pending and "Saved" afterwards. Reference:
  `target/ui-lab/task-cover/cover-picker.png` and `cover-applied.png`.
- Global search includes attached files. Results show the file name, owning
  task, List, and size; opening one selects the task and reveals its **Files**
  tab. Identical name/task pairs are listed once. Reference:
  `target/ui-lab/search-files/search-files.png` and `search-file-open.png`.
- Dependencies store `waiting_on:` task keys in frontmatter; the panel shows
  waiting-on and derived blocking tasks, with add and remove actions. Self-links
  and direct/transitive cycles are rejected with typed errors, dangling ids are
  counted but ignored for blocking, closing a task warns about open subtasks,
  unchecked checklist items, and unfinished dependencies (one consolidated bulk
  dialog, Complete anyway to override), and panel/Gantt/Calendar/bulk due-date
  changes queue offers to shift transitive dependents by the same day delta.
- Within-view search is multi-term and includes task comments (body and
  author), watchers, and custom/file ids in addition to title, description,
  status, assignees, and tags. Reference:
  `target/ui-lab/view-comment-search/view-comment-search.png`.
- Non-blocking relationships store `related:` task keys in frontmatter. The task
  panel lists clickable direct and reverse references with add/remove actions;
  deleting a task clears links to it, and duplicates start without inherited
  relationships. Dependencies and related links also live in a dedicated
  **Relationships** rail tab; both headers collapse to summary counts for the
  session. Tasks also store linked Doc ids in `linked_docs:` frontmatter:
  the Relationships tab lists them with add/remove/open actions, and the Doc
  header shows reverse **Linked tasks (N)** for tasks that link to the page.
  Reference: `target/ui-lab/related-tasks/related-tasks.png`,
  `target/ui-lab/relationships-tab/relationships-tab.png`, and
  `target/ui-lab/task-linked-docs/task-linked-doc-added.png`,
  `task-linked-doc-open.png`, `doc-linked-tasks-menu.png`.
- Window footer: 6 px status strip plus the rail's Invite item and the
  sidebar's priority pill.
- Task comments: stored in each task's YAML frontmatter (`comments:`), in a
  separate **Comments** tab of the task panel (right-rail tab switch), exactly
  like ClickUp. The tab has a `Comments / Created …` header with the same
  14 px search/notification/filter icons, a 17 px body inset, a date separator
  and activity row above the composer, and ClickUp's composer: 23 px
  `Comment / Post` pills, an 80 px rounded input with the add/emoji/attach/
  sticker/GIF/mention/@/card toolbar, microphone, and split send button at the
  bottom, plus the three-slot tool rail (properties, comments, expand).
  Clicking the list's comment count opens that tab. Add/delete are engine
  commands; no account or database.
- Comment interactions: one-level threads with a reply composer, emoji reaction
  chips, edit with an `edited` marker, resolve/reopen, local assignee chips with
  clear, and cascading delete. Root threads can be followed/unfollowed from
  the overflow menu; followed threads show an unread count, and clicking it
  jumps to the first unread entry and marks the thread seen. Followed roots
  and last-seen timestamps persist in preferences. The hover toolbar exposes
  reply, reaction, and an overflow menu (follow, edit, assign, resolve,
  delete). The header search filters the feed as you type, and the filter menu
  switches All / Open / Resolved. New fields round-trip through `comments:`
  frontmatter (`parent`, `edited_at`, `reactions`, `assigned_to`, `resolved`).
  Reference: `target/clickup/comments-tab3.png` (real ClickUp) and
  `target/ui-lab/clickup/comments-tab/00-comments-tab.png` (Maham). New
  interaction captures: `target/ui-lab/comments-final.png`,
  `comments-hover-tools.png`, `comments-reaction.png`, `comment-search.png`,
  `comment-filter-menu.png`, `comment-edit-open.png`, and
  `comment-thread-follow/comment-thread-following.png`,
  `comment-thread-jumped.png`.
- Removed at the user's request: Teams and Forms rail sections, the Form and
  Google Sheets views, the Channel view, the Assignee table column, the gift
  action beside the workspace switcher, the Replies / Assigned Comments /
  Assigned to me / Posts sidebar rows, the Planner rail item, the Record and
  Voice notes top-bar actions, the task panel's Share, Integrate, and timer
  actions, and the separate task Activity view. The Activity and Apps tool-rail
  slots are gone; the Expand slot now opens the full task view.
- Task panel: up to 600 px wide (half of the space left of the rail/sidebar,
  minimum 360), ClickUp header with list switcher, task-type pill,
  generated `MAHAM-xxxx` id, 24 px title, 35 px property rows (Status,
  Assignees, Dates, Priority, Time estimate, Tags, Watchers) with inline values
  and popup menus,
  a Description editor with a Markdown toolbar (bold, italic, underline,
  strikethrough, inline code, H1/H2, bulleted/numbered list, quote), custom
  fields, and the right-hand tool rail. Private tasks show a lock beside the
  type pill and toggle through the `...` menu; the flag is stored as
  `private: true` for future sharing. There is no autosave/created/delete
  footer; Delete lives in the `...` menu and only shows a bottom confirmation
  bar when invoked. Reference: `target/ui-lab/description-format/description-format.png`.
- **Expand** opens a full-window task view with the rail and sidebar hidden and
  the task centred at 980 px; the header panel icon and the rail Maximize button
  both toggle it. **Collapse**, Escape, or closing the task returns
  to the list. All property, comment, file, and time controls remain available.
  Reference: `target/ui-lab/task-expand/expanded-task.png`.
- **Open in new window** (the header external-link icon or the `...` menu)
  launches a second native Maham process with `--workspace` and `--task`, which
  opens the task expanded in its own 1000×860 window. The web build shows an
  explanatory toast because it cannot spawn windows.
- Settings → Appearance adds a persisted **Week starts on** choice (Sunday or
  Monday). One shared helper drives the Calendar week grid and range label, the
  Dashboard “Completed this week” window, Workload and Timeline weeks, and the
  Time tab “This week” total. Reference:
  `target/ui-lab/week-start/week-start-setting-monday.png` and
  `target/ui-lab/week-start/calendar-week-monday.png`.
- Settings opens with **Workspace profile** and **Personal profile** cards. The
  workspace profile stores a display name, description, local slug, and avatar
  colour in preferences; a blank display name keeps the folder label. The
  personal profile edits the current person through `UpdatePerson` and notes
  that people live in the workspace with no cloud account. Saved names and
  colours update the switcher pill, window title, and Settings header.
  Reference: `target/ui-lab/workspace-profiles/workspace-profile.png`,
  `personal-profile.png`, and `workspace-switcher.png`.
- Settings → **Spaces** edits a local Space description, `#RRGGBB` colour, and
  built-in icon, persisted in `space_meta` in the workspace config. A valid
  colour and icon paint that Space’s sidebar tile. In the desktop app,
  **Archive Space** hides the whole directory under
  `tasks/.maham-archive/` without deleting files; archived Spaces list under
  **Archived** with a name search and **Restore**. The GitHub-backed web build
  leaves archive hidden. A **Private Space** checkbox records a local label and explains that
  Maham has no accounts or access control. The sidebar Space menu, Space
  overview, and Spaces browser → **Space settings** open an in-place Space
  settings dialog with that Space selected, without leaving the current page.
  A private
  Space shows a small lock badge on its sidebar tile. Space settings also
  accepts a **Task ID prefix** that Lists without their own prefix inherit.
  Reference:
  `target/ui-lab/space-settings/space-settings.png`,
  `space-sidebar-color.png`, `space-archive-confirm.png`, `space-archived.png`,
  `space-restored.png`, and `space-settings-menu.png`. Space prefix evidence:
  `target/ui-lab/space-id-prefix/space-id-prefix.png`. Archive search:
  `target/ui-lab/archive-search/archived-search.png`.
- **Duplicate Space** copies Space metadata and statuses, every Folder with its
  metadata and statuses, every List with List Info and statuses, and all tasks
  with subtasks and attachments. Copies are named `Space copy`, `Space copy 2`,
  and so on. **Export Space** writes every task in the Space as CSV or JSON
  through the native folder picker. Reference:
  `target/ui-lab/space-duplicate/space-duplicated.png`.
- Space settings chooses a **Default view** applied once when the Space opens,
  reorders view tabs, and marks views **Required**, blocking deletion until the
  requirement is removed; deleting a view clears its Space ordering,
  requirement, and default. It also opens the Space status catalogue through
  **Manage statuses** and chooses a **Default task type** inherited by its
  Folders and Lists. **Required fields** can mark workspace custom fields that
  must be filled before completing any task in the Space; **Field order and
  visibility** reorder those columns and hide them across the Space. Reference:
  `target/ui-lab/space-view-order/space-view-settings.png`,
  `space-default-view.png`,
  `target/ui-lab/space-task-type/space-default-task-type.png`,
  `target/ui-lab/space-required-fields/required-field-warning.png`, and
  `target/ui-lab/space-field-visibility/space-field-visibility.png`.
- Settings → **Lists** edits local List Info: description, `#RRGGBB` colour,
  built-in icon, start date, due date, and owner, persisted in `list_meta` in
  the workspace config. The colour and icon paint that List’s sidebar row, and
  metadata follows list, folder, and Space renames. The sidebar List menu and
  List overview → **List settings** open an in-place List settings dialog with
  that List selected. In the desktop
  app, **Archive List** moves the List directory to
  `tasks/.maham-list-archive/` without deleting files, and **Archived lists**
  restores it; metadata survives the round trip. **Duplicate list** copies its
  tasks, subtasks, attachments, and List Info into a new list with a unique
  name. **Export List** writes only that list's tasks as CSV or JSON through the
  native folder picker. A **Private List** checkbox records a local label with
  the same no-access-control warning as Spaces. A private List shows a small
  lock next to its sidebar icon. The GitHub-backed web build leaves both archive
  actions hidden.
  Reference:
  `target/ui-lab/list-settings/list-settings.png`,
  `list-archive-confirm.png`, `list-archived.png`, `list-restored.png`,
  `list-sidebar-color.png`, and `list-duplicated.png`.
- Settings → Lists → **Manage statuses** opens the status manager scoped to
  that List. Lists without an override inherit their Space or workspace
  catalogue; editing seeds a copy, and **Reset to inherited** removes the
  override and remaps tasks that used list-only statuses. Statuses keep names,
  colours, groups, order, and a default. Reference:
  `target/ui-lab/list-statuses/list-statuses.png` and
  `list-status-added.png`.
- List settings can mark workspace custom fields as **Required**, reorder them
  with up/down controls, and hide them with **Show** checkboxes. The list view
  applies the saved order and visibility only while that List is selected.
  Completing a task in that List counts empty required fields in the
  unresolved-work dialog and offers **Complete anyway**. Warning totals also
  include required fields in bulk completion. Reference:
  `target/ui-lab/required-fields/required-fields-warning.png` and
  `target/ui-lab/list-field-order/list-field-order.png`.
- List settings chooses a **Default task type** with a segmented control. New
  tasks created in that List receive the type in the engine, and the New task
  dialog preselects it unless a task-type filter already chose one. Reference:
  `target/ui-lab/list-task-type/list-default-task-type.png`.
- List settings chooses a **Default view** from saved views. When that List
  becomes active, the app applies the view and its layout once; manually
  switching views for the same List is not overridden until the List is reopened.
  Reference: `target/ui-lab/list-default-view/list-default-view.png`.
- List settings reorders view tabs and marks views **Required** with per-view
  checkboxes. Required views cannot be deleted while any List needs them, and
  deleting a view clears it from list order/defaults. Reference:
  `target/ui-lab/list-view-order/list-view-order.png`.
- Custom field definitions can be workspace-wide or scoped to a Space, a Folder,
  or one List. The field manager's **Scope** menu lists all three, stores the
  chosen identity in `tasks/.maham.yaml`, labels scoped fields in the field
  list, and the table and task panel show only fields that apply to the active
  List (and its Folder and Space). Defaults apply only to tasks created in the
  matching scope. Reference: `target/ui-lab/field-scope/field-scope-created.png`,
  `field-scope-design.png`, and `field-scope-general.png`.
- Task types use the same location scope. The task type manager's **Scope**
  menu stores a workspace, Space, Folder, or List identity, labels scoped types,
  filters the table's type catalogue and the New task dialog to the selected
  List, and filters Space, Folder, and List default-task-type pickers to the
  types that apply there. Reference:
  `target/ui-lab/task-type-scope/task-type-scoped-created.png`,
  `new-task-design.png`, and `new-task-general.png`.
- Moving a List to another Space keeps its tasks and remaps any task status that
  the target catalogue does not contain, matching by group and then default.
  List duplication copies tasks, attachments, and List Info; field ids stay
  stable, so copied values need no remapping.
- The Create List dialog chooses a Space and Folder, then optionally starts from
  a saved List template. Selecting a template prefills the List name and offers
  **Shift dates to today**; the created List becomes the active view. Reference:
  `target/ui-lab/list-templates-create/list-template-picker.png` and
  `list-template-created.png`.
- The sidebar List menu → **List overview** opens a read-only panel with the
  Space/Folder breadcrumb, description, dates, owner, privacy label, total/open/
  done/overdue counts, effective status breakdown, recent tasks, and a shortcut
  to List settings. Reference:
  `target/ui-lab/list-overview/list-overview.png`.
- The sidebar Folder menu, Folder overview, and Settings → **Folders** open an
  in-place **Folder settings** dialog for a local Folder description, colour,
  icon, and **Private Folder** label. The colour and icon paint the sidebar folder glyph;
  private folders get a lock. Metadata follows Folder renames and Space renames,
  and is removed when the Folder is deleted. Reference:
  `target/ui-lab/folder-settings/folder-settings.png` and `folder-sidebar.png`.
- **Archive Folder** moves the folder tree to
  `tasks/.maham-folder-archive/` without deleting files. Archived folders list
  in Settings → Folders with **Restore**; lists and tasks come back together.
  Reference: `target/ui-lab/folder-settings/folder-archived.png` and
  `folder-restored.png`.
- **Duplicate folder** copies the folder metadata, all its lists, list metadata
  and statuses, and tasks with subtasks into a unique sibling folder
  (`Website copy`, `Website copy 2`). Folder templates cover reusable copies.
  Reference: `target/ui-lab/folder-duplicate/folder-duplicated.png`.
- Folder settings chooses a **Default view**; opening the Folder applies it once.
  It also reorders view tabs and marks views **Required**, which blocks deleting
  them until the requirement is removed; deleting a view clears its Folder
  ordering, requirement, and default. **Export Folder** writes every task in the
  folder as CSV or JSON through the native folder picker, and **Default task
  type** is inherited by the Folder's Lists unless they override it. **Required
  fields** add to the Space and List requirements for completing tasks in the
  Folder, and **Field order and visibility** override or extend the Space
  settings for tables in the Folder. References:
  `target/ui-lab/folder-default-view/folder-default-view.png`,
  `target/ui-lab/folder-view-order/folder-view-order.png`, and
  `target/ui-lab/space-task-type/space-default-task-type.png`.
- The sidebar Folder menu → **Folder statuses** and Settings → Folders →
  **Manage statuses** open the status catalogue for one Folder. Lists inside the
  Folder inherit it unless they override it; Folders without a catalogue inherit
  their Space, then the workspace. Reset remaps affected tasks, and Folder/Space
  renames move the catalogues. Reference:
  `target/ui-lab/folder-statuses/folder-statuses.png`.
- The sidebar Folder menu → **Folder overview** opens a read-only panel with the
  Space breadcrumb, privacy label, list/task/open/done/overdue counts, per-list
  open totals with **Open** links, recent tasks, and a Folder settings shortcut.
  Reference: `target/ui-lab/folder-overview/folder-overview.png`.
- List settings accepts a **Task ID prefix** of 1–10 letters/digits. It is
  uppercased and prepended to new task ids, which remain the Markdown file
  stems; existing files keep their names. Subtasks, template tasks, recurring
  occurrences, checklist-created tasks, and duplicates inherit the target
  List's prefix. Reference: `target/ui-lab/list-id-prefix/list-id-prefix.png`.
- Settings → **Date & time** persists date format (mdy/dmy/iso), time format
  (12h/24h), timezone (Local plus curated fixed-offset zones), and currency
  (USD/EUR/GBP/JPY/CAD/AUD). One shared `formats` module drives table and task
  panel dates, date picker labels/hints, Time-tab clocks and timesheet headers,
  currency fields, billable markers, and goal currency. Dates stay ISO in
  Markdown. Reference:
  `target/ui-lab/date-time-currency/settings-date-time-currency.png`,
  `table-iso-24h-eur.png`, and `task-time-24h-utc.png`.
- Settings → **Task types** shows type counts and opens the Task Type Manager:
  add/edit/delete/reorder with stable slug ids, icon presets, colour
  swatches/hex, duplicate-name validation, task counts, and delete-with-
  reassignment to the protected default Task type. Reference:
  `target/ui-lab/task-type-manager/task-types-manager.png`,
  `task-types-add-form.png`, and `task-types-edit.png`.
- Settings → **Tags** lists every tag with its usage count and opens the Tag
  Manager: inline rename, merge into an existing spelling (case-insensitive),
  delete with confirmation, and an empty state. Renames and deletes rewrite task
  files and clean active, saved, and view tag filters plus task templates.
  Reference: `target/ui-lab/tag-manager/tag-manager-counts.png`,
  `tag-manager-rename.png`, and `tag-manager-delete.png`.
- Settings → **Trash** lists deleted tasks with their original list and relative
  deletion time, restores one task at a time (opening it in the inspector), and
  permanently deletes one entry or the whole trash after confirmation. Delete
  moves the Markdown file to `tasks/.maham-trash/` with a JSON sidecar, so the
  file stays out of every task view and the desktop store keeps it across
  reloads. Reference:
  `target/ui-lab/trash/trash-list.png`, `trash-delete-confirm.png`, and
  `trash-restored.png`.
- Settings → **Backups and export** creates atomic timestamped snapshots under
  `.maham-backups/` (tasks, config, Docs, assets; trash excluded), prunes to the
  10 newest, and lists recent backups with time, task count, size, and a native
  Reveal folder action. CSV/JSON export writes every live task with its
  space/folder/list, core properties, tags, assignees, timestamps, archived
  flag, and flattened custom fields. Native only; the web build disables it
  with an explanation. Reference:
  `target/ui-lab/backups-export/backups-and-export.png`.
- Settings **Storage** totals the attachment store under
  `tasks/.maham/assets`, lists the largest files, and reports assets no task,
  Doc, archived page, or trashed task mentions. **Remove unused files** deletes
  only those unreferenced assets and refreshes the totals. Reference:
  `target/ui-lab/storage/storage-before.png` and `storage-after.png`.

## Data and state parity

Pixel-identical screenshots also require identical data and state. The reference
capture shows 13 spaces, 9 category groups with 103 tasks, members, and every
group collapsed. Maham's demo shows 2 spaces, 1 folder, 3 lists, 3 category
groups, and expanded groups. Those cells cannot match pixel-for-pixel without the same content.
When comparing, either point the lab at a workspace seeded with the same data
(`--workspace`), or compare the chrome regions (title/menu/workspace bars,
rail, sidebar frame, view tabs, table header, panel frame).

## Agent interface

Agents have two local adapters over the same engine:

- `maham-cli --json` for shell access, with stable JSON and errors on stderr.
- `maham-mcp` for Model Context Protocol clients over stdio, with tools for
  workspace summary, Spaces/Folders/Lists, tasks, status changes, comments,
  moves, search, and Docs, plus workspace/task/doc resources.

Neither adapter opens a network port or writes task files directly. Every
mutation goes through `Engine::execute`. See [`docs/mcp.md`](mcp.md) for client
configuration and the tool table.

## Next

The hover/interaction state inventory lives in
[`docs/clickup-interaction-matrix.md`](clickup-interaction-matrix.md). Every
control is recorded in rest, hover, focus, and open states before it is
declared matched.

The complete, workstream-by-workstream gap list lives in
[`docs/clickup-parity-todo.md`](clickup-parity-todo.md). It covers the full
non-AI ClickUp feature catalogue, not only the visual work tracked here. The
short list below is the immediate sequence from that document.

1. **Statuses and priorities.** ClickUp uses per-space custom statuses and
   four priority levels (Urgent/High/Normal/Low) plus unset. Maham now has
   per-Space custom status catalogues with workspace inheritance, and the same
   five priority levels.
2. **Views.** Saved view tabs now persist their own grouping, filters, sort,
   columns, and display settings in `tasks/.maham.yaml`. Linked views,
   multi-level grouping, and view permissions remain.
3. **Spaces/folders.** Spaces, optional folders, and nested lists map to real
   directories. Lists and tasks can be dragged between spaces, folders, and
   lists. Per-space icons, members, and folder colours are still open.
4. **Task panel completeness.** Dependencies, subtasks, attachments, and
   watchers are not in the Markdown model. Assignees are now stored as names
   in frontmatter and can be edited from the panel, and the People page manages
   the local member registry; team support is still open. Comments are
   implemented; activity was removed at the user's request. Add frontmatter
   fields and UI only where the local-first promise still holds.
5. **Row and cell interactions.** Inline status/priority/due editing from the
   table, multi-select, drag handles, and ClickUp's exact context menus.
6. **Board view.** Match ClickUp's lanes, card anatomy, add-card row, and drag
   ghost.
7. **Settings pages and desktop Command Bar hotkey.** The unified ClickUp
   Command Bar surface, its `/` and `Ctrl+K`, `Ctrl+J`, `Ctrl+N`, and `Esc`
   shortcuts, and the shell workspace-bar/rail/sidebar parity now ship (see
   §2 and §7 of the TODO). Remaining: Settings page parity, built-in sidebar/rail
   drag reorder, and the OS-global Command Bar hotkey.
8. **Iconography.** Lucide is now the icon set (see `docs/credits.md`). ClickUp's
   rail uses 3D-style artwork; keep the Lucide glyphs but tune per-item colour
   and weight until the rail reads the same without copying ClickUp assets.
9. **Light theme.** Capture ClickUp's light theme and update the light tokens
   and chart/status colors.
10. **Motion and states.** Hover/press transitions, focus rings, toasts, empty
    states, loading, and error surfaces.

## Recent batches: comments, trash, overviews, search, import/export

- **Comment attachments + Markdown shortcuts.** Task comments carry
  per-comment `attachments:` (engine `AttachCommentBytes` /
  `RemoveCommentAttachment`, asset-store backed, image previews in the
  panel). Task comment composers, replies, and edits plus the Doc-comments
  drawer accept Markdown typing shortcuts (`[] `, `* `, ``` fences) and
  Ctrl/Cmd+B/I/U, and task comment bodies render inline Markdown. Lab:
  `docs/ui-lab/comment-attachments.txt`.
- **Universal archive/trash/retention (tasks + Docs).** Docs now trash like
  tasks (`tasks/.maham-trash/docs/` + sidecar) instead of hard-deleting;
  `TrashEntry` gains `kind` and `deleted_by`. Settings → Trash shows kind,
  location, deletion time, and author, offers Restore all, and a persisted
  retention window (Never/7/30/90 days, applied on listing). Whiteboards and
  Dashboards still hard-delete.
- **Spaces Overview + sidebar operations.** `Space overview` joins the
  Folder/List overviews (stats, folders, lists, recent tasks). The Spaces
  sidebar gained a search field filtering Spaces/Folders/Lists by name with
  branches expanded while searching. Labs: `space-overview.txt`,
  `sidebar-search.txt` (both screenshot-verified).
- **Search result actions and states.** Overlay rows expose Open, Preview,
  Copy link (`maham://…`), and Window (tasks/files) on the selected/hovered
  row plus Cmd/Ctrl+Enter; a preview pane renders under the results and the
  no-result state explains itself with a clear-filters action. Lab:
  `search-actions.txt` (preview and no-result screenshots verified).
- **Import/export/backup.** `ImportTasks` imports CSV/JSON (Maham's own
  export shapes and generic Title-first CSVs), creating missing
  Spaces/Folders/Lists and mapping typed custom fields; duplicate
  title+list rows are skipped with counts in the notice, so re-imports are
  no-ops. Settings → Backups & exports gained Import CSV/JSON alongside the
  existing backup and per-scope exports. Excel import, preview/dry-run UI,
  and in-app backup restore remain open.

## Recent batches: hierarchy, task lifecycle, views, whole products

- **Hierarchy & sidebar completion.** Sidebar list clicks navigate to the
  list; rename, duplicate, archive, and delete live in each row's three-dot
  menu (the sidebar multi-select bulk bar was removed). Double-click rename on Space/Folder/List rows,
  keyboard navigation (Up/Down/Left/Right with hover gating), Space
  drag-reorder (`space_order`), and Space colours in the list-editor picker.
  Labs: `sidebar-search.txt`, `sidebar-keyboard.txt`.
- **Task lifecycle completion.** New-task draft persistence in preferences
  (crash recovery), required-field validation that reopens the dialog with
  an error, multi-line panel titles, subtask-from-selection in the
  description toolbar, move/copy status+field remapping, task↔List
  conversion commands, and printable HTML task export (print to PDF).
- **Views & filters completion.** Creator and Comment-assignee conditions,
  "Me" operators, nested OR groups (`condition_groups`, saved filters and
  views), per-value counts in filter menus, filter-aware empty states,
  per-view manual order recorded on drag-reorder, linked views (tab-strip
  visibility per List), Everything-view and Me Mode toggles honoured by the
  engine in every view type, timed/all-day calendar rows sorted by effective
  time, and embedded views in Docs (`{{view:<id>}}`) and as a Dashboard card.
- **Whole products (local-first MVPs).** Forms (hub, submissions table,
  static HTML page export, submit-creates-task), Chat (channels, threads,
  reactions, unread counts, task-from-message), Sprints (entity, backlog
  moves, burndown report, spillover-to-backlog, Dashboard card), anchored
  Doc comments, whiteboard minimap, extra Dashboard cards (in-progress,
  closed, who's behind, worked-on, points, table, discussion), ICS
  import/export, ClickUp JSON and Markdown/Obsidian importers, workspace
  ZIP export, backup restore with a safety backup, an import-preview modal,
  and CLI `import`/`export`/`backup` commands. Labs: `forms.txt`,
  `chat.txt`, `sprints.txt` (all screenshot-verified).

## Foundations hardening, views completion, accessibility & certification

- **Data safety.** Task/config writes are atomic (temp file + rename in the
  filesystem store), Doc writes already were; opening a workspace takes an
  advisory `.maham-lock` (refreshed on writes, 30s TTL, stale locks taken
  over); the workspace schema migrated v1 → v2 (`SCHEMA_VERSION`, additive
  fields); integrity checks on load (duplicate keys, empty titles,
  dangling/cyclic parents, unknown lists, missing Doc parents) surface in
  Settings → Workspace; `BulkUpdateTasks` validates everything before
  writing anything and rolls back on mid-batch failure; store conformance
  tests now run the same operations against the filesystem and memory
  stores.
- **Views completion.** Creator/Comment-assignee conditions, "Me"
  operators, nested OR groups, per-value filter counts, filter-aware empty
  states, linked views, per-view manual order, Everything + Me Mode in the
  engine, timed calendar rows, printable/public HTML view export, a People
  filter popover, Board columns for embedded views, and calendar
  click-to-create.
- **Accessibility & performance.** Interface scale now reaches 200%
  (clamp + segmented options); reduced motion already maps to egui's
  animation time. An ignored 10k-task benchmark
  (`perf_10k_tasks_visible_and_search`) measures ~11ms visible-task
  collection and ~55ms search in a debug build.
- **§22 captures.** `docs/ui-lab/certification-batch.txt` captures Home,
  Spaces sidebar, Docs, Dashboard, Whiteboards, Forms, Chat, Sprints, and
  Settings at 1920×1040 in one AccessKit-driven run; layouts verified
  visually with no overflow. The batch was re-run in the light theme
  (`--theme light`), also clean, and Home was captured at 200% scale
  (960×520pt @2x): layout holds, with only minor rail-label crowding at
  that small logical size. Home was also captured high-contrast
  (`--contrast`) and at 125%/150% scales, all clean apart from the same
  rail crowding at small logical sizes. Measured diffs against ClickUp
  captures for these screens remain open. The lab gained an
  `assert_widget` step; `accessibility-smoke.txt` passes 11
  accessible-name assertions across the main screens.

## Platform essentials, mentions, calendar glance, embeds & certification

- **Platform (desktop).** `maham://` deep links (task/doc/view/list/space/
  dashboard) and `.md` file associations are registered in packager
  metadata; opening a task `.md` file resolves its workspace and opens the
  task. Task, Doc, and Dashboard windows spawn separate processes
  (`--task`/`--doc`/`--dashboard`, `--view` at startup); reminder firings
  also raise a native OS notification (Windows toast / macOS / Linux,
  best-effort). CI now runs a Windows/macOS/Ubuntu matrix.
- **Mentions.** Description and Doc mention autocomplete covers people,
  tasks, Docs, and lists; non-people insert `maham://` Markdown links that
  open in-app from previews. The cover picker is a workspace-wide gallery,
  and missing attachment files are flagged in the Files list.
- **Views.** Calendar Glance (Today/Tomorrow popup, click-to-open), Doc
  embeds gained inline advance-status (›) on Board columns and rows, and
  Mind Map subtask nodes can convert to standalone tasks.
- **§22.** `certification-batch.txt` now also captures Calendar and the
  Glance popup at 1920×1040; `docs/ui-lab/calendar-glance.txt` asserts the
  toolbar controls by accessible name. `accessibility-smoke.txt` passes 13
  assertions. Golden diffs (`certify_1920.py`) are unchanged from the prior
  baseline (menu MAD 4.55, workspace bar 4.12, rail 11.02, tabs 10.21,
  table header 2.71, panel 6.40).

## Desktop platform completion & quality pass

- **Tray, autostart, hotkey, updates (desktop).** A system-tray icon
  (Open / Quick add / Quit) with a close-to-tray preference (Windows/Linux;
  macOS tray pending run-loop integration), launch-at-login (Windows Run
  key, macOS login item, Linux autostart file) with a Settings toggle, a
  Windows global quick-add hotkey (Ctrl+Shift+M, `RegisterHotKey` thread;
  `--quick-add` / `maham://quick-add` everywhere), and a Settings
  "Check for updates" against the GitHub latest-release channel.
- **Quality/§22.** The certification batch was captured in light theme and
  high contrast (all screens) and Calendar at 150% scale — layouts hold;
  the light-theme sidebar search field was switched to the themed
  `search_input` during the pass. Calendar chrome golden diffs were added
  to `certify_1920.py` (workspace bar MAD 11.0 / 77% within-10, rail 13.7,
  tabs 9.85, calendar toolbar 6.71, grid top 4.17; the top menu strip
  differs because the ClickUp calendar capture sits at a different offset).
  List/panel diffs re-measured identical to baseline after regeneration.
  `docs/ui-lab/keyboard-smoke.txt` verifies Ctrl+K palette and Ctrl+J
  search flows by keyboard only. The 10k-task perf benchmark
  (visible ~10ms, search ~42ms debug) now runs as a CI gate on Ubuntu.

## Communication: Inbox tabs, focus mode, personal reminders

(Chat was explicitly skipped this round.)

- **Inbox tabs.** Mentions (entries whose comment mentions the current
  person) and Reminders tabs join All/Assigned/Comments/Updates. The
  Reminders tab lists personal reminders (create with date/time/recurrence,
  snooze 1h, complete, delete; overdue/fired states), upcoming task
  reminders (snooze 1h / dismiss), and the recent-notification log.
- **Personal reminders (engine).** `PersonalReminder` records (title,
  absolute instant, daily/weekly recurrence, optional assignee label)
  live in workspace config with Create/Reschedule/Complete/Fire/Delete
  commands; completing a recurring reminder advances it to the next future
  slot. Personal reminders fire through the same per-frame check as task
  reminders.
- **Focus mode & delivery.** Settings gained focus presets (1h/4h) with an
  Inbox banner; while active, reminder toasts/native alerts are muted, the
  badge counts mentions only, and every delivery (in-app/desktop/muted) is
  recorded in a capped 200-entry notification log in preferences. The
  previously force-disabled "Desktop alerts" preference is now a real,
  gated toggle for the native notification path.
- **§22.** `docs/ui-lab/inbox-reminders.txt` drives the Mentions/Reminders
  tabs, creates and snoozes a personal reminder, and toggles focus mode —
  all screenshot-verified. `accessibility-smoke.txt` passes 16 assertions.

## What "pixel identical" can mean

Every layout coordinate ClickUp exposes — panel edges, row heights, label
baselines, column x positions, colour fills — is matched exactly and asserted by
the screenshots above. A byte-for-byte identical image is not achievable while
keeping this repository's rules, for three reasons:

1. **Font rasterization.** ClickUp ships `Segoe UI Variable Text` and Windows
   renders it with ClearType subpixel antialiasing. Maham loads the installed
   `Segoe UI` (Windows here does not have the variable file) and egui rasterizes
   grayscale antialiasing. Glyph widths differ by 1–3 px and edge pixels differ
   everywhere text appears.
2. **Icon artwork.** ClickUp's rail and top bar use proprietary 3D artwork. The
   project rule forbids copying it, so Lucide glyphs fill the same boxes.
3. **Content.** Task titles, list names, counts, avatars, workspace names, and
   ClickUp's promo banner come from live data and are not part of the codebase.
   Chrome equality therefore has to be measured on the frame, not on cells.

If a screenshot of a specific ClickUp state is supplied, the remaining work is
limited to nudging coordinates and choosing closer Lucide glyphs. Actual
pixel-for-pixel equality requires licensing ClickUp's font and icon binaries,
which this project must not do.

## Rules

- Never copy ClickUp binaries, fonts, or icon files into the repository. The app
  keeps the Maham name and brand; only layout, spacing, colour, and interaction
  patterns are replicated.
- Keep engine boundaries: all mutations go through `Engine::execute`.
- Use the headless lab for visual checks; never take over the user's cursor.
