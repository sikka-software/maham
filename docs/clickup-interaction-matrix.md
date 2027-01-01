# ClickUp interaction matrix

This is the state-by-state recording checklist for UI parity. Every component
gets four captures where ClickUp has them: rest, hover, focus/active, and open
(menu, popup, or modal). Geometry and colours come from the computed CSS in the
Playwright browser, not from eyeballing a screenshot.

Reference conditions: ClickUp web in Playwright at 1920x1040, 100% zoom, dark
theme; ClickUp desktop 3.5.402 at 1920x1040 client area for the native shell.
Screenshots go under `target/clickup/states/`; extracted style JSON goes under
`target/clickup/states/styles/`.

**Shell follow-up 2026-12-18:** the unified Command Bar, workspace switcher,
configurable top-bar quick actions, location-header actions, sidebar Tray,
custom sections, Customize navigation live preview, and status strip are
covered by `docs/ui-lab/clickup-shell.txt`, `search-command-bar.txt`, and
`shell-sidebar-parity.txt` (screenshots under `target/ui-lab/clickup-shell/`,
`search-command-bar/`, and `shell-sidebar-parity/`).

## Shell

| State | Reference | Maham |
| --- | --- | --- |
| Title bar rest | recorded | implemented |
| Title bar window controls hover | pending | pending |
| Menu labels rest | recorded | implemented |
| Menu label hover | pending | implemented approximate |
| Menu open | pending | partial |
| Workspace pill rest/hover/open | partial | implemented: switcher popover with current, recent, Open folder, Reveal, Ctrl+Shift+O |
| Workspace search rest/focus/clear | recorded | implemented: opens Command Bar |
| Top-right action icons rest/hover | pending | implemented; right-click opens Customize quick actions |
| Quick actions dialog rest/toggle/reset | n/a | implemented (`shell-sidebar-parity/quick-actions-dialog.png`) |
| Recent strip chip rest/hover | partial | implemented: always-present Favorites strip, 28 px |
| Rail item rest/hover/active | partial | implemented; 62 px pitch, active tile, dynamic badge |
| Rail More popover open | pending | implemented (`clickup-shell/clickup-shell-more.png`) |
| Rail bottom group rest | recorded | implemented: Labs, Install, Invite |
| Location header breadcrumbs rest/jump | n/a | implemented clickable workspace/Space/Folder crumbs |
| Location header actions rest/hover | pending | implemented: SyncUp, Automate, Ask, Share, Manage |
| Sidebar header rest | recorded | implemented |
| Sidebar header Create/Collapse hover | partial | implemented |
| Sidebar row rest/hover/selected | recorded | implemented |
| Sidebar row add/ellipsis hover | pending | implemented approximate |
| Sidebar section header rest/hover | recorded | implemented |
| Sidebar custom section header drag target | n/a | implemented accent outline + drop (`shell-sidebar-parity/`) |
| Sidebar tree drag target | pending | partial |
| Sidebar footer rest/hover | pending | implemented: Priorities pill + popover |
| Tray header/item rest/hover/collapse | n/a | implemented (`shell-sidebar-parity/tray-pinned.png`) |
| Customize navigation tabs/switches/preview | n/a | implemented (`shell-sidebar-parity/customizer-sidebar.png`) |
| Window status strip rest/hover | n/a | implemented 6 px strip + tooltip (`shell-sidebar-parity/`) |

## Command Bar

| State | Reference | Maham |
| --- | --- | --- |
| Command Bar rest/empty | recorded | implemented: 800×542 modal at 16% viewport height, Recent searches, recent items |
| Command Bar typed/results | recorded | implemented |
| Kind chips hover/active/pin popover | recorded | implemented |
| Filter popover + sub-pages/switch | recorded | implemented |
| Sort popover | recorded | implemented |
| Result row hover/actions/preview strip | recorded | implemented |
| Command row selected/run | recorded | implemented: `/` lists all, plain queries show up to six commands |
| Settings popover | recorded | implemented |
| Footer history arrows/keytips | recorded | implemented |

## List view

| State | Reference | Maham |
| --- | --- | --- |
| Breadcrumb rest/hover | pending | implemented: clickable jump labels + header actions |
| View tab rest/hover/active/context menu | partial | implemented: 16 px icons, 4 px padding, 2 px tab gap, full-width underline, 28 px hover pill |
| Add-view menu | pending | partial |
| Group-by chip rest/hover/open | recorded | `Group: <field>` pill opens builder with field/order/delete and field menu |
| Subtasks chip | recorded | implemented (expanded/collapsed toggle) |
| Columns pill rest/hover/open | recorded | opens 320 px Fields panel with search, Shown/Properties, switches |
| Filter pill rest/hover/open | recorded | 640 px panel, condition builder, Status/Priority/Due/Assignee/Tag |
| Closed toggle off/on/hover | recorded | implemented |
| Assignee filter rest/hover/open | recorded | implemented |
| Customize pill rest/hover/open | recorded | 320 px Customize view panel with display toggles and row height |
| Add Task split pill rest/hover | recorded | white 89 px split button with options menu |
| View search open/focus | pending | implemented transient view search |
| Table header rest/hover/menu/resize | recorded | sort/group/move/hide menu, resize, add-column circle |
| Group header rest/hover | recorded | 36 px header, status pill, count, options, add |
| Group select-all checked/unchecked | recorded | implemented |
| Group options/add hover | recorded | collapse/expand/all, select all, add task |
| Group add row | recorded | per-group Add Task row; inline draft row, Enter commits with group value |
| Task row rest/hover/selected/completed | recorded | implemented |
| Task row selection checkbox | recorded | implemented |
| Task row hover quick actions | recorded | add subtask, edit tags, rename, assign |
| Task row context menu | recorded | favorite, Tray pin, copy/link/duplicate/archive/status/advance/goal |
| Task row status cell hover/menu | recorded | opens 215 px status picker with tabs, search, sections, and check |
| List footer Add Task / Calculate | recorded | add-task row with options and per-column calculations |
| List keyboard navigation | pending | arrow selection, Shift+arrow bulk extend |
| Home / My Tasks dashboard | recorded | greeting + cards, recents, agenda, empty states; My Tasks sidebar selected |
| Home recents / task open | recorded | recent task rows open the inspector over Home |
| Home cards empty states | recorded | Agenda, My Work, Assigned to me with CTAs |
| Calendar month grid | recorded | month navigation, weekday header, today marker, task chips |
| Calendar task chip | recorded | click opens task; status colour and overflow count |
| Toolbar Filter pill/panel | recorded | 640 px panel, condition builder, status/priority/due/assignee/tag conditions, chips |
| Filter condition rows | recorded | inline chips, remove, clear all |
| Bulk bar rest/hover/actions | recorded | 48 px bar; status/priority/assignee/date/fields/tag/move/copy/duplicate/archive/subtask/delete |
| Sidebar selected-lists bulk row | n/a | not used: list actions live in each row's three-dot menu; clicking a list only navigates |
| Task row assignee cell hover/menu | recorded | implemented (inline editor) |
| Task row due-date cell hover/menu | pending | partial |
| Task row priority cell hover/menu | pending | partial |
| Task row more menu | recorded | hover ellipsis menu with done/open/delete |
| Inline cell editor open/save/cancel | partial | implemented |
| Empty view/empty group/loading/error | pending | partial |

## Task panel

| State | Reference | Maham |
| --- | --- | --- |
| Panel header rest/hover | recorded | implemented |
| Prev/next/list/new-window/link/more/expand/close hover | partial | partial |
| Task type/ID/title | recorded | implemented |
| Status row rest/hover/picker | recorded | implemented |
| Assignees row rest/hover/picker | recorded | implemented (names) |
| Dates row rest/hover/date picker | pending | partial |
| Priority row rest/hover/picker | recorded | implemented |
| Tags row rest/hover/add | recorded | implemented |
| Time estimate/track time | pending | implemented |
| Description rest/edit/placeholder | partial | implemented |
| Add fields | pending | implemented as Fields section |
| Add subtask | pending | partial: create/open/toggle children |
| Relate items/dependencies | pending | partial: waiting-on/blocking add/remove |
| Create checklist | pending | partial: add/check/delete items and progress |
| Attach file | partial | picker/drop, thumbnails, preview, cover banner, remove |
| Comments tab header/search/bell/filter | recorded | partial: search and All/Open/Resolved filter work; bell/unread notifications pending |
| Comment thread hover/reply/react/edit/delete | recorded | implemented: hover tools, replies, six reactions, edit/save, resolve/reopen, assign/clear, cascade delete |
| Comment composer rest/focus/toolbar/send | recorded | partial: send, emoji, attach, mention work; sticker/GIF/voice/card and Post pending |
| Tool rail rest/hover/active | recorded | implemented |
| Time estimate value rest/hover/edit popup | recorded | implemented with duration parsing and clear |
| Timer start/stop/running/progress | recorded | implemented in the task panel; top-bar timer pending |
| Time entry row rest/hover/edit/delete | recorded | implemented; centered add/edit dialog |
| Task row checkbox/status/title spacing | recorded | implemented at ClickUp metrics |
| Row pencil inline rename | recorded | implemented; in-place input, Enter/blur/Escape |
| Subtask caret expand/collapse and counts | recorded | implemented with 22 px per-level indent |
| Row + subtask input | recorded | implemented as a persistent inline popup |
| Activity tab | pending | not implemented |
| Tray pin/unpin | n/a | implemented via task row context menu |

## Menus and overlays

| State | Reference | Maham |
| --- | --- | --- |
| App menu open/hover | pending | partial |
| Row context menu | pending | implemented (including Tray pin/unpin) |
| Sidebar context menus | partial | implemented: Customize sidebar, New section, Hide, section menu |
| Popup menu item hover/destructive/check | partial | implemented |
| Modal rest/close/primary-disabled | partial | implemented |
| Command palette rest/search/results | pending | unified into ClickUp Command Bar (see Command Bar) |
| Toasts success/error/info | partial | implemented |
| Tooltips | pending | partial |
| Keyboard focus ring | pending | partial |

## Other views and surfaces

| State | Reference | Maham |
| --- | --- | --- |
| Board column/card rest/hover/drag | pending | partial |
| Calendar day/week/month/event | pending | partial (month/week/day implemented) |
| Gantt/timeline/table/workload/map | pending | implemented core views, limited state capture |
| Docs/Whiteboards/Dashboards/Goals/Forms | pending | implemented MVPs |
| Chat/Inbox/notifications | pending | partial (Chat and Inbox tabs implemented) |
| Settings pages | pending | partial |
| Setup/onboarding | pending | partial |

## Recording procedure

1. Set the Playwright viewport to 1920x1040 and zoom to 100%.
2. Capture the rest state with `browser_take_screenshot`.
3. Hover the target, then capture the hover state.
4. For menus, click the target and capture the open state.
5. For keyboard states, focus the control and capture the focus ring.
6. Extract `getBoundingClientRect()`, padding, gap, font, line-height, colour,
   background, border, radius, shadow, and transition for the element and its
   visible children.
7. Save the JSON beside the screenshots and update the table above.
8. Implement the same geometry and state in Maham, then capture the matching
   UI-lab/desktop state and compare.

The table is deliberately conservative: “partial” means the geometry or one
state exists but the full interaction is not cloned yet.
