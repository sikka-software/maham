# Agents and the Maham CLI

Maham ships a native command line interface for agents and scripts. It is a
thin adapter over `maham-engine`, so every write uses the same validation,
Markdown serialization, list-folder rules, and task-key handling as the desktop
app.

The CLI is intended for agents that can run shell commands. If a client speaks
the Model Context Protocol, use the separate [`maham-mcp`](mcp.md) stdio server
instead; both adapters call the same engine and no second business layer exists.

## Build

```bash
cargo build --release -p maham-cli
# or install it on PATH:
cargo install --path apps/cli
```

The binary is `target/release/maham-cli` (`maham-cli.exe` on Windows). The CLI
is currently built from source; it is not yet included in the desktop
installers.

## Choose a workspace

Workspace resolution order:

1. `--workspace <path>`
2. `MAHAM_WORKSPACE`
3. The nearest ancestor of the current folder that contains `tasks/`
4. The last workspace opened by the desktop app

Invalid or missing folders fail before any task is touched.

## Commands

```text
maham-cli tasks list [--status todo|in-progress|done] [--list NAME|--inbox]
                     [--tag TAG] [--query TEXT] [--due-today] [--limit N] [--json]
maham-cli tasks get <key> [--json]
maham-cli tasks create --title TITLE [--list NAME] [--status STATUS]
                       [--priority low|medium|high] [--due DATE]
                       [--tag TAG ...] [--body TEXT | --body-file PATH] [--json]
maham-cli tasks update <key> [--title TITLE] [--status STATUS]
                       [--priority PRIORITY] [--due DATE | --clear-due]
                       [--tag TAG ... | --clear-tags]
                       [--body TEXT | --body-file PATH] [--json]
maham-cli tasks set-status <key> <status> [--json]
maham-cli tasks toggle <key> [--json]
maham-cli tasks move <key> (--list NAME | --inbox) [--json]
maham-cli tasks delete <key> --yes [--json]
maham-cli lists list [--json]
maham-cli lists create NAME [--space SPACE] [--folder FOLDER] [--json]
maham-cli lists rename FROM TO [--json]
maham-cli lists move FROM [--space SPACE] [--folder FOLDER] [--json]
maham-cli lists delete NAME --yes [--json]
maham-cli folders list [--json]
maham-cli folders create NAME [--space SPACE] [--json]
maham-cli folders rename FROM TO [--json]
maham-cli folders delete NAME --yes [--json]
maham-cli spaces list [--json]
maham-cli spaces create NAME [--json]
maham-cli spaces rename FROM TO [--json]
maham-cli spaces delete NAME --yes [--json]
maham-cli workspace [--json]
maham-cli summary [--json]
maham-cli audit list [--limit N] [--filter TEXT] [--json]
maham-cli audit clear --yes [--json]
maham-cli sync-git [--json]
maham-cli tools
```

Task keys are `Space/List/id` or `Space/Folder/List/id` for filed tasks and `id`
for inbox tasks. Commands that take a key also accept a bare id when it is unique
across the workspace. List commands and `--list` accept either a unique list name
or the full `Space/List` / `Space/Folder/List` identity. Folder commands accept a
unique folder name or the full `Space/Folder` identity. Use `tasks list --json` to
discover keys.

Use `tasks move` to change a task's list. `tasks update` changes fields on the
task in place.

`--due` accepts `YYYY-MM-DD`, `today`, `tomorrow`, or `none`. `--list inbox` is
equivalent to `--inbox`.

Delete commands require `--yes`. List deletion moves the list's tasks to the
inbox first; it does not delete the tasks. `lists create` uses the first space
when `--space` is omitted, creating `My Space` if the workspace has none.

## Audit log

Every mutating command that changes task or workspace configuration appends one
JSON object per line to `<workspace>/tasks/.maham-audit.jsonl`. The file is
local-only: Maham sends nothing anywhere. It keeps the newest 5000 lines and is
excluded from the task scanner, backups, exports, and the trash.

```sh
maham-cli audit list --limit 20 --json
maham-cli audit list --filter "status" --json
maham-cli audit clear --yes
```

`audit list` returns entries newest first. `--filter` matches the command,
actor, task key, and summary without regard to case. Reading skips malformed
lines; JSON output includes an `audit` object with the file path, skipped-line
count, and any failed audit writes. `audit clear` removes the file and does not
record the clear itself, so an emptied log stays empty.

Actions in the desktop app write the same log. There is no hosted API, OAuth, or
webhook delivery in a local workspace; Settings → API and webhooks states that
plainly and offers this CLI example instead.

## JSON output

Pass `--json` for machine-readable output on stdout. Human-readable text is
never mixed into JSON output. Successful responses include `"ok": true`.
Runtime errors go to stderr as a single JSON object with `"ok": false` when
`--json` is set. Command-line usage errors use clap's standard text and exit
code 2.

```json
{"ok":false,"error":"Task 'missing' was not found."}
```

Exit codes:

- `0` success
- `1` runtime error
- `2` usage error

A task summary looks like:

```json
{
  "key": "Work/2026-11-29-ship-the-cli",
  "id": "2026-11-29-ship-the-cli",
  "list": "Work",
  "title": "Ship the CLI",
  "status": "in_progress",
  "priority": "high",
  "tags": ["agent"],
  "due_date": "2026-11-30",
  "file": "Work/2026-11-29-ship-the-cli.md"
}
```

`tasks list` wraps summaries in `{"ok":true,"tasks":[...],"count":N}`.
`tasks get`, `tasks create`, `tasks update`, `tasks set-status`, `tasks toggle`,
and `tasks move` also include `body` and `created_at`. List and summary commands
return `lists` with `space`, `list`, `key`, and per-list counts plus an `inbox`
count.

## Tool definitions

`maham-cli tools` prints a JSON manifest generated from the real clap parser. It
contains every leaf command, its arguments, possible values, usage, global
flags, and exit codes. This is the source of truth for an agent that wants to
build a tool schema without maintaining a separate list.

If a client needs MCP, the manifest is also a good basis for tool names and
descriptions. The MCP wrapper can shell out to `maham-cli ... --json`.

## Important: concurrent edits

The desktop app autosaves title and body 650 ms after typing. If an agent edits
the same task at the same time, the app's autosave can overwrite the agent's
change. For now, avoid editing the same task concurrently. A future version can
add mtime/hash conflict checks or route both writers through one process.

The desktop app watches `tasks/`, so changes made by the CLI appear without a
restart.

## Examples

```bash
# List open work in a list
maham-cli --workspace ~/Tasks tasks list --list Work --status todo --json

# Create a task with a body from stdin
printf 'Notes from the agent' | \
  maham-cli --workspace ~/Tasks tasks create \
    --title "Review the import" --list Work --body-file - --json

# Move a task to done
maham-cli --workspace ~/Tasks tasks set-status 2026-11-29-ship-the-cli done --json

# Confirm a task was written to disk
maham-cli --workspace ~/Tasks tasks get 2026-11-29-ship-the-cli
```
