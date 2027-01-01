# ClickUp parity TODO

Last updated: 2026-12-18

> **Shell sync 2026-12-18:** Sections 2.1–2.4 and 7 were reconciled after the
> ClickUp 3.5.452 shell parity pass (rail, workspace bar, always-present
> recent strip, sidebar footer, and the unified Command Bar opened by Ctrl+K).
> Remaining unchecked or `Partial` items in those sections are the honest
> gaps. The rest of this document is the historical feature backlog and should
> be re-verified before planning from it.

This is the exhaustive gap list for making Maham behave like ClickUp in every
non-AI respect. It is deliberately broader than `docs/clickup-parity.md`: that
document records the pixel work already done, while this one records every
feature, state, platform surface, and engineering prerequisite still missing.

Reference baseline: ClickUp 3.5.402 on Windows (the captures in
`target/clickup/`) plus ClickUp's public feature catalogue for 2026. The
catalogue is used only as a checklist of user-visible behaviour; no ClickUp
code, assets, fonts, or icon files are copied into this repository.

## How to read this document

- `[x]` — shipped and verified in Maham.
- `[ ]` — missing or incomplete.
- `[ ] **Partial**` — present in a basic form, but not at ClickUp parity.
- A checked item is only checked when it works in the engine, persists to disk,
  appears in both themes, is reachable by mouse and keyboard, and has a UI-lab
  scenario.

### Definition of done for every feature

A feature is not "done" until all of these are true:

- [ ] The domain model and Markdown/storage representation are defined and
      documented.
- [ ] A typed `Command` exists for every mutation and `Engine::execute` is the
      only writer.
- [ ] The feature round-trips through `cargo test -p maham-engine`, including a
      workspace reload.
- [ ] The UI exposes it in the expected place, with the expected ClickUp
      layout, density, colour, and interaction.
- [ ] It is reachable by keyboard, by right-click/context menu where ClickUp
      offers one, and from the command bar where ClickUp offers a command.
- [ ] It supports multi-select/bulk actions when ClickUp does.
- [ ] It participates in filters, grouping, sorting, search, undo/redo, trash,
      and permissions when those systems exist.
- [ ] Loading, empty, error, disabled, hover, pressed, focus, and drag states
      exist and look like ClickUp's.
- [ ] A headless UI-lab script clicks the real control and asserts the result.
- [ ] `cargo check --workspace` and
      `cargo check --target wasm32-unknown-unknown -p web` pass.
- [ ] User documentation and a release note exist.

### Project rules that still apply

- `crates/engine` stays headless. No `egui`, `eframe`, `winit`, `rfd`, or
  browser crates.
- `crates/ui-egui` stays thin. It never reads or writes task files, invokes Git,
  or duplicates domain rules.
- Files remain the source of truth. A task stays a standalone Markdown file with
  YAML frontmatter, readable in Obsidian and other tools.
- Do not copy ClickUp binaries, fonts, or icon artwork. Match layout,
  interaction, colour, and density; use Maham's own brand, Lucide icons, and the
  system UI font.
- AI is out of scope. That excludes Brain, AI Fields, AI cards, AI automations,
  AI summaries, AI transcription, Super Agents, AI search, and any other feature
  whose value depends on a model.

### Local-first substitutions

ClickUp's account and cloud layer is intentionally replaced, not cloned. These
substitutions must preserve the same user-visible outcomes.

| ClickUp concept | Maham equivalent |
| --- | --- |
| Workspace members | Local `people:` registry in `tasks/.maham.yaml` |
| Invitations | Share the workspace folder, or export/import a signed workspace bundle |
| Permissions | Local ACLs enforced by the app and exported as read-only shares |
| Public links | Static HTML/JSON exports, or GitHub Pages from the web build |
| Real-time collaboration | Git sync first; optional CRDT sync behind a feature flag |
| Cloud notifications | Desktop/browser notifications, optional SMTP |
| Cloud file storage | `tasks/.maham/assets/` plus optional Git LFS |
| Billing, plans, SSO, SCIM | Not applicable to a local-first app; see open decisions |
| ClickUp mobile apps | Out of scope; desktop + web/wasm only |

## Current baseline

These are already in the repository. They are listed so the backlog does not
re-plan them, not because they are at full ClickUp parity.

- [x] Frameless native window: title bar, menu strip, drag, resize, window
      controls.
- [x] Workspace bar, recent-item strip, icon rail, Home and Spaces sidebars.
- [x] Spaces, folders, and lists as real directories, with create/rename/delete
      dialogs and drag-to-move.
- [x] Saved view tabs with add/rename/delete for List, Board, and a working
      month Calendar.
- [x] Dense grouped List table: resizable columns, status pills, priority flags,
      due labels, comment counts, quick add.
- [x] Board grouped by the active Space status catalogue, with drag-to-change-status.
- [x] Task panel with title, status, dates, priority, tags, description, custom
      fields, and a Comments tab.
- [x] Comments persisted in task frontmatter.
- [x] Assignees persisted as names in task frontmatter, an Assignee table
      column with initial avatars, an inline cell editor, and a task-panel
      property with add/remove chips.
- [x] Local People directory stored in `people:` inside `tasks/.maham.yaml`,
      with add/edit/delete, title, email, avatar colour, task counts, and
      registry-backed colours and suggestion menus across the table, panel,
      bulk bar, filters, groups, dashboard workload, and Home card.
- [x] Multi-select: Ctrl/Cmd-click rows, group select-all checkbox, selection
      highlight, and a bottom bulk bar for done, to-do, delete, and clear.
- [x] Five custom field types (text, number, date, select, checkbox), column
      manager, inline cell editor, single-column sort.
- [x] Browser/desktop command palette (`new task`, `new list`, `go to list/filter/task`, sync,
      settings, theme) superseded by the unified ClickUp Command Bar below.
- [x] Search across title, body, and tags; tag-filter state exists, but it is
      not yet exposed as a full sidebar/tag-manager experience.
- [x] Dark/light theme, accent schemes, UI scale, preferences.
- [x] Background Git sync; GitHub-backed web store; agent CLI with JSON output.
- [x] Headless UI lab for offscreen screenshots and clicks.
- [x] Toast/status strip and basic empty states.
- [ ] Everything else in this document.

### Coverage at a glance

| Area | Today | Target |
| --- | --- | --- |
| Home, navigation, command bar | Complete ClickUp 3.5 shell (workspace bar, rail, Home/Spaces sidebars, recent strip, Priorities footer), Home cards, unified Command Bar with previews/filters/commands | Full ClickUp Home/My Tasks experience, remaining sidebar rows and global hotkey |
| Spaces, folders, lists | Basic CRUD and drag | Metadata, privacy, permissions, templates, archive, multiple locations |
| Tasks | Title, per-Space status catalogues, five priorities, due date, tags, body, comments, activity, files, time | Full ClickUp task model and every task panel action |
| Custom fields | 14 common types with defaults, required flags, coloured options, inline editing, and workspace/Space/Folder/List scopes | ~12 specialised types, formulas, rollups, relationships, permissions |
| Views | Grouped List, Board, Calendar month/week/day, Docs, Dashboard, Goals | All 15+ views and the complete view engine |
| Search | ClickUp Command Bar searching tasks, Docs, Lists, Spaces, Goals, Whiteboards, People, Views, Files, and Dashboard with saved/recent searches, filters, and query operators | Persistent index, custom-field/date filters, natural-language queries, richer previews |
| Communication | Comments, Inbox feed, Replies, Assigned Comments | Chat, Clips, email, meetings, notifications |
| Knowledge | Markdown Docs hub and local Whiteboards | Rich Docs, wikis, Notepad, Sheets |
| Dashboards, Goals, Forms | Configurable live dashboard and goals with metadata/targets | Full reporting, folders, key results, and intake surfaces |
| Sprints, time, scheduling | Time tracking and calendar scheduling | Complete agile, timesheet, and capacity features |
| Automations | Local single-trigger/single-action rules | Conditions, multi-action rules, webhooks, recipes |
| People, permissions, admin | None | Local people, teams, roles, ACLs, audit |
| Integrations | Git/GitHub/CLI | App Center, importers, syncs, API, webhooks |
| Platform | Desktop and web builds | Notifications, tray, updates, offline, mobile |

### Catalogue crosswalk

ClickUp's public feature catalogue is organised into the categories below. All
non-AI categories have a matching workstream in this document.

| ClickUp catalogue category | Maham workstream |
| --- | --- |
| Account & Admin (permissions, user management) | 17, 19.4 |
| Communication (Chat, Inbox, reminders, meetings) | 8 |
| Dashboards & Reporting | 10 |
| Fields & Customization | 5 |
| Growth & Onboarding | 20 |
| Home & Navigation | 2 |
| Integrations & Apps (extensions, imports, syncs) | 18 |
| Knowledge (attachments, Docs, Forms, Whiteboards) | 9, 12 |
| People & Work Analytics | 17 |
| Platform & Infrastructure (desktop, mobile, editor, data) | 1.4, 19, 21 |
| Projects & Tasks (automations, goals, hierarchy, sprints, tasks, templates) | 3, 4, 11, 13, 14, 16 |
| Search & Navigation | 7 |
| Time & Scheduling | 15 |
| Views (task views, view infrastructure) | 6 |
| AI & Brain | **Excluded by request** |

## 1. Foundations

These are prerequisites for almost every feature below. Do them before
building more screens.

### 1.1 Domain model

- [x] Replace the fixed `Status` enum with a workspace status catalogue:
      stable id, name, colour, order, status group (`not_started`, `active`,
      `done`, `closed`), default flag, and legacy aliases for `todo`,
      `in_progress`, and `done`.
- [x] Allow status catalogues per Space, with Folder and List inheritance and
      a clear "which statuses apply here" resolver. Each Space can inherit the
      workspace list or store its own catalogue in `tasks/.maham.yaml`.
- [ ] Replace `Priority` with `None`, `Low`, `Normal`, `High`, `Urgent` plus the
      legacy mapping; store colours/icons per workspace and preserve the old
      three-level values on read.
- [ ] Extend `Task` with: `custom_id`, `task_type`, `parent`, `subtasks`,
      `assignees`, `watchers`, `creator`, `created_at`, `updated_at`,
      `closed_at`, `start_date`, `start_time`, `due_time`, `timezone`,
      `all_day`, `recurrence`, `reminders`, `time_estimate`, `time_entries`,
      `sprint_points`, `checklists`, `dependencies`, `relationships`,
      `attachments`, `cover`, `locations`, `rank`, `archived_at`,
      `deleted_at`, `private`, `shared_with`, and `fields`.
- [ ] Decide and document how one task appears in multiple Lists. ClickUp
      supports "Tasks in Multiple Lists" while Maham's list is currently the
      file's folder. Do not implement both models by accident; see open
      decisions.
- [x] **Partial:** subtasks are first-class tasks with a `parent` reference,
      same-list files, create/open/toggle/delete, recursive parent deletion,
      recursive list and panel trees, expand/collapse, direct-child counts, a
      persistent inline quick-add input, stable manual order (new subtasks
      append; grip-drag reorder in the panel), convert task↔subtask / move
      to another parent (SetTaskParent/ConvertToTask, cycle-checked), and
      per-subtask assignee/due editing via inline row chips.
- [ ] Add checklists: multiple checklists per task, ordered items, item
      assignee/due date, resolved state, templates, and progress.
- [ ] Add dependency records (`waiting_on`, `blocking`, type/lag) and keep both
      sides consistent.
- [ ] Add relationships: linked tasks, linked Docs, and relationship custom
      fields.
- [x] **Partial:** recurring task rules store frequency (daily, weekly,
      monthly, yearly) and an interval in frontmatter; weekly rules select
      weekdays, monthly rules repeat on the nth/last weekday of the month,
      and rules end on a date or after a counted number of further
      occurrences (decremented along the series). Completing a task with a
      due date creates the next occurrence with reset status and checklists
      and a shifted start date. Close-date based rules, skip/reschedule, and
      this/future/all edit scope remain.
- [x] **Partial:** multiple reminders per task, relative to the due date or
      absolute via custom local date-times, with add/remove. Due reminders toast
      while the app is open and persist a fired flag. Recurring, snoozed,
      delegated, native OS notifications, and background delivery remain.
- [ ] **Partial:** running timer, manual entries with description/tags/billable,
      task estimates (incl. per assignee), tracked table columns, subtask
      rollups, and the week/month timesheet grid work. Missing: approvals.
- [x] Custom task IDs: `custom_id:` frontmatter stamped at creation as
      `PREFIX-N` (List prefix → Space prefix → `MAHAM`), sequenced per
      Space in `id_sequences:` (never reused, survives deletes/moves/
      reloads); legacy files stay empty. Shown in the panel badge
      (click to copy), a hidden-by-default Custom ID column, and sorting
      by (prefix, number). Search by custom id remains.
- [ ] Add task types: id, singular/plural name, icon, description, status set,
      custom fields, default flag.
- [ ] Add tags as workspace entities with colour, description, usage count, and
      rename/merge support; keep plain strings in frontmatter for portability.
- [ ] Add milestones and sprint membership/points.
- [ ] Add goals: Goal Folders, goals, number/currency/boolean/task targets,
      owners, dates, updates, linked tasks/lists. Goals have metadata, owners,
      dates, and editable targets; folders, task-derived targets, updates, and
      links remain.
- [ ] Add Docs, Doc pages, Notepad notes, Sheets, Whiteboards, Dashboards,
      Forms, Chat channels/messages, Views, Templates, Automations, and
      notifications as engine-owned models. Whiteboards and automations are
      done; the rest remain.
- [x] **Partial:** list favourites with a header star and sidebar rows.
      Remaining favourites, pins/tray, and custom sections are still open.
- [x] **Partial:** trash metadata (`kind`, `deleted_at`, `deleted_by`) and a
      retention window for tasks and Docs. Other entities remain.
- [x] **Partial:** week start (Sunday/Monday) in Settings → Appearance, shared
      by the Calendar, Dashboard, Workload, Timeline, and Time tab. Timezone,
      date/time formats, working days/hours, holidays, capacity defaults,
      ClickApps, and default privacy remain.

### 1.2 Storage and migration

- [ ] Give every entity a stable id independent of its display name and
      filename; handle duplicates without silent data loss.
- [ ] Define the on-disk layout for new data while keeping task Markdown the
      source of truth:
      - `tasks/.maham/workspace.yaml` — settings, statuses, task types, tags,
        ClickApps, work schedule.
      - `tasks/.maham/people.yaml` — teams, roles, and profiles. Local people
        currently live in `tasks/.maham.yaml` under `people:`.
      - `tasks/.maham/views/<view>.yaml` — view definitions.
      - `tasks/.maham/docs/<doc>/...` — pages and assets.
      - `tasks/.maham/whiteboards/<id>.json` + assets. Whiteboards currently
        live under `whiteboards:` in `tasks/.maham.yaml`.
      - `tasks/.maham/dashboards/<id>.yaml`.
      - `tasks/.maham/forms/<id>.yaml` and submissions.
      - `tasks/.maham/automations/<id>.yaml` and run logs.
      - `tasks/.maham/chat/<channel>.jsonl`.
      - `tasks/.maham/assets/<hash>/...` — attachments and covers.
- [ ] Extend task frontmatter for the new fields while keeping unknown keys
      intact on round-trip. Interoperability with Obsidian must not regress.
- [ ] Define a Markdown representation for mentions, task links, Doc links,
      embeds, checklists with metadata, and inline custom-field references.
- [ ] Define attachment references that work when the workspace is moved,
      zipped, or opened on another OS.
- [x] **Partial:** schema versioning with a v1 → v2 migration framework
      (`SCHEMA_VERSION`); per-release forward migrations remain.
      released version.
- [x] **Partial:** atomic temp-file+rename writes for tasks, config, and
      Docs, with `.bak` backup-on-write and corrupt-file recovery.
      Broader crash recovery remains.
- [ ] Add deterministic serialization so Git diffs stay small and reviewable.
- [x] **Partial:** advisory workspace lock (pid + timestamp, refreshed on
      writes, stale takeover) blocks a second live window. Merge/conflict
      resolution remains.
      or two machines.
- [ ] Add an import path for legacy flat lists (`tasks/<List>/`) and all older
      config shapes.
- [x] **Partial:** conformance operations run against both `FsTaskStore` and
      `MemoryTaskStore`. The GitHub store remains.
      and `MemoryTaskStore`.

### 1.3 Engine and command layer

- [ ] Expand `Command` to cover every new entity and every mutation listed in
      this document.
- [x] **Partial:** `BulkUpdateTasks` validates all keys/references before
      writing and rolls back on mid-batch failure. Larger multi-entity
      transactions remain.
      tasks, apply template, import, automation action) with all-or-nothing
      semantics.
- [x] **Partial:** declarative `TaskQuery` + `query_tasks()` +
      `Engine::query_task_keys` (conditions/groups, list scope, search,
      visibility, offset/limit). Grouping/multi-sort/projection remain.
      projection, and counts. The UI must not reimplement these rules.
- [ ] Add a command/event log with actor, timestamp, before/after diff, source
      (user, automation, template, form, import), and undo tokens.
- [ ] Add undo/redo with sensible coalescing for typing and drag operations.
- [ ] Add an event bus so background jobs can notify the UI about reminders,
      automation runs, sync results, and external file changes.
- [ ] Add a scheduler for recurring tasks, reminders, scheduled comments, form
      windows, dashboard reports, and automations. Native uses a worker thread;
      web uses a timer driven by the UI.
- [ ] Add a permission check on every command, including bulk operations.
- [ ] Add formula and rollup evaluation with dependency ordering and cycle
      detection.
- [ ] Add a full-text index and incremental updates on file changes.
- [ ] Add timezone-correct date handling across storage, display, reminders,
      recurrence, and calendar sync.
- [ ] Add engine-level validation errors that the UI can turn into useful
      inline messages, not generic toasts.
- [ ] Keep the engine wasm-compatible: no threads, no `notify`, no filesystem
      APIs outside the store abstraction.

### 1.4 UI foundation and design system

- [x] **Partial:** recertified List, task panel, and Comments chrome at
      1920×1040 on 2026-12-10 (`docs/ui-lab/parity-certification.txt`);
      fixed-region diffs remain in `target/ui-lab/parity-certification/`.
      Remaining screens, scales, themes, and platforms stay open.
- [ ] Build the full primitive set: buttons (primary, secondary, ghost, danger,
      split, icon, loading), inputs, text areas, search, selects, comboboxes,
      multi-selects, date/time pickers, duration pickers, colour picker, icon
      picker, avatar/stack, chips, status pills, priority flags, checkboxes,
      radios, toggles, sliders, tabs, segmented controls, breadcrumbs, pagination,
      tooltips, popovers, context menus, dropdown menus, modals, side sheets,
      confirmations, toasts, banners, skeletons, empty states, progress bars and
      rings, charts, data tables, trees, kanban columns, Gantt bars, timeline
      rows, calendars, and the whiteboard canvas.
- [ ] Implement hover, pressed, focused, selected, disabled, invalid, loading,
      dragging, drop-target, and read-only states for every primitive.
- [ ] Add row-height and density settings (compact, comfortable, spacious).
- [ ] Add typography scale, ellipsis/wrapping rules, and text measurement that
      matches ClickUp's baselines.
- [ ] Add motion: menu/popover open-close, tab underline, hover transitions,
      drag ghosts, drop highlights, panel slide, toast entrance, skeleton
      shimmer, and reduced-motion variants.
- [ ] Add focus rings and keyboard traversal to every custom-painted control.
      Every control exposes an accessible name through `Response`.
- [ ] Expand the UI lab into a scenario library: one script per screen, state,
      and major interaction, with deterministic data fixtures.
- [ ] Add screenshot diffing against ClickUp crops for every screen, not only
      the task panel.

## 2. Home and navigation

### 2.1 Global shell

- [x] Match the ClickUp 3.5.452 workspace bar: neutral workspace pill, pinned
      Planner shortcut with today's day number, back/forward, 360 px search pill
      with `Search` and inline `Ctrl J`, top-right quick actions in ClickUp order
      (Create, Inbox, Calendar, Record a Clip, Talk to Text, Reminders), 24 px
      avatar with contrast initial, status dot, and chevron, plus the profile
      menu. Clips and Talk to Text show local placeholder toasts. Top-bar quick
      actions are configurable.
- [x] **Partial:** real List recents (newest first, deduplicated, capped at
      eight), click-through, right-click **Pin**/**Unpin**, and **Remove**.
      Pinned Lists stay ahead of the rest; the 28 px strip is always allocated
      so content starts at y = 119 even when it has no chips. Overflow menu,
      keyboard navigation, and per-workspace persistence remain.
- [x] **Partial:** ClickUp 3.5.452 rail order: Home (dynamic open-task badge),
      Spaces, Planner (date-numbered calendar), Teams (People directory), Docs,
      Dashboard, Forms, Goals, More, plus the pinned 56 px bottom group Labs
      (Settings → Labs), Install (releases page), and Invite (People → Add
      person). Whiteboards, Automations, Chat, Sprints, Command bar, and Edit
      navigation rail live in the More popover; rail labels are 10.5 px and the
      customizer lists only the nine rail items. Drag-reordering rail items
      remains.
- [x] **Partial:** workspace switcher on the workspace pill lists the current
      folder and recent local workspaces, opens a folder picker, reveals the
      current folder, and opens from `Ctrl/Cmd+Shift+O` (configurable shortcut).
      Recent roots persist in preferences (capped at eight). Remote/cloud
      workspaces remain tied to the web build's GitHub store.
- [x] **Partial:** top-bar profile menu: local person header, Online/Away/Focus
      status, theme toggle, Settings, Customize quick actions, Keyboard
      shortcuts, Lock app, and Open workspace folder. Help, What's new, Report a
      bug, and Quit remain.
- [x] **Partial:** the top-right Create check-plus action (accessible name
      `Create`), workspace-bar/sidebar capsule `+` buttons, and the sidebar
      create buttons share one menu: task, Doc, Whiteboard, Dashboard, List,
      Folder, Space, Goal, and template. Forms and Chat creation stay out of
      scope.
- [x] Location header above List, Folder, and Space views: clickable workspace,
      Space, and Folder breadcrumbs; favorite star; and ClickUp's right-side
      `SyncUp`, `Automate`, `Ask`, `Share` (copies a `maham://` link), and
      `Manage` (opens the scoped settings dialog) actions beside the compact
      overflow and Add task controls.
- [x] **Partial:** configurable top-bar quick actions: Create, Inbox, Calendar,
      Record a Clip, Talk to Text, and Reminders are enabled by default and can
      be toggled from Profile → Customize quick actions or the quick-action
      context menu, persisted in preferences. Clips and Talk to Text still show
      placeholder toasts, and the full pinned quick-action menu with reminder
      and timer entries remains partial.
- [x] ClickUp-style global Command Bar entry points work from every screen:
      top search pill, Ctrl/Cmd+J, Ctrl/Cmd+F, Ctrl/Cmd+K, `/`, the sidebar More
      row, the rail More menu, and the Window menu's Find item.
- [x] Window status footer: 6 px bottom strip with a 1 px rule, sync-state dot
      (idle/syncing/synced/error), and an accessible hover summary covering
      sync status, current workspace, local-workspace mode, and the Ctrl+K /
      Ctrl+J keyboard hints.

### 2.2 Home sidebar

- [ ] **Partial:** ClickUp-style Home sidebar shell with New, Inbox (the
      notification/task feed), Replies, Assigned Comments, All Spaces,
      Everything, All Tasks, My Tasks, Today & Overdue, Personal List, More, a
      Favorites heading, the Spaces tree, and a dark footer strip whose flag
      pill reads `Priorities` when empty or `1 Priority` / `N Priorities` with a
      task popover and Manage on Home. Dedicated sidebar rows for Docs,
      Dashboards, Whiteboards, Goals, Forms, Calendars, Chat, Templates, Trash,
      and app sections, plus pinned pages and drag ordering, remain.
- [x] Add "Everything" (all tasks in the workspace) and "Me Mode" (only work
      assigned to me). Me Mode is the assignee-filter pill in the view toolbar.
- [x] Make "My Tasks" a real assigned-to-me page: assigned tasks grouped by due
      date plus an assigned comments/checklist summary.
- [x] **Partial:** list favorites toggle from the list-header star, persist in
      `favorite_lists:`, and appear in the sidebar Favorites section. Doc rows
      also toggle a persisted favorite star. Tasks toggle `favorite: true` from
      the task row menu and task-panel header star. The always-visible top
      Favorites bar shows only starred Lists, Docs, and tasks in a stable order
      (never auto-reordering from navigation) and opens them on click.
      Favorites for folders, spaces, views, Dashboards, Whiteboards, Goals,
      forms, and chat; reordering; and multiple sections remain.
- [x] **Partial:** custom sidebar sections: create from the sidebar contextual
      menu or Customize sidebar → Sections, rename, move up/down, collapse, hide
      from the Sections list, delete, and drag lists, table tasks, or Docs onto
      a section header. Per-section item reordering remains.
- [x] **Partial:** the sidebar Tray pins selected tasks and Docs from their
      context menus (`Add to Tray` / `Remove from Tray`), persists in
      preferences, collapses, reopens items on click, and shows up to four rows
      above the Priorities footer in both Home and Spaces sidebars. Reordering
      Tray rows remains.
- [x] **Partial:** sidebar search in the Spaces sidebar filters
     Spaces/Folders/Lists by name with branches expanded while searching.
     Resizing, keyboard navigation, and multi-select remain.
- [x] Add the "Spaces Home" page: browse, show/hide, and manage every Space.
      Hidden Spaces are stored in local preferences and stay on disk.
- [x] **Partial:** Customize navigation dialog with Sidebar / Sections / Rail
      tabs, a live preview of visible items, visibility switches, section
      create/rename/move/hide/delete controls, and Show all reset per tab.
      Reordering built-in sidebar rows and rail buttons remains.

### 2.3 Home / My Tasks page

- [x] **Partial:** My Tasks greeting and the Recents, Agenda, My Work, and
      Assigned to me cards are implemented with ClickUp card surfaces and empty
      states. Manage cards adds Docs, Goals, and Time tracked cards with
      reorder/remove/add controls. View-history recents, calendar connections,
      reminders, and custom cards remain.
- [x] **Partial:** My Tasks landing page cards are reorderable and include My
      Work, Assigned Comments, Personal List, Recents, Reminders, Agenda, Docs,
      Goals, and Time tracked. Priorities and custom cards remain.
- [x] My Work card: Today, Overdue, Next, Unscheduled, with inline complete and
      open-task actions.
- [x] Assigned Comments card: list assigned comment threads and resolve them
      from the card.
- [x] Personal List card: create the Personal List, quick-add tasks, and open
      them without leaving Home.
- [x] Priorities card: add assigned tasks, reorder them, remove them, and show
      the top three in the profile menu.
- [x] Recents card: recently opened tasks, Docs, views, and Dashboards, newest
      first and capped at twelve. Falls back to recently created tasks when the
      history is empty.
- [x] Reminders card: list, snooze, complete, and open task reminders. Create
      reminders from the task Dates > Remind menu.
- [ ] Agenda card: today's meetings and scheduled tasks, with join actions.
- [x] **Partial:** card add/remove/reorder and vertical drag-resize are persisted
      in local preferences. Width resize remains.
- [ ] Add the one-person "personal workspace" layout that hides collaboration
      features and assigns everything to the local user.

### 2.4 Command bar

- [x] **Partial:** Command Bar searches tasks, Docs, Lists, Spaces, Goals,
      Whiteboards, People, saved Views, Files, and the Dashboard page with
      results, Commands, and Ask AI chrome; Forms and Chat results are postponed
      with those features.
- [x] ClickUp 3.5.452 Command Bar surface: 800×542 modal at 16% viewport
      height, tabs, multi-select kind chips with the `...` pin menu, Filter
      popover with searchable sub-pages and Clear filters, Sort menu, 34 px
      result rows with hover actions (Preview, Copy link, Open in new window,
      Open), footer history arrows, keycap tips, and the Settings popover
      (Save current search, Show commands, Include archived items, Clear recent
      searches).
- [x] **Partial:** search supports Assignee, Creator, Location, Status, Task
      types, and Archived filters plus `assignee:`, `status:`, `tag:`, `list:`,
      `due:`, and `created:` query operators with quoted values; `me` and person
      names resolve to ids. Relative windows cover today, tomorrow, overdue,
      week, month, and year. Custom date expressions and multi-value filters
      remain.
- [x] **Partial:** commands cover create actions for task, Subtask (under the
      selected task), Doc, Whiteboard, Dashboard, List, Folder, Space, Goal,
      Person, and Automation, plus the selected task's complete/reopen, advance
      status, set status, set priority, assign to me, due today/tomorrow,
      watch/unwatch, duplicate, archive, copy key, move to another List, and
      delete actions under a Commands heading. Form, reminder, and Chat channel
      commands remain.
- [x] **Partial:** navigation commands cover Home/My Tasks, Inbox, Docs,
      Whiteboards, Dashboards, Goals, People, Automations, and Settings. Each
      Space/Folder/List, view, Doc, and Dashboard command remains.
- [x] **Partial:** custom command entries can open an external link or copy
      saved text. Settings → Custom commands names each entry and validates
      links; entries are capped at 20 and can be deleted. Running local scripts
      with explicit permission remains.
- [x] **Partial:** command access works from the top search pill, Ctrl/Cmd+J,
      Ctrl/Cmd+F, Ctrl/Cmd+K, `/`, the sidebar More row, the rail More popover,
      and the Window menu's Find item, including without a workspace open. The
      legacy palette surface is retired. An OS-global Command Bar hotkey
      remains.
- [x] Recent searches and saved searches: the empty Command Bar lists saved
      searches, recent searches, and recent items; delete and Clear actions
      persist in preferences (saved capped at twenty).
- [ ] **Partial:** keyboard operation covers arrows, Enter, Ctrl+Enter,
      Escape with popups first, and history arrows. Tab additional-actions
      strip, Ctrl+1–9 source filters, and Backspace/forward-delete remain.

## 3. Spaces, Folders, and Lists

### 3.1 Hierarchy

- [x] ClickUp's one-level subfolders inside Folders: the storage
      identity `Space/Folder/Subfolder/List`, filesystem scanning, nested
      sidebar rows, create/rename/delete/archive/restore, per-subfolder colours,
      icons, privacy labels, and settings, list move/rename/duplicate, folder
      templates and duplication, and dragging a subfolder onto another top-level
      folder keep subfolder paths. Permissions remain out of scope for the local
      single-user build.
- [x] Support folderless Lists directly inside a Space.
- [ ] Add "List in Multiple Locations" after the storage decision is made.
- [x] **Partial:** hierarchy drag/drop covers Spaces (reorder), Folders,
      Subfolders, Lists, and tasks with drop highlighting. Multi-select drag,
      auto-expand, and undo remain.
- [x] Spaces-sidebar lists use per-row three-dot menu actions (rename,
      duplicate, archive, delete); clicking a list only navigates. Multi-select
      bulk actions are not used on lists.
- [x] **Partial:** double-clicking a Space, Folder, or List row in the Spaces
      sidebar opens its rename dialog. True inline text editing remains.
- [x] **Partial:** Spaces-sidebar keyboard navigation (Up/Down moves between
      Lists, Left/Right collapses/expands Space and Folder) while hovering
      the sidebar. Enter/context-menu key and type-ahead remain.
- [x] **Partial:** tree rows show task counts, and private Spaces and Lists
      carry a lock badge. Unread, assigned, overdue, favourite, and archived
      badges remain.
- [x] The "Spaces" page (Spaces Home) and per-Space Overview page both exist.

### 3.2 Space settings

- [ ] Space name, description, icon, colour, and avatar.
- [x] **Partial:** Space description, colour, and icon are editable in
      Settings → Spaces and persisted in `space_meta`; the saved colour and icon
      paint the sidebar tile. **Archive Space** (desktop) moves the whole
      directory to hidden `tasks/.maham-archive/` and **Restore** brings it
      back. A **Private Space** checkbox stores a local-only privacy label
      (there is no access control).
- [ ] Space statuses, status groups, status templates, and default status.
      **Partial:** the status manager edits names, colours, kinds, order, and
      default for the whole workspace or one Space; status templates remain.
- [ ] Space ClickApps: enable/disable sprints, points, time tracking, tags,
      priorities, dependencies, milestones, reminders, custom IDs, multiple
      assignees, workload, and other optional capabilities.
- [x] Space settings sets a default task ID prefix inherited by Lists
      without their own prefix; new tasks are stamped `PREFIX-N` with a
      per-Space sequence (see §2 custom task IDs).
- [x] Space default and required views: Space settings chooses a default view,
      reorders view tabs, and marks views required so the engine refuses to
      delete them. Deleting a view clears it from Space ordering and defaults.
- [x] **Partial:** Space custom fields: Space settings marks custom fields
      required, orders them, and hides them from tables in every List under the
      Space. Roles of required fields are additive; the nearest field order
      wins. New fields can be defined workspace-wide or scoped to a Space.
- [x] **Partial:** Space task types: Space settings chooses a default task type
      inherited by Folders and Lists without their own default. New types can be
      defined workspace-wide or scoped to a Space.
- [ ] Space automations and forms.
- [ ] Space templates.
- [x] Space archive/restore, duplicate, export, and delete: archive moves the
      Space tree under `tasks/.maham-space-archive/`; restore recreates it;
      duplicate copies metadata, statuses, folders, lists, and tasks; **Export
      Space** writes its tasks as CSV or JSON; delete requires an empty Space.
- [ ] Space owner and members.
- [ ] Space colour/icon in the sidebar and all pickers.

### 3.3 Folder settings

- [x] **Partial:** Folder name comes from inline rename; Settings → Folders edits
      a local description, `#RRGGBB` colour, and built-in icon. Owner remains.
- [x] **Partial:** a **Private Folder** checkbox stores a local-only privacy
      label with a no-access-control warning. Members and permissions are out of
      scope.
- [x] Folder statuses and inheritance from the Space: each Folder can own a
      catalogue with names, colours, status groups, order, and a default. Lists
      inside the Folder inherit it unless they override it; without a Folder
      catalogue they inherit the Space. Reset remaps affected tasks, and Folder,
      Space, and List renames move the stored catalogues.
- [x] **Partial:** Folder task types choose a default inherited by its Lists;
      Folder required fields add to Space and List requirements; Folder field
      order overrides Space order, and Folder hidden fields union with Space and
      List visibility. Fields and task types can be scoped to a Folder.
- [x] Folder default and required views: Folder settings chooses a default view,
      reorders view tabs, and marks views required so the engine refuses to
      delete them. Deleting a view clears it from folder ordering and defaults.
- [x] **Partial:** Folder archive/restore, duplicate, template, delete, and
      **Export Folder** (CSV/JSON of every task in the folder) are implemented.
- [x] **Partial:** Folder drag between Spaces moves the folder, its lists, its
      tasks, and its saved metadata together, with an accent space-row drop
      outline and a confirmation toast. Dropping onto the folder's current
      Space is a no-op. Subfolder drag within a Folder moves its tree onto
      another top-level folder.
- [x] Folder-level Overview page: the sidebar Folder menu opens a read-only
      panel with task/list counts, per-list open totals, recent tasks, and a
      Folder settings shortcut.

### 3.4 List settings

- [x] **Partial:** List Info in Settings → Lists stores description, colour,
      icon, start date, due date, and owner in `list_meta`; the colour and icon
      paint the sidebar row and the metadata follows list/space/folder renames.
      Statuses, privacy, required fields, views, and task ID prefixes remain.
- [x] **Partial:** a **Private List** checkbox stores a local-only privacy
      label with a no-access-control warning. Members, permissions, and public
      links are out of scope.
- [x] List statuses and status groups: each List can own a catalogue with
      names, colours, Not started/Active/Closed groups, order, and a default;
      without one it inherits its Space or workspace catalogue. Reset returns
      to the inherited catalogue and remaps affected tasks.
- [x] List settings can mark custom fields **Required**, reorder them, and hide
      them per List. Completing a task warns with the number of missing required
      fields and can proceed anyway. Fields scoped to the List appear only in
      that List's tables and task panel.
- [x] **Partial:** List settings chooses a **Default task type** from the types
      applicable to that List. New tasks created in that List start with it, and
      the New task dialog lists only types that apply to the selected List.
      List-specific task type definitions are stored in the catalogue.
- [x] List default and required views: List settings chooses a default view,
      reorders view tabs, and marks views required so the engine refuses to
      delete them. Deleting a view clears it from list ordering and defaults.
- [x] List task ID prefix: a 1–10 character alphanumeric prefix is uppercased
      and prepended to new task ids in that List, including subtasks, template
      tasks, checklist-created tasks, recurring occurrences, and duplicates.
      Existing file stems are never renamed.
- [x] **Partial:** List archive and restore move the List directory to
      `tasks/.maham-list-archive/` without deleting files (desktop).
      **Duplicate list** copies tasks, subtasks, attachments, and List Info into
      a new list. **Export List** writes only that list's tasks as CSV or JSON.
      Print remains out of scope for the local build.
- [ ] List in Multiple Locations.
- [x] **Partial:** moving a List between Spaces keeps its tasks and remaps
      statuses that no longer exist in the target Space to a matching group or
      default. Duplicate List copies tasks and catalogues. Custom fields are
      workspace-global, so no field remap is needed.
- [x] List-level Overview page: the sidebar List menu opens a read-only panel
      with breadcrumb, dates, owner, privacy, task counts, status breakdown, and
      recent tasks, plus a shortcut to List settings.
- [x] List creation dialog parity: choose a Space/Folder, start from a blank
      list or a saved List template, prefill the template name, and shift template
      dates to today.

### 3.5 Archive, Trash, and retention

- [ ] Archive any Space, Folder, Subfolder, List, task, Doc, Whiteboard,
      Dashboard, Goal, Form, or view.
- [x] Archive search and restore: Settings → Spaces, Folders, and Lists filter
      their archived entries by name and restore any match in place.
- [x] **Partial:** tasks and Docs are trashed (Docs move to
      `tasks/.maham-trash/docs/` with a sidecar) and can be restored
      individually or all at once. Whiteboards and Dashboards still
      hard-delete.
- [x] **Partial:** permanent delete and empty trash with confirmations, plus
      a persisted retention window (Never/7/30/90 days) applied when the
      trash is listed. Activity/chat/attachment retention remains.
- [x] **Partial:** the trash listing shows each item's kind, location, when
      it was deleted, and who deleted it (`deleted_by:`).
- [x] **Partial:** trashed tasks and Docs leave the live model, so they are
      excluded from counts and search. Sync/automation exclusion follows
      those surfaces.

## 4. Tasks

### 4.1 Task creation

- [x] **Partial:** quick-create modal follows ClickUp's layout with Task, Doc,
      Reminder, Whiteboard, and Dashboard tabs; list and task-type chips; a
      large title input; description; Status, Assignee, Due date, Priority,
      Tags, and + More pills; a Fields section with custom-field inputs and
      "+ Create new field"; Templates, attachment and watch controls; and a
      Create task split button with "Create & add another" preserving chosen
      properties. Doc, Reminder, Whiteboard, and Dashboard tabs open their own
      create flows, and the dialog stays compatible with filter prefill and
      keyboard submit. Additional creation entry points remain.
- [x] **Partial:** inline create at the bottom of a List group and a Board
      column, with the group/column value pre-filled and the draft kept open.
      Calendar/Gantt/Timeline/Table/Workload views remain.
- [x] **Partial:** create with the current view's concrete status, priority,
      assignee, tag, task type, and Today due date pre-filled. Other due
      conditions and list filters remain.
- [ ] Create from a template, duplicate, comment, Chat message, Doc, Whiteboard
      shape, form submission, email, calendar event, or API call.
- [x] **Partial:** subtasks from the parent and from checklists existed;
      the description selection toolbar now also creates a subtask from the
      selected text.
      item.
- [x] **Partial:** the new-task title/notes draft persists in preferences and
      is restored when the dialog reopens (crash/navigation recovery).
      Task-panel edits already autosave through the engine.
- [x] **Partial:** creation is blocked with a reopened dialog and an error
      when required fields without defaults are empty for the target List;
      the dialog reopens with custom fields visible and preserves the rest of
      the draft. Required custom fields can also be filled directly in the
      dialog before creating.
- [x] "Create task" keyboard shortcut (Ctrl/Cmd+N) works from every screen.

### 4.2 Core task properties

- [x] Editable title with in-row inline rename on the pencil action.
- [x] **Partial:** the task-panel title field is multi-line (titles keep
      internal newlines); quick-create stays single-line, and title undo
      rides the existing edit snapshot undo.
- [x] **Partial:** Markdown description toolbar for bold, italic, underline,
      strikethrough, inline code, H1/H2, bulleted/numbered lists, and quotes,
      applied to the selected text. Code blocks, checklists, links, mentions,
      tables, images, embeds, colours, and Markdown shortcuts remain.
- [x] **Partial:** slash menu (all sixteen commands, keyboard navigation,
      caret anchor), mention picker, Markdown line shortcuts, a floating
      selection toolbar (Bold/Italic/Strikethrough/Inline code/Link above
      the selection), and a full-screen editor with Edit/Preview toggle
      (rendered Markdown with workspace media) now work in task
      descriptions as well as Docs. Block drag handles ship in Docs
      (descriptions keep slash/toolbar only); version history/restore
      remains.
- [x] **Partial:** task cover picker over attached images, upload via the file
      picker, replace/remove, and drag-to-reposition persisted as
      `cover_position`. Linked remote covers and a stock gallery remain.
- [ ] Status with custom statuses, status groups, "done" mapping, and inline
      quick-set.
- [ ] Priority with None/Low/Normal/High/Urgent, icons, colours, and inline
      quick-set.
- [ ] **Partial:** multiple assignees exist as frontmatter names, an Assignee
      table column, inline cell editing, and a task-panel property backed by
      the local People registry. Still missing: teams, profile photos, teams
      and manager columns, reassign, mention/autocomplete search, and
      online/away presence.
- [ ] **Partial:** watchers are stored in `watchers:` frontmatter with a table
      column, panel chips, one-click watch, and auto-watch on
      assignment/comment. Doc comments also auto-follow the author and
      mentioned active registry people; notification delivery remains.
- [x] Creator, created date, updated date, and closed date columns:
      `created_by:` is stamped from the current person at creation (empty
      for legacy files), `closed_at:` is stamped on the transition into a
      done status and cleared on reopen, and Updated derives from the
      newest activity/comment. All four are hidden-by-default columns with
      sorting; Creator also groups subgroups/columns. The panel header
      shows "Created by <name> · <date>" when a creator is recorded.
- [ ] Tags: add/remove, create on the fly, colour, search, bulk edit, and tag
      manager.
- [ ] Start date and due date, with optional times, all-day, timezone, date
      range, duration, and natural-language parsing.
- [x] Relative date display (Today, Tomorrow, Yesterday, weekday for the near
      week, absolute date otherwise) in the table, task panel, and Board cards,
      with a “Use absolute due dates” preference.
- [x] **Partial:** recurring tasks with a Repeat picker and interval; completing
      one creates the next occurrence. Series editing, future occurrence
      previews, skip, and end conditions remain.
- [x] **Partial:** relative due-date reminders with in-app toasts and persisted
      fired state. Absolute, recurring, snoozed, delegated, and notification
      delivery remain.
- [x] Per-task time estimate works and formats in the table and panel, with
      per-assignee shares (`assignee_estimates:`; explicit share wins,
      otherwise an equal split of the total) editable in the estimate
      popup, and subtask estimate rollups ("Estimate incl. subtasks" in the
      time section; the Time estimate column shows the effective estimate).
- [x] Sprint points: per task (`sprint_points:`) and per assignee
      (`assignee_points:`, explicit share or equal split, zero kept),
      editable in the panel popup, the Sprint points table column
      (off by default), and subtask rollups ("Points incl. subtasks").
- [x] Custom task ID is visible (panel badge + column), copyable (badge
      click), stable across moves, and searchable (matches_query and the
      workspace search include custom/file ids, exact matches score top).
- [x] **Partial:** task type selector in the status picker, a type icon/name
      pill in the task panel header, and a coloured type glyph on Board cards,
      backed by default workspace types (Task, Bug, Feature, Idea) and
      `task_type:` frontmatter. Type-specific fields/statuses and custom type
      management remain.
- [ ] Milestone flag and milestone rendering.
- [x] **Partial:** private task flag, More-menu toggle, lock glyph, and
      frontmatter round-trip. Sharing/access enforcement remains.
- [ ] Task locations: show the primary List and any additional Lists.
- [x] **Partial:** manual rank/order for List rows and within a Board column
      (midpoint `order` on drop). Subtask ordering remains.
- [ ] Task template save/apply.

### 4.3 Task structure

- [x] Create/open/toggle/delete subtasks and delete with parent handling.
- [x] Nested list and panel trees, collapse/expand, direct-child counts, and a
      toolbar show/hide toggle.
- [x] Show/hide subtasks in every view (Mind Map keeps its tree by design) and
      show clickable parent breadcrumbs in the task panel.
- [x] **Partial:** direct and nested subtask progress rollups in List, Table,
      Board, Gallery, and the task panel, including archived/cycle handling;
      time rolled up separately already.
- [x] Not applicable: Maham is single-location by design; subtasks live in their parent’s list. Multiple Lists per subtask would require shared/multi-user task placement and is intentionally out of scope.
- [x] **Partial:** multiple checklists are stored in frontmatter and shown in
      the task panel with collapse/expand, inline rename, done/total progress,
      checklist reordering, add/delete items, item reordering, checkboxes,
      assignee menus, ISO due dates, and reusable checklist templates.
      Templates with item due/assignee metadata remain.
- [x] Convert a checklist item to a subtask (assignee and due date move with
      it) and convert a direct subtask back into a checklist item. Both are
      confirmed inline, audited as one command, and the reverse conversion moves
      the child task to the trash.
- [x] **Partial:** waiting-on links are stored in frontmatter, blocking is
      derived, cycles and self-links are rejected, dangling ids are counted, and
      the panel adds/removes dependencies. Panel, Gantt, Calendar, and bulk
      due-date changes queue dependent-shift prompts.
- [x] Warn before closing a task that still has open subtasks, unresolved
      checklist items, or unfinished dependencies, with a consolidated bulk
      dialog and an explicit Complete anyway override.
- [x] **Partial:** related-task links stored in `related:` frontmatter with
      clickable direct and reverse references and add/remove actions. Linking
      Docs, side-panel previews, and link metadata remain.
- [x] Duplicate task with a chooser for subtasks, comments, attachments,
      checklists, fields, time entries, and destination. Subtasks copy
      recursively with remapped parent and waiting-on links, attachments get
      independent asset files, and the destination list is validated.
- [x] Merge tasks: choose the surviving task, merge comments, attachments,
      checklists, tracked time, fields, and descriptions, reparent subtasks, and
      move the source to trash.
- [x] Convert task to List (subtasks become its tasks, original trashed) and
      convert List to task (its tasks become a checklist).
- [x] **Partial:** move and copy between Lists remap status (name → kind →
      default) and drop field values not belonging to the target List.
- [ ] Archive, trash, restore, delete permanently.

### 4.4 Task actions and menus

- [x] **Partial:** right-click List/Table rows offer Open, Copy ID, Copy link,
      Duplicate, Archive/Restore, and Complete/Reopen. Move, convert, add to
      List/sprint, follow-up, remind, and delete remain in the panel menu.
- [x] **Partial:** the task panel More menu offers milestone, privacy, save as
      template, Move to List (including Inbox), Convert to task/subtask, Copy
      task ID, Copy task link (`maham://task/<key>`), Create follow-up,
      Duplicate…, Merge into…, Delete, Close, and Open in new window.
      Right-click row menu, add to sprint, and reminders remain.
- [ ] **Partial:** row hover actions include checkbox, quick status, add
      subtask, edit tags, inline rename, and more. Quick assignee and comment
      actions are still missing.
- [ ] **Partial:** Filter panel supports Status, Priority, Due date,
      Assignee, Tag, Task type, Watcher, and custom-field conditions with
      toolbar chips, saved filters, a match-any mode, and nested OR groups.
      The archived builder field remains.
- [ ] **Partial:** bulk status, priority, assignee, due date, custom fields,
      tags, move/add, copy, duplicate, archive, convert to subtask, delete, and
      clear work. Still missing: merge and templates.
- [ ] **Partial:** row checkboxes, Ctrl/Cmd-click toggle, Shift-click ranges,
      group select-all, row highlight, and selection count work. Still missing:
      keyboard selection and multi-select on Board/Calendar/other views.
- [x] Copy/paste tasks between Lists and views; Ctrl/Cmd+Shift+V pastes as a
      subtask, and the row menu exposes Copy task / Paste as task / Paste as
      subtask. Reference: `target/ui-lab/clipboard-paste/clipboard-paste.png`.
- [x] Drag tasks between List group headers (status, task type, priority,
      assignee, tags, due date, custom fields), Lists, Board columns, Board
      swimlanes, Calendar dates, Gantt/Timeline bars, and Workload day cells.
- [x] **Partial:** Undo/redo restores prior snapshots of task edits (last 50)
      from the task panel More menu and `Ctrl/Cmd+Z` / `Ctrl/Cmd+Shift+Z`
      (plus `Ctrl+Y`) when no text field has focus. **Undo last delete**
      restores the newest trashed task, and pasted-asset attachment and checklist
      edits are included; menu labels show the available undo/redo depth, list
      moves restore the Markdown file to its old path, and task creation can be
      undone/redone through the trash. Depth labels and shortcuts stand in for a
      dedicated history panel.
- [ ] Public read-only task view with comments disabled and an optional expiry.
- [x] **Partial:** "Print / save as PDF…" exports a printable HTML task page
      (open in a browser and print to PDF).

### 4.5 Task panel and full task view

- [ ] **Partial:** the task panel now has a right-hand tool rail for Properties,
      Activity, Comments, Files, and Time. Activity records local field changes,
      task creation, comments, attachments, and logged time; Files lists
      attachments; Time owns estimates and tracked entries. Email,
      Relationships, References, Integrations, layout modes, and collaborative
      presence remain.
- [ ] Add the right-sidebar tabs ClickUp exposes: Details/Comments, Email,
      Activity, Files, Time, Relationships, References, Integrations.
      Relationships is implemented; Email, References, and Integrations remain.
- [x] **Partial:** panel, full-screen, and native-window layouts; the expanded
      layout is remembered in preferences. Split-screen and true modal layouts
      remain.
- [x] Previous/next navigation, resize, close, expand/collapse, and open in a
      new native window.
- [x] **Partial:** Dependencies and Related sections collapse/expand and show
      summary counts; collapse state is session-only. Persisting it per task and
      collapsing every property section remain.
- [ ] Add inline property editing from the panel with the same popups as the
      table.
- [ ] Add keyboard navigation between fields and actions.
- [x] **Partial:** the task panel header shows “Saving…” while the debounced
      autosave is pending and “Saved” once written. Explicit unsaved-change
      protection when closing/ switching tasks remains.
- [x] **Partial:** the inspector distinguishes a selected-empty state from a
      deleted/missing task with a Close panel action. Loading, error, and
      permission-denied states remain.
- [ ] **Partial:** task activity records field-level changes, comments,
      attachments, and time entries with local actor/time. Automations,
      template/form/import sources, filters, and actor avatars remain.
- [x] Add "assigned comments" and "resolve comment" flows inside the panel.

### 4.6 Task comments and email

- [ ] **Partial:** one-level threaded replies with an inline reply composer.
- [x] Recursive subtasks in the list with expand/collapse, direct-child counts,
      quick add, and the same-list `parent:` frontmatter tree.
- [ ] **Partial:** six emoji reactions with grouped chips and an "add reaction"
      picker; custom emoji are not supported.
- [x] **Partial:** @mentions with autocomplete cover people, tasks, Docs,
      and lists in task descriptions and Docs (tasks/Docs/lists insert
      `maham://` links that open in-app). Teams and mention notifications
      remain.
- [x] **Partial:** attach files/images to existing task comments through the
     file picker (`AttachCommentBytes`/`RemoveCommentAttachment`, frontmatter
     `attachments:` per comment, image previews); paste/drag uploads and
     attaching to a not-yet-sent draft remain.
- [x] **Partial:** Markdown shortcuts in task- and Doc-comment composers,
     replies, and edits (`[] `, `* `, ``` fences, Ctrl/Cmd+B/I/U), with inline
     Markdown rendering for task comment bodies. Full rich text remains.
- [x] Edit and delete your own comments; show edited state.
- [x] Assign a comment to a local person, resolve/unresolve, and filter assigned
      comments.
- [x] **Partial:** global Replies and Assigned Comments pages list local threads
      with task context and open the task's Comments tab. Notifications and
      unread state remain.
- [x] Save comment for later (drafts persist in preferences).
- [x] Schedule a comment to send later (processed on the next command).
- [x] Follow/unfollow a thread from its comment actions, with persisted
      per-thread unread counts and jump-to-first-unread scrolling.
- [x] Comment search and comment filters (All, Open, Resolved).
- [ ] Email into a task or List; reply by email; email signatures and templates.
- [ ] Send email from a task with attachments, scheduled send, and contact
      autocomplete.

### 4.7 Attachments and media

- [ ] **Partial:** native picker, drag/drop, frontmatter metadata, asset
      storage, remove, cover assignment, image thumbnails, image/text previews,
      and a full-width cover banner work. Clipboard image paste (desktop),
      image zoom/rotate/flip, path copying, and export-all are done. Still
      missing: cloud providers, PDF/Office previews, and web/GitHub assets.
- [x] **Partial:** image and text attachments preview in-app; other file types
      intentionally use native Open externally. In-app video/audio/PDF/Office
      rendering is out of scope for the local build.
- [x] **Partial:** image preview supports Fit, zoom out/in 25%–400%
      (buttons and scroll), clockwise 90° rotation, horizontal/vertical flip,
      center-square crop, 50% resize, and JPEG compression as new attachments.
      Restore/compare remain.
- [ ] Proofing comments pinned to images, video timestamps, and PDF locations.
- [x] **Partial:** transformed image copies are grouped as **Versions**
      (Original, Cropped, Half size, Compressed) in the preview, with
      **Restore as copy** and a side-by-side **Compare original** thumbnail.
      Non-image versions are not applicable until a non-image edit flow exists.
- [x] **Partial:** “Export all” copies every attachment into
      `<workspace>/exports/<task>/` on native; a true ZIP download remains.
- [x] Cover image selection from attachments and the workspace-wide gallery
      (the cover picker lists images from every task).
- [ ] Attachment share links and permission checks.
- [ ] Clips: record screen/webcam/mic, trim, embed, timestamped comments,
      transcript placeholder (transcription is AI and excluded).
- [ ] Voice clips and voice notes in comments.
- [ ] Clips hub: browse, search, replay, and manage recordings.
- [x] **Partial:** missing attachment files are surfaced in the Files list
      ("Missing file" with restore/remove guidance). Storage limits remain.

## 5. Fields, statuses, tags, and task types

### 5.1 Custom field types

Implement every non-AI ClickUp field type:

- [x] Text (short and long).
- [x] Number with basic formatting.
- [x] Money with a currency value.
- [x] Percent (0-100, bar + `%` display, numeric calculations).
- [x] Date.
- [x] Date range (canonical `YYYY-MM-DD..YYYY-MM-DD` text, collapsed display).
- [x] Dropdown with coloured options and option ordering.
- [x] Labels with multiple coloured options.
- [x] Checkbox.
- [x] Email.
- [x] Phone (stored as text; no country formatting yet).
- [x] Website/URL.
- [x] Location stored as canonical `lat,lng,label` text, with latitude,
      longitude, and optional label inputs, range validation, and a local map
      plot. Address search and geocoding remain intentionally absent.
- [x] Rating (five-star display; configurable emoji and scale remain).
- [x] Progress (manual, 0-100; start/end values and colour remain).
- [ ] Progress (automatic) from subtasks, checklist items, or assigned comments.
- [x] **Partial:** Formula field with arithmetic (`+ - * / %`, parentheses,
      unary minus) referencing other fields by id in braces, evaluated in
      the engine for display, sorting, grouping, filtering, and export.
      Date/text/logic functions remain.
- [x] **Partial:** Relationship field linking tasks by stable key, picked
      from a task checklist in the cell editor and task panel and displayed
      as titles. Linking Docs remains.
- [ ] **Partial:** the Relationship field covers the Tasks-field use case
      (link any tasks); a List-restricted Tasks variant remains.
- [x] **Partial:** Rollup field over direct subtasks or over tasks linked
      through a Relationship field (sum, average, min, max, count of a
      source field). Percent-of-total operations remain.
- [ ] Files.
- [ ] Signature (typed/drawn).
- [x] **Partial:** People field (multiple names from the people registry, stored as a list). Team fields remain.
- [ ] Voting with emoji and voter list.
- [ ] Button field that runs an automation action.
- [ ] Standard built-in fields usable as columns: assignee, creator, dates,
      priority, status, tags, list, task type, sprint, points, estimate, time
      tracked, comments, attachments, watchers.

### 5.2 Field management

- [x] Custom Field Manager: list, search, create, edit, and delete fields.
      Duplicate, archive, and usage counts remain.
- [ ] Field scope: workspace, Space, Folder, List; inheritance and overrides.
- [ ] Field permissions: who can view/edit; hide from guests; required fields.
- [x] Default values and required flags in the field definition; pinned fields,
      hide-when-empty, and show-on-card remain.
- [x] Field order and grouping in the task panel and table.
- [ ] Move/merge fields and map existing values.
- [ ] Field type conversion with validation and rollback.
- [ ] Per-task-type field visibility.
- [ ] **Partial:** field values work in grouping, sorting, footer calculations,
      bulk edit, and Markdown. Filters, search, automation, formulas, rollups,
      dashboards, imports, exports, and the API remain.
- [x] Field value icons/colours in every view.
- [ ] Bulk edit field values with "leave unchanged" semantics.
- [x] Validation and error messages inline.

### 5.3 Statuses

- [x] Status manager per location with groups, colours, order, default, and
      aliases. Names, colours, order, default, and the kind are editable from
      the workspace or any Space; Spaces inherit the workspace catalogue until
      their first edit, and a Space can reset to inheritance.
- [x] Status templates: **Save as template** stores the current scope catalogue
      under `<scope> template`; **Templates** applies a saved catalogue to the
      current scope (remapping tasks by kind to the nearest new status) and
      deletes templates.
- [ ] Status groups drive reports, dependencies, "done" behaviour, and
      automation.
- [x] Board WIP limits per status column with near/at/over indicators.
- [x] Status progress pie on tasks: a parent task's status glyph carries a
      completion ring for its non-archived subtasks, with a `done/total` hover
      tooltip. Tasks without subtasks keep the plain status glyph.
- [x] Quick status cycling: the task row context menu offers **Advance status**,
      which moves to the next status in the effective Space/Folder/List
      catalogue and wraps to the first; the command palette offers the same
      action for the selected task.
- [x] Bulk status changes with mapping between status sets: when selected tasks
      live in Lists with different catalogues, the chosen status id is used where
      it exists and otherwise mapped by status kind, then that catalogue's
      default and first status.
- [ ] Status permissions and status-change automations.
- [x] Preserve unknown status strings from external files and show a fallback:
      the status id stays in the file, the row/panel shows its raw name in a
      muted pill, and grouped views place it in a muted fallback group instead
      of hiding it. A status written by display name is matched to the catalogue.

### 5.4 Priorities, tags, and task types

- [x] ClickUp's five priorities: Urgent, High, Normal, Low, and No priority,
      with ordering, colours, filters, grouping, CLI values, and legacy aliases.
- [x] **Partial:** task types and the task-type picker use the workspace
      `task_types` catalogue (Task, Bug, Feature, Idea) with coloured icons and
      frontmatter persistence. Custom type management remains.
- [x] **Partial:** tag rename, merge, delete, and usage counts with filter and
      template cleanup. Colours, bulk edit, tag groups, and permissions remain.

- [ ] Five priority levels plus unset, with ClickUp colours/icons and sorting.
- [ ] Priority breakdown and priority-over-time reporting.
- [x] **Partial:** Tag Manager with usage counts, inline rename, merge into an
      existing spelling, and delete confirmation. Create without a task, colour,
      search, and bulk apply/remove remain.
- [ ] Tag chips in every view, filter, and task panel.
- [x] **Partial:** Task type manager with stable ids, icon, name, colour,
      reorder, add/edit/delete, task counts, and reassignment on delete.
      Description, status set, type-specific fields, and a default-type picker
      remain.
- [x] **Partial:** task type selector in the status picker, task panel, and
      New task modal. Type-specific fields/statuses and custom type management
      remain.
- [x] **Partial:** task-type filter in the filter builder, type glyphs on Board
      cards, and an optional Task type table column. Type-specific views and
      Calendar chip icons remain.
- [x] **Partial:** milestone flag, icons, and List/Calendar/Board/Gantt
      rendering. Milestone filters remain.
- [ ] Sprint points: per task and per assignee, rollups, workload/velocity.
- [ ] ClickApps toggles for every optional capability.

## 6. Views

### 6.1 View infrastructure

- [ ] Replace `ViewConfig` with a full view model: kind, name, icon, colour,
      location, owner, visibility, filters, filter groups, grouping, sorting,
      columns, display settings, permissions, pinned, required, default,
      created/updated, and template origin.
- [x] **Partial:** View CRUD: create, duplicate, rename, delete, move left/right,
      pin, set default, require, protect, and private. Sharing, export, and save
      as template remain.
- [x] **Partial:** View bar parity. Tabs, right-click Duplicate/Move/Pin/Protect/
      Private/Require/Default/Rename/Delete, drag reorder, active underline,
      pinned star, add-view button, and view icons are shipped. Overflow and tab
      scrolling remain.
- [x] **Partial:** `+ View` is a full picker sheet with capsule search,
      Private/Pin controls, task and file tiles, disabled unsupported kinds,
      filtering, and pinned insertion. The Personalized, Dashboards, and
      Templates sections from ClickUp's picker remain.
- [x] **Partial:** single-user views auto-save their settings; protected views
      block rename and delete. Shared-save modes, revert to saved, and an
      unsaved indicator remain.
- [x] **Partial:** views can be linked to the current List from the tab menu;
      linked views only appear in their linked Lists' tab strips.
- [ ] View permissions separate from location permissions.
- [ ] View caching for fast reopening; invalidate on data changes.
- [x] View-level filter/group/sort/columns state persisted per view, including
      the task-type filter.
- [x] **Partial:** People filter popover on every view toolbar plus an
      optional people sidebar listing assignees with counts.
- [x] **Partial:** Me Mode toggle sets the normal assignee filter to the current
      user and persists with the saved view. Me operators for creator, watcher,
      and comment assignee remain.
- [ ] Default-private views option for a workspace, alongside protected and
      required views.
- [ ] Public views with static/GitHub-backed rendering.
- [x] **Partial:** Print pill on List/Board/Calendar toolbars exports a
      grouped printable/public HTML page for the active view.
- [x] **Partial:** Docs embed live views with `{{view:<id>}}` blocks and
      Dashboards gained an Embedded view card. Board/Table picker variants
      remain.

### 6.2 Filters

- [x] Quick filter chips above the view.
- [ ] **Partial:** advanced filter builder with compact value menus for Status,
      Priority, Due date, Assignee, Tag, Task type, and Watcher, plus a
      floating 220 px searchable field menu. Conditions stack in one list
      combined match-all or match-any (the "Match any condition" toggle),
      plus nested OR groups and Creator/Comment-assignee conditions;
      multi-value conditions and relative dates remain.
- [ ] **Partial:** filter by status, assignee, watcher, priority, dates,
      tags, task type, and every custom field works, including computed
      Formula/Rollup values. Creator, comments, attachments, time, location,
      and relationships filters remain.
- [x] "Me" operators for assignee, creator, watcher, and comment assignee
      (Creator and Comment-assignee conditions added), plus a global Me Mode.
- [x] **Partial:** filter menus show per-value counts computed against the
      active conditions; the empty state previews what is hiding tasks.
- [x] **Partial:** save filter combinations as workspace snapshots, apply one
      from the Saved filters panel, rename inline, and delete it. Personal vs
      workspace scope and applying saved filters from other locations remain.
- [x] Clear all, remove individual chips, edit a chip inline.
- [x] **Partial:** pre-fill new tasks with an active concrete status, priority,
      assignee, tag, task type, and Today due date. Other due conditions remain.
- [x] Search within a filtered view: a **Search view** field narrows the current
      List/Board/Table result set by title, description, status, assignee,
      watcher, tag, custom/file id, and comment body/author with multi-term
      matching, without changing the workspace filter; clear restores the view.
- [x] Empty-state copy lists the active filters (conditions, OR groups, Me
      Mode, search) hiding tasks, with a Clear filters action.

### 6.3 Grouping, sorting, and display

- [x] **Partial:** group by Status, Task type, Assignee, Priority, Due date,
      Tags, and custom fields.
- [x] Multiple grouping levels with a defined order: the Group builder adds a
      Subgroup by field, saved per view, and the List renders secondary headers
      inside each primary group.
- [x] Collapse/expand groups; remember state; collapse all.
- [x] Show empty groups.
- [x] Group summaries and counts.
- [x] Group colours and status ordering.
- [x] Board swimlanes/subgroups by a second field: cards are sub-grouped inside
      each status column by Assignee, Priority, Tag, or Task type, with counts
      and saved per-view state. Dropping a card on another lane header rewrites
      that lane field. Richer lane headers remain.
- [x] Reorder groups: the group menu moves a group up/down and saves the order
      per view. Reference: `target/ui-lab/group-reorder5/group-reordered.png`.
- [x] Drag a task onto a List group header to move it between status, task
      type, priority, assignee, tag, due-date, and custom-field groups. Board
      swimlane drops still remain.
- [ ] **Partial:** manual drag order within a group/list is stored in task
      frontmatter and survives reloads. Resetting manual order remains.
- [x] Multi-column sorting with direction and priority: the view menu sets a
      primary column, **Then by** appends tie-breakers with their own direction,
      and saved views preserve the full sort chain.
- [x] **Partial:** manual drag order is recorded per view (`manual_order` in
      view settings) and honoured ahead of the workspace sort; reset and
      cross-group moves remain.
- [ ] **Partial:** display settings cover columns/fields, order, widths, row
      height, subtask visibility, task locations, closed tasks, and empty
      groups. Pin/freeze, wrap text, task progress, and task colours remain.
- [x] **Partial:** column calculations for count, filled, empty, sum, average,
      min, and max, with duration formatting for time fields. Percent and
      rating/date-specific calculations remain.
- [x] Copy-down field values and same-column cell copy/paste: the bulk Custom
      Fields menu copies the first selected task's value to the selection, and
      any table cell's context menu copies/pastes a value in the same column
      with built-in parsing. Pasting across different column types remains.
- [x] Row numbers in Table view.
- [x] Frozen columns in Table view (row-number gutter, selection, and Name).
- [ ] **Partial:** inline edit for title, status, priority, assignee, due date,
      tags, list, time estimate, and custom fields. Every field type and view is
      not covered yet.
- [x] Multi-select and bulk action bar across list and board views.

### 6.4 View types

#### List

- [ ] **Partial:** ClickUp List parity now includes group headers with status
      pills and counts, per-field grouping, group options, inline fields,
      recursive subtasks, quick add, footer calculations, comments, attachments,
      status pills, priority flags, assignee avatars, tags, custom fields, row
      hover actions, footer Add Task, Fields panel, Customize view panel,
      filter builder, keyboard navigation, and bulk actions. Drag reorder,
      wrap text, task progress, export/print, and public view remain.
- [x] Choose which fields appear as columns and in what order.
- [x] Collapse/expand subtasks and groups.
- [ ] Export and print.
- [ ] Public List view.

#### Board

- [x] **Partial:** status columns with counts, header add buttons, draggable
      cards, title with the workspace task-type glyph, list/tag chips, priority,
      due date, comment/attachment counts, assignee avatars, a sticky
      per-column Add task row with inline title entry, within-column drag
      reordering with a 2 px insertion line, and WIP limits with presets and
      over-capacity styling. Covers, subtask/checklist progress, and custom
      fields remain.
- [x] **Partial:** column headers carry colour, count, WIP limit menu (custom
      and presets), and add button. Collapse remains.
- [x] **Partial:** swimlanes/subgroups by Assignee, Priority, Tag, or Task type
      inside each status column, with lane counts and saved per-view state.
      Dragging a card between lanes does not yet reassign the lane field.
- [x] **Partial:** drag cards between columns to change status, and drag within
      a column to reorder with midpoint orders. Dragging between lanes remains.
- [x] Add-card row with inline title entry.
- [x] Card size/density settings: Small / Medium / Large, persisted per board
      view.
- [x] Empty column state and "add task" affordance: a compact panel with a
      muted status glyph, "No tasks", a short hint, and an inline Add task link
      that opens the column draft row.
- [ ] Public Board view and embedded Board view.

#### Calendar

- [x] **Partial:** day, week, month, year, and agenda calendar views with
      navigation, today marker, status-coloured chips and year dots, overflow
      counts, task opening, drag-to-reschedule, and projected future occurrences
      for recurring tasks. Timed tasks, external sync, and task creation from a
      day remain.
- [x] Day, week, month, year, and agenda views.
- [x] **Partial:** tasks carry optional start/due times; week, month, and day
      calendars sort timed tasks first with time prefixes, the rest all-day.
- [x] **Partial:** multi-day task bars and recurring future occurrences in
      Calendar. Future occurrences in Timeline, Gantt, and Workload remain.
- [x] **Partial:** drag-to-reschedule task chips in month and week views.
      Resize to change duration, create by dragging a range, and day-view time
      slots remain.
- [ ] Multiple calendars/colours, show/hide, calendar sidebar, mini calendar.
- [x] **Partial:** local `.ics` export and import (no hosted two-way sync).
- [x] **Partial:** start-of-week setting (Sunday/Monday) applied to the week
      view, date picker, workload, timeline, and weekly totals. Weekends,
      working hours, holidays, and timezone settings remain.
- [ ] Event creation/editing, reminders, attendees, locations, video links.
- [x] Calendar Glance in the toolbar (Today/Tomorrow agenda popup; entries
      open the task expanded).
- [ ] Standalone personal calendar of connected events, separate from task
      views.
- [ ] Public Calendar view and print.
- [ ] Planner: drag tasks from a sidebar onto time slots.

#### Gantt

- [x] **Partial:** Gantt bars positioned by start and due dates across a month,
      with a task column, day header, status colours, today line, month
      navigation, click-to-open rows, horizontal drag-to-shift start/due,
      edge-drag resizing, and waiting-on dependency arrows. Baselines, zoom
      levels, and export remain.

#### Timeline

- [x] **Partial:** 14-day Timeline with status-coloured bars, task column, day
      header, today line, previous/next navigation, shift drag, edge resizing,
      and dependency arrows. Grouping, zoom levels, unscheduled tray, and print
      remain.

#### Table

- [x] **Partial:** full-width table grid without group headers, saved as its own
      Table view with active tab/title and a 36 px row-number gutter that
      includes visible subtask rows, with the gutter, selection, and Name
      frozen during horizontal scroll. Multi-cell ranges (drag, Shift+click,
      Shift+arrows) with TSV copy/paste and fill-down shipped in the shared
      grid.
- [x] **Partial:** copy/paste ranges and fill down (Ctrl+C/V/D and cell-menu
      actions, reusing per-column paste parsing). Multi-cell edit (typing
      into a range) remains; keyboard navigation beyond range extension
      remains.
- [ ] Inline field editors for every field type.
- [ ] Sort, filter, group, hide columns, and export.
- [ ] Public Table view and embedded Table view.

#### Workload

- [x] **Partial:** weekly Workload view with per-person and Unassigned rows,
      per-day task counts, tinted capacity cells, weekly totals, estimate
      rollups, and Today/previous/next navigation. Capacity settings, buckets by
      day/week/month, time-off, drag-to-reassign, and drill-down remain.

#### Gallery

- [x] **Partial:** responsive card grid with Small/Medium/Large sizes, status
      covers, type glyph, list badge, status, assignees, due date, tag overflow,
      subtask count, hover actions, and click/double-click/Enter opening.
      Uploaded cover images, repositioning, and a public Gallery remain.

#### Box / Team

- [x] **Partial:** one box per active person, plus an Unassigned box, with
      initials, title, open/completed counts, a 40-hour capacity line, a
      completion bar, up to six due-date-ordered rows, and `+N more`. Filters,
      search, task type, and closed visibility drive rows and counts; Show
      completed is saved per view and starts off. A workload chart inside the
      view, grouping boxes by another field, drag-to-reassign, and custom
      per-box sorting remain.
- [ ] Workload chart inside the view.
- [ ] Group by any field, not only assignee.
- [ ] Drag tasks between boxes and custom sorting.

#### Activity

- [x] **Partial:** Activity view with a newest-first task-change feed grouped by
      date, author, change text, task context, time, and click-to-open. Grouping
      by person/task/field, event-type filters, field-level diffs, and public
      activity remain.

#### Map

- [x] Plot tasks by Location custom field; markers, clustering, zoom, pan.
- [x] Task preview on marker click; open task from the map.
- [x] Empty state and `N pinned · M without location` coverage dialog.
- [ ] Geocoding and address search; fallback for missing coordinates.
- [ ] Public Map view.

#### Mind Map

- [x] Render tasks as connected nodes.
- [x] Create, rename, collapse, expand, and delete nodes. Indent, outdent, and
      drag-to-reparent remain.
- [x] **Partial:** nodes are tasks (add-subtask creates a task, Open edits
      it); subtask nodes gain "Convert to standalone task" (detaches the
      parent). Tasks-into-nodes conversion from other views remains.
- [x] Tree layout, zoom, pan, and fit. Export remains.
- [ ] Public Mind Map.

#### Everything, Me Mode, Overview, and embedded views

- [x] **Partial:** per-view Everything toggle ignores the List scope in every
      view type (plus the workspace Everything page).
- [x] Me Mode filtering across all view types (engine-wide, toolbar toggle).
- [x] **Partial:** read-only Overview panels for each Space, Folder, and List
     (stats, child breakdown, recent tasks) from their sidebar menus. Sprint
     Folder overviews arrive with the sprint entity.
      cards, recent work, docs, and progress.
- [x] Doc view inside a Space/Folder/List: the + View picker's **Doc** tile
      adds a Docs view tab that lists non-archived pages scoped to the current
      Space, Folder, or List, creates pages with that location, and opens a
      page in the Docs hub. Form, Whiteboard, Embed, and Dashboard views remain.
- [x] **Partial:** embedded List/Board/Table views inside Docs render live
      rows with click-to-open tasks, "Open view", and inline advance-status
      (›) actions. Full drag interactions remain.

## 7. Search and command navigation

- [x] Workspace search across tasks, Docs, Lists, Spaces, Goals, Whiteboards,
      People, saved Views, Files, and the Dashboard page using a live in-memory
      scan. A persistent index remains.
- [x] ClickUp 3.5 Command Bar with ranked results, source tabs, kind chips,
      Sort menu, per-result preview strip, and keyboard navigation. Section
      previews remain.
- [x] **Partial:** Filter popover covers Assignee, Creator, Location, Status,
      Task types, and Archived with searchable sub-pages, subtitles, switches,
      and Clear filters. Custom-field, multi-value, and date filters remain.
- [x] **Partial:** query operators cover `assignee:`, `status:`, `tag:`,
      `list:`, `due:`, and `created:` with quoted values and `me` resolution;
      natural-language phrases remain.
- [x] Recent searches, saved searches (twenty-entry cap, names, delete, Clear),
      and the empty-query saved/recent/recent-items sections persist in
      preferences.
- [x] Search within the current view and within comments: engine
      `matches_query` and List view search include comment bodies/authors
      and multi-term queries.
- [ ] Connected search for configured integrations (Drive, GitHub, Slack, etc.).
- [x] Search result actions: open, open in a new window (tasks/files),
      in-Command-Bar preview, and copy local `maham://` link, from the row
      hover/focus actions and Cmd/Ctrl+Enter.
- [ ] Search indexing updates incrementally after every command and external
      file change.
- [x] Empty-query, no-result (with Clear filters), and preview states in the
      Command Bar; Settings popover saves searches, toggles Show commands and
      Include archived items, and clears recent searches. Search is synchronous
      and local, so there is no loading state.
- [ ] Search card for Dashboards.

## 8. Communication

### 8.1 Inbox and notifications

- [x] Replace the task "Inbox" alias with ClickUp's notification Inbox while
      keeping unfiled tasks visible in All Tasks.
- [x] **Partial:** local activity entries provide actor, event, task, timestamp,
      and read/unread via a persisted last-seen timestamp, with per-item
      Mark read, Snooze (1 day, persisted), Clear, and Priority hover
      actions. High-priority entries sort first and show a flag.
- [x] **Partial:** All/Assigned/Comments/Mentions/Reminders/Updates tabs are
      implemented. The Requests tab remains (permission requests are out
      per §24).
- [x] **Partial:** Mark all read, per-item read/unread, snooze (1 day),
      clear, Restore cleared, Unsnooze all, checkbox bulk selection, and
      bulk read/unread/snooze/clear/priority actions are implemented
      (persisted in preferences, where applicable).
- [x] Follow/unfollow Docs via the header button and manage the full
      follower list from the header popover (`watchers:` frontmatter,
      ToggleDocWatcher for registry people and typed names).
- [x] In-app notification settings per event with mentions and quiet hours.
- [x] **Partial:** in-app and desktop notification channels (desktop alerts
      are a real Settings toggle, gated and logged). Browser/email channels
      remain.
- [x] **Partial:** focus mode with expiry (1h/4h presets in Settings,
      Inbox banner, badge keeps mentions only). Urgent-DM exceptions are
      out of scope with Chat.
- [x] **Partial:** desktop native notifications while the app is open
      (Windows/macOS/Linux shells). Browser push remains.
- [ ] Email notifications and reply-by-email.
- [ ] Request access notifications and approvals.
- [x] Unread badges on the rail, Inbox, and sidebar Inbox row.

### 8.2 Chat

- [x] **Partial:** local-first Chat with channels (public/private flag),
      messages, and per-channel unread counts. Direct/group DMs remain.
- [x] **Partial:** threaded replies and emoji reactions. Quote reply and
      forwarding remain.
- [x] **Partial:** reactions exist; custom emoji, mentions, and attachments
      remain (the model carries attachments).
- [ ] Rich text, links, code blocks, and embeds.
- [ ] Posts/announcements in a channel with title, rich text, and discussion.
- [ ] Pinned messages, saved messages, drafts, scheduled messages, and sent
      history.
- [ ] Follow-ups assigned to a teammate and a "waiting on me" list.
- [x] **Partial:** per-channel unread counts. Notification settings and chat
      search remain.
- [x] **Partial:** create a task from a message. Linking messages to tasks
      remains.
- [ ] Email-to-channel.
- [ ] Chat cards (charts, task lists, notes, bookmarks) at the top of channels.
- [ ] Chat channel sidebar, favourites, and categories.
- [ ] Chat activity feed.
- [ ] Chat permissions and membership.
- [ ] SyncUps: audio/video calls, screen sharing, recording, picture-in-picture,
      annotations, virtual backgrounds, and call links.
- [ ] Meetings hub: upcoming meetings, notes, transcripts (recording only;
      AI notes excluded), and meeting actions.
- [ ] Clips and Voice Clips integration with chat and comments.

### 8.3 Reminders

- [x] **Partial:** personal reminders with date/time and daily/weekly
      recurrence live in the Inbox Reminders tab (engine
      `PersonalReminder` in workspace config; notes/attachments remain).
- [x] **Partial:** a reminder can carry an assignee label (delegation is
      local-only; no delivery to the person).
- [x] **Partial:** reminder list in the Inbox Reminders tab with complete,
      snooze (1h), reschedule, and delete for personal reminders, plus
      snooze/dismiss for task reminders. The Home reminders card still
      covers task reminders only.
- [x] **Partial:** every reminder delivery is recorded in a capped
      notification log (In-app/Desktop/Muted channel) shown in the
      Reminders tab; muted entries are the missed-reminder record.

### 8.4 Presence and collaboration

- [ ] **Partial:** people have colour-initial avatars from the local registry;
      online/away/focus status and profile photos remain.
- [ ] Presence in tasks/Docs: who is viewing or editing.
- [ ] Real-time collaborative editing for Docs, descriptions, comments,
      Whiteboards, and Dashboards.
- [ ] Live cursors and selection presence.
- [ ] Conflict detection and resolution for concurrent edits.
- [ ] Activity notifications for collaborators.
- [ ] Decide between CRDT sync, Git-based sync, or both; document the trade-off.

## 9. Knowledge

### 9.1 Docs and wikis

- [x] **Partial:** a Docs hub with a searchable nested page tree, Markdown
      create/edit/save/delete, `.maham-docs` storage, a formatting toolbar,
      Edit/Preview rendering, word counts, and autosave. The tree indents
      children, expands/collapses with session state, creates child pages, and
      shows a clickable parent breadcrumb. Doc row favorite stars toggle and
      persist, pages carry emoji icons plus gradient, colour, or workspace-
      image covers, and every content save keeps the previous page in a local
      history capped at 20 versions. The hub sorts by Updated/Created/Title,
      filters favorites, and archives/restores pages. Permissions, drag reorder,
      HTML/PDF export, and wiki features remain.
- [x] **Partial:** Docs Hub browse, search, sort, favorites filter, create,
      duplicate, archive/restore, and delete. Bulk actions remain.
- [x] **Partial:** the nested page tree covers indentation, expand/collapse,
      child-page creation, parent breadcrumbs, emoji page icons, and covers;
      drag reorder and icon/cover history remain.
- [x] **Partial:** the Markdown editor toolbar covers headings, bold, italic,
      underline, strike, inline code, code blocks, quotes, dividers, bulleted/
      numbered/checklist lists, links, and Image/File pickers; Preview renders
      those plus simple tables, local images, media/file cards, missing-asset
      placeholders, and bookmark/provider cards. Colours/highlights, mentions,
      task/Doc links, columns, LaTeX, synced blocks, and inline playback
      remain.
- [x] **Partial:** Docs slash menu (16 block/insert commands, caret-anchored,
      keyboard and mouse), Markdown line shortcuts, inline delimiter typing,
      callouts, and person mentions — the slash menu, mention picker, and
      line shortcuts also run in task descriptions. Floating selection
      toolbar shipped; block drag handles shipped (gutter grip per
      paragraph: drag to reorder with insertion line, click for
      Turn into/Duplicate/Delete). Block selection shipped
      (Ctrl/Cmd+Shift+Up/Down selects whole blocks, growing one block at a
      time); also feeds the floating selection toolbar.
- [x] **Partial:** whole-paragraph links render as bookmark/provider cards
      with a safe local fallback, and pasted workspace asset paths become
      relative references. Rich metadata previews (titles/thumbnails) remain
      intentionally unfetched.
- [x] **Partial:** page comments with author avatars, relative time, Markdown
      bodies, mention highlights/picker, compose, inline edit, and delete.
      Comments opened with a text selection are anchored to it
      (`anchor_start`/`anchor_end`) and render the quoted text.
- [x] Page history, versions, compare, and restore. Each successful title/body
      save snapshots the previous page under
      `tasks/.maham-docs/.history/<doc-id>/`, newest first, capped at 20. The
      Docs header History drawer previews rendered Markdown, compares a version
      with the current page line by line, restores after an inline confirmation
      that explains the current page becomes a new version, and clears the
      history after confirmation. Restores keep the page id, parent, icon,
      cover, favorite, and creation time while updating `updated_at`.
- [ ] Page permissions, private Docs, protected/locked pages, and public links.
- [x] Emoji page icons and gradient/colour/workspace-image covers with pickers,
      tree/breadcrumb display, and scroll-with-page banners.
- [x] **Partial:** Doc page templates: **Templates** → **Save page as template**
      stores the current title, body, tags, and icon in `doc_templates`; the
      menu creates a new page from any template and can delete templates.
- [x] **Partial:** Doc tags: pages store normalized tags in frontmatter, the page
      header adds/removes tag pills, the Docs tree searches tags, and global
      search matches them.
- [x] Docs wiki mode: a page can be marked **Wiki page**, the flag round-trips in
      frontmatter and page templates, and the Docs hub **Wiki** filter shows only
      wiki pages.
- [x] **Partial:** Docs **Export** writes the open page as Markdown or a
      standalone HTML document with built-in styles and rendered headings,
      emphasis, lists, task lists, code, tables, links, and images. PDF and print
      remain.
- [x] **Partial:** the Docs hub search matches both page titles and body text,
      and the page header lists **Backlinks** for `[[Title]]` links plus
      **Mentions** for plain-text references to the page title. Mention
      detection is case-insensitive and skips pages already linked and archived
      pages.
- [x] Link Docs to tasks via `linked_docs:` frontmatter (`SetLinkedDocs`);
      linked Docs appear in the task Relationships tab with add/remove/open,
      and the Doc header shows reverse Linked tasks.
- [x] **Partial:** Notepad doc kind with checklist starter and
      convert-to-task. Privacy is a label only (see §24 permissions).
- [x] **Partial:** Sheets doc kind with a grid editor over a Markdown
      table; basic formulas (arithmetic, cell refs, SUM/AVG ranges)
      evaluate in-grid. Linked workspace data remains.
- [x] Doc view inside a Space/Folder/List: the + View picker adds a Docs view
      tab, pages store their `location:` scope in frontmatter, and the view
      lists and creates pages for the active location. Embedded live views
      inside pages remain.
- [ ] Markdown storage representation and round-trip tests.

### 9.2 Whiteboards and Canvas

- [x] Infinite canvas with pan/zoom and dot, grid, or plain backgrounds.
- [x] Tools: select, hand, sticky note, rectangle, ellipse, text, and
      connectors that stay attached to their nodes.
- [x] Move, select, recolour, resize from the bottom-right, edit text inline,
      and delete items; rename boards and browse a hub with scaled previews and
      item counts.
- [x] Undo/redo for adds, moves, resizes, colours, text edits, connectors,
      backgrounds, and deletions.
- [x] Persist boards and connectors under `whiteboards:` in
      `tasks/.maham.yaml` with autosave.
- [ ] Still missing: embed and live task/Doc cards; rotate, distribute,
      group, edge selection and arrow styles; templates; presentation mode
      and export; comments; private links; cross-session undo history;
      Whiteboard views and Doc embeds. (Pen, highlighter, eraser, frame,
      image, align, lock, layers, and minimap shipped.)

### 9.3 Attachments and media

- [x] **Partial:** one attachment viewer for images (zoom/flip/crop),
      text/code, and external open with kind/size metadata. Inline
      PDF/Office/video rendering remains.
      previews.
- [ ] Resources card for Space/Folder attachments.
- [x] Attachment search across the workspace: the global search overlay lists
      attached files by name, shows their task and List, and opening a result
      selects the task and reveals its Files tab. Duplicate name/task pairs are
      shown once.
- [x] Storage usage reporting and cleanup: Settings → **Storage** totals the
      attachment store, lists the largest files, counts assets no task or Doc
      mentions, and **Remove unused files** deletes only those assets after
      checking live, archived, Docs, and trashed Markdown.
- [ ] Attachment links and permissions.
- [ ] Clips Hub and transcript placeholders (recording only; AI excluded).

## 10. Dashboards and reporting

### 10.1 Dashboard platform

- [x] **Partial:** a live, scrollable Dashboard with configurable card
      instances (Summary, Status, Priority, Goals, Workload, Activity),
      add/remove/reorder/duplicate persisted in preferences, live figures,
      dashboard-level filters, and per-card filters. Exports to file,
      public dashboards, and scheduled reports remain.
- [ ] Dashboard view inside a Space/Folder/List.
- [x] Card layout grid: add, remove, reorder, and configure the available
      cards, including per-card filters, wide span, and height.
- [x] **Partial:** card resizing by bottom-right grip drag, duplication
      (Manage cards and chart-card menu), and drag-to-reorder via the
      top-left grip (accent outline drop target, before/after by drop
      half) shipped.
- [x] **Partial:** dashboard-level status, priority, assignee, and list filters
      with removable tokens and Clear, plus per-card status/priority/
      assignee/list filters applied on top (including drill-downs). Date
      ranges, tags, and saved filter sets remain.
- [ ] Dashboard permissions and public links.
- [x] **Partial:** Export copies the filtered dashboard task set as CSV or a
      self-contained HTML snapshot to the clipboard. Saving to a file, hosted
      public links, and PDF/PNG/JPEG/SVG exports remain.
- [ ] Scheduled dashboard reports (local email/SMTP).
- [x] **Partial:** summary stats and status/priority/workload bars open a
      task drill-down modal listing the matching tasks, and choosing one opens
      it in the list view. Opening a fully filtered Table and chart-segment
      drill-down remain.
- [x] **Partial:** live recompute with a header Live indicator. Manual refresh
      and a last-updated timestamp remain.
- [x] **Partial:** dashboard templates supply Overview, Delivery, Team
      workload, and Goals card presets. User-defined templates remain.

### 10.2 Cards

Implement every non-AI ClickUp card:

- [x] Assigned and unassigned task counts.
- [x] **Partial:** Tasks by assignee as stacked status bars with counts,
      ordering, inactive-with-tasks handling, and drill-down. Pie/battery
      variants remain.
- [x] **Partial:** Completed this week stat card with a weekly window and a
      filtered-task comparison. Custom periods remain.
- [ ] Custom charts and calculations.
- [x] **Partial:** bar, stacked-bar, donut, and line chart cards. Battery and
      custom calculation cards remain.
- [ ] Portfolio card across Lists/Folders.
- [x] Bookmark card.
- [ ] Embed cards for web pages and supported services.
- [ ] Figma, Google Docs, Google Sheets, Google Slides, YouTube, Vimeo,
      Typeform, X, InVision, Loom, Miro, Airtable embeds.
- [x] **Partial:** plain-text Notes card saved with preferences; rich text,
      images, and multiple notes remain.
- [x] **Partial:** Priority breakdown bars with colours, counts, percentages,
      and drill-down. Priority over time remains.
- [x] **Partial:** Status breakdown donut with legend and drill-down, plus a
      30-day status-over-time line chart with sparse-data fallback. Time in
      status remains.
- [ ] Tasks in progress/closed/completed.
- [x] Workload by status.
- [ ] Table card with ready-made task lists.
- [x] **Partial:** Tag counts with sorted bars and drill-down. Tag usage over
      time remains.
- [ ] Who's behind card.
- [ ] Worked-on card.
- [ ] Workspace points card.
- [ ] Discussion card.
- [x] **Partial:** Time tracked vs estimated card with billable amount and
      progress bar. Full time reports, timesheets, and billable reports remain.
- [ ] Goal card and Goal Folder card.
- [ ] Task list card, activity card, and search card.
- [x] Chart legends, tooltips, colours, empty states, and accessible labels.

## 11. Goals

- [x] **Partial:** Goals page with create/delete, persisted `.maham-goals.yaml`
      storage, descriptions, owners, folders, start/due dates, targets, an
      editor for metadata and target names/values/current progress, percent
      bars, search, archive/restore with an archived section, and a Dashboard
      Goals card. Targets support number, currency, true/false, and
      task-completion kinds; task targets track all tasks or a chosen list.
      Folder management, key results, charts, and sharing remain.
- [x] **Partial:** Goals Hub search, filter, and archive. Favourites, saved
      filters, sorting, and sharing remain.
- [ ] **Partial:** goal folders are inferred from each goal's folder name and
      render as grouped sections. Create/rename/delete folder entities,
      permissions, and drag-between-folders remain.
- [x] **Partial:** goal targets support number, currency, true/false, and
      task-completion kinds. Task targets track all tasks or a chosen list and
      resolve progress from live task completion.
- [x] Goal owners, start/due dates, description, folders, and target editing.
- [x] **Partial:** targets act as key results. Goals support parent/sub-goal
      nesting, cycle prevention, sub-goal progress rows, and parent rollup when
      the parent has no targets. Key-result owners, weighting, and task-derived
      key results remain.
- [x] **Partial:** progress for task-completion targets derives from linked
      tasks/lists. Task-picker scoping, custom fields, and manual updates remain.
- [x] **Partial:** goal updates feed with author, timestamp, text, progress
      snapshot, post, and delete. Comments, edit history, and progress-over-time
      charts remain.
- [ ] Goal permissions and sharing.
- [x] Goals card on Dashboards.
- [ ] Link tasks/Lists to goals; show goal progress in task panels.
- [ ] Goal templates and recurring goals.
- [x] **Partial:** goal updates show a progress-over-time chart built from saved
      update snapshots. Exportable goal reports remain.

## 12. Forms

- [x] **Partial:** Forms Hub (rail page) with create, open/close, and delete.
      Duplicate, archive, and search remain.
- [x] **Partial:** basic builder model (fields with required/defaults) and an
      in-app response runner. Help text, sections, and one-question-per-page
      remain.
- [x] **Partial:** workspace custom fields map onto created tasks with typed
      conversion; every field type in the builder UI remains.
- [ ] Conditional logic with nested rules and branching.
- [ ] Hidden/prefilled fields via link parameters.
- [x] **Partial:** destination List/status/priority and field mapping on
      submit. Assignees/dates/tags/task-type/template destinations remain.
- [x] **Partial:** open/closed toggle. Dates, limits, messages, redirect,
      spam protection, and authentication remain.
- [ ] Branding: logo, cover, colours, fonts, layout, remove Maham branding.
- [x] **Partial:** static HTML form page export (submits a JSON response
      file, server-free). Embed and QR code remain.
- [x] **Partial:** submissions table linked to the created task (open task).
      Export/delete/resend remain; convert-to-task happens on submit.
- [ ] Form view inside a List/Space.
- [ ] Notifications on submission and automation triggers.
- [ ] Form templates.

## 13. Sprints, milestones, and agile

- [ ] Sprint Folders and Sprint Subfolders with shared duration, start day, and
      effort measure.
- [x] **Partial:** sprint entity (name, dates, goal, capacity points, status)
      over a List backlog on the Sprints page. Sprint Folders remain above.
- [x] **Partial:** backlog membership moves tasks in/out of sprints (buttons;
      drag remains). Sprint points per task/assignee already shipped.
- [ ] Epics and stories via task types/relationships.
- [x] **Partial:** sprint header shows status, dates, and total effort;
      no-estimate warning remains.
- [x] **Partial:** "Move unfinished to backlog" spillover action. Banner and
      move-to-next-sprint remain.
- [ ] Sprint automations: mark done on end date, create next sprint, spill over.
- [x] **Partial:** burndown remaining-per-day report and points totals on the
      sprint page plus a Dashboard card. Burnup/velocity/flow remain.
- [x] **Partial:** Sprint progress Dashboard card (points done per sprint).
- [x] **Partial:** Workload weekly grid with person/day task counts, estimates,
      totals, and over-capacity tint. Remaining capacity and scheduling details
      are still open.
- [ ] Sprint view/workload integration.
- [x] **Partial:** milestone tasks with a frontmatter flag, task-panel toggle,
      and diamond markers in List, Board, Calendar, and Gantt. Milestone filters,
      Timeline, and dedicated milestone entities remain.
- [x] **Partial:** board WIP limits per status with presets, custom values,
      over-capacity styling, and per-view persistence. Per-lane limits and hard
      enforcement remain.
- [ ] Capacity planning with time off and working days.

## 14. Automations

### 14.1 Automation engine

- [x] **Partial:** local manager in `automations:` with one trigger,
      optional conditions, and multiple ordered actions per rule,
      enable/disable, edit/duplicate/delete, activity attribution, and engine
      execution on create, status/priority changes, assignee added, due date
      set, and comment added. Legacy single-action configs still load.
- [ ] **Partial:** conditions and multiple actions (up to 10, applied in
      order) shipped, with match-all/match-any combination. Location scope,
      run-as identity, limits, and audit metadata remain.
- [ ] **Partial:** trigger catalogue now covers task created/updated,
      status/priority changed, assignee added, due date set, comment added,
      attachment added, checklist completed, task archived/restored, and
      interval schedules, and dependency resolved (fires when a task's last
      waiting-on dependency completes, cascading through automation
      completions). Recurring, webhook (out of scope per the local-API
      decision: no network port), form submitted, Doc/Whiteboard/Dashboard
      created, and Chat message posted remain.
- [x] **Partial:** condition catalogue covers field equals/not equals/
      contains/is empty/is not empty, due-within-days, status, status group,
      priority, assignee, creator, tag, and task type, combined
      match-all/match-any.
- [ ] **Partial:** action catalogue covers set status/priority/field/due/
      start dates, assign/unassign, add/remove tag, add watcher, and comment.
      Create task/subtask/checklist item/Doc, move/copy task, archive/delete,
      and notification/email/chat actions remain.
- [x] **Partial:** delay/wait step shipped: remaining actions persist as
      pending runs in the workspace config and fire at the start of the
      next command after their due time (pending count and countdown shown
      in the manager). Scheduled wall-clock triggers, loop protection, and
      timeouts remain.
- [x] **Partial:** up to 20 recent runs per rule with the trigger label, task,
      action summary, success/error, persistence, and a Clear history action.
      Conditions, actor, and full audit metadata remain.
- [ ] **Partial:** Duplicate automation shipped (fresh id, runs cleared).
      Export/import rules remain.
- [ ] Suggested automations based on location data.
- [ ] Task-level automations.
- [x] ClickBot-style attribution in the activity feed and comments authored by
      "Automation".
- [ ] Automation templates, test mode/dry run, webhooks, email/integration
      actions, permissions, and quotas.

### 14.2 Recurring tasks and reminders

- [x] **Partial:** recurring task UI and engine with weekday selection,
      monthly nth-weekday modes, and on-date/count end conditions; completing
      an occurrence creates the next task and shifts the start date. Scheduler
      integration and series editing remain.
- [x] **Partial:** future occurrence previews in Calendar. Timeline, Gantt, and
      Workload previews remain.
- [ ] Recurring task overview page.
- [x] **Partial:** edit this/future/all occurrences via series scopes in
      the Repeat popover (series id stamped on first set, inherited by
      spawned occurrences; per-occurrence counts preserved), plus two-step
      confirmed delete of future/all occurrences to trash, plus Detach this
      occurrence (clears only that task's series link). Renaming an
      occurrence out of the series remains.
- [ ] Recurring reminder delegation and completion.

## 15. Time and scheduling

### 15.1 Time tracking

- [ ] **Partial:** start/stop from the task panel; top bar, row, board card,
      and command bar still need it.
- [x] Running timer indicator with elapsed time and quick stop.
- [x] Manual time entries with duration, date, description, billable flag, and
      tags.
- [ ] Track time without a task.
- [ ] Time entry editing, deleting, splitting, and duplicating.
- [ ] Estimates (task and per assignee) and remaining time.
- [x] Time tracking rollups for subtasks.
- [x] **Partial:** the task Time tab groups entries by local calendar day with
      Today/Yesterday headers, per-day totals, clock ranges, total, billable,
      non-billable, and this-week summaries, plus a Week/Month calendar grid
      of daily totals (click a tracked day to filter the list; month
      navigation arrows). Per-person views, approvals, and locking remain.
- [ ] **Partial:** Timesheets: week/month grid shipped (this task); per
      person, submit, and approve/reject remain.
- [ ] Timesheet approvals and locking.
- [ ] Billable reports and invoicing export.
- [ ] Time tracking Dashboard cards.
- [ ] Time in status tracking.
- [ ] Timezone-aware timestamps.

### 15.2 Scheduling and planning

- [x] **Partial:** date-only start and due dates in task frontmatter and the
      Dates popup, with start–due ranges. Times, durations, all-day handling,
      and duration-based shifts remain.
- [x] **Partial:** the Dates popover is compact (300 px) with formatted Start
      and Due fields, a month-grid picker (previous/next, today, selected day,
      Today/Clear, manual ISO fallback), and paged Repeat and Remind drill-ins.
      Time entry, date ranges, and timezone handling remain.
- [ ] Natural-language date input ("next Friday", "in 3 days", "end of month").
- [ ] Duration-based scheduling that shifts start/due automatically.
- [ ] Skip non-working days and holidays.
- [ ] Parent/subtask date syncing and remapping.
- [ ] Dependency-aware rescheduling.
- [ ] Work schedules: working days, hours, holidays, company days off.
- [ ] Custom capacity per day and per person.
- [ ] Personal time off shown in Workload, Timeline, Gantt, Timesheets, and
      Planner.
- [ ] Date remapping when applying templates.
- [x] **Partial:** week-view drops set the due time from drop height
      (30-minute steps) on top of the reschedule flow.
      (manual; AI time-blocking excluded).

## 16. Templates

- [x] **Partial:** task, list, folder, and space templates in Settings with
      save, apply, and delete. Search, rich previews, editing, sharing, and
      versioned updates remain.
- [x] **Partial:** task templates can be saved from a task's More menu and
      applied from the New task dialog; Settings lists and deletes them.
      Templates copy title, priority, tags, assignees, watchers, body,
      checklists, fields, and estimate. Template Center, previews, editing,
      sharing, subtasks, attachments, and date remapping remain.
- [x] Checklist templates: save any checklist from the task panel and add it
      from the checklist menu; item text only.
- [x] **Partial:** list templates capture tasks and nested subtasks with status
      names, fields, checklists, estimates, and absolute/relative dates, and
      apply into a space with fresh ids, remapped parents, optional date
      shifting, and collision-safe names. Views, automations, and full status
      catalogues are not captured.
- [x] **Partial:** folder templates capture direct lists and their tasks, and
      recreate the folder in a space with unique names. Nested per-list views,
      automations, and folder icon/colour remain.
- [x] **Partial:** space templates capture statuses, folders, lists, and tasks,
      and recreate the space with scoped statuses and unique names. Fields,
      task types, automations, and space icon/colour remain.
- [ ] Doc templates and page templates.
- [ ] View templates.
- [ ] Whiteboard templates.
- [x] **Partial:** built-in dashboard card presets. User-defined dashboard
      templates and save-as-template remain.
- [ ] Form templates.
- [ ] Goal templates.
- [ ] Save any supported entity as a template; update the template later.
- [ ] Apply with date remapping and field/status mapping.
- [ ] Template sharing: workspace, people, public link (local/static).
- [ ] Block public template sharing (local policy).
- [x] **Partial:** a “New from template” picker in the sidebar New menu lists
      list, folder, and space templates and feeds the existing apply dialogs.
      Template pickers inside the create dialogs themselves remain.

## 17. People, permissions, and admin

### 17.1 People and teams

- [x] **Partial:** local people registry with name, email, avatar, title,
      colour, and a person/AI-agent kind. Role, teams, department, manager,
      timezone, working hours, status, and duplicate merging remain.
- [x] **Partial:** invite/add people locally, remove them with a protected last
      person, and deactivate/reactivate with inactive people excluded from new
      assignments and workload. Duplicate merging remains.
- [ ] Teams/user groups; mention a team; assign a team; team permissions.
- [x] **Partial:** person profiles with contact details, assigned/open/completed
      counts, five recent tasks, and View tasks. Local time, role, teams,
      current priorities, and activity remain.
- [ ] User status with emoji and expiry (available, away, focus, custom).
- [ ] Org chart and People overview with filters/sorting/columns.
- [ ] Teams Hub: browse people and teams, see what each team is working on,
      and open team profiles.
- [ ] Pulse/analytics: online status, recent activity, workload, and completion
      trends per person and team.
- [ ] Presence and "who's online".
- [ ] Personal priorities visible on profile.
- [ ] People custom fields (department, manager, etc.).
- [ ] Export people as CSV.

### 17.2 Roles and permissions

- [ ] Roles: owner, admin, member, limited member, guest, view-only guest.
- [ ] Custom roles with a permission matrix.
- [ ] Permission levels for view, comment, edit, full manage.
- [ ] Permissions at workspace, Space, Folder, List, task, Doc, Whiteboard,
      Dashboard, Goal, Form, and view level.
- [ ] Private items and default privacy.
- [ ] Location-level permissions per person/team.
- [ ] Share by mention with permission choice.
- [ ] Share links with expiry (7/30/90 days or a chosen date) and optional
      password; manage and revoke every public link.
- [ ] Request access flow and approvals.
- [ ] Field-level view/edit permissions; hide fields from guests.
- [ ] Admin controls for private fields and private Spaces, with ownership
      transfer.
- [ ] Status-change and automation permissions.
- [ ] Enforce permissions in the engine, not only the UI.
- [ ] Audit log for permission and admin changes.
- [x] **Partial:** local app lock with a salted passcode, idle timeout, and
      lock on startup; a local screen, not file encryption. Per-workspace
      passwords remain.
- [ ] Document that file-system access can bypass app permissions; do not
      pretend otherwise.

### 17.3 Workspace and personal settings

- [x] **Partial:** workspace profile with display name, description, local slug,
      colour, and workspace pill/title branding. Stored in global preferences;
      per-workspace storage and custom domains remain.
- [ ] Workspace branding/white labeling for shared exports: logo, colours,
      custom domain where the web build supports it.
- [ ] Workspace members and teams pages.
- [x] **Partial:** workspace settings for timezone, week start, date/time
      formats, and currency. Defaults, privacy, ClickApps, work schedule, and
      holidays remain.
- [x] **Partial:** Custom Field, Status, Task Type, and Tag managers. Tag
      colours, type descriptions/status sets, and field templates remain.
- [ ] Templates, automations, forms, integrations, apps.
- [x] **Partial:** Trash with restore, permanent delete, and empty trash;
      metadata-only retention and no automatic expiry. Timestamped backups
      capped at 10 and CSV/JSON task export on native. Automatic/scheduled
      backups and import remain.
- [x] **Partial:** local JSONL audit log (5000-line bound, actor, command,
      task key, filter, export, clear) with CLI `audit list/clear`. API tokens
      and webhook delivery do not apply to a local workspace and are documented
      as such; the CLI `--json` mode and the stdio MCP server are the local
      agent interfaces.
- [x] **Partial:** personal settings profile (name, title, email, colour),
      theme, accent, scale, start of week, date/time formats, time zones,
      currency, list/board density, high contrast, in-app notifications,
      shortcuts, Labs, help, and bug report. Language and avatar uploads remain.
- [x] **Partial:** in-app notification settings per event, mentions, and quiet
      hours. Desktop, browser, and email channels remain.
- [x] Keyboard shortcut editor with per-row and reset-all, duplicate blocking,
      capture/unbind, and default fallback.
- [x] Labs/beta feature toggles with three real experiments and Reset Labs.
- [x] **Partial:** “What's new” with the last three releases and per-version
      dismissal, plus an in-app help center with six topics and the live
      shortcut reference.
- [x] **Partial:** bug report form with diagnostics preview, clipboard copy, and
      native save; workspace path is opt-in and logs are explicitly not
      collected. Screenshot capture remains.
- [x] Session/sign-on settings are not applicable locally; app lock with a
      passcode replaces them.

## 18. Integrations, import/export, and API

### 18.1 Import

- [x] **Partial:** CSV/JSON task importer (`ImportTasks`) that round-trips
      Maham exports, creates missing Spaces/Folders/Lists, maps status,
      priority, dates, assignees, tags, body, and typed custom fields, with
      a preview-before-import modal, plus an Excel (.xlsx) importer.
      Import history remains.
- [x] **Partial:** Markdown/Obsidian importer (files with optional
      frontmatter become tasks).
- [x] **Partial:** ClickUp JSON export importer (Spaces/Folders/Lists/tasks
      with status/priority/assignees/tags/dates). Comments, attachments, and
      time remain.
- [x] **Partial:** Todoist CSV, Trello JSON, and Asana CSV importers
      shipped. Jira, Monday, Notion, Basecamp, Wrike, Confluence, and Slack
      importers remain.
- [x] **Partial:** HTML and Word (.docx) document importers create Docs
      pages. Legacy binary .doc remains.
- [ ] Map statuses, fields, users, tags, and dates; report skipped items.
- [ ] Import attachments and preserve links.
- [x] **Partial:** import skips rows whose title already exists in the target
      list and reports imported/duplicate/invalid counts, so re-importing the
      same file is a no-op.
- [ ] Import history and rollback.

### 18.2 Export and backup

- [x] **Partial:** workspace ZIP export (whole `tasks/` tree) alongside the
      CSV/JSON task exports. Markdown bundle export remains.
- [ ] Export selected Spaces/Folders/Lists/tasks.
- [ ] Per-view export as CSV/Excel.
- [x] **Partial:** Docs export as Markdown per page; PDF/HTML and print remain.
- [ ] Gantt PDF; Dashboard PDF/PNG/JPEG/SVG/CSV; Calendar print.
- [x] **Partial:** backup restore from Settings (safety backup taken first,
      staging-swap). Clean-machine restore verification remains.
- [ ] Git-friendly export and import.
- [ ] Verify restores on a clean machine and on wasm.

### 18.3 Integrations

- [ ] Integration/App Center framework with connect, disconnect, permissions,
      status, and logs.
- [ ] Track the full ClickUp App Center catalogue in a coverage matrix, with
      one checkbox, owner, and test fixture per integration.
- [ ] Two-way sync connectors: Azure DevOps, Jira, Salesforce, HubSpot,
      Pipedrive, Zendesk, Freshdesk, ServiceNow, QuickBooks Online.
- [ ] Time-tracking connectors: Clockify, Everhour, Harvest, Hubstaff, Memtime,
      PomoDone, Rize, Time Doctor, TimeCamp, Timely, Timeneye, TMetric, Toggl.
- [ ] GitHub/GitLab/Bitbucket: commits, branches, PRs/MRs linked to tasks.
- [ ] Google Drive, Dropbox, OneDrive, SharePoint, Box attachments.
- [ ] Google Calendar and Outlook Calendar two-way sync.
- [x] **Partial:** local `.ics` file export and import. Subscriptions and
      two-way sync remain.
- [ ] Slack, Microsoft Teams, Discord, Google Chat notifications and task
      creation.
- [ ] Zoom meetings, Loom recordings, Figma/Miro embeds.
- [ ] Gmail/IMAP/Outlook email.
- [ ] Zapier, Make, Relay.app, webhooks.
- [ ] Browser extension: save page/email/screenshot as task, time tracking,
      create from Gmail, annotate screenshots.
- [ ] Desktop global quick-add and clipboard history.
- [x] **Partial:** stdio MCP server exposing workspace summary, Spaces,
      Folders, Lists, tasks, status changes, comments, moves, search, Docs,
      checklists, dependencies, custom fields, time tracking, Goals, and saved
      views. MCP client mode remains.
- [ ] Connected search across configured providers.
- [ ] Workspace-level connections so shared external content is searchable by
      everyone with access.
- [ ] Integration admin controls and personal vs workspace connections.
- [ ] Sync conflict handling and field mapping.
- [ ] Integration tests that run against local fakes, not live services.

### 18.4 API and CLI

- [ ] Local HTTP API on `127.0.0.1` with authentication, documented endpoints,
      pagination, filtering, and errors.
- [x] **Partial:** MCP parity for workspace summary, Spaces, Folders, Lists,
      tasks, comments, moves, search, Docs, checklists, dependencies, custom
      fields, time tracking, Goals, and saved views. Attachments, raw
      frontmatter, and bulk export remain.
- [ ] Personal API tokens and revocation. Out of scope; the local app has no
      accounts or hosted API.
- [ ] OAuth-style app authorization for local integrations, with scoped
      permissions.
- [ ] Webhook subscriptions with signing, retries, and delivery logs.
- [ ] OpenAPI/JSON schema and generated examples.
- [x] **Partial:** CLI gained import/export/backup plus Docs, Forms, Chat,
      and Sprints commands. Remaining entities keep expanding coverage.
- [ ] CLI `--json` stability and error contract.
- [x] **Partial:** MCP server exposing the same engine capabilities used by the
      core task, list, search, Doc, checklist, dependency, custom field, time,
      Goal, and saved-view workflows. Attachments and bulk export still need
      tools.
- [ ] Rate limits/quotas suitable for a local app.
- [ ] API audit log.

## 19. Platform and infrastructure

### 19.1 Desktop

- [x] **Partial:** system tray with Open/Quick-add/Quit menu and
      close-to-tray preference (Windows/Linux via tray-icon; macOS tray
      needs run-loop integration and is not yet wired).
- [x] **Partial:** launch at login (Windows Run registry key, macOS login
      item, Linux autostart .desktop file; Settings toggle in the desktop
      app).
- [x] **Partial:** native system notifications for task reminders (Windows
      toast, macOS osascript, Linux notify-send; best-effort shell calls).
- [x] **Partial:** global quick-add shortcut Ctrl+Shift+M on Windows
      (dedicated RegisterHotKey message thread; opens a new-task draft);
      macOS/Linux hotkey registration remains. `--quick-add` and
      `maham://quick-add` also work.
- [x] **Partial:** manual update check in Settings against the GitHub
      latest-release channel (opens the release page when newer).
      Stable/beta channels, background checks, and rollback remain.
- [x] **Partial:** multi-window for task, Doc, and Dashboard (separate
      processes via `--task`/`--doc`/`--dashboard`, with in-app open buttons);
      a saved-view window opens via `--view` but has no in-app entry point yet.
- [x] **Partial:** deep links (`maham://task/...`, `maham://doc/...`,
      `view/`, `list/`, `space/`, `dashboard`) parsed at startup, with the
      `maham` scheme registered in packager metadata.
- [x] **Partial:** file associations for `.md` registered in packager
      metadata; opening a `.md` task file (or `file://` URL) resolves its
      workspace and opens the task. Drag/drop already shipped.
- [ ] Native menus and keyboard accelerators.
- [ ] Clipboard history.
- [ ] Desktop command bar that opens from any app, searches the workspace, and
      can launch installed apps by name (AI actions excluded).
- [ ] Screen recording for Clips (with permission prompts).
- [ ] Crash recovery and safe mode.
- [ ] Signed Windows/macOS/Linux builds and notarization.
- [ ] Server-side rendering? Not applicable; keep native rendering.

### 19.2 Web

Desktop + web/wasm are supported; mobile/PWA install is out of scope.

- [ ] Browser notifications.
- [ ] Responsive layout down to tablet widths.
- [ ] Touch and pen input for Whiteboards/Calendar.
- [ ] GitHub token storage and permission guidance.
- [ ] GitHub-backed assets and conflict handling.
- [ ] Public/static share pages.
- [ ] Browser tab limits/least-recently-used tab suspension.
- [ ] Large-repo performance and incremental fetch.
- [ ] CSP, sanitized HTML/Markdown, and XSS protection.
- [ ] Web keyboard shortcuts that do not conflict with browser shortcuts.

### 19.3 Mobile (out of scope)

Maham ships desktop + web/wasm. Native mobile apps, a PWA/mobile install, and
touch-specific navigation are not planned at this time.

- [x] Decide mobile scope: no native iOS/Android apps and no mobile PWA work.
- [ ] If mobile is revisited: Home, tasks, views, Docs, Inbox, notifications,
      share sheet, offline sync, and biometric lock.

### 19.4 Offline, sync, and data safety

- [ ] Offline queue for every mutation; replay on reconnect.
- [ ] Conflict detection and merge UI.
- [ ] Git sync status, errors, retry, and conflict resolution.
- [ ] Optional end-to-end encrypted workspace.
- [x] **Partial:** timestamped workspace backups (create/list/reveal, ten
      kept) and CSV/JSON import/export exist. In-app restore from a backup
      and disaster-recovery drills remain.
- [x] **Partial:** integrity checks on open (duplicate keys, empty titles,
      dangling/cyclic parents, unknown lists, missing Doc parents) surfaced
      in Settings → Workspace.
- [ ] Storage usage and cleanup.
- [ ] Retention settings for trash, activity, chat, and attachments;
      configurable deletion windows.
- [ ] Compliance exports and deletion requests; document why data residency,
      HIPAA, and GDPR hosting obligations do not apply to a local-only store.
- [ ] No telemetry by default; opt-in diagnostics only.
- [ ] Security review of tokens, paths, attachments, imports, and web embeds.

### 19.5 Performance

- [ ] Virtualize List, Table, Board, Calendar, Gantt, Timeline, Workload,
      Activity, and Map views.
- [ ] Incremental search index and lazy loading.
- [ ] Lazy-load attachments, images, Docs, and Whiteboards.
- [x] **Partial:** ignored 10k-task benchmark (visible collection + search)
      runnable via `cargo test -p maham-engine perf_10k -- --ignored`.
      100k-task and Docs benchmarks remain.
- [ ] Startup time budget and idle CPU budget.
- [ ] Memory budget for wasm.
- [ ] Background parsing and batched writes.
- [ ] Avoid full refreshes after every command; update incrementally.
- [ ] Profile the custom-painted views and cache layout/text galleys.

## 20. Growth and onboarding

- [ ] First-run welcome and workspace setup.
- [ ] Sample workspace with representative data, or an option to start empty.
- [ ] Guided tours for Home, tasks, views, Docs, and automations.
- [ ] In-app tips and empty-state coaching.
- [x] Keyboard shortcut cheat sheet.
- [x] What's new / changelog panel.
- [x] **Partial:** help center links and in-app topics; searchable external docs
      remain.
- [x] **Partial:** feedback/bug report flow with a diagnostics preview; logs and
      screenshots are not collected.
- [x] Labs/beta feature flags with natural-language dates, a wide task
      panel, and highlighted weekends.
- [ ] Workspace templates and import suggestions.
- [ ] "Invite people" flow using local workspace sharing.
- [ ] Onboarding analytics only if opt-in (no default telemetry).

## 21. Quality, accessibility, and localisation

### 21.1 Accessibility

- [x] **Partial:** keyboard operation covers the shortcut registry (rebindable,
      in Help), command palette and workspace search by keyboard
      (`docs/ui-lab/keyboard-smoke.txt`: Ctrl+K/Ctrl+J flows verified), and
      sidebar arrow navigation. Every-control coverage remains.
- [x] **Partial:** screen-reader names cover view tabs, group/subgroup headers,
      Workload cells, board lanes, Home card resize grips, and the goal progress
      chart. The remaining custom-painted controls still need labels.
- [ ] Focus order and focus trapping in modals/menus.
- [ ] Visible focus indicators.
- [x] High-contrast theme and system contrast support for app palettes; OS
      contrast APIs remain.
- [x] Reduced-motion mode: Settings "Reduce motion" disables non-essential
      animation.
- [x] **Partial:** interface scale options and clamp reach 200%; Home was
      captured at 200% (holds, minor rail crowding). Other screens remain.
- [ ] Colour is never the only signal (status, priority, errors, capacity).
- [ ] Accessible tables, trees, charts, calendars, and kanban boards.
- [x] **Partial:** `assert_widget` lab step + accessibility smoke script
      (16 assertions across Home/Spaces/Docs/Dashboard/Forms/Chat/Sprints/
      Calendar Glance).

### 21.2 Localisation (out of scope for now)

English-only is the current product decision. The items below stay recorded for
a future localisation effort; they are not part of the local single-user build.

- [ ] Externalise all UI strings.
- [ ] Language picker and per-user language.
- [ ] RTL layout support.
- [ ] Localised date, time, number, currency, and relative-date formats.
- [ ] Timezone-aware display.
- [ ] Translation workflow and fallback language.
- [ ] Locale-aware search/sorting.
- [ ] Decide which ClickUp languages to support at launch.

### 21.3 Testing

- [ ] Unit tests for every engine module and command.
- [ ] Round-trip tests for every Markdown/frontmatter shape.
- [ ] Migration tests from every released schema.
- [x] **Partial:** deterministic fuzz round-trip for task
      serialization (30 generated tasks). Broader property tests remain.
- [ ] Store conformance tests for native, memory, and GitHub stores.
- [ ] Command invariant tests: no duplicate ids, valid hierarchy, consistent
      dependencies, no orphan attachments.
- [ ] UI-lab scenarios for every screen and state.
- [x] **Partial:** golden diffs measured for List/panel/Comments (unchanged
      baseline) and Calendar chrome (workspace bar, rail, tabs, toolbar,
      grid top) at 1920×1040. Every screen and light captures at ClickUp
      geometry remain.
- [ ] Interaction tests: create/edit/delete, drag, bulk, keyboard, undo, sync,
      offline, permissions.
- [x] **Partial:** cross-platform CI matrix (Ubuntu, Windows, macOS) runs
      fmt/clippy/engine+CLI tests and the native check; wasm check and web
      build run on Ubuntu. Full test suite on every OS remains.
- [x] **Partial:** the ignored 10k-task benchmark (visible collection +
      search, 10s ceilings) runs as a CI gate on Ubuntu. 100k and Docs
      benchmarks remain.
- [ ] Import/export fixture corpus.
- [ ] Accessibility regression tests.
- [ ] Manual parity checklist per release.

### 21.4 Documentation and release

- [ ] User guide covering every feature.
- [ ] Keyboard shortcut reference.
- [ ] Admin/permissions guide.
- [ ] Import/export and backup guide.
- [ ] API/CLI reference.
- [ ] Architecture decision records for storage, sync, permissions, rich text,
      and multiple lists.
- [ ] Changelog and release notes.
- [ ] Contributor guide and issue templates.
- [ ] Release channels and auto-update policy.
- [ ] Keep packaging metadata and signing docs current.

## 22. Visual and behavioural parity certification

- [ ] **Partial:** captured List, task panel, and Comments at 1920×1040 /
      100% on 2026-12-10 (`docs/ui-lab/parity-certification.txt`). Remaining:
      every other screen/state plus 125% and 150% scales, including Home,
      Spaces, Everything, My Tasks, Inbox, Board, Calendar, Gantt, Timeline,
      Table, Workload, Box/Team, Activity, Map, Mind Map, Docs, Whiteboards,
      Dashboards, Goals, Forms, Chat, Templates, Trash, Settings, People,
      Automations, search, command bar, modals, menus, popovers,
      notifications, toasts, and empty/loading/error states. A 1920×1040
      capture batch for Home, Spaces sidebar, Docs, Dashboard, Whiteboards,
      Forms, Chat, Sprints, and Settings now exists
      (`docs/ui-lab/certification-batch.txt`, also an AccessKit smoke pass);
      measured ClickUp diffs for those screens remain.
- [ ] Record exact region sizes, paddings, colours, typography, icon sizes, and
      hover/focus states for each.
- [ ] Build the same fixtures/data volumes so screenshots compare content, not
      only chrome.
- [ ] Compare chrome and content crops separately where content differs.
- [x] **Partial:** dark, light (`--theme light`), and high-contrast
      (`--contrast`) themes captured at 1920×1040 for the whole
      certification batch (Home through Settings, incl. Calendar); Home at
      125%/150%/200% and Calendar at 150% scale. The light sidebar search
      field was fixed to the themed input during this pass. Measured
      ClickUp diffs for most screens remain.
- [ ] Certify native Windows, macOS, Linux, and web rendering.
- [x] **Partial:** keyboard-only flows certified in the lab
      (`keyboard-smoke.txt` palette/search, `sidebar-keyboard.txt`);
      mouse/touch/screen-reader certification remains.
- [ ] Maintain a live parity matrix: feature, status, screenshots, lab script,
      owner, release.
- [ ] Re-run the matrix before every release and block on regressions.

## 23. Phased roadmap

This ordering keeps the engine coherent and avoids building screens on top of a
model that will be replaced. Every phase ends with tests, docs, and UI-lab
coverage, not just code.

### Phase 0 — Foundations

- Status/priority overhaul, task model expansion, view model, people registry,
  storage layout/migrations, command/event log, undo/redo, query layer.
- Design tokens and the full primitive component set.
- **Exit:** existing List/Board/task panel still work after migration; all
  engine tests and both target checks pass.

### Phase 1 — Core task parity

- Assignees, watchers, start/due times, subtasks, checklists, dependencies,
  relationships, tags manager, task types, custom IDs, recurring tasks,
  reminders, attachments, time estimates, full custom fields, bulk actions,
  multi-select, attachment viewer, task comments/activity parity.
- **Exit:** a user can model and run a ClickUp-style project with one List,
  including subtasks, dependencies, recurring work, attachments, and fields.

### Phase 2 — Views and navigation

- Complete List and Board; Calendar, Table, Gantt, Timeline, Workload,
  Box/Team, Activity, Map, Mind Map; view infrastructure, filters, grouping,
  multi-sort, calculations, view permissions/templates, Everything/Me Mode.
- Full Home sidebar, My Tasks page, favourites, recents, tray, command bar,
  search index.
- **Exit:** all non-AI view types operate on the same data and persist per view.

### Phase 3 — Workspace, people, and collaboration

- Full Spaces/Folders/Lists settings, subfolders, archive/trash, permissions,
  people/teams/roles, sharing, requests, audit log.
- Inbox, notifications, presence, comments everywhere, email.
- **Exit:** multiple local people can share a workspace safely; every item has
  a permission model and an audit trail.

### Phase 4 — Knowledge and reporting

- Docs/wikis/Notepad/Sheets, Whiteboards/Canvas, Dashboards and cards, Goals,
  Forms, Chat/Clips/SyncUps, Sprints, time tracking/timesheets.
- **Exit:** ClickUp's "work + knowledge + communication + reporting" loop is
  usable without leaving Maham.

### Phase 5 — Automation and ecosystem

- Automations, recurring jobs, templates, import/export, integrations,
  local API/webhooks/MCP, browser extension, calendar sync, email sync.
- **Exit:** common ClickUp workflows can be imported, automated, and integrated
  without a Maham server.

### Phase 6 — Platform and polish

- Desktop tray/updates/global shortcuts/multi-window, offline behavior,
  accessibility, performance at scale, visual certification, documentation, and
  release hardening. Mobile and localisation are out of scope.
- **Exit:** feature, interaction, and pixel parity matrix is green on every
  supported platform and theme.

### Suggested first slice

If the goal is the fastest visible ClickUp parity, do this first:

1. Custom statuses and five priorities.
2. Assignees + people registry.
3. Start/due dates with times + recurring tasks.
4. Subtasks, checklists, dependencies.
5. Full custom fields (at least dropdown, labels, date range, people, formula,
   rollup, relationship).
6. Multi-select + bulk action toolbar.
7. Calendar view and the full view/filter/group/sort model.
8. Inbox/notifications and task activity.
9. Docs and Whiteboards.
10. Dashboard + Goals + Forms.

That slice removes the biggest "it does not feel like ClickUp yet" gaps.

## 24. Open decisions

These need a decision before the related work starts; each one changes the data
model and cannot be cheaply reversed.

- [x] **Tasks in Multiple Lists.** Decided (2026-12-10): not needed. One task
      lives in one List; the file-is-list rule stands.
- [x] **Real-time collaboration.** Decided (2026-12-10): not needed. No
      presence, live cursors, or CRDT sync; files + Git remain the model.
- [x] **Rich text engine.** Use a hybrid: Markdown stays canonical and the
      egui block editor covers normal Docs/descriptions. Add a desktop-only
      webview editor only if ClickUp-level rich text becomes mandatory. wasm
      parity must not depend on a webview.
- [x] **Whiteboard/canvas engine.** Stay egui-native for native + wasm parity,
      no web canvas dependency. Build missing tools incrementally behind the
      existing board file format.
- [x] **Multiple status scopes.** Decided (2026-12-10): workspace catalogue
      with per-Space/Folder/List overrides (the shipped model).
- [x] **Public sharing.** Decided (2026-12-10): not needed. Static HTML
      export (print/share-as-file) is the ceiling; no hosted sharing.
- [x] **Permissions reality.** Decided (2026-12-10): no permission
      enforcement. Maham is single-user/local; private flags stay labels.
      §17 permission-engine work is out of scope unless priorities change.
- [x] **Mobile scope.** Desktop + web/wasm only. No native mobile app and no
      PWA/mobile work for now.
- [x] **Chat/SyncUps/Clips scope.** Decided (2026-12-10): local Chat (shipped
      MVP) in scope; SyncUps and Clips out of scope.
- [x] **Local API.** MCP stdio server plus the existing CLI `--json` mode. No
      localhost HTTP server, ports, OAuth, or token management.
- [x] **Asset storage.** Decided (2026-12-10): plain files under
      `tasks/.maham/assets` (current). No Git LFS, no content-addressed store.
- [x] **Search index.** Decided (2026-12-10): speed at scale is the priority.
      In-memory corpus built lazily on first search and invalidated by a
      content fingerprint (fast open, fast repeat search); a persisted index
      is revisited only if the 100k-task benchmark demands it.
- [x] **Localisation.** English only for now. Date, time, number, currency, and
      timezone formatting settings stay as formatting preferences; no
      translation workflow or RTL work.
- [x] **ClickUp baseline.** Decided (2026-12-10): track the current ClickUp
      release; re-capture per release. Version churn is expected to be slow
      relative to the remaining parity work.
- [x] **Billing/SSO/SCIM.** Permanently out of scope for the local, accountless
      app.
- [x] **AI boundary.** Decided (2026-12-10): ClickUp's AI features stay
      excluded. A Maham-native AI integration may be designed separately in
      the future; it is not part of ClickUp parity.

## 25. Parity invariants

Use these as review rules for every new feature:

- [ ] Every entity has create, read, update, delete, archive, restore,
      duplicate, move, share, favourite, and search behaviour where ClickUp
      does.
- [ ] Every collection supports filter, group, sort, bulk action, and empty/
      loading/error states.
- [ ] Every action is available from the UI, keyboard, context menu, and
      command bar where ClickUp exposes it.
- [ ] Every mutation is a `Command`, persisted, undoable, permission-checked,
      and covered by a test.
- [ ] Every visible state has a dark and light screenshot in the UI lab.
- [ ] No feature reads or writes files outside the engine; no UI-only domain
      rules.
- [ ] No ClickUp binaries, fonts, or icon artwork enter the repository.
- [ ] Both native and wasm builds compile after every change.
- [ ] User-facing copy is sentence case, clear, and consistent with the rest of
      Maham.
