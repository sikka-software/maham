//! Minimal Model Context Protocol server over stdio.
//!
//! The server is deliberately a thin adapter over `maham-engine`: every write
//! goes through `Engine::execute`, no file is edited directly, and stdout is
//! reserved for JSON-RPC messages. Diagnostics go to stderr.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use chrono::NaiveDate;
use maham_engine::{Command, Engine, Priority, SearchFilters, Task, TaskPatch};
use serde_json::{json, Value};

pub struct Server {
    engine: Engine,
    workspace_error: Option<String>,
}

impl Server {
    pub fn new(root: Option<PathBuf>) -> Self {
        let mut engine = Engine::new();
        let workspace_error = match root {
            Some(root) => engine
                .execute(Command::OpenWorkspace { path: root })
                .err()
                .map(|error| error.to_string()),
            None => Some(
                "No workspace found. Pass --workspace <path> or set MAHAM_WORKSPACE.".to_owned(),
            ),
        };
        Self {
            engine,
            workspace_error,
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
                "tools": {},
                "resources": {}
            },
            "serverInfo": {
                "name": "maham",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": "Local-first Maham task manager. All reads and writes stay on this machine and go through the Maham engine."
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
        match self.call_tool(name, &arguments) {
            Ok(value) => ok_response(
                id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string())
                    }],
                    "isError": false
                }),
            ),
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
            "search" => self.search(args),
            "docs_list" => self.docs_list(),
            "doc_get" => self.doc_get(args),
            other => Err(format!("Unknown tool: {other}")),
        }
    }

    fn engine(&self) -> Result<&Engine, String> {
        if let Some(error) = &self.workspace_error {
            return Err(error.clone());
        }
        Ok(&self.engine)
    }

    fn engine_mut(&mut self) -> Result<&mut Engine, String> {
        if let Some(error) = &self.workspace_error {
            return Err(error.clone());
        }
        Ok(&mut self.engine)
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
            .list_summaries()
            .into_iter()
            .map(|(identity, count)| {
                json!({
                    "identity": identity,
                    "name": maham_engine::list_name(&identity),
                    "space": maham_engine::list_space(&identity),
                    "folder": maham_engine::list_folder(&identity),
                    "subfolder": maham_engine::list_subfolder(&identity),
                    "tasks": count
                })
            })
            .collect();
        Ok(json!({ "lists": lists, "count": lists.len() }))
    }

    fn tasks_list(&self, args: &Value) -> Result<Value, String> {
        let engine = self.engine()?;
        let list_filter = optional_string(args, "list");
        let status_filter = optional_string(args, "status");
        let assignee_filter = optional_string(args, "assignee");
        let query = optional_string(args, "query").map(|query| query.to_lowercase());
        let include_archived = args
            .get("include_archived")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(50)
            .clamp(1, 500) as usize;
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
                query.as_deref().is_none_or(|query| {
                    task.title.to_lowercase().contains(query)
                        || task.body.to_lowercase().contains(query)
                })
            })
            .collect();
        tasks.sort_by_key(|task| task.due_date);
        let total = tasks.len();
        tasks.truncate(limit);
        Ok(json!({
            "tasks": tasks.iter().map(|task| task_summary(task)).collect::<Vec<_>>(),
            "count": tasks.len(),
            "total": total
        }))
    }

    fn task_get(&self, args: &Value) -> Result<Value, String> {
        let engine = self.engine()?;
        let key = required_string(args, "key")?;
        let task = resolve_task(engine, key)?;
        Ok(json!({ "task": task_detail(task) }))
    }

    fn task_create(&mut self, args: &Value) -> Result<Value, String> {
        let title = required_string(args, "title")?.trim().to_owned();
        if title.is_empty() {
            return Err("A task title cannot be empty.".to_owned());
        }
        let list_raw = optional_string(args, "list");
        let list = match list_raw {
            Some(raw) => list_target(self.engine()?, raw)?,
            None => None,
        };
        let (patch, status_requested) = self.task_patch_from_args(args, list.as_deref())?;
        let outcome = self
            .engine_mut()?
            .execute(Command::CreateTask { title, list })
            .map_err(|error| error.to_string())?;
        let key = outcome
            .task
            .ok_or_else(|| "The engine did not report the created task.".to_owned())?;
        if !patch.is_empty() {
            self.engine_mut()?
                .execute(Command::UpdateTask {
                    key: key.clone(),
                    patch,
                })
                .map_err(|error| error.to_string())?;
        }
        if status_requested {
            // The patch already carried the resolved status id.
        }
        let task = self
            .engine()?
            .task(&key)
            .ok_or_else(|| format!("Created task '{key}' could not be reloaded."))?;
        Ok(json!({ "task": task_detail(task), "notice": outcome.notice }))
    }

    fn task_update(&mut self, args: &Value) -> Result<Value, String> {
        let key_raw = required_string(args, "key")?.to_owned();
        let task = resolve_task(self.engine()?, &key_raw)?;
        let key = task.key();
        let list = task.list.clone();
        let (patch, _) = self.task_patch_from_args(args, list.as_deref())?;
        if patch.is_empty() {
            return Err("Nothing to update. Pass at least one field.".to_owned());
        }
        let outcome = self
            .engine_mut()?
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch,
            })
            .map_err(|error| error.to_string())?;
        let task = self
            .engine()?
            .task(&key)
            .ok_or_else(|| format!("Updated task '{key}' could not be reloaded."))?;
        Ok(json!({ "task": task_detail(task), "notice": outcome.notice }))
    }

    fn task_patch_from_args(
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
        if let Some(raw) = optional_string(args, "priority") {
            patch.priority = Some(parse_priority(raw)?);
        }
        if let Some(raw) = optional_string(args, "due_date") {
            patch.due_date = Some(parse_date(raw)?);
        }
        if let Some(raw) = optional_string(args, "start_date") {
            patch.start_date = Some(parse_date(raw)?);
        }
        if let Some(tags) = args.get("tags") {
            patch.tags = Some(string_list(tags)?);
        }
        if let Some(assignees) = args.get("assignees") {
            patch.assignees = Some(string_list(assignees)?);
        }
        if let Some(body) = optional_string(args, "description") {
            patch.body = Some(body.to_owned());
        }
        if let Some(title) = optional_string(args, "title") {
            patch.title = Some(title.to_owned());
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
        self.engine_mut()?
            .execute(Command::MoveTaskToList {
                key: key.clone(),
                list,
            })
            .map_err(|error| error.to_string())?;
        let task = self.engine()?.task(&key).ok_or("Task disappeared")?;
        Ok(json!({ "task": task_detail(task) }))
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

    fn search(&self, args: &Value) -> Result<Value, String> {
        let query = required_string(args, "query")?;
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(30)
            .clamp(1, 200) as usize;
        let results = self
            .engine()?
            .search_filtered(query, &SearchFilters::default(), limit);
        let hits: Vec<Value> = results
            .hits
            .iter()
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

    fn docs_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let docs: Vec<Value> = engine
            .docs()
            .iter()
            .filter(|doc| !doc.archived)
            .map(|doc| {
                json!({
                    "id": doc.id,
                    "title": doc.title,
                    "location": doc.location,
                    "tags": doc.tags,
                    "wiki": doc.wiki,
                    "updated_at": doc.updated_at.to_rfc3339()
                })
            })
            .collect();
        Ok(json!({ "docs": docs, "count": docs.len() }))
    }

    fn doc_get(&self, args: &Value) -> Result<Value, String> {
        let engine = self.engine()?;
        let raw = required_string(args, "id")?;
        let doc = engine
            .docs()
            .iter()
            .find(|doc| doc.id == raw || doc.title.eq_ignore_ascii_case(raw))
            .ok_or_else(|| format!("Doc '{raw}' was not found."))?;
        Ok(json!({
            "doc": {
                "id": doc.id,
                "title": doc.title,
                "location": doc.location,
                "tags": doc.tags,
                "wiki": doc.wiki,
                "archived": doc.archived,
                "updated_at": doc.updated_at.to_rfc3339(),
                "body": doc.body
            }
        }))
    }

    fn resources_list(&self) -> Value {
        json!({
            "resources": [
                { "uri": "maham://workspace", "name": "Workspace summary", "mimeType": "application/json" },
                { "uri": "maham://docs", "name": "Docs", "mimeType": "application/json" }
            ]
        })
    }

    fn resources_read(&self, id: Value, params: &Value) -> Value {
        let Some(uri) = params.get("uri").and_then(Value::as_str) else {
            return error_response(id, -32602, "resources/read needs a uri".to_owned());
        };
        let result = match uri {
            "maham://workspace" => self.workspace_summary(),
            "maham://docs" => self.docs_list(),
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
    vec![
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
            "List tasks, optionally filtered by list, status, assignee, or text.",
            json!({
                "type": "object",
                "properties": {
                    "list": { "type": "string", "description": "List identity or name." },
                    "status": { "type": "string" },
                    "assignee": { "type": "string" },
                    "query": { "type": "string" },
                    "include_archived": { "type": "boolean", "default": false },
                    "limit": { "type": "integer", "default": 50, "minimum": 1, "maximum": 500 }
                },
                "additionalProperties": false
            }),
            true,
        ),
        tool(
            "task_get",
            "Read one task by key or id.",
            json!({
                "type": "object",
                "properties": { "key": { "type": "string" } },
                "required": ["key"],
                "additionalProperties": false
            }),
            true,
        ),
        tool(
            "task_create",
            "Create a task.",
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "list": { "type": "string" },
                    "status": { "type": "string" },
                    "priority": { "type": "string", "enum": ["none", "low", "normal", "high", "urgent"] },
                    "due_date": { "type": "string", "description": "YYYY-MM-DD" },
                    "start_date": { "type": "string", "description": "YYYY-MM-DD" },
                    "description": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "assignees": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["title"],
                "additionalProperties": false
            }),
            false,
        ),
        tool(
            "task_update",
            "Update task fields by key or id.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
                    "title": { "type": "string" },
                    "status": { "type": "string" },
                    "priority": { "type": "string", "enum": ["none", "low", "normal", "high", "urgent"] },
                    "due_date": { "type": "string", "description": "YYYY-MM-DD" },
                    "start_date": { "type": "string", "description": "YYYY-MM-DD" },
                    "description": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "assignees": { "type": "array", "items": { "type": "string" } }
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
            "Append a comment to a task.",
            json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string" },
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
            "search",
            "Search tasks, Docs, Lists, Spaces, Goals, and files.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "default": 30, "minimum": 1, "maximum": 200 }
                },
                "required": ["query"],
                "additionalProperties": false
            }),
            true,
        ),
        tool(
            "docs_list",
            "List non-archived Docs.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            true,
        ),
        tool(
            "doc_get",
            "Read one Doc by id or title.",
            json!({
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"],
                "additionalProperties": false
            }),
            true,
        ),
    ]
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

fn task_summary(task: &Task) -> Value {
    json!({
        "key": task.key(),
        "id": task.id,
        "title": task.title,
        "list": task.list,
        "status": task.status,
        "status_name": task.status_name,
        "priority": task.priority.as_str(),
        "task_type": task.task_type,
        "tags": task.tags,
        "assignees": task.assignees,
        "due_date": task.due_date.map(|date| date.to_string()),
        "parent": task.parent,
        "archived": task.archived,
        "file": task.relative_file_path()
    })
}

fn task_detail(task: &Task) -> Value {
    let mut value = task_summary(task);
    value["body"] = json!(task.body);
    value["watchers"] = json!(task.watchers);
    value["start_date"] = json!(task.start_date.map(|date| date.to_string()));
    value["created_at"] = json!(task.created_at.to_rfc3339());
    value["comments"] = json!(task.comments.len());
    value["checklists"] = json!(task.checklists.len());
    value["attachments"] = json!(task.attachments.len());
    value
}

fn resolve_task<'a>(engine: &'a Engine, raw: &str) -> Result<&'a Task, String> {
    let raw = raw.trim();
    if let Some(task) = engine.task(raw) {
        return Ok(task);
    }
    engine
        .tasks()
        .iter()
        .find(|task| task.id.eq_ignore_ascii_case(raw))
        .ok_or_else(|| format!("Task '{raw}' was not found."))
}

fn list_target(engine: &Engine, raw: &str) -> Result<Option<String>, String> {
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

fn string_list(value: &Value) -> Result<Vec<String>, String> {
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

fn optional_string<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn required_string<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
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
                    "due_date": "2026-12-19",
                    "description": "Created through MCP."
                }),
            )
            .unwrap();
        let key = created["task"]["key"].as_str().unwrap().to_owned();
        assert_eq!(created["task"]["priority"], "high");

        let updated = server
            .call_tool(
                "task_update",
                &json!({ "key": key, "status": "in_progress", "tags": ["agent"] }),
            )
            .unwrap();
        assert_eq!(updated["task"]["status"], "in_progress");
        assert_eq!(updated["task"]["tags"][0], "agent");

        let fetched = server
            .call_tool("task_get", &json!({ "key": key }))
            .unwrap();
        assert_eq!(fetched["task"]["title"], "MCP task");
        assert_eq!(fetched["task"]["body"], "Created through MCP.");

        let searched = server
            .call_tool("search", &json!({ "query": "MCP task" }))
            .unwrap();
        assert!(searched["count"].as_u64().unwrap() >= 1);
    }

    #[test]
    fn resources_read_the_workspace_summary() {
        let dir = tempdir();
        let server = Server::new(Some(dir.path().to_path_buf()));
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
}
