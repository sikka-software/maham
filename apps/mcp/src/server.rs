//! Minimal Model Context Protocol server over stdio.
//!
//! The server is deliberately a thin adapter over `maham-engine`: every write
//! goes through `Engine::execute`, no file is edited directly, and stdout is
//! reserved for JSON-RPC messages. Diagnostics go to stderr.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use maham_engine::{
    Command, Doc, Engine, FieldKind, FieldSpec, FieldValue, GoalPatch, Outcome, Priority,
    SearchFilters, Task, TaskKey, TaskPatch,
};
use serde_json::{json, Value};

pub struct Server {
    pub(crate) engine: Engine,
    pub(crate) workspace_error: Option<String>,
    pub(crate) workspace_root: Option<PathBuf>,
}

impl Server {
    pub fn new(root: Option<PathBuf>) -> Self {
        let mut engine = Engine::new();
        let (workspace_root, workspace_error) = match root {
            Some(root) => {
                let error = engine
                    .open_shared_workspace(root.clone())
                    .err()
                    .map(|error| error.to_string());
                (Some(root), error)
            }
            None => (
                None,
                Some(
                    "No workspace found. Pass --workspace <path> or set MAHAM_WORKSPACE."
                        .to_owned(),
                ),
            ),
        };
        Self {
            engine,
            workspace_error,
            workspace_root,
        }
    }

    /// Reopens the workspace from disk before each MCP operation so the server
    /// always acts on the files as they are now, including edits made by the
    /// desktop app or another MCP/CLI process. Uses the shared store so the
    /// server never holds the exclusive workspace lock between calls.
    pub(crate) fn refresh_workspace(&mut self) {
        let Some(root) = self.workspace_root.clone() else {
            return;
        };
        match self.engine.open_shared_workspace(root) {
            Ok(_) => self.workspace_error = None,
            Err(error) => self.workspace_error = Some(error.to_string()),
        }
    }

    pub fn run(mut self) -> io::Result<()> {
        let stdin = io::stdin();
        let mut stdout = io::stdout();
        for line in stdin.lock().lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let response = match serde_json::from_str::<Value>(&line) {
                Ok(message) => self.handle(message),
                Err(error) => Some(error_response(
                    Value::Null,
                    -32700,
                    format!("Parse error: {error}"),
                )),
            };
            if let Some(response) = response {
                writeln!(stdout, "{response}")?;
                stdout.flush()?;
            }
        }
        Ok(())
    }

    fn handle(&mut self, message: Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str)?.to_owned();
        // Notifications such as notifications/initialized need no response.
        let id = id?;
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        match method.as_str() {
            "initialize" => Some(ok_response(id, self.initialize(&params))),
            "ping" => Some(ok_response(id, json!({}))),
            "tools/list" => Some(ok_response(id, json!({ "tools": tool_definitions() }))),
            "tools/call" => Some(self.tools_call(id, &params)),
            "resources/list" => Some(ok_response(id, self.resources_list())),
            "resources/templates/list" => Some(ok_response(id, self.resources_templates_list())),
            "resources/read" => Some(self.resources_read(id, &params)),
            "prompts/list" => Some(ok_response(id, json!({ "prompts": [] }))),
            "logging/setLevel" => Some(ok_response(id, json!({}))),
            _ => Some(error_response(
                id,
                -32601,
                format!("Method not found: {method}"),
            )),
        }
    }

    fn initialize(&self, params: &Value) -> Value {
        let protocol = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .filter(|version| {
                *version == "2024-11-05" || *version == "2025-03-26" || *version == "2025-06-18"
            })
            .unwrap_or("2024-11-05");
        json!({
            "protocolVersion": protocol,
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "subscribe": false, "listChanged": false }
            },
            "serverInfo": {
                "name": "maham",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": "Local-first Maham task manager. All reads and writes stay on this machine and go through the Maham engine. Read tools first (workspace_summary, lists_list, statuses_list, task_types_list, people_list, fields_list), then write with task_create, tasks_create, task_update, tasks_update, and the structure tools. A task 'key' accepts the full key (list/id), the task id, or the task's custom_id (for example KUTUL-5052)."
        })
    }

    fn tools_call(&mut self, id: Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return error_response(id, -32602, "tools/call needs a tool name".to_owned());
        };
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        self.refresh_workspace();
        match self.call_tool(name, &arguments) {
            Ok(value) => {
                let text =
                    serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
                let mut result = json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                });
                if value.is_object() {
                    result["structuredContent"] = value;
                }
                ok_response(id, result)
            }
            Err(error) => ok_response(
                id,
                json!({
                    "content": [{ "type": "text", "text": error }],
                    "isError": true
                }),
            ),
        }
    }

    fn call_tool(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "workspace_summary" => self.workspace_summary(),
            "spaces_list" => self.spaces_list(),
            "folders_list" => self.folders_list(),
            "lists_list" => self.lists_list(),
            "tasks_list" => self.tasks_list(args),
            "task_get" => self.task_get(args),
            "task_create" => self.task_create(args),
            "task_update" => self.task_update(args),
            "task_set_status" => self.task_set_status(args),
            "task_toggle_status" => self.task_toggle_status(args),
            "task_move" => self.task_move(args),
            "task_comment" => self.task_comment(args),
            "task_delete" => self.task_delete(args),
            "task_set_field" => self.task_set_field(args),
            "task_set_dependencies" => self.task_set_dependencies(args),
            "task_set_related" => self.task_set_related(args),
            "task_time_start" => self.task_time_start(args),
            "task_time_stop" => self.task_time_stop(args),
            "task_time_add" => self.task_time_add(args),
            "task_checklist_add" => self.task_checklist_add(args),
            "task_checklist_item_add" => self.task_checklist_item_add(args),
            "task_checklist_item_done" => self.task_checklist_item_done(args),
            "goals_list" => self.goals_list(),
            "goal_create" => self.goal_create(args),
            "goal_update" => self.goal_update(args),
            "views_list" => self.views_list(),
            "fields_list" => self.fields_list(),
            "field_add" => self.field_add(args),
            "field_delete" => self.field_delete(args),
            "search" => self.search(args),
            "docs_list" => self.docs_list(args),
            "doc_get" => self.doc_get(args),
            other => self.call_extra_tool(other, args),
        }
    }

    pub(crate) fn engine(&self) -> Result<&Engine, String> {
        if let Some(error) = &self.workspace_error {
            return Err(error.clone());
        }
        Ok(&self.engine)
    }

    pub(crate) fn engine_mut(&mut self) -> Result<&mut Engine, String> {
        if let Some(error) = &self.workspace_error {
            return Err(error.clone());
        }
        Ok(&mut self.engine)
    }

    pub(crate) fn execute(&mut self, command: Command) -> Result<Outcome, String> {
        self.engine_mut()?
            .execute(command)
            .map_err(|error| error.to_string())
    }

    fn workspace_summary(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let counts = engine.counts();
        let info = engine.workspace();
        Ok(json!({
            "label": info.map(|info| info.label.clone()).unwrap_or_else(|| "Maham".to_owned()),
            "kind": info.map(|info| info.kind.label()),
            "root": info.and_then(|info| info.root.as_ref()).map(|path| path.display().to_string()),
            "counts": {
                "all": counts.all,
                "today": counts.today,
                "todo": counts.todo,
                "in_progress": counts.in_progress,
                "done": counts.done
            },
            "spaces": engine.spaces().len(),
            "folders": engine.folders().len(),
            "lists": engine.lists().len(),
            "docs": engine.docs().len(),
            "people": engine.people().len()
        }))
    }

    fn spaces_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let spaces: Vec<Value> = engine
            .spaces()
            .iter()
            .map(|space| {
                let lists = engine
                    .list_summaries()
                    .into_iter()
                    .filter(|(list, _)| maham_engine::list_space(list) == Some(space.as_str()))
                    .count();
                json!({ "name": space, "lists": lists })
            })
            .collect();
        Ok(json!({ "spaces": spaces, "count": spaces.len() }))
    }

    fn folders_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let folders: Vec<Value> = engine
            .folders()
            .iter()
            .map(|folder| {
                let parent = folder
                    .rsplit_once('/')
                    .map(|(parent, _)| parent)
                    .unwrap_or("");
                json!({
                    "identity": folder,
                    "name": maham_engine::list_name(folder),
                    "space": maham_engine::list_space(folder),
                    "parent": parent,
                    "subfolder": maham_engine::list_subfolder(folder).is_some()
                })
            })
            .collect();
        Ok(json!({ "folders": folders, "count": folders.len() }))
    }

    fn lists_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let lists: Vec<Value> = engine
            .lists()
            .iter()
            .map(|identity| crate::extra::list_entry(engine, identity))
            .collect();
        Ok(json!({ "lists": lists, "count": lists.len() }))
    }

    fn tasks_list(&self, args: &Value) -> Result<Value, String> {
        let engine = self.engine()?;
        let list_filter = optional_string(args, "list");
        let status_filter = optional_string(args, "status");
        let assignee_filter = optional_string(args, "assignee");
        let tag_filter = optional_string(args, "tag");
        let task_type_filter = optional_string(args, "task_type");
        let space_filter = optional_string(args, "space");
        let folder_filter = optional_string(args, "folder");
        let parent_filter = optional_string(args, "parent");
        let query = optional_string(args, "query").map(|query| query.to_lowercase());
        let priority_filter = match optional_string(args, "priority") {
            Some(raw) => Some(parse_priority(raw)?),
            None => None,
        };
        let due_before = match optional_string(args, "due_before") {
            Some(raw) => parse_optional_date(&json!(raw), "due_before")?,
            None => None,
        };
        let due_after = match optional_string(args, "due_after") {
            Some(raw) => parse_optional_date(&json!(raw), "due_after")?,
            None => None,
        };
        let include_archived = args
            .get("include_archived")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let top_level_only = args
            .get("top_level_only")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(50)
            .clamp(1, 500) as usize;
        let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let sort = optional_string(args, "sort")
            .unwrap_or("due")
            .to_ascii_lowercase();
        if !matches!(
            sort.as_str(),
            "due" | "title" | "priority" | "rank" | "created" | "status"
        ) {
            return Err(format!(
                "Unknown sort '{sort}' (use due, title, priority, rank, created, or status)."
            ));
        }
        let descending = args
            .get("descending")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let parent_key = match parent_filter {
            None => None,
            Some(raw)
                if matches!(
                    raw.to_ascii_lowercase().as_str(),
                    "none" | "top" | "top-level" | "null"
                ) =>
            {
                Some(String::new())
            }
            Some(raw) => Some(resolve_task(engine, raw)?.key()),
        };
        let task_type_canonical: Option<String> = task_type_filter.map(|raw| {
            engine
                .config()
                .task_types
                .iter()
                .find(|candidate| {
                    candidate.id.eq_ignore_ascii_case(raw)
                        || candidate.name.eq_ignore_ascii_case(raw)
                })
                .map(|candidate| candidate.id.clone())
                .unwrap_or_else(|| raw.to_owned())
        });
        let priority_rank = |priority: Priority| match priority {
            Priority::Urgent => 4,
            Priority::High => 3,
            Priority::Normal => 2,
            Priority::Low => 1,
            Priority::None => 0,
        };
        let mut tasks: Vec<&Task> = engine
            .tasks()
            .iter()
            .filter(|task| include_archived || !task.archived)
            .filter(|task| {
                list_filter.is_none_or(|filter| {
                    task.list.as_deref().is_some_and(|list| {
                        list.eq_ignore_ascii_case(filter)
                            || maham_engine::list_name(list).eq_ignore_ascii_case(filter)
                    })
                })
            })
            .filter(|task| {
                status_filter.is_none_or(|filter| {
                    task.status.eq_ignore_ascii_case(filter)
                        || task.status_name.eq_ignore_ascii_case(filter)
                })
            })
            .filter(|task| {
                assignee_filter.is_none_or(|filter| {
                    task.assignees
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(filter))
                })
            })
            .filter(|task| {
                tag_filter.is_none_or(|filter| {
                    task.tags.iter().any(|tag| tag.eq_ignore_ascii_case(filter))
                })
            })
            .filter(|task| {
                task_type_canonical
                    .as_deref()
                    .is_none_or(|filter| task.task_type.eq_ignore_ascii_case(filter))
            })
            .filter(|task| {
                space_filter.is_none_or(|filter| {
                    task.list
                        .as_deref()
                        .and_then(maham_engine::list_space)
                        .is_some_and(|space| space.eq_ignore_ascii_case(filter))
                })
            })
            .filter(|task| {
                folder_filter.is_none_or(|filter| {
                    task.list.as_deref().is_some_and(|list| {
                        let Some(space) = maham_engine::list_space(list) else {
                            return false;
                        };
                        let Some(folder) = maham_engine::list_folder(list) else {
                            return false;
                        };
                        folder.eq_ignore_ascii_case(filter)
                            || format!("{space}/{folder}").eq_ignore_ascii_case(filter)
                    })
                })
            })
            .filter(|task| {
                if top_level_only {
                    return task.parent.is_none();
                }
                parent_key.as_deref().is_none_or(|parent| {
                    if parent.is_empty() {
                        task.parent.is_none()
                    } else {
                        task.parent.as_deref() == Some(parent)
                    }
                })
            })
            .filter(|task| {
                priority_filter
                    .is_none_or(|priority| priority_rank(task.priority) == priority_rank(priority))
            })
            .filter(|task| {
                due_before.is_none_or(|date| task.due_date.is_some_and(|due| due <= date))
            })
            .filter(|task| {
                due_after.is_none_or(|date| task.due_date.is_some_and(|due| due >= date))
            })
            .filter(|task| {
                query.as_deref().is_none_or(|query| {
                    task.title.to_lowercase().contains(query)
                        || task.body.to_lowercase().contains(query)
                })
            })
            .collect();
        tasks.sort_by(|a, b| {
            let ordering = match sort.as_str() {
                "title" => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                "priority" => priority_rank(b.priority).cmp(&priority_rank(a.priority)),
                "rank" => match (a.rank, b.rank) {
                    (Some(left), Some(right)) => left.total_cmp(&right),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                },
                "created" => a.created_at.cmp(&b.created_at),
                "status" => (a.status_kind as u8, a.status_name.to_lowercase())
                    .cmp(&(b.status_kind as u8, b.status_name.to_lowercase())),
                _ => match (a.due_date, b.due_date) {
                    (Some(left), Some(right)) => left.cmp(&right),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                },
            };
            ordering
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                .then_with(|| a.key().cmp(&b.key()))
        });
        if descending {
            tasks.reverse();
        }
        let total = tasks.len();
        let page: Vec<&Task> = tasks.into_iter().skip(offset).take(limit).collect();
        Ok(json!({
            "tasks": page.iter().map(|task| task_summary(task)).collect::<Vec<_>>(),
            "count": page.len(),
            "total": total,
            "offset": offset,
            "limit": limit,
            "has_more": offset + page.len() < total
        }))
    }

    fn task_get(&self, args: &Value) -> Result<Value, String> {
        let engine = self.engine()?;
        let key = required_string(args, "key")?;
        let task = resolve_task(engine, key)?;
        let task_key = task.key();
        let subtasks: Vec<Value> = engine
            .tasks()
            .iter()
            .filter(|candidate| {
                candidate.parent.as_deref() == Some(task_key.as_str()) && !candidate.archived
            })
            .map(|candidate| {
                json!({
                    "key": candidate.key(),
                    "id": candidate.id,
                    "title": candidate.title,
                    "status": candidate.status,
                    "status_name": candidate.status_name,
                    "done": candidate.is_done()
                })
            })
            .collect();
        Ok(json!({
            "task": task_detail(task),
            "subtasks": subtasks,
            "subtask_count": subtasks.len()
        }))
    }

    pub(crate) fn task_create(&mut self, args: &Value) -> Result<Value, String> {
        let title = required_string(args, "title")?.trim().to_owned();
        if title.is_empty() {
            return Err("A task title cannot be empty.".to_owned());
        }
        let parent_raw = optional_string(args, "parent");
        let (list, parent_key) = match parent_raw {
            Some(raw) => {
                let parent = resolve_task(self.engine()?, raw)?;
                (parent.list.clone(), Some(parent.key()))
            }
            None => {
                let list = match optional_string(args, "list") {
                    Some(raw) => list_target(self.engine()?, raw)?,
                    None => None,
                };
                (list, None)
            }
        };
        let (patch, _) = self.task_patch_from_args(args, list.as_deref())?;
        let command = match parent_key {
            Some(parent) => Command::CreateSubtask { parent, title },
            None => Command::CreateTask { title, list },
        };
        let outcome = self.execute(command)?;
        let key = outcome
            .task
            .or(outcome.created)
            .ok_or_else(|| "The engine did not report the created task.".to_owned())?;
        if !patch.is_empty() {
            self.execute(Command::UpdateTask {
                key: key.clone(),
                patch,
            })?;
        }
        self.apply_fields_map(&key, args)?;
        let task = self
            .engine()?
            .task(&key)
            .ok_or_else(|| format!("Created task '{key}' could not be reloaded."))?;
        Ok(json!({ "task": task_detail(task), "notice": outcome.notice }))
    }

    pub(crate) fn task_update(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let (key, list) = {
            let task = resolve_task(self.engine()?, &key_raw)?;
            (task.key(), task.list.clone())
        };
        let (patch, _) = self.task_patch_from_args(args, list.as_deref())?;
        let has_fields = args.get("fields").is_some();
        if patch.is_empty() && !has_fields {
            return Err("Nothing to update. Pass at least one field.".to_owned());
        }
        let mut notice = None;
        if !patch.is_empty() {
            let outcome = self.execute(Command::UpdateTask {
                key: key.clone(),
                patch,
            })?;
            notice = outcome.notice;
        }
        self.apply_fields_map(&key, args)?;
        let task = self
            .engine()?
            .task(&key)
            .ok_or_else(|| format!("Updated task '{key}' could not be reloaded."))?;
        Ok(json!({ "task": task_detail(task), "notice": notice }))
    }

    pub(crate) fn apply_fields_map(&mut self, key: &str, args: &Value) -> Result<(), String> {
        let Some(fields) = args.get("fields") else {
            return Ok(());
        };
        let Some(object) = fields.as_object() else {
            return Err(
                "'fields' must be an object mapping field id or name to a value.".to_owned(),
            );
        };
        for (field_raw, raw_value) in object {
            let field_id = self
                .engine()?
                .fields()
                .iter()
                .find(|definition| {
                    definition.id.eq_ignore_ascii_case(field_raw)
                        || definition.name.eq_ignore_ascii_case(field_raw)
                })
                .map(|definition| definition.id.clone())
                .ok_or_else(|| format!("Unknown custom field '{field_raw}'."))?;
            let value = match raw_value {
                Value::Null => None,
                other => Some(field_value(other)?),
            };
            self.execute(Command::SetTaskField {
                key: key.to_owned(),
                field: field_id,
                value,
            })?;
        }
        Ok(())
    }

    pub(crate) fn task_patch_from_args(
        &self,
        args: &Value,
        list: Option<&str>,
    ) -> Result<(TaskPatch, bool), String> {
        let engine = self.engine()?;
        let mut patch = TaskPatch::default();
        let mut status_requested = false;
        if let Some(raw) = optional_string(args, "status") {
            let status = engine
                .config()
                .statuses_for_list(list)
                .iter()
                .find(|status| {
                    status.id.eq_ignore_ascii_case(raw) || status.name.eq_ignore_ascii_case(raw)
                })
                .map(|status| status.id.clone())
                .ok_or_else(|| format!("Unknown status '{raw}'"))?;
            patch.status = Some(status);
            status_requested = true;
        }
        if let Some(raw) = optional_string(args, "task_type") {
            let task_type = engine
                .config()
                .task_types_for_list(list)
                .into_iter()
                .find(|task_type| {
                    task_type.id.eq_ignore_ascii_case(raw)
                        || task_type.name.eq_ignore_ascii_case(raw)
                })
                .map(|task_type| task_type.id.clone())
                .ok_or_else(|| format!("Unknown task type '{raw}'"))?;
            patch.task_type = Some(task_type);
        }
        if let Some(raw) = optional_string(args, "priority") {
            patch.priority = Some(parse_priority(raw)?);
        }
        if let Some(value) = args.get("rank") {
            patch.rank = Some(match value {
                Value::Null => None,
                Value::Number(number) => Some(
                    number
                        .as_f64()
                        .filter(|rank| rank.is_finite())
                        .ok_or_else(|| "'rank' must be a finite number or null.".to_owned())?,
                ),
                _ => return Err("'rank' must be a number or null.".to_owned()),
            });
        }
        if let Some(value) = args.get("due_date") {
            patch.due_date = Some(parse_optional_date(value, "due_date")?);
        }
        if let Some(value) = args.get("start_date") {
            patch.start_date = Some(parse_optional_date(value, "start_date")?);
        }
        if let Some(value) = args.get("due_time") {
            patch.due_time = Some(parse_optional_time(value, "due_time")?);
        }
        if let Some(value) = args.get("start_time") {
            patch.start_time = Some(parse_optional_time(value, "start_time")?);
        }
        if let Some(tags) = args.get("tags") {
            patch.tags = Some(if tags.is_null() {
                Vec::new()
            } else {
                string_list(tags)?
            });
        }
        if let Some(assignees) = args.get("assignees") {
            patch.assignees = Some(if assignees.is_null() {
                Vec::new()
            } else {
                string_list(assignees)?
            });
        }
        if let Some(watchers) = args.get("watchers") {
            patch.watchers = Some(if watchers.is_null() {
                Vec::new()
            } else {
                string_list(watchers)?
            });
        }
        if let Some(value) = args.get("description") {
            match value {
                Value::Null => patch.body = Some(String::new()),
                Value::String(text) => patch.body = Some(text.clone()),
                _ => return Err("'description' must be a string or null.".to_owned()),
            }
        }
        if let Some(title) = optional_string(args, "title") {
            patch.title = Some(title.to_owned());
        }
        if let Some(value) = args.get("time_estimate") {
            patch.time_estimate = Some(if value.is_null() {
                None
            } else {
                Some(
                    value
                        .as_u64()
                        .ok_or_else(|| "'time_estimate' must be seconds or null.".to_owned())?,
                )
            });
        }
        if let Some(value) = args.get("sprint_points") {
            patch.sprint_points = Some(if value.is_null() {
                None
            } else {
                Some(
                    value
                        .as_u64()
                        .and_then(|points| u32::try_from(points).ok())
                        .ok_or_else(|| {
                            "'sprint_points' must be a whole number or null.".to_owned()
                        })?,
                )
            });
        }
        if let Some(milestone) = args.get("milestone").and_then(Value::as_bool) {
            patch.milestone = Some(milestone);
        }
        if let Some(private) = args.get("private").and_then(Value::as_bool) {
            patch.private = Some(private);
        }
        if let Some(favorite) = args.get("favorite").and_then(Value::as_bool) {
            patch.favorite = Some(favorite);
        }
        Ok((patch, status_requested))
    }

    fn task_set_status(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let status_raw = required_string(args, "status")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let status = self
            .engine()?
            .config()
            .statuses_for_list(task.list.as_deref())
            .iter()
            .find(|status| {
                status.id.eq_ignore_ascii_case(&status_raw)
                    || status.name.eq_ignore_ascii_case(&status_raw)
            })
            .map(|status| status.id.clone())
            .ok_or_else(|| format!("Unknown status '{status_raw}'"))?;
        self.engine_mut()?
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some(status),
                    ..Default::default()
                },
            })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn task_toggle_status(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        self.engine_mut()?
            .execute(Command::ToggleStatus { key: key.clone() })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn task_move(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let list = match optional_string(args, "list") {
            Some("inbox") | None => None,
            Some(raw) => list_target(self.engine()?, raw)?,
        };
        let outcome = self.execute(Command::MoveTaskToList {
            key: key.clone(),
            list,
        })?;
        let new_key = outcome.task.clone().unwrap_or_else(|| key.clone());
        let task = self
            .engine()?
            .task(&new_key)
            .ok_or_else(|| format!("Moved task '{new_key}' could not be reloaded."))?;
        Ok(json!({
            "task": task_detail(task),
            "key": new_key,
            "previous_key": key,
            "notice": outcome.notice
        }))
    }

    fn task_comment(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let body = required_string(args, "body")?.trim().to_owned();
        if body.is_empty() {
            return Err("A comment cannot be empty.".to_owned());
        }
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let outcome = self
            .engine_mut()?
            .execute(Command::AddComment {
                key: key.clone(),
                body,
            })
            .map_err(|error| error.to_string())?;
        Ok(json!({ "key": key, "notice": outcome.notice }))
    }

    fn task_delete(&mut self, args: &Value) -> Result<Value, String> {
        if !args
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err("Pass confirm: true to move a task to the trash.".to_owned());
        }
        let key_raw = required_string(args, "key")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let outcome = self
            .engine_mut()?
            .execute(Command::DeleteTask { key: key.clone() })
            .map_err(|error| error.to_string())?;
        Ok(json!({ "deleted": key, "notice": outcome.notice }))
    }

    fn task_set_field(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let field_raw = required_string(args, "field")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let field = self
            .engine()?
            .fields()
            .iter()
            .find(|definition| {
                definition.id.eq_ignore_ascii_case(&field_raw)
                    || definition.name.eq_ignore_ascii_case(&field_raw)
            })
            .map(|definition| definition.id.clone())
            .ok_or_else(|| format!("Unknown custom field '{field_raw}'."))?;
        let value = match args.get("value") {
            None => {
                return Err("Missing 'value'. Pass null to clear the field.".to_owned());
            }
            Some(Value::Null) => None,
            Some(raw) => Some(field_value(raw)?),
        };
        self.engine_mut()?
            .execute(Command::SetTaskField {
                key: key.clone(),
                field,
                value,
            })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn task_set_dependencies(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let waiting_on = resolve_task_keys(self.engine()?, args.get("waiting_on"))?;
        self.engine_mut()?
            .execute(Command::SetDependencies {
                key: key.clone(),
                waiting_on,
            })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn task_set_related(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let related = resolve_task_keys(self.engine()?, args.get("related"))?;
        self.engine_mut()?
            .execute(Command::SetRelated {
                key: key.clone(),
                related,
            })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn task_time_start(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        self.engine_mut()?
            .execute(Command::StartTimer { key: key.clone() })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn task_time_stop(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        self.engine_mut()?
            .execute(Command::StopTimer { key: key.clone() })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn task_time_add(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let duration = args
            .get("duration")
            .and_then(Value::as_u64)
            .ok_or_else(|| "Missing 'duration' in seconds.".to_owned())?;
        let start = match optional_string(args, "start") {
            Some(raw) => DateTime::parse_from_rfc3339(raw)
                .map(|value| value.with_timezone(&Utc))
                .map_err(|_| format!("'{raw}' is not an RFC 3339 timestamp."))?,
            None => Utc::now(),
        };
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let description = optional_string(args, "description")
            .unwrap_or_default()
            .to_owned();
        let billable = args
            .get("billable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let tags = match args.get("tags") {
            Some(value) => string_list(value)?,
            None => Vec::new(),
        };
        self.engine_mut()?
            .execute(Command::AddTimeEntry {
                key: key.clone(),
                start,
                duration,
                description,
                billable,
                tags,
            })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn task_checklist_add(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let name = optional_string(args, "name")
            .unwrap_or("Checklist")
            .to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        self.engine_mut()?
            .execute(Command::AddChecklist {
                key: key.clone(),
                name,
            })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        let checklist = task
            .checklists
            .last()
            .map(|checklist| json!(checklist))
            .ok_or_else(|| "The checklist could not be reloaded.".to_owned())?;
        Ok(json!({ "task": task_detail(task), "checklist": checklist }))
    }

    fn task_checklist_item_add(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let text = required_string(args, "text")?.trim().to_owned();
        if text.is_empty() {
            return Err("A checklist item cannot be empty.".to_owned());
        }
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let checklist_id = resolve_checklist_id(task, &checklist_raw)?;
        self.engine_mut()?
            .execute(Command::AddChecklistItem {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                text,
            })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        let item = task
            .checklists
            .iter()
            .find(|checklist| checklist.id == checklist_id)
            .and_then(|checklist| checklist.items.last())
            .map(|item| json!(item))
            .ok_or_else(|| "The checklist item could not be reloaded.".to_owned())?;
        Ok(json!({ "task": task_detail(task), "item": item }))
    }

    fn task_checklist_item_done(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let item_raw = required_string(args, "item")?.to_owned();
        let done = args.get("done").and_then(Value::as_bool).unwrap_or(true);
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let checklist_id = resolve_checklist_id(task, &checklist_raw)?;
        let item_id = resolve_checklist_item_id(task, &checklist_id, &item_raw)?;
        self.engine_mut()?
            .execute(Command::SetChecklistItemDone {
                key: key.clone(),
                checklist_id,
                item_id,
                done,
            })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn goals_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let goals: Vec<Value> = engine
            .goals()
            .iter()
            .filter(|goal| !goal.archived)
            .map(|goal| {
                let targets: Vec<Value> = goal
                    .targets
                    .iter()
                    .map(|target| {
                        let (current, total) = engine.goal_target_values(target);
                        json!({
                            "id": target.id,
                            "name": target.name,
                            "unit": target.unit,
                            "kind": target.kind.label(),
                            "start": target.start,
                            "current": current,
                            "target": total,
                            "linked_list": target.linked_list,
                            "linked_task": target.linked_task,
                            "include_subtasks": target.include_subtasks
                        })
                    })
                    .collect();
                json!({
                    "id": goal.id,
                    "name": goal.name,
                    "description": goal.description,
                    "owner": goal.owner,
                    "folder": goal.folder,
                    "parent": goal.parent,
                    "start_date": goal.start_date.map(|date| date.to_string()),
                    "due_date": goal.due_date.map(|date| date.to_string()),
                    "progress": engine.goal_progress(goal),
                    "targets": targets,
                    "updates": goal.updates
                })
            })
            .collect();
        Ok(json!({ "goals": goals, "count": goals.len() }))
    }

    fn goal_create(&mut self, args: &Value) -> Result<Value, String> {
        let name = required_string(args, "name")?.to_owned();
        let outcome = self.execute(Command::CreateGoal { name })?;
        let id = outcome
            .goal
            .ok_or_else(|| "The engine did not report the created goal.".to_owned())?;
        let mut patch = GoalPatch::default();
        if let Some(description) = optional_string(args, "description") {
            patch.description = Some(description.to_owned());
        }
        if let Some(owner) = args.get("owner") {
            patch.owner = Some(
                owner
                    .as_str()
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty()),
            );
        }
        if let Some(folder) = args.get("folder") {
            patch.folder = Some(
                folder
                    .as_str()
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty()),
            );
        }
        if let Some(parent) = args.get("parent") {
            let parent_id = match parent {
                Value::String(raw) if !raw.trim().is_empty() => {
                    Some(resolve_goal_id(self.engine()?, raw)?)
                }
                Value::Null | Value::String(_) => None,
                _ => return Err("'parent' must be a goal id or name, or null.".to_owned()),
            };
            patch.parent = Some(parent_id);
        }
        if let Some(start_date) = args.get("start_date") {
            patch.start_date = Some(parse_optional_date(start_date, "start_date")?);
        }
        if let Some(due_date) = args.get("due_date") {
            patch.due_date = Some(parse_optional_date(due_date, "due_date")?);
        }
        if patch.name.is_some()
            || patch.description.is_some()
            || patch.owner.is_some()
            || patch.folder.is_some()
            || patch.parent.is_some()
            || patch.start_date.is_some()
            || patch.due_date.is_some()
            || patch.archived.is_some()
        {
            self.execute(Command::UpdateGoal {
                id: id.clone(),
                patch,
            })?;
        }
        let goal = self
            .engine()?
            .goal(&id)
            .ok_or_else(|| "The created goal could not be reloaded.".to_owned())?;
        Ok(json!({ "goal": crate::extra::goal_detail(self.engine()?, goal) }))
    }

    fn goal_update(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let id = resolve_goal_id(self.engine()?, &id_raw)?;
        let mut patch = GoalPatch::default();
        if let Some(name) = optional_string(args, "name") {
            patch.name = Some(name.to_owned());
        }
        if let Some(description) = args.get("description") {
            patch.description = Some(match description {
                Value::Null => String::new(),
                Value::String(text) => text.trim().to_owned(),
                _ => return Err("'description' must be a string or null.".to_owned()),
            });
        }
        if let Some(owner) = args.get("owner") {
            patch.owner = Some(
                owner
                    .as_str()
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty()),
            );
        }
        if let Some(folder) = args.get("folder") {
            patch.folder = Some(
                folder
                    .as_str()
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty()),
            );
        }
        if let Some(parent) = args.get("parent") {
            let parent_id = match parent {
                Value::String(raw) if !raw.trim().is_empty() => {
                    Some(resolve_goal_id(self.engine()?, raw)?)
                }
                Value::Null | Value::String(_) => None,
                _ => return Err("'parent' must be a goal id or name, or null.".to_owned()),
            };
            patch.parent = Some(parent_id);
        }
        if let Some(start_date) = args.get("start_date") {
            patch.start_date = Some(parse_optional_date(start_date, "start_date")?);
        }
        if let Some(due_date) = args.get("due_date") {
            patch.due_date = Some(parse_optional_date(due_date, "due_date")?);
        }
        if let Some(archived) = args.get("archived").and_then(Value::as_bool) {
            patch.archived = Some(archived);
        }
        if patch.name.is_none()
            && patch.description.is_none()
            && patch.owner.is_none()
            && patch.folder.is_none()
            && patch.parent.is_none()
            && patch.start_date.is_none()
            && patch.due_date.is_none()
            && patch.archived.is_none()
        {
            return Err("Nothing to update. Pass at least one goal field.".to_owned());
        }
        self.execute(Command::UpdateGoal {
            id: id.clone(),
            patch,
        })?;
        let goal = self
            .engine()?
            .goal(&id)
            .ok_or_else(|| "The updated goal could not be reloaded.".to_owned())?;
        Ok(json!({ "goal": crate::extra::goal_detail(self.engine()?, goal) }))
    }

    fn views_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let views: Vec<Value> = engine
            .config()
            .views
            .iter()
            .map(|view| {
                json!({
                    "id": view.id,
                    "name": view.name,
                    "kind": view.kind.label(),
                    "private": view.private
                })
            })
            .collect();
        Ok(json!({ "views": views, "count": views.len() }))
    }

    fn fields_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let fields: Vec<Value> = engine
            .fields()
            .iter()
            .map(|field| {
                json!({
                    "id": field.id,
                    "name": field.name,
                    "kind": field.kind.label(),
                    "options": field.options,
                    "required": field.required,
                    "description": field.description,
                    "space": field.space,
                    "folder": field.folder,
                    "list": field.list
                })
            })
            .collect();
        Ok(json!({ "fields": fields, "count": fields.len() }))
    }

    fn field_add(&mut self, args: &Value) -> Result<Value, String> {
        let name = required_string(args, "name")?.to_owned();
        let kind = match optional_string(args, "kind") {
            Some(raw) => parse_field_kind(raw)?,
            None => FieldKind::Text,
        };
        let options = match args.get("options") {
            Some(value) => string_list(value)?,
            None => Vec::new(),
        };
        let description = optional_string(args, "description")
            .unwrap_or_default()
            .to_owned();
        let required = args
            .get("required")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let field = FieldSpec {
            name,
            kind,
            options,
            option_colors: Default::default(),
            description,
            required,
            default_value: None,
            formula: optional_string(args, "formula")
                .unwrap_or_default()
                .to_owned(),
            rollup_field: optional_string(args, "rollup_field")
                .unwrap_or_default()
                .to_owned(),
            rollup_op: optional_string(args, "rollup_op")
                .unwrap_or_default()
                .to_owned(),
            rollup_over: optional_string(args, "rollup_over")
                .unwrap_or_default()
                .to_owned(),
            rollup_link_field: optional_string(args, "rollup_link_field")
                .unwrap_or_default()
                .to_owned(),
            space: optional_string(args, "space").map(str::to_owned),
            folder: optional_string(args, "folder").map(str::to_owned),
            list: optional_string(args, "list").map(str::to_owned),
        };
        self.engine_mut()?
            .execute(Command::AddField { field })
            .map_err(|error| error.to_string())?;
        let created = self
            .engine()?
            .fields()
            .last()
            .map(|field| {
                json!({
                    "id": field.id,
                    "name": field.name,
                    "kind": field.kind.label(),
                    "required": field.required,
                    "options": field.options
                })
            })
            .ok_or_else(|| "The custom field could not be reloaded.".to_owned())?;
        Ok(json!({ "field": created }))
    }

    fn field_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "id")?.to_owned();
        let id = self
            .engine()?
            .fields()
            .iter()
            .find(|field| {
                field.id.eq_ignore_ascii_case(&raw) || field.name.eq_ignore_ascii_case(&raw)
            })
            .map(|field| field.id.clone())
            .ok_or_else(|| format!("Custom field '{raw}' was not found."))?;
        self.engine_mut()?
            .execute(Command::DeleteField { id: id.clone() })
            .map_err(|error| error.to_string())?;
        Ok(json!({ "deleted": id }))
    }

    fn search(&self, args: &Value) -> Result<Value, String> {
        let query = required_string(args, "query")?;
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(30)
            .clamp(1, 200) as usize;
        let filters = SearchFilters {
            assignee: optional_string(args, "assignee").map(str::to_owned),
            status: optional_string(args, "status").map(str::to_owned),
            tag: optional_string(args, "tag").map(str::to_owned),
            list: optional_string(args, "list").map(str::to_owned),
            due: optional_string(args, "due")
                .map(parse_date_window)
                .transpose()?,
            created: optional_string(args, "created")
                .map(parse_date_window)
                .transpose()?,
        };
        let kinds: Option<Vec<String>> = match args.get("kinds") {
            Some(value) => Some(
                string_list(value)?
                    .into_iter()
                    .map(|kind| singular_kind(&kind))
                    .collect(),
            ),
            None => None,
        };
        let fetch_limit = if kinds.is_some() {
            limit.saturating_mul(8).min(1000)
        } else {
            limit
        };
        let results = self.engine()?.search_filtered(query, &filters, fetch_limit);
        let hits: Vec<Value> = results
            .hits
            .iter()
            .filter(|hit| {
                kinds.as_ref().is_none_or(|kinds| {
                    kinds
                        .iter()
                        .any(|kind| kind == &hit.kind.label().to_ascii_lowercase())
                })
            })
            .take(limit)
            .map(|hit| {
                json!({
                    "kind": hit.kind.label(),
                    "id": hit.id,
                    "title": hit.title,
                    "subtitle": hit.subtitle,
                    "snippet": hit.snippet
                })
            })
            .collect();
        Ok(json!({ "hits": hits, "count": hits.len() }))
    }

    fn docs_list(&self, args: &Value) -> Result<Value, String> {
        let engine = self.engine()?;
        let include_archived = args
            .get("include_archived")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let location = optional_string(args, "location");
        let docs: Vec<Value> = engine
            .docs()
            .iter()
            .filter(|doc| include_archived || !doc.archived)
            .filter(|doc| {
                location.is_none_or(|filter| {
                    doc.location
                        .as_deref()
                        .is_some_and(|value| value.eq_ignore_ascii_case(filter))
                })
            })
            .map(|doc| {
                json!({
                    "id": doc.id,
                    "title": doc.title,
                    "kind": doc.kind.as_str(),
                    "parent": doc.parent,
                    "location": doc.location,
                    "icon": doc.icon,
                    "tags": doc.tags,
                    "wiki": doc.wiki,
                    "favorite": doc.favorite,
                    "archived": doc.archived,
                    "updated_at": doc.updated_at.to_rfc3339()
                })
            })
            .collect();
        Ok(json!({ "docs": docs, "count": docs.len() }))
    }

    fn doc_get(&self, args: &Value) -> Result<Value, String> {
        let engine = self.engine()?;
        let raw = required_string(args, "id")?;
        let doc = resolve_doc(engine, raw)?;
        Ok(json!({ "doc": doc_detail(doc) }))
    }

    fn resources_list(&self) -> Value {
        json!({
            "resources": [
                { "uri": "maham://workspace", "name": "Workspace summary", "mimeType": "application/json" },
                { "uri": "maham://docs", "name": "Docs", "mimeType": "application/json" }
            ]
        })
    }

    fn resources_templates_list(&self) -> Value {
        json!({
            "resourceTemplates": [
                {
                    "uriTemplate": "maham://task/{key}",
                    "name": "Task detail",
                    "description": "One task by key or id, including body, comments, checklists, fields, links, and time.",
                    "mimeType": "application/json"
                },
                {
                    "uriTemplate": "maham://doc/{id}",
                    "name": "Doc detail",
                    "description": "One Doc page by id or title, including its body and comments.",
                    "mimeType": "application/json"
                }
            ]
        })
    }

    fn resources_read(&mut self, id: Value, params: &Value) -> Value {
        let Some(uri) = params.get("uri").and_then(Value::as_str).map(str::to_owned) else {
            return error_response(id, -32602, "resources/read needs a uri".to_owned());
        };
        self.refresh_workspace();
        let result = match uri.as_str() {
            "maham://workspace" => self.workspace_summary(),
            "maham://docs" => self.docs_list(&json!({})),
            other => {
                if let Some(key) = other.strip_prefix("maham://task/") {
                    self.task_get(&json!({ "key": key }))
                } else if let Some(doc) = other.strip_prefix("maham://doc/") {
                    self.doc_get(&json!({ "id": doc }))
                } else {
                    Err(format!("Unknown resource: {other}"))
                }
            }
        };
        match result {
            Ok(value) => ok_response(
                id,
                json!({
                    "contents": [{
                        "uri": uri,
                        "mimeType": "application/json",
                        "text": serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string())
                    }]
                }),
            ),
            Err(error) => error_response(id, -32602, error),
        }
    }
}

fn tool_definitions() -> Vec<Value> {
    let mut tools = vec![
        tool(
            "workspace_summary",
            "Workspace counts, spaces, folders, lists, Docs, and people.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            true,
        ),
        tool(
            "spaces_list",
            "List Spaces with their list counts.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            true,
        ),
        tool(
            "folders_list",
            "List folders and subfolders with their parent identities.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            true,
        ),
        tool(
            "lists_list",
            "List list identities with task counts.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            true,
        ),
        tool(
            "tasks_list",
            "List tasks with optional filters (list, status, assignee, tag, task_type, priority, space, folder, parent, due date range, text), sorting (due, title, priority, rank, created, status), and pagination.",
            json!({
                "type": "object",
                "properties": {
                    "list": { "type": "string", "description": "List identity or name." },
                    "status": { "type": "string", "description": "Status id or display name." },
                    "assignee": { "type": "string" },
                    "tag": { "type": "string" },
                    "task_type": { "type": "string", "description": "Task type id or name." },
                    "priority": { "type": "string", "enum": ["none", "low", "normal", "high", "urgent"] },
                    "space": { "type": "string" },
                    "folder": { "type": "string", "description": "Folder identity or name." },
                    "parent": { "type": "string", "description": "Parent task key or id; \"none\" lists top-level tasks." },
                    "top_level_only": { "type": "boolean", "default": false },
                    "query": { "type": "string", "description": "Case-insensitive text match in title or description." },
                    "due_before": { "type": "string", "description": "YYYY-MM-DD, inclusive." },
                    "due_after": { "type": "string", "description": "YYYY-MM-DD, inclusive." },
                    "include_archived": { "type": "boolean", "default": false },
                    "sort": { "type": "string", "enum": ["due", "title", "priority", "rank", "created", "status"], "default": "due" },
                    "descending": { "type": "boolean", "default": false },
                    "offset": { "type": "integer", "default": 0, "minimum": 0 },
                    "limit": { "type": "integer", "default": 50, "minimum": 1, "maximum": 500 }
                },
                "additionalProperties": false
            }),
            true,
        ),
        tool(
            "task_get",
            "Read one task by key, id, or custom_id (for example KUTUL-5052).",
            json!({
                "type": "object",
                "properties": { "key": { "type": "string", "description": "Task key (list/id), task id, or custom_id." } },
                "required": ["key"],
                "additionalProperties": false
            }),
            true,
        ),
        tool(
            "task_create",
            "Create a task, or a subtask when parent is set. Can set status, priority, numeric rank, dates/times, tags, assignees, watchers, description, custom fields, and more in one call.",
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "list": { "type": "string", "description": "List identity or name; omit for the inbox." },
                    "parent": { "type": "string", "description": "Parent task key or id to create a subtask." },
                    "task_type": { "type": "string", "description": "Task type id or name." },
                    "status": { "type": "string", "description": "Status id or display name." },
                    "priority": { "type": "string", "enum": ["none", "low", "normal", "high", "urgent"] },
                    "rank": { "type": ["number", "null"], "description": "Numeric importance/order; higher is more important; null clears." },
                    "due_date": { "type": "string", "description": "YYYY-MM-DD" },
                    "due_time": { "type": "string", "description": "HH:MM (24-hour)." },
                    "start_date": { "type": "string", "description": "YYYY-MM-DD" },
                    "start_time": { "type": "string", "description": "HH:MM (24-hour)." },
                    "description": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "assignees": { "type": "array", "items": { "type": "string" } },
                    "watchers": { "type": "array", "items": { "type": "string" } },
                    "time_estimate": { "type": ["integer", "null"], "description": "Seconds." },
                    "sprint_points": { "type": ["integer", "null"] },
                    "milestone": { "type": "boolean" },
                    "private": { "type": "boolean" },
                    "favorite": { "type": "boolean" },
                    "fields": { "type": "object", "description": "Custom field values keyed by field id or name; null clears." }
                },
                "required": ["title"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_update",
            "Update task fields by key, id, or custom_id (for example KUTUL-5052). Pass null to clear rank, dates, times, estimates, or sprint points; pass fields to set custom fields.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string", "description": "Task key (list/id), task id, or custom_id." },
                    "title": { "type": "string" },
                    "task_type": { "type": "string", "description": "Task type id or name." },
                    "status": { "type": "string", "description": "Status id or display name." },
                    "priority": { "type": "string", "enum": ["none", "low", "normal", "high", "urgent"] },
                    "rank": { "type": ["number", "null"], "description": "Numeric importance/order; higher is more important; null clears." },
                    "due_date": { "type": ["string", "null"], "description": "YYYY-MM-DD; null clears." },
                    "due_time": { "type": ["string", "null"], "description": "HH:MM; null clears." },
                    "start_date": { "type": ["string", "null"], "description": "YYYY-MM-DD; null clears." },
                    "start_time": { "type": ["string", "null"], "description": "HH:MM; null clears." },
                    "description": { "type": ["string", "null"] },
                    "tags": { "type": ["array", "null"], "items": { "type": "string" } },
                    "assignees": { "type": ["array", "null"], "items": { "type": "string" } },
                    "watchers": { "type": ["array", "null"], "items": { "type": "string" } },
                    "time_estimate": { "type": ["integer", "null"], "description": "Seconds; null clears." },
                    "sprint_points": { "type": ["integer", "null"] },
                    "milestone": { "type": "boolean" },
                    "private": { "type": "boolean" },
                    "favorite": { "type": "boolean" },
                    "fields": { "type": "object", "description": "Custom field values keyed by field id or name; null clears." }
                },
                "required": ["key"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_set_status",
            "Set a task status by id or display name.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "status": { "type": "string" }
                },
                "required": ["key", "status"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_toggle_status",
            "Toggle a task between open and done statuses.",
            json!({
                "type": "object",
                "properties": { "key": { "type": "string" } },
                "required": ["key"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_move",
            "Move a task to a list, or to the inbox with list: \"inbox\".",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "list": { "type": "string", "description": "List identity or name; use inbox for the inbox." }
                },
                "required": ["key", "list"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_comment",
            "Append a comment to a task by key, id, or custom_id (for example KUTUL-5052).",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string", "description": "Task key (list/id), task id, or custom_id." },
                    "body": { "type": "string" }
                },
                "required": ["key", "body"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_delete",
            "Move a task to the trash. Requires confirm: true.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["key", "confirm"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_set_field",
            "Set or clear one custom field by field id or name.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "field": { "type": "string", "description": "Custom field id or name." },
                    "value": {
                        "description": "Field value: string, number, boolean, or array of strings. Use null to clear."
                    }
                },
                "required": ["key", "field", "value"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_set_dependencies",
            "Replace the tasks this task is waiting on.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "waiting_on": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["key", "waiting_on"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_set_related",
            "Replace the task's non-blocking related links.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "related": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["key", "related"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_time_start",
            "Start a running timer on a task.",
            json!({
                "type": "object",
                "properties": { "key": { "type": "string" } },
                "required": ["key"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_time_stop",
            "Stop the running timer on a task.",
            json!({
                "type": "object",
                "properties": { "key": { "type": "string" } },
                "required": ["key"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_time_add",
            "Add a completed time entry to a task.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "duration": { "type": "integer", "description": "Seconds." },
                    "start": { "type": "string", "description": "RFC 3339; defaults to now." },
                    "description": { "type": "string" },
                    "billable": { "type": "boolean", "default": false },
                    "tags": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["key", "duration"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_checklist_add",
            "Append a checklist to a task.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "name": { "type": "string", "default": "Checklist" }
                },
                "required": ["key"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_checklist_item_add",
            "Add an item to a task checklist by checklist id or name.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "checklist": { "type": "string", "description": "Checklist id or name." },
                    "text": { "type": "string" }
                },
                "required": ["key", "checklist", "text"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_checklist_item_done",
            "Mark a checklist item done or not done by id or text.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "checklist": { "type": "string", "description": "Checklist id or name." },
                    "item": { "type": "string", "description": "Item id or text." },
                    "done": { "type": "boolean", "default": true }
                },
                "required": ["key", "checklist", "item"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "goals_list",
            "List active Goals with targets and progress.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            true,
        ),
        tool(
            "goal_create",
            "Create a Goal with optional description, owner, folder, parent, and dates.",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "owner": { "type": ["string", "null"] },
                    "folder": { "type": ["string", "null"] },
                    "parent": { "type": ["string", "null"], "description": "Parent goal id or name." },
                    "start_date": { "type": ["string", "null"], "description": "YYYY-MM-DD" },
                    "due_date": { "type": ["string", "null"], "description": "YYYY-MM-DD" }
                },
                "required": ["name"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "goal_update",
            "Update a Goal by id or name.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Goal id or name." },
                    "name": { "type": "string" },
                    "description": { "type": ["string", "null"] },
                    "owner": { "type": ["string", "null"] },
                    "folder": { "type": ["string", "null"] },
                    "parent": { "type": ["string", "null"], "description": "Parent goal id or name." },
                    "start_date": { "type": ["string", "null"], "description": "YYYY-MM-DD" },
                    "due_date": { "type": ["string", "null"], "description": "YYYY-MM-DD" },
                    "archived": { "type": "boolean" }
                },
                "required": ["id"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "views_list",
            "List saved views.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            true,
        ),
        tool(
            "fields_list",
            "List custom field definitions.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            true,
        ),
        tool(
            "field_add",
            "Create a custom field, optionally scoped to a Space, folder, or List.",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "kind": {
                        "type": "string",
                        "enum": [
                            "text", "long_text", "number", "currency", "date", "select",
                            "labels", "checkbox", "email", "phone", "url", "rating",
                            "progress", "location", "percent", "date_range", "people",
                            "formula", "rollup", "relationship"
                        ],
                        "default": "text"
                    },
                    "options": { "type": "array", "items": { "type": "string" } },
                    "description": { "type": "string" },
                    "required": { "type": "boolean", "default": false },
                    "formula": { "type": "string", "description": "Expression for formula fields." },
                    "rollup_field": { "type": "string" },
                    "rollup_op": { "type": "string" },
                    "rollup_over": { "type": "string" },
                    "rollup_link_field": { "type": "string" },
                    "space": { "type": "string" },
                    "folder": { "type": "string", "description": "Space/Folder identity." },
                    "list": { "type": "string", "description": "List identity." }
                },
                "required": ["name"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "field_delete",
            "Delete a custom field by id or name and clear its values.",
            json!({
                "type": "object",
                "properties": { "id": { "type": "string", "description": "Field id or name." } },
                "required": ["id"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "search",
            "Search tasks, Docs, Lists, Spaces, Goals, people, views, whiteboards, and files, with optional task filters and a kind filter.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "assignee": { "type": "string" },
                    "status": { "type": "string" },
                    "tag": { "type": "string" },
                    "list": { "type": "string", "description": "Exact list identity." },
                    "due": { "type": "string", "enum": ["today", "tomorrow", "overdue", "week", "month", "year"] },
                    "created": { "type": "string", "enum": ["today", "week", "month", "year"] },
                    "kinds": {
                        "type": "array",
                        "items": {
                            "type": "string",
                            "enum": ["task", "doc", "list", "space", "goal", "whiteboard", "person", "view", "file"]
                        },
                        "description": "Restrict hits to these kinds."
                    },
                    "limit": { "type": "integer", "default": 30, "minimum": 1, "maximum": 200 }
                },
                "required": ["query"],
                "additionalProperties": false
            }),
            true,
        ),
        tool(
            "docs_list",
            "List Docs, optionally including archived pages or filtering by location.",
            json!({
                "type": "object",
                "properties": {
                    "include_archived": { "type": "boolean", "default": false },
                    "location": { "type": "string", "description": "Location key such as list:Work/Design." }
                },
                "additionalProperties": false
            }),
            true,
        ),
        tool(
            "doc_get",
            "Read one Doc by id or title, including body, comments, watchers, and metadata.",
            json!({
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"],
                "additionalProperties": false
            }),
            true,
        ),
    ];
    tools.extend(crate::extra::extra_tool_definitions());
    tools
}

fn tool(name: &str, description: &str, input_schema: Value, read_only: bool) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
        "annotations": {
            "readOnlyHint": read_only,
            "destructiveHint": name == "task_delete"
        }
    })
}

pub(crate) fn task_summary(task: &Task) -> Value {
    json!({
        "key": task.key(),
        "id": task.id,
        "title": task.title,
        "list": task.list,
        "status": task.status,
        "status_name": task.status_name,
        "priority": task.priority.as_str(),
        "rank": task.rank,
        "task_type": task.task_type,
        "tags": task.tags,
        "assignees": task.assignees,
        "start_date": task.start_date.map(|date| date.to_string()),
        "due_date": task.due_date.map(|date| date.to_string()),
        "custom_id": task.custom_id,
        "favorite": task.favorite,
        "parent": task.parent,
        "archived": task.archived,
        "file": task.relative_file_path()
    })
}

pub(crate) fn task_detail(task: &Task) -> Value {
    let mut value = task_summary(task);
    value["body"] = json!(task.body);
    value["watchers"] = json!(task.watchers);
    value["due_time"] = json!(task
        .due_time
        .map(|time| time.format("%H:%M:%S").to_string()));
    value["start_time"] = json!(task
        .start_time
        .map(|time| time.format("%H:%M:%S").to_string()));
    value["created_at"] = json!(task.created_at.to_rfc3339());
    value["created_by"] = json!(task.created_by);
    value["closed_at"] = json!(task.closed_at.map(|date| date.to_rfc3339()));
    value["comments"] = json!(task.comments);
    value["comment_count"] = json!(task.comments.len());
    value["checklists"] = json!(task.checklists);
    value["attachments"] = json!(task.attachments);
    value["attachment_count"] = json!(task.attachments.len());
    value["cover"] = json!(task.cover);
    value["cover_position"] = json!(task.cover_position);
    value["fields"] = json!(task.fields);
    value["waiting_on"] = json!(task.waiting_on);
    value["related"] = json!(task.related);
    value["linked_docs"] = json!(task.linked_docs);
    value["reminders"] = json!(task.reminders);
    value["recurrence"] = json!(task.recurrence);
    value["sprint"] = json!(task.sprint);
    value["milestone"] = json!(task.milestone);
    value["private"] = json!(task.private);
    value["time_entries"] = json!(task.time_entries);
    value["time_estimate"] = json!(task.time_estimate);
    value["assignee_estimates"] = json!(task.assignee_estimates);
    value["sprint_points"] = json!(task.sprint_points);
    value["assignee_points"] = json!(task.assignee_points);
    value["activity_count"] = json!(task.activity.len());
    value
}

pub(crate) fn doc_detail(doc: &Doc) -> Value {
    json!({
        "id": doc.id,
        "title": doc.title,
        "kind": doc.kind.as_str(),
        "parent": doc.parent,
        "location": doc.location,
        "icon": doc.icon,
        "cover": doc.cover,
        "favorite": doc.favorite,
        "wiki": doc.wiki,
        "archived": doc.archived,
        "tags": doc.tags,
        "watchers": doc.watchers,
        "comments": doc.comments,
        "comment_count": doc.comments.len(),
        "created_at": doc.created_at.to_rfc3339(),
        "updated_at": doc.updated_at.to_rfc3339(),
        "body": doc.body
    })
}

pub(crate) fn resolve_task<'a>(engine: &'a Engine, raw: &str) -> Result<&'a Task, String> {
    let raw = raw.trim();
    if let Some(task) = engine.task(raw) {
        return Ok(task);
    }
    let matches: Vec<&Task> = engine
        .tasks()
        .iter()
        .filter(|task| {
            task.id.eq_ignore_ascii_case(raw)
                || (!task.custom_id.trim().is_empty() && task.custom_id.eq_ignore_ascii_case(raw))
        })
        .collect();
    match matches.as_slice() {
        [task] => Ok(task),
        [] => Err(format!(
            "Task '{raw}' was not found. Use a task key (list/id), task id, or custom_id (for example KUTUL-5052)."
        )),
        _ => Err(format!(
            "Task key '{raw}' matches more than one task; use the full key (list/id): {}",
            matches
                .iter()
                .map(|task| task.key())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

pub(crate) fn resolve_doc<'a>(engine: &'a Engine, raw: &str) -> Result<&'a Doc, String> {
    let raw = raw.trim();
    engine
        .doc(raw)
        .or_else(|| {
            engine
                .docs()
                .iter()
                .find(|doc| doc.id.eq_ignore_ascii_case(raw) || doc.title.eq_ignore_ascii_case(raw))
        })
        .ok_or_else(|| format!("Doc '{raw}' was not found."))
}

pub(crate) fn list_target(engine: &Engine, raw: &str) -> Result<Option<String>, String> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("inbox") {
        return Ok(None);
    }
    let matches: Vec<&String> = engine
        .lists()
        .iter()
        .filter(|list| {
            list.eq_ignore_ascii_case(raw)
                || maham_engine::list_name(list).eq_ignore_ascii_case(raw)
        })
        .collect();
    match matches.as_slice() {
        [list] => Ok(Some((*list).clone())),
        [] => Err(format!("List '{raw}' was not found.")),
        _ => Err(format!(
            "List name '{raw}' is ambiguous; use the full Space/Folder/List identity."
        )),
    }
}

fn priority_from_str(raw: &str) -> Option<Priority> {
    match raw.to_ascii_lowercase().as_str() {
        "none" | "no priority" => Some(Priority::None),
        "low" => Some(Priority::Low),
        "normal" | "medium" => Some(Priority::Normal),
        "high" => Some(Priority::High),
        "urgent" => Some(Priority::Urgent),
        _ => None,
    }
}

fn parse_priority(raw: &str) -> Result<Priority, String> {
    priority_from_str(raw).ok_or_else(|| format!("Unknown priority '{raw}'."))
}

fn parse_date(raw: &str) -> Result<Option<NaiveDate>, String> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map(Some)
        .map_err(|_| format!("'{raw}' is not a YYYY-MM-DD date."))
}

pub(crate) fn parse_optional_time(value: &Value, key: &str) -> Result<Option<NaiveTime>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let text = value
        .as_str()
        .ok_or_else(|| format!("'{key}' must be an HH:MM time string or null."))?
        .trim();
    if text.is_empty() {
        return Ok(None);
    }
    NaiveTime::parse_from_str(text, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(text, "%H:%M:%S"))
        .map(Some)
        .map_err(|_| format!("'{text}' is not an HH:MM time."))
}

fn parse_date_window(raw: &str) -> Result<maham_engine::search::DateWindow, String> {
    use maham_engine::search::DateWindow;
    match raw.trim().to_ascii_lowercase().as_str() {
        "today" => Ok(DateWindow::Today),
        "tomorrow" => Ok(DateWindow::Tomorrow),
        "overdue" => Ok(DateWindow::Overdue),
        "week" => Ok(DateWindow::Week),
        "month" => Ok(DateWindow::Month),
        "year" => Ok(DateWindow::Year),
        other => Err(format!(
            "Unknown date window '{other}' (use today, tomorrow, overdue, week, month, or year)."
        )),
    }
}

fn singular_kind(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "docs" => "doc".to_owned(),
        "tasks" => "task".to_owned(),
        "lists" => "list".to_owned(),
        "spaces" => "space".to_owned(),
        "goals" => "goal".to_owned(),
        "files" => "file".to_owned(),
        "people" => "person".to_owned(),
        "views" => "view".to_owned(),
        "whiteboards" => "whiteboard".to_owned(),
        other => other.to_owned(),
    }
}

pub(crate) fn string_list(value: &Value) -> Result<Vec<String>, String> {
    let array = value
        .as_array()
        .ok_or_else(|| "Expected an array of strings.".to_owned())?;
    array
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty())
                .ok_or_else(|| "Expected an array of strings.".to_owned())
        })
        .collect()
}

pub(crate) fn field_value(value: &Value) -> Result<FieldValue, String> {
    if let Some(text) = value.as_str() {
        return Ok(FieldValue::Text(text.to_owned()));
    }
    if let Some(number) = value.as_f64() {
        return Ok(FieldValue::Number(number));
    }
    if let Some(flag) = value.as_bool() {
        return Ok(FieldValue::Bool(flag));
    }
    if let Some(array) = value.as_array() {
        let values = array
            .iter()
            .map(|entry| {
                entry
                    .as_str()
                    .map(|text| text.trim().to_owned())
                    .filter(|text| !text.is_empty())
                    .ok_or_else(|| "Expected an array of strings.".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(FieldValue::List(values));
    }
    Err("Field values must be a string, number, boolean, or array of strings.".to_owned())
}

fn resolve_task_keys(engine: &Engine, value: Option<&Value>) -> Result<Vec<TaskKey>, String> {
    let Some(value) = value else {
        return Err("Missing a task key array.".to_owned());
    };
    string_list(value)?
        .iter()
        .map(|raw| resolve_task(engine, raw).map(|task| task.key()))
        .collect()
}

pub(crate) fn resolve_checklist_id(task: &Task, raw: &str) -> Result<String, String> {
    task.checklists
        .iter()
        .find(|checklist| {
            checklist.id.eq_ignore_ascii_case(raw) || checklist.name.eq_ignore_ascii_case(raw)
        })
        .map(|checklist| checklist.id.clone())
        .ok_or_else(|| format!("Checklist '{raw}' was not found on this task."))
}

pub(crate) fn resolve_checklist_item_id(
    task: &Task,
    checklist_id: &str,
    raw: &str,
) -> Result<String, String> {
    let checklist = task
        .checklists
        .iter()
        .find(|checklist| checklist.id == checklist_id)
        .ok_or_else(|| format!("Checklist '{checklist_id}' was not found."))?;
    checklist
        .items
        .iter()
        .find(|item| item.id.eq_ignore_ascii_case(raw) || item.text.eq_ignore_ascii_case(raw))
        .map(|item| item.id.clone())
        .ok_or_else(|| format!("Checklist item '{raw}' was not found."))
}

pub(crate) fn parse_field_kind(raw: &str) -> Result<FieldKind, String> {
    match raw
        .to_ascii_lowercase()
        .replace([' ', '-', '_'], "")
        .as_str()
    {
        "text" => Ok(FieldKind::Text),
        "longtext" | "textarea" => Ok(FieldKind::LongText),
        "number" => Ok(FieldKind::Number),
        "currency" | "money" => Ok(FieldKind::Currency),
        "date" => Ok(FieldKind::Date),
        "select" | "dropdown" => Ok(FieldKind::Select),
        "labels" | "label" => Ok(FieldKind::Labels),
        "checkbox" | "boolean" | "bool" => Ok(FieldKind::Checkbox),
        "email" => Ok(FieldKind::Email),
        "phone" => Ok(FieldKind::Phone),
        "url" | "website" => Ok(FieldKind::Url),
        "rating" => Ok(FieldKind::Rating),
        "progress" => Ok(FieldKind::Progress),
        "location" => Ok(FieldKind::Location),
        "percent" | "percentage" => Ok(FieldKind::Percent),
        "daterange" => Ok(FieldKind::DateRange),
        "people" | "person" => Ok(FieldKind::People),
        "formula" => Ok(FieldKind::Formula),
        "rollup" => Ok(FieldKind::Rollup),
        "relationship" | "relation" => Ok(FieldKind::Relationship),
        _ => Err(format!("Unknown custom field kind '{raw}'.")),
    }
}

pub(crate) fn resolve_goal_id(engine: &Engine, raw: &str) -> Result<String, String> {
    engine
        .goals()
        .iter()
        .find(|goal| goal.id == raw || goal.name.eq_ignore_ascii_case(raw))
        .map(|goal| goal.id.clone())
        .ok_or_else(|| format!("Goal '{raw}' was not found."))
}

pub(crate) fn parse_optional_date(value: &Value, key: &str) -> Result<Option<NaiveDate>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let text = value
        .as_str()
        .ok_or_else(|| format!("'{key}' must be a YYYY-MM-DD string or null."))?;
    parse_date(text)
}

pub(crate) fn optional_string<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(crate) fn required_string<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    optional_string(args, key).ok_or_else(|| format!("Missing '{key}'."))
}

fn ok_response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_response(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir() -> tempfile::TempDir {
        let base =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/mcp-test-tmp");
        std::fs::create_dir_all(&base).expect("create mcp temp directory");
        tempfile::Builder::new()
            .prefix("maham-mcp-")
            .tempdir_in(&base)
            .expect("create mcp tempdir")
    }

    #[test]
    fn tool_list_covers_core_workflows() {
        let names: Vec<String> = tool_definitions()
            .into_iter()
            .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
            .collect();
        for expected in [
            "workspace_summary",
            "tasks_list",
            "task_get",
            "task_create",
            "task_update",
            "task_set_status",
            "task_move",
            "task_comment",
            "task_set_field",
            "task_set_dependencies",
            "task_set_related",
            "task_time_start",
            "task_time_stop",
            "task_time_add",
            "task_checklist_add",
            "task_checklist_item_add",
            "task_checklist_item_done",
            "goals_list",
            "goal_create",
            "goal_update",
            "views_list",
            "fields_list",
            "field_add",
            "field_delete",
            "search",
            "docs_list",
            "doc_get",
        ] {
            assert!(names.iter().any(|name| name == expected), "{expected}");
        }
    }

    #[test]
    fn workspace_errors_are_reported_per_tool() {
        let mut server = Server::new(None);
        let error = server
            .call_tool("workspace_summary", &json!({}))
            .unwrap_err();
        assert!(error.contains("No workspace"));
    }

    #[test]
    fn tools_create_update_and_read_a_task() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));
        let created = server
            .call_tool(
                "task_create",
                &json!({
                    "title": "MCP task",
                    "priority": "high",
                    "rank": 12.5,
                    "due_date": "2026-12-19",
                    "description": "Created through MCP."
                }),
            )
            .unwrap();
        let key = created["task"]["key"].as_str().unwrap().to_owned();
        assert_eq!(created["task"]["priority"], "high");
        assert_eq!(created["task"]["rank"], 12.5);

        let updated = server
            .call_tool(
                "task_update",
                &json!({
                    "key": key,
                    "status": "in_progress",
                    "tags": ["agent"],
                    "task_type": "bug",
                    "watchers": ["Sikka"],
                    "time_estimate": 3600,
                    "rank": 7
                }),
            )
            .unwrap();
        assert_eq!(updated["task"]["status"], "in_progress");
        assert_eq!(updated["task"]["tags"][0], "agent");
        assert_eq!(updated["task"]["task_type"], "bug");
        assert_eq!(updated["task"]["watchers"][0], "Sikka");
        assert_eq!(updated["task"]["time_estimate"], 3600);
        assert_eq!(updated["task"]["rank"], 7.0);

        let fetched = server
            .call_tool("task_get", &json!({ "key": key }))
            .unwrap();
        assert_eq!(fetched["task"]["title"], "MCP task");
        assert_eq!(fetched["task"]["body"], "Created through MCP.");
        assert_eq!(fetched["task"]["rank"], 7.0);

        let custom_id = fetched["task"]["custom_id"].as_str().unwrap().to_owned();
        assert!(!custom_id.is_empty());
        for tool in ["task_get", "task_update"] {
            let args = if tool == "task_get" {
                json!({ "key": custom_id })
            } else {
                json!({ "key": custom_id, "rank": 8 })
            };
            let result = server.call_tool(tool, &args).unwrap();
            assert_eq!(result["task"]["key"], key, "{tool} by custom_id");
        }
        let commented = server
            .call_tool(
                "task_comment",
                &json!({ "key": custom_id, "body": "comment by custom id" }),
            )
            .unwrap();
        assert_eq!(commented["key"], key);

        let searched = server
            .call_tool("search", &json!({ "query": "MCP task" }))
            .unwrap();
        assert!(searched["count"].as_u64().unwrap() >= 1);
    }

    #[test]
    fn task_update_resolves_short_custom_id_full_id_and_rejects_unknown() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));
        let created = server
            .call_tool(
                "task_create",
                &json!({ "title": "Resolve me", "priority": "high" }),
            )
            .unwrap();
        let key = created["task"]["key"].as_str().unwrap().to_owned();
        let custom_id = created["task"]["custom_id"].as_str().unwrap().to_owned();
        assert!(!custom_id.is_empty(), "task has a short custom_id");
        assert_ne!(custom_id, key, "custom_id is the short PREFIX-NNN id");

        // 1. Short custom_id resolves in the write path.
        let by_short = server
            .call_tool(
                "task_update",
                &json!({ "key": custom_id, "assignees": ["Kutul"] }),
            )
            .unwrap();
        assert_eq!(by_short["task"]["key"], key, "short custom_id update");
        assert_eq!(by_short["task"]["assignees"][0], "Kutul");

        // The change is persisted in the task file on disk.
        fn find_file(dir: &std::path::Path, needle: &str) -> Option<String> {
            for entry in std::fs::read_dir(dir).ok()? {
                let path = entry.ok()?.path();
                if path.is_dir() {
                    if let Some(found) = find_file(&path, needle) {
                        return Some(found);
                    }
                } else if path.extension().map(|e| e == "md").unwrap_or(false) {
                    let text = std::fs::read_to_string(&path).ok()?;
                    if text.contains(needle) {
                        return Some(text);
                    }
                }
            }
            None
        }
        let on_disk = find_file(dir.path(), &custom_id).expect("task file on disk");
        assert!(
            on_disk.contains("Kutul"),
            "assignee written to the task file:\n{on_disk}"
        );

        // 2. Full (long) id still resolves.
        let by_full = server
            .call_tool("task_update", &json!({ "key": key, "rank": 3 }))
            .unwrap();
        assert_eq!(by_full["task"]["key"], key);
        assert_eq!(by_full["task"]["rank"], 3.0);

        // 3. Unknown keys still error clearly — no silent no-op.
        for bogus in ["MAHAMAPP-999999", "no-such-task-key"] {
            let err = server
                .call_tool("task_update", &json!({ "key": bogus, "rank": 1 }))
                .unwrap_err();
            assert!(err.contains("was not found"), "{bogus}: {err}");
        }
    }

    #[test]
    fn tools_cover_fields_checklists_dependencies_and_time() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));

        let field = server
            .call_tool("field_add", &json!({ "name": "Effort", "kind": "number" }))
            .unwrap();
        let field_id = field["field"]["id"].as_str().unwrap().to_owned();
        assert_eq!(field["field"]["kind"], "Number");

        let first = server
            .call_tool("task_create", &json!({ "title": "First task" }))
            .unwrap();
        let first_key = first["task"]["key"].as_str().unwrap().to_owned();
        let second = server
            .call_tool("task_create", &json!({ "title": "Second task" }))
            .unwrap();
        let second_key = second["task"]["key"].as_str().unwrap().to_owned();

        let with_field = server
            .call_tool(
                "task_set_field",
                &json!({ "key": first_key, "field": field_id, "value": 8 }),
            )
            .unwrap();
        assert_eq!(with_field["task"]["fields"][&field_id], 8.0);

        let checklist = server
            .call_tool(
                "task_checklist_add",
                &json!({ "key": first_key, "name": "Launch" }),
            )
            .unwrap();
        let checklist_id = checklist["checklist"]["id"].as_str().unwrap().to_owned();
        let item = server
            .call_tool(
                "task_checklist_item_add",
                &json!({ "key": first_key, "checklist": "Launch", "text": "Write the post" }),
            )
            .unwrap();
        assert_eq!(item["item"]["done"], false);

        let done = server
            .call_tool(
                "task_checklist_item_done",
                &json!({ "key": first_key, "checklist": checklist_id, "item": "Write the post" }),
            )
            .unwrap();
        assert_eq!(done["task"]["checklists"][0]["items"][0]["done"], true);

        let dependencies = server
            .call_tool(
                "task_set_dependencies",
                &json!({ "key": first_key, "waiting_on": [second_key] }),
            )
            .unwrap();
        assert_eq!(dependencies["task"]["waiting_on"][0], second_key);

        server
            .call_tool("task_time_start", &json!({ "key": first_key }))
            .unwrap();
        let timed = server
            .call_tool("task_time_stop", &json!({ "key": first_key }))
            .unwrap();
        assert_eq!(timed["task"]["time_entries"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn tools_manage_goals_and_views() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));

        let goal = server
            .call_tool(
                "goal_create",
                &json!({ "name": "Ship Maham", "description": "Local-first" }),
            )
            .unwrap();
        let id = goal["goal"]["id"].as_str().unwrap().to_owned();
        let updated = server
            .call_tool(
                "goal_update",
                &json!({ "id": id, "due_date": "2026-12-31" }),
            )
            .unwrap();
        assert_eq!(updated["goal"]["due_date"], "2026-12-31");

        let goals = server.call_tool("goals_list", &json!({})).unwrap();
        assert_eq!(goals["count"], 1);

        let views = server.call_tool("views_list", &json!({})).unwrap();
        assert!(views["count"].as_u64().unwrap() >= 1);

        let fields = server.call_tool("fields_list", &json!({})).unwrap();
        assert_eq!(fields["count"], 0);
    }

    #[test]
    fn resources_read_the_workspace_summary() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));
        let response = server.resources_read(json!(1), &json!({ "uri": "maham://workspace" }));
        assert_eq!(
            response["result"]["contents"][0]["uri"],
            "maham://workspace"
        );
        assert!(response["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("counts"));
    }

    fn call(server: &mut Server, name: &str, args: Value) -> Value {
        server
            .call_tool(name, &args)
            .unwrap_or_else(|error| panic!("{name} failed: {error}"))
    }

    #[test]
    fn tool_list_has_unique_names_and_covers_extended_surface() {
        let defs = tool_definitions();
        let mut names = std::collections::BTreeSet::new();
        for def in &defs {
            let name = def["name"].as_str().expect("tool name");
            assert!(names.insert(name.to_owned()), "duplicate tool {name}");
            assert_eq!(def["inputSchema"]["type"], "object", "{name}");
            assert!(def["description"]
                .as_str()
                .is_some_and(|text| !text.is_empty()));
        }
        for expected in [
            "space_create",
            "folder_create",
            "list_create",
            "list_move",
            "statuses_list",
            "status_add",
            "task_types_list",
            "people_list",
            "tasks_create",
            "tasks_update",
            "task_set_parent",
            "task_checklist_rename",
            "task_comment_update",
            "task_time_update",
            "task_attach_bytes",
            "doc_create",
            "doc_update",
            "doc_comment_add",
            "doc_versions_list",
            "goal_target_add",
            "trash_list",
            "task_restore",
            "import_tasks",
            "backup_create",
            "sprints_list",
        ] {
            assert!(names.contains(expected), "missing tool {expected}");
        }
        assert!(
            names.len() >= 150,
            "expected 150+ tools, got {}",
            names.len()
        );
    }

    #[test]
    fn structure_tools_build_hierarchy_and_move_tasks_across_keys() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));

        call(&mut server, "space_create", json!({ "name": "Work" }));
        call(
            &mut server,
            "folder_create",
            json!({ "space": "Work", "name": "Website" }),
        );
        let created = call(
            &mut server,
            "list_create",
            json!({ "space": "Work", "folder": "Website", "name": "Design" }),
        );
        assert_eq!(created["list"]["identity"], "Work/Website/Design");

        let task = call(&mut server, "task_create", json!({ "title": "Inbox task" }));
        let original_key = task["task"]["key"].as_str().unwrap().to_owned();
        assert!(!original_key.contains('/'));

        let moved = call(
            &mut server,
            "task_move",
            json!({ "key": original_key, "list": "Work/Website/Design" }),
        );
        let new_key = moved["key"].as_str().unwrap().to_owned();
        assert!(new_key.starts_with("Work/Website/Design/"));
        assert_eq!(moved["task"]["key"], new_key);
        assert_eq!(moved["task"]["list"], "Work/Website/Design");

        let listed = call(&mut server, "lists_list", json!({}));
        assert_eq!(listed["count"], 1);
        assert_eq!(listed["lists"][0]["tasks"], 1);

        let duplicated = call(
            &mut server,
            "list_duplicate",
            json!({ "list": "Work/Website/Design" }),
        );
        assert!(duplicated["notice"].as_str().is_some());
        assert_eq!(duplicated["lists"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn bulk_subtask_checklist_comment_time_and_attachment_tools() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));

        let field = call(
            &mut server,
            "field_add",
            json!({ "name": "Effort", "kind": "number" }),
        );
        let field_id = field["field"]["id"].as_str().unwrap().to_owned();

        let bulk = call(
            &mut server,
            "tasks_create",
            json!({
                "tasks": [
                    { "title": "One", "priority": "low", "fields": { "Effort": 3 } },
                    { "title": "Two" },
                    "bad entry",
                    { "title": "" }
                ]
            }),
        );
        assert_eq!(bulk["created_count"], 2);
        assert_eq!(bulk["failed_count"], 2);
        let first_key = bulk["created"][0]["key"].as_str().unwrap().to_owned();
        let second_key = bulk["created"][1]["key"].as_str().unwrap().to_owned();
        assert_eq!(bulk["created"][0]["fields"][&field_id], 3.0);

        let updated = call(
            &mut server,
            "tasks_update",
            json!({
                "keys": [first_key, second_key],
                "priority": "high",
                "status": "in_progress",
                "tags": ["migrated"]
            }),
        );
        assert_eq!(updated["count"], 2);
        assert_eq!(updated["updated"][0]["priority"], "high");

        let subtask = call(
            &mut server,
            "task_create",
            json!({ "title": "Child", "parent": first_key }),
        );
        let subtask_key = subtask["task"]["key"].as_str().unwrap().to_owned();
        assert_eq!(subtask["task"]["parent"], first_key);
        let fetched = call(&mut server, "task_get", json!({ "key": first_key }));
        assert_eq!(fetched["subtask_count"], 1);
        let detached = call(
            &mut server,
            "task_set_parent",
            json!({ "key": subtask_key, "parent": null }),
        );
        assert!(detached["task"]["parent"].is_null());

        call(
            &mut server,
            "task_checklist_add",
            json!({ "key": first_key, "name": "Launch" }),
        );
        call(
            &mut server,
            "task_checklist_item_add",
            json!({ "key": first_key, "checklist": "Launch", "text": "Ship it" }),
        );
        let renamed = call(
            &mut server,
            "task_checklist_item_rename",
            json!({ "key": first_key, "checklist": "Launch", "item": "Ship it", "text": "Ship the release" }),
        );
        assert_eq!(
            renamed["task"]["checklists"][0]["items"][0]["text"],
            "Ship the release"
        );
        let assigned = call(
            &mut server,
            "task_checklist_item_assign",
            json!({ "key": first_key, "checklist": "Launch", "item": "Ship the release", "assignee": "Dana" }),
        );
        assert_eq!(
            assigned["task"]["checklists"][0]["items"][0]["assignee"],
            "Dana"
        );
        let converted = call(
            &mut server,
            "task_checklist_item_to_subtask",
            json!({ "key": first_key, "checklist": "Launch", "item": "Ship the release" }),
        );
        assert!(converted["key"].as_str().is_some());
        assert_eq!(
            converted["task"]["checklists"][0]["items"]
                .as_array()
                .unwrap()
                .len(),
            0
        );

        let commented = call(
            &mut server,
            "task_comment",
            json!({ "key": first_key, "body": "First comment" }),
        );
        let comment_id = call(&mut server, "task_get", json!({ "key": first_key }))["task"]
            ["comments"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(commented["key"], first_key);
        let edited = call(
            &mut server,
            "task_comment_update",
            json!({ "key": first_key, "comment": comment_id, "body": "Edited comment" }),
        );
        assert_eq!(edited["task"]["comments"][0]["body"], "Edited comment");
        let reply = call(
            &mut server,
            "task_comment_reply",
            json!({ "key": first_key, "parent": comment_id, "body": "A reply" }),
        );
        assert_eq!(reply["task"]["comment_count"], 2);
        let resolved = call(
            &mut server,
            "task_comment_resolve",
            json!({ "key": first_key, "comment": comment_id }),
        );
        assert_eq!(resolved["task"]["comments"][0]["resolved"], true);

        call(
            &mut server,
            "task_time_add",
            json!({ "key": first_key, "duration": 600, "description": "work" }),
        );
        let entry_id = call(&mut server, "task_get", json!({ "key": first_key }))["task"]
            ["time_entries"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let time_updated = call(
            &mut server,
            "task_time_update",
            json!({ "key": first_key, "entry": entry_id, "duration": 900, "description": "edited" }),
        );
        assert_eq!(time_updated["task"]["time_entries"][0]["duration"], 900);
        assert_eq!(
            time_updated["task"]["time_entries"][0]["description"],
            "edited"
        );
        let time_deleted = call(
            &mut server,
            "task_time_delete",
            json!({ "key": first_key, "entry": entry_id }),
        );
        assert_eq!(
            time_deleted["task"]["time_entries"]
                .as_array()
                .unwrap()
                .len(),
            0
        );

        let attached = call(
            &mut server,
            "task_attach_bytes",
            json!({ "key": first_key, "name": "note.txt", "content_base64": "aGVsbG8=" }),
        );
        assert_eq!(attached["task"]["attachment_count"], 1);
        assert_eq!(attached["task"]["attachments"][0]["name"], "note.txt");
        let removed = call(
            &mut server,
            "task_attachment_remove",
            json!({ "key": first_key, "attachment": "note.txt" }),
        );
        assert_eq!(removed["task"]["attachment_count"], 0);
    }

    #[test]
    fn docs_write_comments_and_templates() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));

        let created = call(
            &mut server,
            "doc_create",
            json!({
                "title": "Runbook",
                "body": "# Runbook\n",
                "tags": ["ops"],
                "wiki": true
            }),
        );
        let doc_id = created["doc"]["id"].as_str().unwrap().to_owned();
        assert_eq!(created["doc"]["wiki"], true);
        assert_eq!(created["doc"]["body"], "# Runbook\n");

        let updated = call(
            &mut server,
            "doc_update",
            json!({ "id": doc_id, "body": "Updated body", "kind": "notepad" }),
        );
        assert_eq!(updated["doc"]["body"], "Updated body");
        assert_eq!(updated["doc"]["kind"], "notepad");

        let commented = call(
            &mut server,
            "doc_comment_add",
            json!({ "doc": doc_id, "body": "Please review" }),
        );
        let comment_id = commented["doc"]["comments"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let edited = call(
            &mut server,
            "doc_comment_update",
            json!({ "doc": doc_id, "comment": comment_id, "body": "Reviewed" }),
        );
        assert_eq!(edited["doc"]["comments"][0]["body"], "Reviewed");
        let deleted_comment = call(
            &mut server,
            "doc_comment_delete",
            json!({ "doc": doc_id, "comment": comment_id }),
        );
        assert_eq!(deleted_comment["doc"]["comment_count"], 0);

        let duplicated = call(&mut server, "doc_duplicate", json!({ "id": doc_id }));
        let copy_id = duplicated["doc"]["id"].as_str().unwrap().to_owned();
        let archived = call(
            &mut server,
            "doc_archive",
            json!({ "id": copy_id, "archived": true }),
        );
        assert_eq!(archived["doc"]["archived"], true);
        let listed = call(&mut server, "docs_list", json!({}));
        assert_eq!(listed["count"], 1);
        let listed_all = call(
            &mut server,
            "docs_list",
            json!({ "include_archived": true }),
        );
        assert_eq!(listed_all["count"], 2);

        call(
            &mut server,
            "doc_template_save",
            json!({ "doc": doc_id, "name": "Runbook template" }),
        );
        let templates = call(&mut server, "doc_templates_list", json!({}));
        assert_eq!(templates["count"], 1);
        let from_template = call(
            &mut server,
            "doc_template_create",
            json!({ "template": "Runbook template" }),
        );
        assert_eq!(from_template["doc"]["body"], "Updated body");

        let deleted = call(&mut server, "doc_delete", json!({ "id": copy_id }));
        assert_eq!(deleted["deleted"], copy_id);
    }

    #[test]
    fn catalogues_statuses_types_tags_people() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));

        let added = call(
            &mut server,
            "status_add",
            json!({ "name": "Review", "kind": "in_progress", "color": "#123456" }),
        );
        assert_eq!(added["status"]["name"], "Review");
        assert_eq!(added["status"]["kind"], "in_progress");
        let listed = call(&mut server, "statuses_list", json!({}));
        assert!(listed["statuses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|status| status["name"] == "Review"));
        call(
            &mut server,
            "status_update",
            json!({ "id": "review", "name": "In review" }),
        );
        let deleted = call(&mut server, "status_delete", json!({ "id": "review" }));
        assert_eq!(deleted["deleted"], "review");

        let type_added = call(
            &mut server,
            "task_type_add",
            json!({ "name": "Incident", "color": "#FF0000", "icon": "flag" }),
        );
        assert_eq!(type_added["task_type"]["name"], "Incident");
        let types = call(&mut server, "task_types_list", json!({}));
        assert!(types["task_types"]
            .as_array()
            .unwrap()
            .iter()
            .any(|kind| kind["id"] == "incident"));
        call(
            &mut server,
            "task_type_update",
            json!({ "id": "incident", "name": "Outage" }),
        );
        let type_deleted = call(&mut server, "task_type_delete", json!({ "id": "outage" }));
        assert_eq!(type_deleted["deleted"], "incident");

        let person = call(
            &mut server,
            "person_add",
            json!({ "name": "Dana", "email": "dana@example.com" }),
        );
        let person_id = person["person"]["id"].as_str().unwrap().to_owned();
        call(
            &mut server,
            "person_update",
            json!({ "id": person_id, "title": "Designer" }),
        );
        let people = call(&mut server, "people_list", json!({}));
        assert!(people["people"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["name"] == "Dana" && entry["title"] == "Designer"));

        call(
            &mut server,
            "task_create",
            json!({ "title": "Tagged", "tags": ["old-tag"] }),
        );
        call(
            &mut server,
            "tag_rename",
            json!({ "from": "old-tag", "to": "new-tag" }),
        );
        let tags = call(&mut server, "tags_list", json!({}));
        assert!(tags["tags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tag| tag["name"] == "new-tag" && tag["tasks"] == 1));
        call(&mut server, "tag_delete", json!({ "tag": "new-tag" }));
        let tags_after = call(&mut server, "tags_list", json!({}));
        assert_eq!(tags_after["count"], 0);

        let deleted_person = call(&mut server, "person_delete", json!({ "id": person_id }));
        assert_eq!(deleted_person["deleted"], person_id);
    }

    #[test]
    fn server_treats_files_as_source_of_truth_and_shares_the_workspace() {
        let dir = tempdir();
        let tasks_dir = dir.path().join("tasks");
        std::fs::create_dir_all(&tasks_dir).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let lock_path = tasks_dir.join(".maham-lock");
        let lock_contents = format!("999999 {now}\n");
        std::fs::write(&lock_path, &lock_contents).unwrap();

        let mut server = Server::new(Some(dir.path().to_path_buf()));
        let created = call(&mut server, "task_create", json!({ "title": "From MCP" }));
        assert!(created["task"]["key"].is_string());
        // The MCP server uses the shared store, so the desktop lock is untouched.
        assert_eq!(std::fs::read_to_string(&lock_path).unwrap(), lock_contents);

        // A second MCP server instance sees the task written by the first.
        let mut other = Server::new(Some(dir.path().to_path_buf()));
        let listed = call(&mut other, "tasks_list", json!({}));
        assert_eq!(listed["count"], 1);
        assert_eq!(listed["tasks"][0]["title"], "From MCP");
    }

    #[test]
    fn trash_goals_import_backup_and_export() {
        let dir = tempdir();
        let mut server = Server::new(Some(dir.path().to_path_buf()));

        let created = call(&mut server, "task_create", json!({ "title": "Temporary" }));
        let key = created["task"]["key"].as_str().unwrap().to_owned();
        call(
            &mut server,
            "task_delete",
            json!({ "key": key, "confirm": true }),
        );
        let trash = call(&mut server, "trash_list", json!({}));
        assert_eq!(trash["count"], 1);
        let trash_id = trash["entries"][0]["id"].as_str().unwrap().to_owned();
        let restored = call(&mut server, "task_restore", json!({ "trash_id": trash_id }));
        assert!(restored["key"].as_str().is_some());
        let fetched = call(
            &mut server,
            "task_get",
            json!({ "key": restored["key"].as_str().unwrap() }),
        );
        assert_eq!(fetched["task"]["title"], "Temporary");

        let goal = call(
            &mut server,
            "goal_create",
            json!({ "name": "Ship it", "description": "Q4", "due_date": "2026-12-31" }),
        );
        let goal_id = goal["goal"]["id"].as_str().unwrap().to_owned();
        assert_eq!(goal["goal"]["due_date"], "2026-12-31");
        let with_target = call(
            &mut server,
            "goal_target_add",
            json!({ "goal": goal_id, "name": "Customers", "target": 100 }),
        );
        assert_eq!(with_target["goal"]["targets"].as_array().unwrap().len(), 1);
        let target = call(
            &mut server,
            "goal_target_update",
            json!({ "goal": goal_id, "target": "Customers", "current": 25, "unit": "accounts" }),
        );
        assert_eq!(target["goal"]["targets"][0]["unit"], "accounts");
        assert_eq!(target["goal"]["targets"][0]["current"], 25.0);
        let updated_goal = call(
            &mut server,
            "goal_update_add",
            json!({ "goal": goal_id, "text": "Halfway there" }),
        );
        assert_eq!(updated_goal["goal"]["updates"].as_array().unwrap().len(), 1);

        let clickup = json!({
            "spaces": [{
                "name": "Engineering",
                "folders": [{
                    "name": "Platform",
                    "lists": [{
                        "name": "Sprint 1",
                        "tasks": [{
                            "name": "Fix login",
                            "status": { "status": "in progress" },
                            "priority": 2,
                            "assignees": [{ "username": "dana" }],
                            "tags": [{ "name": "bug" }],
                            "due_date": "1798761600000",
                            "text_content": "Details here"
                        }]
                    }]
                }]
            }]
        });
        let imported = call(
            &mut server,
            "import_tasks",
            json!({ "content": clickup.to_string(), "format": "json" }),
        );
        assert!(imported["notice"]
            .as_str()
            .unwrap()
            .contains("Imported 1 task"));
        let migrated = call(
            &mut server,
            "tasks_list",
            json!({ "list": "Engineering/Platform/Sprint 1" }),
        );
        assert_eq!(migrated["count"], 1);
        assert_eq!(migrated["tasks"][0]["title"], "Fix login");
        assert_eq!(migrated["tasks"][0]["priority"], "high");
        assert_eq!(migrated["tasks"][0]["assignees"][0], "dana");
        assert_eq!(migrated["tasks"][0]["tags"][0], "bug");

        let filtered = call(
            &mut server,
            "tasks_list",
            json!({ "tag": "bug", "priority": "high", "sort": "priority" }),
        );
        assert_eq!(filtered["count"], 1);
        assert_eq!(filtered["has_more"], false);

        let backup = call(&mut server, "backup_create", json!({}));
        assert!(backup["notice"].as_str().unwrap().contains("Backup"));
        let backups = call(&mut server, "backups_list", json!({}));
        assert_eq!(backups["count"], 1);

        let export_dir = dir.path().join("exports");
        let exported = call(
            &mut server,
            "export_tasks",
            json!({ "destination": export_dir.display().to_string(), "format": "json" }),
        );
        assert!(exported["notice"].as_str().unwrap().contains("Exported"));
        assert!(std::fs::read_dir(&export_dir).unwrap().count() >= 1);

        let deleted_goal = call(&mut server, "goal_delete", json!({ "id": goal_id }));
        assert_eq!(deleted_goal["deleted"], goal_id);
    }
}
