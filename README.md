
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/maham-logo-white.svg">
    <img src="assets/brand/maham-logo.svg" alt="Maham" width="280">
  </picture>
</p>


# Maham
A local-first Markdown task manager for the desktop and the browser, written in
Rust. Every task is a plain `.md` file with YAML frontmatter, so your workspace
stays readable and editable in Obsidian, VS Code, or any text editor.

Maham uses a decoupled engine (`crates/engine`) with a command-driven API and a
thin `egui`/`eframe` frontend (`crates/ui-egui`) that compiles to both native
desktop and WebAssembly.

| List · dark | List · light | Board · dark |
| --- | --- | --- |
| ![Maham list dark](docs/screenshot-dark.png) | ![Maham list light](docs/screenshot-light.png) | ![Maham board dark](docs/screenshot-board.png) |

## Download

Prebuilt desktop builds are attached to
[GitHub releases](https://github.com/sikka-software/maham/releases/latest):

| Platform | Download |
| --- | --- |
| Windows | [Portable `.zip`](https://github.com/sikka-software/maham/releases/latest/download/maham-windows-x86_64-portable.zip) · [Installer `.exe`](https://github.com/sikka-software/maham/releases/latest/download/maham-windows-x86_64-setup.exe) |
| macOS (Apple silicon + Intel) | [`.dmg`](https://github.com/sikka-software/maham/releases/latest/download/Maham-macos-universal.dmg) |
| Linux | [`.deb`](https://github.com/sikka-software/maham/releases/latest/download/maham-linux-x86_64.deb) · [Portable `.tar.gz`](https://github.com/sikka-software/maham/releases/latest/download/maham-linux-x86_64.tar.gz) |

The current builds are **unsigned**: Windows SmartScreen may warn, and macOS
Gatekeeper requires right-click → Open the first time. Signing steps are in
[`docs/releasing.md`](docs/releasing.md).

## Features

- **Plain Markdown files** — one file per task under
  `<workspace>/tasks/<Space>/<List>/` or
  `<workspace>/tasks/<Space>/<Folder>/<List>/`.
- **Spaces, folders, and lists are folders** — spaces contain folders and lists,
  folders group lists, and lists contain tasks. A task in the
  `Work / Website / Design` list lives at
  `tasks/Work/Website/Design/<task>.md`; unfiled tasks stay in `tasks/`. Moving
  the file in Obsidian or Explorer moves the task.
- **Local-first** — the desktop app has no account, no server, and no database.
  The folder is the source of truth. The web app uses a GitHub repository you
  own, so the same Markdown files travel with you.
- **Live external edits** — a filesystem watcher picks up changes made in other
  editors.
- **Debounced autosave** — title and notes save automatically while you type.
- **List and board views** — a dense grouped table with priority, due date, and
  status columns, or a kanban board grouped by the active Space's statuses.
- **Saved views** — each List, Board, or Calendar tab keeps its own filters,
  grouping, sort order, columns, and display settings.
- **Global search** — search tasks, Docs, Lists, Spaces, and Goals with
  keyboard navigation and type filters.
- **Custom statuses** — workspace and per-Space names, colours, order, kinds,
  and defaults, stored in `tasks/.maham.yaml`.
- **Custom columns** - text, long text, number, currency, date, dropdown,
  labels, checkbox, email, phone, website, rating, and progress fields, then
  show, hide, reorder, resize, and sort by them. Field values live under
  `fields:` in each task's frontmatter; definitions live in
  `tasks/.maham.yaml`.
- **Three-pane workspace** — filters and tags on the left, tasks in the middle,
  the Markdown inspector on the right.
- **Command palette** — `Ctrl/Cmd + K` searches tasks and runs commands.
- **Git sync** — commits task changes in the background, then pulls with rebase
  and pushes when a remote is configured.
- **Desktop and web** — the same UI and engine compile to native (wgpu) and
  WebAssembly. The web build signs in with GitHub, reads the `tasks/` folder of
  a repository you choose, and commits edits back to that branch.
- **Agent-ready interfaces** - `maham-cli` reads and writes the same workspace
  from a terminal with stable `--json` output, and `maham-mcp` exposes the
  workspace as Model Context Protocol tools and resources over stdio.

## Quick start

Requirements:

- Rust 1.95 or newer
- Git on `PATH` (optional, for sync)
- `wasm32-unknown-unknown` and [Trunk](https://trunkrs.dev/) for the web build

### Desktop

```bash
cargo run -p maham-desktop
```

Choose a folder in the welcome screen, or pass a workspace path directly:

```bash
cargo run -p maham-desktop -- "C:\Users\me\Documents\Tasks"
```

Maham creates a `tasks/` subfolder if it doesn't exist. The last opened folder is
remembered between launches. A native folder picker is available from the top
bar, sidebar, and command palette.

### Command line / agents

Agents with shell access can manage the same workspace through the CLI:

```bash
cargo build --release -p maham-cli

./target/release/maham-cli --workspace ~/Tasks tasks list --json
./target/release/maham-cli --workspace ~/Tasks tasks create \
  --title "Review the import" --list Work --json
./target/release/maham-cli --workspace ~/Tasks summary --json
```

Use `maham-cli tools` for a machine-readable command manifest, or
[`docs/cli.md`](docs/cli.md) for the full guide and JSON shapes.

Agents that speak the Model Context Protocol can use the local stdio server
instead:

```bash
cargo build --release -p maham-mcp

./target/release/maham-mcp --workspace ~/Tasks
```

See [`docs/mcp.md`](docs/mcp.md) for client configuration and the tool surface.
Both interfaces read and write the same workspace through the same engine.

### Web

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk
cd apps/web
trunk serve --open
```

The browser build opens a landing page. Sign in with a GitHub fine-grained token
that has **Contents: Read and write** and **Metadata: Read-only** access to the
repository you want to use. Maham reads and writes the same Markdown files under
`tasks/` and commits changes through the GitHub API. The token stays in the
browser and is sent only to `api.github.com`; there is no Maham server. Leave
**Keep me connected** unchecked for a session-only login, or check it to persist
the token in local storage.

## Using Maham

### Tasks

Click **New task**, type a title, and press `Enter`. Fill in the details in the
right inspector:

- **Status** — any status in the workspace or Space catalogue. The defaults are
  To do, In progress, and Done.
- **Priority** — No priority, Low, Normal, High, or Urgent
- **Due date** — `YYYY-MM-DD`
- **Tags** — add with `Enter`, remove with the chip's `×`
- **Notes** — free-form Markdown, including checklists

Clicking a task's checkbox toggles it between done and not done. Title and notes
are saved 650 ms after you stop typing; status, priority, due date, and tags save
immediately.

### Views

The header switches between two views:

- **List** — a grouped table with task, priority, due date, and status columns.
  Group by status, assignee, priority, due date, tags, or a custom field.
- **Board** — a kanban board whose columns come from the active Space status
  catalogue. Click a card to open it in the inspector, or drag it to another
  column to change its status.

The status manager (status picker → **Manage statuses**, or the command palette)
adds, renames, recolours, reorders, and deletes statuses, sets the default, and
chooses whether a Space inherits the workspace catalogue or has its own.

The inspector only takes space when a task is selected. Close it with `×` or
`Esc`; the list expands to the full width.

### Spaces, folders, and lists

Spaces are folders directly inside `tasks/`; folders group lists inside a space;
lists are folders inside a space or folder. Create a space with the **+** on the
sidebar's **Spaces** heading, then use **New folder** or **New list** on the
space or folder row. Pick a list in the inspector to file a task there; the
new-task dialog also lets you choose one up front.

- **Inbox** contains tasks that are not in any list.
- Clicking a list shows only that list's tasks; clicking a folder shows every
  task in its lists; clicking the same row again clears the filter.
- Click the **Spaces** icon on the left rail for a hierarchy-only sidebar with
  All Tasks, every Space, folder, and list; **Home** switches back.
- Click the chevron on a space or folder to collapse it; the state persists
  across restarts. Drag a list onto a space or folder to move it, or a task row
  onto a list to file it there.
- Right-click a space for New list / New folder / Rename / Delete, a folder for
  New list / Rename / Delete, or a list for Rename / Delete.
- Deleting a list moves its tasks back to the inbox and removes the empty
  folder. Folders containing files Maham does not manage are left alone.
- Deleting a space or folder requires it to be empty.
- Creating a list creates a real `tasks/Space/List/` (or
  `tasks/Space/Folder/List/`) folder, so empty lists still exist on disk.

### Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl/Cmd + K` | Open the command palette |
| `Ctrl/Cmd + N` | New task |
| `Ctrl/Cmd + S` | Save the current task now |
| `Ctrl/Cmd + F` or `/` | Focus search |
| `Ctrl/Cmd + O` | Open a workspace folder |

On the web, the command palette also has a toolbar button in case the browser
intercepts `Ctrl + K`.

### Git sync

The **Sync Git** button:

1. Initializes a Git repository in the workspace if one does not exist.
2. Stages task files under `tasks/` only.
3. Creates a commit if anything changed.
4. Pulls with `--rebase` when an upstream is configured.
5. Pushes, or sets the upstream on the first push.

Sync runs on a worker thread. The toolbar shows `Syncing…`, `Synced`, or
`Retry` on failure, and the tooltip contains the repository branch, remote, and
last result. Authentication uses your existing system Git setup (SSH agent,
credential helper, GitHub CLI, etc.).

If Git has no configured identity, Maham uses a local-only fallback identity
(`Maham <maham@localhost>`) for the commit so a first sync still works.

The browser build does not shell out to Git. It writes the same Markdown files
through the GitHub Git Data API after you connect a repository, and reports
progress in a small status chip in the bottom-right corner.

## File format

```markdown
---
id: "2026-11-27-buy-groceries"
title: "Buy groceries"
status: "todo"
priority: "normal"
tags: ["work", "mvp"]
due_date: "2026-12-01"
created_at: "2026-11-27T16:00:00Z"
---
Optional Markdown notes and checklist items for this task...

- [ ] Milk
- [ ] Bread
```

- `status` — a status id from the active catalogue. Built-in ids are `todo`,
  `in_progress`, and `done`; custom statuses live in `tasks/.maham.yaml`.
- `priority` — `none`, `low`, `normal`, `high`, or `urgent`
- `due_date` — optional `YYYY-MM-DD`
- `created_at` — RFC 3339 timestamp
- Unknown frontmatter fields are ignored.
- Files without frontmatter still load, using the file name as a fallback title.
- The file name is the storage identity; keep task files under `tasks/` with a
  `.md` extension.
- A task's list is its folder, not a frontmatter field. A file at
  `tasks/Work/Projects/brief.md` is in the `Work/Projects` list; a file at
  `tasks/brief.md` is in the inbox.
- `tasks/.maham.yaml` stores view configuration, custom fields, and status
  catalogues. `statuses` is the workspace list; `space_statuses` maps a Space to
  its own catalogue. A Space without an entry inherits `statuses`.

## Architecture

```
crates/engine   pure domain: markdown parser/writer, model, task stores,
                command dispatcher, background Git sync. No UI dependencies.
crates/ui-egui  theme, three-pane egui UI, inspector, command palette.
apps/desktop    eframe + wgpu entry point, rfd folder picker.
apps/web        landing page, GitHub-backed wasm entry point, Trunk assets.
```

All mutations flow through `Engine::execute(Command)`:

```
UI event -> Command -> Engine -> TaskStore (filesystem / memory)
                          |
                          +-> background Git worker -> channel -> status
```

`crates/engine` must never import `egui`, `eframe`, `winit`, `rfd`, or browser
crates. See [`AGENTS.md`](AGENTS.md) for the full architecture rules.

### Storage

- `FsTaskStore` (native) - writes `.md` files, manages space/list folders, and
  watches `tasks/` recursively for external changes with `notify`.
- `MemoryTaskStore` (web cache/tests) - in-memory tasks and view configuration;
  the web app uses it as the cache in front of GitHub.
- `GitHubTaskStore` (`apps/web`) - commits the cache to a GitHub repository and
  keeps the Markdown files in `tasks/` as the source of truth.

## Development

```bash
cargo fmt --all
cargo test -p maham-engine
cargo check --workspace
cargo check --target wasm32-unknown-unknown -p web
cargo run -p maham-desktop
```

The engine tests cover Markdown round-tripping, CRLF and alias tolerance, file
store CRUD, path-traversal rejection, command dispatch, filtering, and Git
initialization/commit behavior. Git tests are local-only and never contact a
remote.

To build the production web bundle:

```bash
cd apps/web
trunk build --release
```

To build desktop release artifacts (portable zip, NSIS installer, `.dmg`, `.deb`),
see [`docs/releasing.md`](docs/releasing.md). On Windows:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
```

## License

Maham is MIT licensed. See [`LICENSE`](LICENSE).

The bundled IBM Plex Sans and IBM Plex Mono fonts are licensed under the SIL
Open Font License; see `crates/ui-egui/assets/fonts/OFL-*.txt`.
