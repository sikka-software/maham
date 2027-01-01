# Maham MCP server

`maham-mcp` is a local [Model Context Protocol](https://modelcontextprotocol.io)
server over stdio. It exposes one Maham workspace as MCP tools and resources so
agents can read and mutate tasks, Docs, lists, statuses, people, attachments,
and settings without shelling out to the CLI.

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

OpenCode uses the `mcp.servers` shape:

```json
{
  "mcp": {
    "servers": {
      "maham": {
        "type": "local",
        "command": [
          "C:\\path\\to\\maham-mcp.exe",
          "--workspace",
          "C:\\Tasks"
        ]
      }
    }
  }
}
```

Use the absolute path to the compiled binary. On Windows the binary is
`maham-mcp.exe`; on macOS/Linux it is `maham-mcp`.

The server implements the `2024-11-05` stdio protocol and negotiates
`2025-03-26` or `2025-06-18` when a client asks for them. It advertises `tools`
and `resources`, individual tools carry `readOnlyHint`, `destructiveHint`, and
`idempotentHint` annotations, and every tool returns both a JSON text block and
`structuredContent`.

## Tools

### Workspace and structure

| Tool | Kind | Purpose |
| --- | --- | --- |
| `workspace_summary` | read | Counts, spaces, folders, lists, Docs, people, workspace root |
| `spaces_list` | read | Spaces with list counts |
| `folders_list` | read | Folders/subfolders with parents and identities |
| `lists_list` | read | List identities, names, folders, task counts, favorite flag |
| `space_create` | write | Create a Space |
| `space_update` | write | Rename a Space or change description, colour, icon, id prefix, defaults, private |
| `space_delete` / `space_archive` / `space_restore` | write | Delete an empty Space, archive it, or restore it |
| `space_duplicate` | write | Copy a Space with its folders, lists, metadata, and tasks |
| `folder_create` / `subfolder_create` | write | Create a folder inside a Space or a subfolder inside a folder |
| `folder_rename` / `folder_move` / `subfolder_move` | write | Rename or relocate folders |
| `folder_meta` | write | Folder description, colour, icon, defaults, private flag |
| `folder_archive` / `folder_restore` / `folder_delete` / `folder_duplicate` | write | Archive, restore, delete an empty folder, or duplicate |
| `list_create` | write | Create a List in a Space or folder |
| `list_rename` / `list_move` | write | Rename or move a List (task keys follow the new identity) |
| `list_meta` | write | List Info: description, colour, icon, dates, assignee, defaults, id prefix, field lists, private |
| `list_archive` / `list_restore` / `list_delete` / `list_duplicate` | write | Archive, restore, delete an empty List, or duplicate |
| `list_favorite` | write | Toggle a List's sidebar favorite |

### Catalogues and people

| Tool | Kind | Purpose |
| --- | --- | --- |
| `statuses_list` | read | Effective status catalogue for the workspace, a Space, folder, or List |
| `status_add` / `status_update` / `status_delete` | write | Manage statuses in a workspace or scoped catalogue |
| `status_reorder` / `status_set_default` / `status_reset` | write | Order, default, or reset a catalogue |
| `task_types_list` | read | Task types with ids, colours, icons, and scopes |
| `task_type_add` / `task_type_update` / `task_type_delete` | write | Manage task types |
| `tags_list` | read | Tags with task counts |
| `tag_rename` / `tag_delete` / `tag_merge` | write | Manage tags across all tasks |
| `people_list` | read | People and agents with ids, contact details, kind, active state |
| `person_add` / `person_update` / `person_delete` | write | Manage the workspace people registry |
| `views_list` / `fields_list` | read | Saved views and custom field definitions |
| `field_add` / `field_update` / `field_delete` | write | Manage custom fields (all field kinds, formulas, rollups, scopes) |

### Tasks

| Tool | Kind | Purpose |
| --- | --- | --- |
| `tasks_list` | read | Filter by list, status, assignee, tag, task type, priority, space, folder, parent, due range, or text; sort and paginate |
| `task_get` | read | One task by key, id, or custom_id (for example `KUTUL-5052`) with body, comments, checklists, attachments, fields, links, reminders, time, and subtasks |
| `task_create` | write | Create a task or subtask (via `parent`), with status, priority, dates/times, tags, assignees, watchers, description, and custom `fields` |
| `tasks_create` | write | Create many tasks in one call; reports per-entry results |
| `task_update` | write | Update task fields by key, id, or custom_id; `null` clears dates, times, estimates, and points; `fields` sets custom fields |
| `tasks_update` | write | Apply one patch to many tasks transactionally (`BulkUpdateTasks`) |
| `task_set_status` / `task_toggle_status` | write | Set a status by id or display name, or toggle open/done |
| `task_move` | write | Move a task to a List or the inbox; returns the new key |
| `tasks_move` | write | Move many tasks; reports per-task results |
| `task_delete` | write | Move a task to the trash; requires `confirm: true` |
| `tasks_delete` | write | Move many tasks to the trash; requires `confirm: true` |
| `task_archive` | write | Hide or restore a task without deleting its file |
| `task_set_parent` | write | Make a task a subtask of another, or top-level with `null` |
| `task_duplicate` / `task_merge` / `task_copy_to_list` | write | Duplicate with options, merge into another task, or copy to another List |
| `task_convert_to_list` / `list_convert_to_task` | write | Convert a task into a List, or a List into a checklist task |
| `task_set_field` | write | Set or clear one custom field by id or name |
| `task_set_dependencies` / `task_set_related` | write | Replace blocking dependencies or non-blocking related links |
| `task_set_linked_docs` | write | Replace linked Doc pages by id or title |
| `task_set_sprint` | write | Move a task into a Sprint by id or name, or clear it |
| `task_time_start` / `task_time_stop` / `task_time_add` | write | Start or stop the timer or add a completed time entry |
| `task_time_update` / `task_time_delete` | write | Edit or delete a time entry |
| `task_attach_file` / `task_attach_bytes` | write | Attach a local file by path or base64 bytes |
| `task_attachment_remove` / `task_attachment_export` | write | Remove an attachment by id/name or export all attachments |
| `task_set_cover` | write | Set or clear a task cover image path |

### Comments, checklists, goals

| Tool | Kind | Purpose |
| --- | --- | --- |
| `task_comment` | write | Append a comment |
| `task_comment_update` / `task_comment_delete` | write | Edit or delete a comment by id |
| `task_comment_reply` | write | Append a threaded reply |
| `task_comment_react` / `task_comment_assign` / `task_comment_resolve` | write | Toggle an emoji reaction, assign/unassign, resolve/reopen |
| `task_comment_schedule` | write | Add a scheduled comment visible at an RFC 3339 time |
| `task_checklist_add` / `task_checklist_rename` / `task_checklist_delete` / `task_checklist_reorder` | write | Manage task checklists |
| `task_checklist_item_add` / `task_checklist_item_done` | write | Add items or mark them done/open |
| `task_checklist_item_rename` / `task_checklist_item_delete` / `task_checklist_item_reorder` | write | Rename, delete, or reorder items |
| `task_checklist_item_assign` / `task_checklist_item_due` | write | Set or clear an item's assignee or due date |
| `task_checklist_item_to_subtask` / `task_subtask_to_checklist_item` | write | Convert between checklist items and subtasks |
| `goals_list` | read | Active Goals with computed target progress and updates |
| `goal_create` / `goal_update` / `goal_delete` | write | Manage Goals |
| `goal_target_add` / `goal_target_update` / `goal_target_delete` | write | Manage measurable targets |
| `goal_update_add` / `goal_update_delete` | write | Manage Goal progress updates |

### Docs

| Tool | Kind | Purpose |
| --- | --- | --- |
| `docs_list` | read | List Docs, optionally including archived pages or filtering by location |
| `doc_get` | read | One Doc by id or title with body, comments, watchers, and metadata |
| `doc_create` / `doc_update` / `doc_delete` | write | Create, edit, or delete pages, Notepad notes, and Sheets |
| `doc_archive` / `doc_duplicate` | write | Archive/restore or copy a Doc |
| `doc_comment_add` / `doc_comment_update` / `doc_comment_delete` | write | Manage Doc comments, including anchored comments |
| `doc_versions_list` / `doc_version_restore` / `doc_history_clear` | read/write | Read, restore, or clear saved page history |
| `doc_watcher_toggle` | write | Toggle a follower on a Doc |
| `doc_export` | write | Write a Doc as Markdown or HTML into a folder |
| `doc_templates_list` / `doc_template_save` / `doc_template_delete` / `doc_template_create` | read/write | Manage Doc page templates |

### Trash, import/export, backups, sprints, search

| Tool | Kind | Purpose |
| --- | --- | --- |
| `trash_list` | read | Trashed tasks and Docs plus the retention setting |
| `task_restore` / `task_purge` / `trash_empty` / `trash_restore_all` | write | Restore or permanently delete trashed items |
| `trash_set_retention` | write | Set trash retention in days (`null` keeps forever) |
| `import_tasks` | write | Import CSV, JSON (auto-detects ClickUp's `spaces` export shape), or named Todoist/Trello/Asana exports; creates missing Spaces/folders/Lists and skips duplicate titles |
| `export_tasks` | write | Export the workspace or one List, folder, or Space to CSV or JSON |
| `export_workspace_zip` / `import_workspace_zip` | write | Export or import the whole `tasks/` tree as a ZIP |
| `export_calendar_ics` / `import_calendar_ics` | write | Export tasks to `.ics` or import events as tasks |
| `backup_create` / `backups_list` / `backup_restore` | read/write | Create, list, or restore workspace backups |
| `sprints_list` / `sprint_create` / `sprint_update` / `sprint_delete` | read/write | Manage Sprints |
| `search` | read | Workspace search across tasks, Docs, Lists, Spaces, Goals, people, views, whiteboards, and files, with task filters and `kinds` |

`task_get` and the write tools return comments with ids, checklists with item
ids, custom field values, attachments, dependencies, reminders, and time
entries, so an agent can discover the ids that later calls need.

Task `key` arguments accept the full task key (`list/id` or
`Space/Folder/List/id`), the task `id`, or the task's `custom_id` (for example
`KUTUL-5052`), matched case-insensitively. An ambiguous match lists the
candidate keys.

Tool results are JSON text in a `text` content block plus `structuredContent`.
Failures set `isError: true` and keep the message in the text block, so agents
can correct arguments without treating the connection as broken. On Windows, a
write from a Low-integrity agent process can fail with `Access is denied`; the
error explains how to fix it by granting Low integrity Modify on the workspace
tasks folder (`icacls "<tasks-folder>" /setintegritylevel "(OI)(CI)Low"`) or
running the write through a medium-integrity helper.

## Resources

| URI | Content |
| --- | --- |
| `maham://workspace` | Workspace summary JSON |
| `maham://docs` | Non-archived Docs JSON |
| `maham://task/<key>` | Task detail JSON |
| `maham://doc/<id>` | Doc detail JSON |

Task keys may contain slashes, for example
`maham://task/Work/Website/Design/2026-12-02-audit-the-design-tokens`.
`resources/templates/list` advertises `maham://task/{key}` and
`maham://doc/{id}`.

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
