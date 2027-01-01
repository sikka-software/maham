# AGENTS.md — Maham architecture rules

Maham is a local-first Markdown task manager that compiles to a native desktop app
and to WebAssembly. Read these rules before changing code.

## Non-negotiable boundaries

- The user tests changes by launching the installed desktop app at
  `%LOCALAPPDATA%\Programs\Maham\maham.exe` (Start menu / desktop shortcuts).
  After any change that affects the desktop app, always refresh that installed
  release build before reporting the work as done:
  `powershell -ExecutionPolicy Bypass -File scripts/sync-desktop.ps1`
  The script builds `maham-desktop` in release mode, replaces the installed
  `maham.exe`, and verifies the copy. If the user has Maham open, close it or
  pass `-StopRunning`. Never report a desktop change as finished while the
  installed executable is stale.

- `crates/engine` is **headless**. It must never import `egui`, `eframe`, `winit`,
  `rfd`, `web-sys`, or any UI/framework crate. It may depend on `serde`,
  `serde_yaml_ng`, `chrono`, `thiserror`, `notify` (native only), and the standard
  library.
- `crates/ui-egui` is a **thin** immediate-mode layer. It reads engine state and
  mutates it only through `Engine::execute(Command::…)`. It must not read or write
  task files, invoke git, or duplicate domain rules (filtering, sorting,
  serialization).
- All mutations are commands. Add a `Command` variant and handle it in
  `crates/engine/src/engine.rs`; do not mutate engine internals from the UI.
- `apps/mcp` is a stdio Model Context Protocol adapter over the engine. It must
  route every mutation through `Engine::execute`, keep stdout for JSON-RPC
  messages only, and send diagnostics to stderr. It must not open a network
  port or write task files directly.
- Files are the source of truth. Every task is a standalone `.md` file with YAML
  frontmatter inside `<workspace>/tasks/<Space>/<List>/` or
  `<workspace>/tasks/<Space>/<Folder>/<List>/`. Keep the format interoperable
  with Obsidian and other Markdown tools. Spaces are directories inside
  `tasks/`; folders group lists inside a space; a task's folder is its list, so
  list, folder, and space names never go in frontmatter. Folders carry a hidden
  `.maham-folder` marker, spaces carry `.maham-space`. Legacy flat list folders
  (`tasks/<List>/`) are migrated into `tasks/My Space/<List>/` when the
  workspace is opened. A list identity is `Space/List` or
  `Space/Folder/List`; task keys are `Space/List/<id>`,
  `Space/Folder/List/<id>`, or bare `<id>` for inbox tasks.
- Custom field definitions, list columns, and sorting live in
  `tasks/.maham.yaml` (ignored by the task scanner). Per-task field values live
  under the `fields:` map in each task's frontmatter; field ids are stable YAML
  keys, so never rename an id when renaming a field.
- UI state that belongs to the workspace (columns, custom fields, sort) goes
  through `Engine::execute(Command::…)`; only transient presentation state
  belongs in the UI crate.
- Git operations live in the engine and always run on a background thread. Never
  block the UI thread with `git`. Only files under `tasks/` (task Markdown and
  its `.maham.yaml` view config) are staged, so a user's unrelated workspace
  files are never committed.
- Both targets must compile:
  - `cargo check --workspace`
  - `cargo check --target wasm32-unknown-unknown -p web`
  Platform-specific code must be behind `#[cfg(target_arch = "wasm32")]` or
  `#[cfg(not(target_arch = "wasm32"))]`.

## Layout

```
crates/engine   pure domain: model, markdown, stores, commands, git worker
crates/ui-egui  theme + three-pane egui UI + command palette (no I/O)
apps/cli        native agent-facing CLI, depends only on the engine
apps/mcp        stdio Model Context Protocol server, depends only on the engine
apps/desktop    eframe + wgpu entry point, rfd folder picking
apps/web        landing page + GitHub-backed wasm entry point, Trunk assets
```

## Conventions

- UI copy uses sentence case. Identifiers and code comments use clear English.
- The agent-facing CLI (`apps/cli`) must route all mutations through
  `Engine::execute`; never write task files directly. In `--json` mode stdout
  carries only JSON and errors go to stderr.
- Visual UI work goes through the headless UI lab, never the user's mouse:
  `cargo run -p maham-ui --features ui-lab --example ui_lab -- --script <file>`.
  It renders the real app offscreen and clicks widgets by accessible name. See
  `docs/ui-lab.md`. New custom-painted controls must expose a name with
  `Response::widget_info` or `Response::accessible_name` so the lab and screen
  readers can reach them.
- ClickUp parity work follows `docs/clickup-parity.md`. Match layout, density,
  colour, and interaction patterns, but never copy ClickUp's binaries, fonts,
  or icon artwork into this repository.
- Domain errors are typed (`EngineError`); UI converts them into a transient toast.
- Autosave is debounced in the UI, but the actual write happens inside the engine
  when `UpdateTask` is executed. Save failures must not silently disappear.
- The web build is GitHub-backed. `apps/web/index.html` is a plain HTML landing
  page; after a fine-grained GitHub token is stored in the browser, the wasm
  shell loads `tasks/` from the chosen repository into `MemoryTaskStore` and
  commits changes through the GitHub Git Data API. There is no Maham server,
  OAuth backend, or second account provider. Keep the token in browser storage
  and send it only to `api.github.com`; never log it or ship it in the bundle.
- After changing serialization, run `cargo test -p maham-engine`.

## Working lanes (git worktree railways)

Every change to this repo goes through a lane. Never edit the main checkout.

- **One task per thread, one lane per task.** Acquire a lane before the first
  edit: `worktree_acquire {task:"<TASK-ID>", slug:"<short-slug>"}` (the kernel
  resolves the Maham repo automatically for the Maham bot; from a CLI or another
  bot use
  `node <kutul>/tools/worktree-railways/cli.mjs acquire --repo C:\Sikka\development\Projects\maham --owner <bot> --task <TASK-ID> --slug <slug> --json`).
  The lane lands in `C:\Sikka\development\Projects\maham\.worktrees\lane-N`
  (pool size 4). Work **only** inside that lane path.
- **The main checkout is read-only.** `C:\Sikka\development\Projects\maham` is
  never edited, committed to, or checked out. It is a GitButler workspace
  checkout, so do not switch its branch either; lanes are always cut from
  `main`. Finishing a lane never changes the branch the main checkout sits on.
- **Lane pool:** 4 lanes. If acquire reports queued, end the turn and wait for
  the wake — do not work in main while you wait.
- **Commit each logical step in the lane with `Refs: <TASK-ID>`** in the
  message. Rebase on main with
  `worktree_sync {lane}` (CLI: `cli.mjs sync --repo <maham> --lane <lane> --json`)
  before finishing if main moved.
- **Finish is PR-only.** `worktree_finish {lane}` opens/links a pull request
  against `main` on `sikka-software/maham` and never merges it; the owner
  reviews and merges. Report the PR link and what was verified. Never push to
  `main` and never `--no-verify`.
- **Verify before finishing:** `cargo test -p maham-engine` for engine or
  serialization changes; the headless UI lab for visual work; the `Release`
  workflow tag path is not touched by normal PRs.
- **Don't touch uncommitted work:** if the main checkout has uncommitted edits
  (it normally does — this is a GitButler workspace), leave them alone. Never
  stash, reset, or `git clean` there.

## Releases

- The version lives in `[workspace.package]` in the root `Cargo.toml`. Tag
  releases as `v<version>` (`v0.1.0`), matching that value.
- Packaging metadata lives in `apps/desktop/Cargo.toml` under
  `[package.metadata.packager]`. cargo-packager discovers it through Cargo
  metadata; do not add a separate `Packager.toml`.
- Windows builds use the static C runtime via `.cargo/config.toml`; keep the
  binary self-contained so users do not need the VC++ Redistributable.
- Brand sources live in `assets/brand/` (`maham-symbol.svg` and the wordmark).
  App icons live in `apps/desktop/assets/icons/` and are generated by
  `scripts/make-icon.ps1`; it also writes `apps/web/favicon.svg`. Change the
  source or script, not the generated binaries.
- Local packaging and signing steps are documented in `docs/releasing.md`;
  the `Release` workflow builds all three platforms from a pushed tag.
