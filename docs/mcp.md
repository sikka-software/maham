# Maham MCP server

`maham-mcp` is a local [Model Context Protocol](https://modelcontextprotocol.io)
server over stdio. It exposes one Maham workspace as MCP tools and resources so
agents can read and mutate tasks without shelling out to the CLI.

Everything stays local:

- No HTTP server, port, telemetry, or hosted service.
- Every mutation goes through `maham-engine` and the same `Command` API as the
  desktop and web apps.
- Task files remain the source of truth.
- Stdout carries JSON-RPC messages only; diagnostics go to stderr.

## Build and run

```bash
cargo build --release -p maham-mcp

./target/release/maham-mcp --workspace ~/Tasks
```

The workspace comes from, in order:

1. `--workspace <path>`
2. `MAHAM_WORKSPACE`
3. the nearest ancestor folder containing `tasks/`
4. the desktop app's last opened workspace

The server starts even when no workspace is found, but tools then return a clear
error instead of reading or writing anything.

## Client configuration

Most MCP clients accept a command/args pair. For example:

```json
{
  "mcpServers": {
    "maham": {
      "command": "/absolute/path/to/maham-mcp",
      "args": ["--workspace", "/absolute/path/to/Tasks"]
    }
  }
}
```

Use the absolute path to the compiled binary. On Windows the binary is
`maham-mcp.exe`; on macOS/Linux it is `maham-mcp`.

The server implements the `2024-11-05` stdio protocol and negotiates
`2025-03-26` or `2025-06-18` when a client asks for them. It advertises `tools`
and `resources`.

## Tools

| Tool | Kind | Purpose |
| --- | --- | --- |
| `workspace_summary` | read | Counts, spaces, folders, lists, Docs, people, workspace root |
| `spaces_list` | read | Spaces with list counts |
| `folders_list` | read | Folders/subfolders with parents and identities |
| `lists_list` | read | List identities, names, folders, task counts |
| `tasks_list` | read | Tasks filtered by list, status, assignee, text, archived, limit |
| `task_get` | read | One task by key or id, including body and counts |
| `task_create` | write | Create a task with optional list, status, priority, dates, tags, assignees, description |
| `task_update` | write | Update task fields by key or id |
| `task_set_status` | write | Set a status by id or display name |
| `task_toggle_status` | write | Toggle open/done |
| `task_move` | write | Move to a List or the inbox |
| `task_comment` | write | Append a comment |
| `task_delete` | write | Move a task to the trash; requires `confirm: true` |
| `task_set_field` | write | Set or clear one custom field by id or name |
| `task_set_dependencies` | write | Replace the tasks a task is waiting on |
| `task_set_related` | write | Replace non-blocking related links |
| `task_time_start` / `task_time_stop` | write | Start or stop the task timer |
| `task_time_add` | write | Add a completed time entry in seconds |
| `task_checklist_add` | write | Append a checklist |
| `task_checklist_item_add` | write | Add an item by checklist id or name |
| `task_checklist_item_done` | write | Mark an item done or not done by id or text |
| `goals_list` | read | Active Goals with targets and progress |
| `goal_create` / `goal_update` | write | Create or update a Goal |
| `views_list` | read | Saved views |
| `fields_list` | read | Custom field definitions |
| `field_add` / `field_delete` | write | Create or delete a custom field, optionally scoped |
| `search` | read | Workspace search across tasks, Docs, Lists, Spaces, Goals, and files |
| `docs_list` | read | Non-archived Docs |
| `doc_get` | read | One Doc by id or title |

`task_get` and the write tools return checklists with item ids, custom field
values, dependencies, reminders, and time entries, so an agent can discover the
ids that later calls need.

Tool results are JSON text in a `text` content block. Failures set
`isError: true` and keep the message in the text block, so agents can correct
arguments without treating the connection as broken.

## Resources

| URI | Content |
| --- | --- |
| `maham://workspace` | Workspace summary JSON |
| `maham://docs` | Non-archived Docs JSON |
| `maham://task/<key>` | Task detail JSON |
| `maham://doc/<id>` | Doc detail JSON |

Task keys may contain slashes, for example
`maham://task/Work/Website/Design/2026-12-02-audit-the-design-tokens`.

## Protocol example

MCP stdio uses one JSON-RPC message per line. A minimal session:

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"agent","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tasks_list","arguments":{"list":"Design","limit":5}}}
```

## Boundaries

- No multi-user auth, permissions, public links, or remote access.
- No AI generation inside the server; an agent supplies the reasoning.
- No direct file edits. If a client needs an operation, add a tool that maps to
  a `Command`.
- Keep the CLI `--json` mode for shell scripts; MCP is for structured tool use.
