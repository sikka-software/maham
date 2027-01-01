//! Tool schemas for the extended MCP surface defined in `extra.rs`.

use serde_json::{json, Value};

pub(crate) fn definitions() -> Vec<Value> {
    vec![
        // ------------------------------------------------------------------
        // Workspace structure
        // ------------------------------------------------------------------
        tdef(
            "space_create",
            "Create a Space.",
            json!({ "name": { "type": "string" } }),
            &["name"],
            false,
        ),
        tdef(
            "space_update",
            "Rename a Space and/or update its description, colour, icon, id prefix, default view, default task type, or private flag. Use null to clear nullable fields.",
            json!({
                "space": { "type": "string" },
                "name": { "type": "string", "description": "New Space name." },
                "description": { "type": ["string", "null"] },
                "color": { "type": ["string", "null"], "description": "Hex colour, e.g. #7B68EE." },
                "icon": { "type": ["string", "null"] },
                "id_prefix": { "type": ["string", "null"] },
                "default_view": { "type": ["string", "null"] },
                "default_task_type": { "type": ["string", "null"] },
                "private": { "type": "boolean" }
            }),
            &["space"],
            false,
        ),
        tdef(
            "space_delete",
            "Delete an empty Space.",
            json!({ "space": { "type": "string" } }),
            &["space"],
            false,
        ),
        tdef(
            "space_archive",
            "Archive a Space without deleting files.",
            json!({ "space": { "type": "string" } }),
            &["space"],
            false,
        ),
        tdef(
            "space_restore",
            "Restore an archived Space.",
            json!({ "space": { "type": "string" } }),
            &["space"],
            false,
        ),
        tdef(
            "space_duplicate",
            "Copy a Space with its folders, lists, metadata, and tasks.",
            json!({ "space": { "type": "string" } }),
            &["space"],
            false,
        ),
        tdef(
            "folder_create",
            "Create a folder inside a Space.",
            json!({
                "space": { "type": "string" },
                "name": { "type": "string" }
            }),
            &["space", "name"],
            false,
        ),
        tdef(
            "subfolder_create",
            "Create a subfolder inside a top-level folder.",
            json!({
                "folder": { "type": "string", "description": "Parent folder identity or name." },
                "name": { "type": "string" }
            }),
            &["folder", "name"],
            false,
        ),
        tdef(
            "folder_rename",
            "Rename a folder or subfolder.",
            json!({
                "folder": { "type": "string" },
                "name": { "type": "string" }
            }),
            &["folder", "name"],
            false,
        ),
        tdef(
            "folder_move",
            "Move a top-level folder and its lists into another Space.",
            json!({
                "folder": { "type": "string" },
                "space": { "type": "string" }
            }),
            &["folder", "space"],
            false,
        ),
        tdef(
            "subfolder_move",
            "Move a subfolder into another top-level folder in the same Space.",
            json!({
                "folder": { "type": "string", "description": "Subfolder identity." },
                "parent_folder": { "type": "string", "description": "Destination top-level folder." }
            }),
            &["folder", "parent_folder"],
            false,
        ),
        tdef(
            "folder_meta",
            "Update a folder's description, colour, icon, default view, default task type, or private flag.",
            json!({
                "folder": { "type": "string" },
                "description": { "type": ["string", "null"] },
                "color": { "type": ["string", "null"] },
                "icon": { "type": ["string", "null"] },
                "default_view": { "type": ["string", "null"] },
                "default_task_type": { "type": ["string", "null"] },
                "private": { "type": "boolean" }
            }),
            &["folder"],
            false,
        ),
        tdef(
            "folder_archive",
            "Archive a folder without deleting files.",
            json!({ "folder": { "type": "string" } }),
            &["folder"],
            false,
        ),
        tdef(
            "folder_restore",
            "Restore an archived folder.",
            json!({ "folder": { "type": "string" } }),
            &["folder"],
            false,
        ),
        tdef(
            "folder_delete",
            "Delete an empty folder.",
            json!({ "folder": { "type": "string" } }),
            &["folder"],
            false,
        ),
        tdef(
            "folder_duplicate",
            "Copy a folder with its lists and tasks.",
            json!({ "folder": { "type": "string" } }),
            &["folder"],
            false,
        ),
        tdef(
            "list_create",
            "Create a List inside a Space, optionally inside a folder.",
            json!({
                "space": { "type": "string" },
                "folder": { "type": "string", "description": "Optional folder name or Space/Folder identity." },
                "name": { "type": "string" }
            }),
            &["space", "name"],
            false,
        ),
        tdef(
            "list_rename",
            "Rename a List. Task keys follow the new identity.",
            json!({
                "list": { "type": "string", "description": "List identity or unique name." },
                "name": { "type": "string" }
            }),
            &["list", "name"],
            false,
        ),
        tdef(
            "list_move",
            "Move a List to another Space or folder. Task keys follow the new location.",
            json!({
                "list": { "type": "string" },
                "space": { "type": "string" },
                "folder": { "type": ["string", "null"], "description": "Destination folder name or identity; omit/null for the Space root." }
            }),
            &["list", "space"],
            false,
        ),
        tdef(
            "list_meta",
            "Update List Info metadata: description, colour, icon, dates, assignee, default view/task type, id prefix, private flag, and field lists.",
            json!({
                "list": { "type": "string" },
                "description": { "type": ["string", "null"] },
                "color": { "type": ["string", "null"] },
                "icon": { "type": ["string", "null"] },
                "start_date": { "type": ["string", "null"], "description": "YYYY-MM-DD" },
                "due_date": { "type": ["string", "null"], "description": "YYYY-MM-DD" },
                "assignee": { "type": ["string", "null"], "description": "Person id or name." },
                "default_view": { "type": ["string", "null"] },
                "default_task_type": { "type": ["string", "null"] },
                "id_prefix": { "type": ["string", "null"] },
                "required_fields": { "type": ["array", "null"], "items": { "type": "string" } },
                "field_order": { "type": ["array", "null"], "items": { "type": "string" } },
                "hidden_fields": { "type": ["array", "null"], "items": { "type": "string" } },
                "private": { "type": "boolean" }
            }),
            &["list"],
            false,
        ),
        tdef(
            "list_archive",
            "Archive a List without deleting files.",
            json!({ "list": { "type": "string" } }),
            &["list"],
            false,
        ),
        tdef(
            "list_restore",
            "Restore an archived List.",
            json!({ "list": { "type": "string" } }),
            &["list"],
            false,
        ),
        tdef(
            "list_delete",
            "Delete an empty List (its tasks are moved to the inbox first).",
            json!({ "list": { "type": "string" } }),
            &["list"],
            false,
        ),
        tdef(
            "list_duplicate",
            "Copy a List with its tasks and List Info.",
            json!({ "list": { "type": "string" } }),
            &["list"],
            false,
        ),
        tdef(
            "list_favorite",
            "Toggle a List's favorite (sidebar star) state.",
            json!({ "list": { "type": "string" } }),
            &["list"],
            false,
        ),
        // ------------------------------------------------------------------
        // Catalogues
        // ------------------------------------------------------------------
        tdef(
            "statuses_list",
            "List the effective status catalogue for the workspace, a Space, a folder, or a List.",
            json!({
                "space": { "type": "string" },
                "folder": { "type": "string" },
                "list": { "type": "string" }
            }),
            &[],
            true,
        ),
        tdef(
            "status_add",
            "Add a status to the workspace or a Space, folder, or List catalogue. Scoped catalogues start from the inherited list.",
            json!({
                "name": { "type": "string" },
                "kind": { "type": "string", "enum": ["todo", "in_progress", "done"], "default": "todo" },
                "color": { "type": "string", "description": "Hex colour; defaults to the kind colour." },
                "space": { "type": "string" },
                "folder": { "type": "string" },
                "list": { "type": "string" }
            }),
            &["name"],
            false,
        ),
        tdef(
            "status_update",
            "Rename, recolour, or change the kind of a status in a catalogue. The status id never changes.",
            json!({
                "id": { "type": "string", "description": "Status id or current name." },
                "name": { "type": "string" },
                "color": { "type": "string" },
                "kind": { "type": "string", "enum": ["todo", "in_progress", "done"] },
                "space": { "type": "string" },
                "folder": { "type": "string" },
                "list": { "type": "string" }
            }),
            &["id"],
            false,
        ),
        tdef(
            "status_delete",
            "Delete a status from a catalogue; its tasks move to the default status.",
            json!({
                "id": { "type": "string", "description": "Status id or name." },
                "space": { "type": "string" },
                "folder": { "type": "string" },
                "list": { "type": "string" }
            }),
            &["id"],
            false,
        ),
        tdef(
            "status_reorder",
            "Move a status earlier or later in its catalogue (offset is usually -1 or 1).",
            json!({
                "id": { "type": "string", "description": "Status id or name." },
                "offset": { "type": "integer", "default": 1 },
                "space": { "type": "string" },
                "folder": { "type": "string" },
                "list": { "type": "string" }
            }),
            &["id"],
            false,
        ),
        tdef(
            "status_set_default",
            "Mark a status as the default for new tasks in a catalogue.",
            json!({
                "id": { "type": "string", "description": "Status id or name." },
                "space": { "type": "string" },
                "folder": { "type": "string" },
                "list": { "type": "string" }
            }),
            &["id"],
            false,
        ),
        tdef(
            "status_reset",
            "Drop a Space, folder, or List status catalogue so it inherits its parent again.",
            json!({
                "space": { "type": "string" },
                "folder": { "type": "string" },
                "list": { "type": "string" }
            }),
            &[],
            false,
        ),
        tdef(
            "task_types_list",
            "List task types with their ids, colours, icons, and scopes.",
            json!({}),
            &[],
            true,
        ),
        tdef(
            "task_type_add",
            "Add a task type, optionally scoped to a Space, folder, or List.",
            json!({
                "name": { "type": "string" },
                "color": { "type": "string", "description": "Six-digit hex, e.g. #7B68EE." },
                "icon": { "type": "string", "description": "Icon id such as list, bug, sparkles, flag, star, trophy, calendar, doc, chart." },
                "space": { "type": "string" },
                "folder": { "type": "string" },
                "list": { "type": "string" }
            }),
            &["name"],
            false,
        ),
        tdef(
            "task_type_update",
            "Rename or restyle a task type by id or name.",
            json!({
                "id": { "type": "string", "description": "Task type id or name." },
                "name": { "type": "string" },
                "color": { "type": "string" },
                "icon": { "type": "string" }
            }),
            &["id"],
            false,
        ),
        tdef(
            "task_type_delete",
            "Delete a task type; its tasks fall back to the built-in task type.",
            json!({ "id": { "type": "string", "description": "Task type id or name." } }),
            &["id"],
            false,
        ),
        tdef(
            "tags_list",
            "List tags used in the workspace with task counts.",
            json!({}),
            &[],
            true,
        ),
        tdef(
            "tag_rename",
            "Rename a tag everywhere it is used.",
            json!({
                "from": { "type": "string" },
                "to": { "type": "string" }
            }),
            &["from", "to"],
            false,
        ),
        tdef(
            "tag_delete",
            "Remove a tag from every task.",
            json!({ "tag": { "type": "string" } }),
            &["tag"],
            false,
        ),
        tdef(
            "tag_merge",
            "Merge one tag into another tag, keeping the target spelling.",
            json!({
                "from": { "type": "string" },
                "into": { "type": "string" }
            }),
            &["from", "into"],
            false,
        ),
        tdef(
            "people_list",
            "List workspace people and agents with ids, contact details, and status.",
            json!({}),
            &[],
            true,
        ),
        tdef(
            "person_add",
            "Add a person to the workspace registry.",
            json!({
                "name": { "type": "string" },
                "email": { "type": "string" },
                "title": { "type": "string" },
                "color": { "type": "string" }
            }),
            &["name"],
            false,
        ),
        tdef(
            "person_update",
            "Update a person's name, email, title, colour, active flag, or kind (person/agent). Renaming updates task assignments.",
            json!({
                "id": { "type": "string", "description": "Person id or name." },
                "name": { "type": "string" },
                "email": { "type": ["string", "null"] },
                "title": { "type": ["string", "null"] },
                "color": { "type": "string" },
                "active": { "type": "boolean" },
                "kind": { "type": "string", "enum": ["person", "agent"] }
            }),
            &["id"],
            false,
        ),
        tdef(
            "person_delete",
            "Delete a person and clear their assignments from tasks.",
            json!({ "id": { "type": "string", "description": "Person id or name." } }),
            &["id"],
            false,
        ),
        // ------------------------------------------------------------------
        // Tasks
        // ------------------------------------------------------------------
        tdef(
            "task_set_parent",
            "Move a task under a parent (subtask), or pass null to make it top-level.",
            json!({
                "key": { "type": "string" },
                "parent": { "type": ["string", "null"], "description": "Parent task key or id; null makes it top-level." }
            }),
            &["key", "parent"],
            false,
        ),
        tdef(
            "task_archive",
            "Hide or restore a task without deleting its file.",
            json!({
                "key": { "type": "string" },
                "archived": { "type": "boolean", "default": true }
            }),
            &["key"],
            false,
        ),
        tdef(
            "task_duplicate",
            "Duplicate a task with options for subtasks, comments, attachments, checklists, fields, time, and destination list.",
            json!({
                "key": { "type": "string" },
                "include_subtasks": { "type": "boolean", "default": false },
                "include_comments": { "type": "boolean", "default": false },
                "include_attachments": { "type": "boolean", "default": true },
                "include_checklists": { "type": "boolean", "default": true },
                "include_fields": { "type": "boolean", "default": true },
                "include_time": { "type": "boolean", "default": false },
                "destination_list": { "type": ["string", "null"], "description": "List identity or name; omit/null keeps the source list." }
            }),
            &["key"],
            false,
        ),
        tdef(
            "task_merge",
            "Merge the source task into the target task and move the source to the trash.",
            json!({
                "source": { "type": "string" },
                "target": { "type": "string" },
                "comments": { "type": "boolean", "default": true },
                "attachments": { "type": "boolean", "default": true },
                "checklists": { "type": "boolean", "default": true },
                "time": { "type": "boolean", "default": true },
                "body": { "type": "boolean", "default": true },
                "source_fields_win": { "type": "boolean", "default": false }
            }),
            &["source", "target"],
            false,
        ),
        tdef(
            "task_copy_to_list",
            "Copy a task (with its subtasks, comments, attachments, checklists, and time) to another List or the inbox.",
            json!({
                "key": { "type": "string" },
                "list": { "type": ["string", "null"], "description": "List identity or name; use inbox or null for the inbox." }
            }),
            &["key", "list"],
            false,
        ),
        tdef(
            "task_convert_to_list",
            "Convert a task into a List named after it; subtasks become tasks and the original is trashed.",
            json!({ "key": { "type": "string" } }),
            &["key"],
            false,
        ),
        tdef(
            "list_convert_to_task",
            "Convert a List into a task whose checklist holds its tasks.",
            json!({ "list": { "type": "string" } }),
            &["list"],
            false,
        ),
        tdef(
            "task_set_linked_docs",
            "Replace the Doc pages linked to a task.",
            json!({
                "key": { "type": "string" },
                "docs": { "type": "array", "items": { "type": "string" }, "description": "Doc ids or titles." }
            }),
            &["key", "docs"],
            false,
        ),
        tdef(
            "task_set_sprint",
            "Move a task into a Sprint, or pass null to remove it from its Sprint.",
            json!({
                "key": { "type": "string" },
                "sprint": { "type": ["string", "null"], "description": "Sprint id or name; null clears." }
            }),
            &["key", "sprint"],
            false,
        ),
        tdef(
            "tasks_create",
            "Create many tasks in one call. Each entry accepts the same fields as task_create (title, list, parent, status, priority, rank, dates, tags, assignees, description, fields, ...).",
            json!({
                "tasks": {
                    "type": "array",
                    "items": { "type": "object" },
                    "description": "Task objects, same shape as task_create arguments."
                },
                "continue_on_error": { "type": "boolean", "default": true }
            }),
            &["tasks"],
            false,
        ),
        tdef(
            "tasks_update",
            "Apply one update (same fields as task_update) to many tasks transactionally. Pass null to clear dates, estimates, and so on.",
            json!({
                "keys": { "type": "array", "items": { "type": "string" }, "description": "Task keys or ids." },
                "title": { "type": "string" },
                "task_type": { "type": "string" },
                "status": { "type": "string" },
                "priority": { "type": "string", "enum": ["none", "low", "normal", "high", "urgent"] },
                "rank": { "type": ["number", "null"], "description": "Numeric importance/order; higher is more important; null clears." },
                "due_date": { "type": ["string", "null"] },
                "due_time": { "type": ["string", "null"] },
                "start_date": { "type": ["string", "null"] },
                "start_time": { "type": ["string", "null"] },
                "description": { "type": ["string", "null"] },
                "tags": { "type": ["array", "null"], "items": { "type": "string" } },
                "assignees": { "type": ["array", "null"], "items": { "type": "string" } },
                "watchers": { "type": ["array", "null"], "items": { "type": "string" } },
                "time_estimate": { "type": ["integer", "null"] },
                "sprint_points": { "type": ["integer", "null"] },
                "milestone": { "type": "boolean" },
                "private": { "type": "boolean" },
                "favorite": { "type": "boolean" },
                "fields": { "type": "object" }
            }),
            &["keys"],
            false,
        ),
        tdef(
            "tasks_move",
            "Move many tasks to a List or the inbox. Reports per-task results because keys change when lists change.",
            json!({
                "keys": { "type": "array", "items": { "type": "string" } },
                "list": { "type": "string", "description": "List identity or name; use inbox for the inbox." }
            }),
            &["keys", "list"],
            false,
        ),
        tdef(
            "tasks_delete",
            "Move many tasks to the trash. Requires confirm: true.",
            json!({
                "keys": { "type": "array", "items": { "type": "string" } },
                "confirm": { "type": "boolean" }
            }),
            &["keys", "confirm"],
            false,
        ),
        tdef(
            "task_checklist_rename",
            "Rename a task checklist by id or name.",
            json!({
                "key": { "type": "string" },
                "checklist": { "type": "string" },
                "name": { "type": "string" }
            }),
            &["key", "checklist", "name"],
            false,
        ),
        tdef(
            "task_checklist_delete",
            "Delete a task checklist and its items.",
            json!({
                "key": { "type": "string" },
                "checklist": { "type": "string" }
            }),
            &["key", "checklist"],
            false,
        ),
        tdef(
            "task_checklist_reorder",
            "Move a checklist earlier or later (offset is usually -1 or 1).",
            json!({
                "key": { "type": "string" },
                "checklist": { "type": "string" },
                "offset": { "type": "integer", "default": 1 }
            }),
            &["key", "checklist"],
            false,
        ),
        tdef(
            "task_checklist_item_rename",
            "Rename a checklist item by checklist id/name and item id/text.",
            json!({
                "key": { "type": "string" },
                "checklist": { "type": "string" },
                "item": { "type": "string" },
                "text": { "type": "string" }
            }),
            &["key", "checklist", "item", "text"],
            false,
        ),
        tdef(
            "task_checklist_item_delete",
            "Delete a checklist item.",
            json!({
                "key": { "type": "string" },
                "checklist": { "type": "string" },
                "item": { "type": "string" }
            }),
            &["key", "checklist", "item"],
            false,
        ),
        tdef(
            "task_checklist_item_reorder",
            "Move a checklist item earlier or later inside its checklist.",
            json!({
                "key": { "type": "string" },
                "checklist": { "type": "string" },
                "item": { "type": "string" },
                "offset": { "type": "integer", "default": 1 }
            }),
            &["key", "checklist", "item"],
            false,
        ),
        tdef(
            "task_checklist_item_assign",
            "Assign or clear a checklist item's assignee.",
            json!({
                "key": { "type": "string" },
                "checklist": { "type": "string" },
                "item": { "type": "string" },
                "assignee": { "type": ["string", "null"] }
            }),
            &["key", "checklist", "item", "assignee"],
            false,
        ),
        tdef(
            "task_checklist_item_due",
            "Set or clear a checklist item's due date (YYYY-MM-DD or null).",
            json!({
                "key": { "type": "string" },
                "checklist": { "type": "string" },
                "item": { "type": "string" },
                "due": { "type": ["string", "null"] }
            }),
            &["key", "checklist", "item", "due"],
            false,
        ),
        tdef(
            "task_checklist_item_to_subtask",
            "Convert a checklist item into a subtask in the same List.",
            json!({
                "key": { "type": "string" },
                "checklist": { "type": "string" },
                "item": { "type": "string" }
            }),
            &["key", "checklist", "item"],
            false,
        ),
        tdef(
            "task_subtask_to_checklist_item",
            "Convert a subtask into a checklist item on its parent task and trash the subtask.",
            json!({
                "key": { "type": "string", "description": "Subtask key or id." },
                "parent": { "type": "string", "description": "Parent task key or id; optional, defaults to the subtask's parent." },
                "checklist": { "type": "string", "description": "Target checklist id or name; optional when the parent has zero or one checklist." }
            }),
            &["key"],
            false,
        ),
        tdef(
            "task_comment_update",
            "Edit a task comment's body. Use the comment id from task_get.",
            json!({
                "key": { "type": "string" },
                "comment": { "type": "string" },
                "body": { "type": "string" }
            }),
            &["key", "comment", "body"],
            false,
        ),
        tdef(
            "task_comment_delete",
            "Delete a task comment by id.",
            json!({
                "key": { "type": "string" },
                "comment": { "type": "string" }
            }),
            &["key", "comment"],
            false,
        ),
        tdef(
            "task_comment_reply",
            "Append a threaded reply to a top-level task comment.",
            json!({
                "key": { "type": "string" },
                "parent": { "type": "string", "description": "Parent comment id." },
                "body": { "type": "string" }
            }),
            &["key", "parent", "body"],
            false,
        ),
        tdef(
            "task_comment_react",
            "Toggle one emoji reaction on a task comment by the local user.",
            json!({
                "key": { "type": "string" },
                "comment": { "type": "string" },
                "emoji": { "type": "string" }
            }),
            &["key", "comment", "emoji"],
            false,
        ),
        tdef(
            "task_comment_assign",
            "Assign or clear a task comment's assignee.",
            json!({
                "key": { "type": "string" },
                "comment": { "type": "string" },
                "assignee": { "type": ["string", "null"] }
            }),
            &["key", "comment", "assignee"],
            false,
        ),
        tdef(
            "task_comment_resolve",
            "Mark a task comment resolved or open.",
            json!({
                "key": { "type": "string" },
                "comment": { "type": "string" },
                "resolved": { "type": "boolean", "default": true }
            }),
            &["key", "comment"],
            false,
        ),
        tdef(
            "task_comment_schedule",
            "Add a scheduled task comment that becomes visible at an RFC 3339 time.",
            json!({
                "key": { "type": "string" },
                "body": { "type": "string" },
                "at": { "type": "string", "description": "RFC 3339 timestamp." }
            }),
            &["key", "body", "at"],
            false,
        ),
        tdef(
            "task_time_update",
            "Edit a completed time entry. Omitted fields keep their current values.",
            json!({
                "key": { "type": "string" },
                "entry": { "type": "string", "description": "Time entry id from task_get." },
                "start": { "type": "string", "description": "RFC 3339 timestamp." },
                "duration": { "type": "integer", "description": "Seconds." },
                "description": { "type": "string" },
                "billable": { "type": "boolean" },
                "tags": { "type": "array", "items": { "type": "string" } }
            }),
            &["key", "entry"],
            false,
        ),
        tdef(
            "task_time_delete",
            "Delete a time entry from a task (stops it first when running).",
            json!({
                "key": { "type": "string" },
                "entry": { "type": "string", "description": "Time entry id from task_get." }
            }),
            &["key", "entry"],
            false,
        ),
        tdef(
            "task_attach_file",
            "Attach a local file to a task by path. The file is copied into the workspace assets.",
            json!({
                "key": { "type": "string" },
                "path": { "type": "string", "description": "Absolute or relative path to a local file." }
            }),
            &["key", "path"],
            false,
        ),
        tdef(
            "task_attach_bytes",
            "Attach base64-encoded bytes (for example a downloaded image) to a task.",
            json!({
                "key": { "type": "string" },
                "name": { "type": "string", "description": "File name including extension." },
                "content_base64": { "type": "string", "description": "Standard base64 content." }
            }),
            &["key", "name", "content_base64"],
            false,
        ),
        tdef(
            "task_attachment_remove",
            "Remove an attachment from a task by id or file name.",
            json!({
                "key": { "type": "string" },
                "attachment": { "type": "string" }
            }),
            &["key", "attachment"],
            false,
        ),
        tdef(
            "task_attachment_export",
            "Copy every attachment of a task to <workspace>/exports/<task>/.",
            json!({ "key": { "type": "string" } }),
            &["key"],
            false,
        ),
        tdef(
            "task_set_cover",
            "Set or clear a task cover image using an attachment path.",
            json!({
                "key": { "type": "string" },
                "cover": { "type": ["string", "null"] }
            }),
            &["key", "cover"],
            false,
        ),
        tdef(
            "field_update",
            "Update a custom field definition by id or name (name, kind, options, description, required, formula, rollup settings, scope).",
            json!({
                "id": { "type": "string", "description": "Field id or name." },
                "name": { "type": "string" },
                "kind": { "type": "string" },
                "options": { "type": ["array", "null"], "items": { "type": "string" } },
                "description": { "type": ["string", "null"] },
                "required": { "type": "boolean" },
                "formula": { "type": ["string", "null"] },
                "rollup_field": { "type": ["string", "null"] },
                "rollup_op": { "type": ["string", "null"] },
                "rollup_over": { "type": ["string", "null"] },
                "rollup_link_field": { "type": ["string", "null"] },
                "space": { "type": ["string", "null"] },
                "folder": { "type": ["string", "null"] },
                "list": { "type": ["string", "null"] }
            }),
            &["id"],
            false,
        ),
        // ------------------------------------------------------------------
        // Docs
        // ------------------------------------------------------------------
        tdef(
            "doc_create",
            "Create a Doc page, Notepad note, or Sheet, optionally nested under a parent page or placed at a location key (space:, folder:, list:).",
            json!({
                "title": { "type": "string" },
                "parent": { "type": "string", "description": "Parent Doc id." },
                "location": { "type": "string", "description": "Location key such as space:Work, folder:Work/Website, or list:Work/Website/Design." },
                "body": { "type": "string", "description": "Markdown body." },
                "tags": { "type": "array", "items": { "type": "string" } },
                "wiki": { "type": "boolean" },
                "kind": { "type": "string", "enum": ["page", "notepad", "sheet"], "default": "page" },
                "icon": { "type": "string" }
            }),
            &["title"],
            false,
        ),
        tdef(
            "doc_update",
            "Update a Doc's title, body, parent, location, icon, cover, favorite, wiki flag, kind, tags, or watchers. Use null to clear nullable fields.",
            json!({
                "id": { "type": "string", "description": "Doc id or title." },
                "title": { "type": "string" },
                "body": { "type": "string" },
                "parent": { "type": ["string", "null"] },
                "location": { "type": ["string", "null"] },
                "icon": { "type": ["string", "null"] },
                "cover": { "type": ["string", "null"] },
                "favorite": { "type": "boolean" },
                "wiki": { "type": "boolean" },
                "kind": { "type": "string", "enum": ["page", "notepad", "sheet"] },
                "tags": { "type": ["array", "null"], "items": { "type": "string" } },
                "watchers": { "type": ["array", "null"], "items": { "type": "string" } }
            }),
            &["id"],
            false,
        ),
        tdef(
            "doc_delete",
            "Delete a Doc page (moves it to the trash).",
            json!({ "id": { "type": "string", "description": "Doc id or title." } }),
            &["id"],
            false,
        ),
        tdef(
            "doc_archive",
            "Archive or restore a Doc page without deleting its file.",
            json!({
                "id": { "type": "string", "description": "Doc id or title." },
                "archived": { "type": "boolean", "default": true }
            }),
            &["id"],
            false,
        ),
        tdef(
            "doc_duplicate",
            "Copy a Doc page, optionally under another parent.",
            json!({
                "id": { "type": "string", "description": "Doc id or title." },
                "parent": { "type": "string" }
            }),
            &["id"],
            false,
        ),
        tdef(
            "doc_comment_add",
            "Append a comment to a Doc page, optionally anchored to a character range.",
            json!({
                "doc": { "type": "string", "description": "Doc id or title." },
                "body": { "type": "string" },
                "anchor_start": { "type": "integer", "minimum": 0 },
                "anchor_end": { "type": "integer", "minimum": 1 }
            }),
            &["doc", "body"],
            false,
        ),
        tdef(
            "doc_comment_update",
            "Edit a Doc comment's body.",
            json!({
                "doc": { "type": "string", "description": "Doc id or title." },
                "comment": { "type": "string" },
                "body": { "type": "string" }
            }),
            &["doc", "comment", "body"],
            false,
        ),
        tdef(
            "doc_comment_delete",
            "Delete a Doc comment.",
            json!({
                "doc": { "type": "string", "description": "Doc id or title." },
                "comment": { "type": "string" }
            }),
            &["doc", "comment"],
            false,
        ),
        tdef(
            "doc_versions_list",
            "List the saved history versions of a Doc page.",
            json!({ "doc": { "type": "string", "description": "Doc id or title." } }),
            &["doc"],
            true,
        ),
        tdef(
            "doc_version_restore",
            "Restore a Doc page to a saved version (the current content becomes a version first).",
            json!({
                "doc": { "type": "string", "description": "Doc id or title." },
                "version": { "type": "string", "description": "Version id from doc_versions_list." }
            }),
            &["doc", "version"],
            false,
        ),
        tdef(
            "doc_history_clear",
            "Delete every saved version of a Doc page.",
            json!({ "doc": { "type": "string", "description": "Doc id or title." } }),
            &["doc"],
            false,
        ),
        tdef(
            "doc_watcher_toggle",
            "Toggle a person (or the current user when omitted) in a Doc's watchers.",
            json!({
                "doc": { "type": "string", "description": "Doc id or title." },
                "person": { "type": "string" }
            }),
            &["doc"],
            false,
        ),
        tdef(
            "doc_export",
            "Write a Doc as a Markdown or HTML file into a chosen folder.",
            json!({
                "doc": { "type": "string", "description": "Doc id or title." },
                "destination": { "type": "string", "description": "Destination folder path." },
                "format": { "type": "string", "enum": ["markdown", "html"], "default": "markdown" }
            }),
            &["doc", "destination"],
            false,
        ),
        tdef(
            "doc_templates_list",
            "List saved Doc page templates.",
            json!({}),
            &[],
            true,
        ),
        tdef(
            "doc_template_save",
            "Save a Doc page as a reusable template.",
            json!({
                "doc": { "type": "string", "description": "Doc id or title." },
                "name": { "type": "string" }
            }),
            &["doc", "name"],
            false,
        ),
        tdef(
            "doc_template_delete",
            "Delete a saved Doc page template by id or name.",
            json!({ "id": { "type": "string", "description": "Template id or name." } }),
            &["id"],
            false,
        ),
        tdef(
            "doc_template_create",
            "Create a new Doc page from a saved template.",
            json!({
                "template": { "type": "string", "description": "Template id or name." },
                "parent": { "type": "string", "description": "Parent Doc id." }
            }),
            &["template"],
            false,
        ),
        // ------------------------------------------------------------------
        // Goals
        // ------------------------------------------------------------------
        tdef(
            "goal_delete",
            "Delete a Goal by id or name.",
            json!({ "id": { "type": "string", "description": "Goal id or name." } }),
            &["id"],
            false,
        ),
        tdef(
            "goal_target_add",
            "Add a measurable target to a Goal.",
            json!({
                "goal": { "type": "string", "description": "Goal id or name." },
                "name": { "type": "string" },
                "target": { "type": "number" },
                "unit": { "type": "string" },
                "kind": { "type": "string", "enum": ["number", "currency", "boolean", "tasks"], "default": "number" },
                "start": { "type": "number", "default": 0 },
                "current": { "type": "number", "default": 0 },
                "linked_list": { "type": ["string", "null"], "description": "List tracked by a tasks target." },
                "linked_task": { "type": ["string", "null"], "description": "Task whose subtasks are tracked by a tasks target." },
                "include_subtasks": { "type": "boolean", "default": true }
            }),
            &["goal", "name", "target"],
            false,
        ),
        tdef(
            "goal_target_update",
            "Update a Goal target by id or name: rename, change unit/kind/values/total/current, linked list/task, or subtask counting.",
            json!({
                "goal": { "type": "string", "description": "Goal id or name." },
                "target": { "type": "string", "description": "Target id or name." },
                "name": { "type": "string" },
                "unit": { "type": "string" },
                "kind": { "type": "string", "enum": ["number", "currency", "boolean", "tasks"] },
                "start": { "type": "number" },
                "total": { "type": "number", "description": "Target amount." },
                "current": { "type": "number" },
                "linked_list": { "type": ["string", "null"] },
                "linked_task": { "type": ["string", "null"] },
                "include_subtasks": { "type": "boolean" }
            }),
            &["goal", "target"],
            false,
        ),
        tdef(
            "goal_target_delete",
            "Remove a target from a Goal.",
            json!({
                "goal": { "type": "string", "description": "Goal id or name." },
                "target": { "type": "string", "description": "Target id or name." }
            }),
            &["goal", "target"],
            false,
        ),
        tdef(
            "goal_update_add",
            "Post a progress update on a Goal.",
            json!({
                "goal": { "type": "string", "description": "Goal id or name." },
                "text": { "type": "string" }
            }),
            &["goal", "text"],
            false,
        ),
        tdef(
            "goal_update_delete",
            "Delete a progress update from a Goal.",
            json!({
                "goal": { "type": "string", "description": "Goal id or name." },
                "update": { "type": "string", "description": "Update id or text." }
            }),
            &["goal", "update"],
            false,
        ),
        // ------------------------------------------------------------------
        // Trash
        // ------------------------------------------------------------------
        tdef(
            "trash_list",
            "List trashed tasks and Docs with the trash retention setting.",
            json!({}),
            &[],
            true,
        ),
        tdef(
            "task_restore",
            "Restore one item from the trash by its trash id.",
            json!({ "trash_id": { "type": "string" } }),
            &["trash_id"],
            false,
        ),
        tdef(
            "task_purge",
            "Permanently delete one trashed item. Requires confirm: true.",
            json!({
                "trash_id": { "type": "string" },
                "confirm": { "type": "boolean" }
            }),
            &["trash_id", "confirm"],
            false,
        ),
        tdef(
            "trash_empty",
            "Permanently delete everything in the trash. Requires confirm: true.",
            json!({ "confirm": { "type": "boolean" } }),
            &["confirm"],
            false,
        ),
        tdef(
            "trash_restore_all",
            "Restore every item currently in the trash.",
            json!({}),
            &[],
            false,
        ),
        tdef(
            "trash_set_retention",
            "Set how long trashed items are kept, in days (null keeps them indefinitely).",
            json!({ "days": { "type": ["integer", "null"], "minimum": 0 } }),
            &["days"],
            false,
        ),
        // ------------------------------------------------------------------
        // Import / export / backup
        // ------------------------------------------------------------------
        tdef(
            "import_tasks",
            "Import tasks from CSV, JSON, or a named third-party export. JSON auto-detects ClickUp's own export shape (top-level 'spaces') as well as Maham's task arrays. Importing creates missing Spaces, folders, and Lists and skips tasks whose title already exists in the target List.",
            json!({
                "content": { "type": "string", "description": "Raw export content; pass either content or path." },
                "path": { "type": "string", "description": "Local file to read; pass either content or path." },
                "format": { "type": "string", "enum": ["csv", "json"], "description": "Defaults to the path extension, or json for raw content." },
                "kind": { "type": "string", "enum": ["todoist", "trello", "asana"], "description": "Named importer; overrides format." }
            }),
            &[],
            false,
        ),
        tdef(
            "export_tasks",
            "Export live tasks to a CSV or JSON file: the whole workspace, or one List, folder, or Space.",
            json!({
                "destination": { "type": "string", "description": "Destination folder path." },
                "format": { "type": "string", "enum": ["csv", "json"], "default": "csv" },
                "list": { "type": "string" },
                "folder": { "type": "string" },
                "space": { "type": "string" }
            }),
            &["destination"],
            false,
        ),
        tdef(
            "export_workspace_zip",
            "Export the whole workspace tasks/ tree as a ZIP archive.",
            json!({ "destination": { "type": "string" } }),
            &["destination"],
            false,
        ),
        tdef(
            "import_workspace_zip",
            "Import a workspace ZIP archive over the current workspace. Requires confirm: true.",
            json!({
                "path": { "type": "string" },
                "confirm": { "type": "boolean" }
            }),
            &["path", "confirm"],
            false,
        ),
        tdef(
            "export_calendar_ics",
            "Export tasks with a start or due date as an .ics calendar file.",
            json!({ "destination": { "type": "string" } }),
            &["destination"],
            false,
        ),
        tdef(
            "import_calendar_ics",
            "Import calendar events from .ics content as tasks.",
            json!({ "content": { "type": "string" } }),
            &["content"],
            false,
        ),
        tdef(
            "backup_create",
            "Create a timestamped backup of the workspace tasks folder under .maham-backups/.",
            json!({}),
            &[],
            false,
        ),
        tdef(
            "backups_list",
            "List completed workspace backups, newest first.",
            json!({}),
            &[],
            true,
        ),
        tdef(
            "backup_restore",
            "Restore a named backup over the workspace (a safety backup is taken first). Requires confirm: true.",
            json!({
                "name": { "type": "string" },
                "confirm": { "type": "boolean" }
            }),
            &["name", "confirm"],
            false,
        ),
        // ------------------------------------------------------------------
        // Sprints
        // ------------------------------------------------------------------
        tdef(
            "sprints_list",
            "List Sprints.",
            json!({}),
            &[],
            true,
        ),
        tdef(
            "sprint_create",
            "Create a Sprint over a List backlog.",
            json!({
                "name": { "type": "string" },
                "list": { "type": "string", "description": "Backlog list identity or name." },
                "start": { "type": "string", "description": "YYYY-MM-DD" },
                "end": { "type": "string", "description": "YYYY-MM-DD" },
                "goal": { "type": "string" },
                "capacity_points": { "type": ["integer", "null"] },
                "status": { "type": "string", "enum": ["planned", "active", "closed"], "default": "planned" }
            }),
            &["name"],
            false,
        ),
        tdef(
            "sprint_update",
            "Update a Sprint by id or name. Use null to clear list, dates, or capacity.",
            json!({
                "id": { "type": "string", "description": "Sprint id or name." },
                "name": { "type": "string" },
                "list": { "type": ["string", "null"] },
                "start": { "type": ["string", "null"] },
                "end": { "type": ["string", "null"] },
                "goal": { "type": ["string", "null"] },
                "capacity_points": { "type": ["integer", "null"] },
                "status": { "type": "string", "enum": ["planned", "active", "closed"] }
            }),
            &["id"],
            false,
        ),
        tdef(
            "sprint_delete",
            "Delete a Sprint by id or name and remove its tasks from it.",
            json!({ "id": { "type": "string", "description": "Sprint id or name." } }),
            &["id"],
            false,
        ),
    ]
}

fn tdef(
    name: &str,
    description: &str,
    properties: Value,
    required: &[&str],
    read_only: bool,
) -> Value {
    let schema = if required.is_empty() {
        json!({
            "type": "object",
            "properties": properties,
            "additionalProperties": false
        })
    } else {
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false
        })
    };
    let destructive = name.contains("delete")
        || name.contains("purge")
        || name.contains("empty")
        || name.contains("merge")
        || matches!(
            name,
            "backup_restore"
                | "import_workspace_zip"
                | "doc_version_restore"
                | "doc_history_clear"
                | "trash_restore_all"
                | "list_convert_to_task"
                | "task_convert_to_list"
                | "task_copy_to_list"
                | "space_duplicate"
                | "folder_duplicate"
                | "list_duplicate"
                | "task_duplicate"
        );
    json!({
        "name": name,
        "description": description,
        "inputSchema": schema,
        "annotations": {
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": read_only
        }
    })
}
