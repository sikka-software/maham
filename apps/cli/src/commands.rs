//! Command handlers. They translate CLI arguments into engine commands and
//! render stable JSON or compact human output.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use maham_engine::{
    list_folder, list_name, list_space, split_list_key, AuditFilter, Command, Engine, ExportFormat,
    Filter, GitStatus, ImportFormat, ListFilter, StoreKind, Task, TaskPatch,
};
use serde_json::{json, Value};

use crate::args::{
    AuditCommand, ChatCommand, Cli, Command as CliCommand, CreateTaskArgs, DocCommand,
    FolderCommand, FormCommand, ListCommand, MoveTaskArgs, SpaceCommand, SprintCommand,
    TaskCommand, TaskListArgs, UpdateTaskArgs,
};
use crate::error::{CliError, Result};
use crate::output;
use crate::tools;
use crate::workspace;

pub fn run(cli: Cli) -> Result<()> {
    let Cli {
        workspace,
        json,
        command,
    } = cli;

    if let CliCommand::Tools = &command {
        return tools::print();
    }

    let root = workspace::resolve(workspace.as_deref())?;
    let mut engine = Engine::new();
    engine.execute(Command::OpenWorkspace { path: root })?;

    match command {
        CliCommand::Tasks { command } => run_tasks(&mut engine, command, json),
        CliCommand::Lists { command } => run_lists(&mut engine, command, json),
        CliCommand::Folders { command } => run_folders(&mut engine, command, json),
        CliCommand::Spaces { command } => run_spaces(&mut engine, command, json),
        CliCommand::Workspace => run_workspace(&engine, json),
        CliCommand::Summary => run_summary(&engine, json),
        CliCommand::Audit { command } => run_audit(&mut engine, command, json),
        CliCommand::SyncGit => run_sync_git(&mut engine, json),
        CliCommand::Import { file, format } => run_import(&mut engine, file, format, json),
        CliCommand::Export {
            destination,
            format,
        } => run_export(&mut engine, destination, &format, json),
        CliCommand::Backup => {
            let outcome = engine.execute(Command::CreateBackup)?;
            print_notice(outcome.notice.as_deref(), "Backup created", json)
        }
        CliCommand::Docs { command } => run_docs(&mut engine, command, json),
        CliCommand::Forms { command } => run_forms(&mut engine, command, json),
        CliCommand::Chat { command } => run_chat(&mut engine, command, json),
        CliCommand::Sprints { command } => run_sprints(&mut engine, command, json),
        CliCommand::Tools => unreachable!("handled before opening the workspace"),
    }
}

fn print_notice(notice: Option<&str>, fallback: &str, json_output: bool) -> Result<()> {
    let message = notice.unwrap_or(fallback);
    if json_output {
        return output::print_json(&json!({ "ok": true, "notice": message }));
    }
    println!("{message}");
    Ok(())
}

fn run_import(
    engine: &mut Engine,
    file: PathBuf,
    format: Option<String>,
    json_output: bool,
) -> Result<()> {
    let content = std::fs::read_to_string(&file)?;
    let extension = file
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let kind = format
        .as_deref()
        .map(|value| value.to_lowercase())
        .unwrap_or(extension);
    let outcome = match kind.as_str() {
        "md" | "markdown" => {
            let name = file
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "task.md".to_owned());
            engine.execute(Command::ImportMarkdownFiles {
                files: vec![(name, content)],
            })?
        }
        "ics" => engine.execute(Command::ImportCalendarIcs { content })?,
        "csv" => engine.execute(Command::ImportTasks {
            content,
            format: ImportFormat::Csv,
        })?,
        "json" => engine.execute(Command::ImportTasks {
            content,
            format: ImportFormat::Json,
        })?,
        other => {
            return Err(crate::error::CliError::new(format!(
                "Unknown import format '{other}' (use csv, json, markdown, or ics)"
            )))
        }
    };
    print_notice(outcome.notice.as_deref(), "Imported", json_output)
}

fn run_export(
    engine: &mut Engine,
    destination: PathBuf,
    format: &str,
    json_output: bool,
) -> Result<()> {
    let format = match format.to_lowercase().as_str() {
        "csv" => ExportFormat::Csv,
        "json" => ExportFormat::Json,
        other => {
            return Err(crate::error::CliError::new(format!(
                "Unknown export format '{other}' (use csv or json)"
            )))
        }
    };
    let outcome = engine.execute(Command::ExportTasks {
        destination,
        format,
    })?;
    print_notice(outcome.notice.as_deref(), "Exported", json_output)
}

fn run_docs(engine: &mut Engine, command: DocCommand, json_output: bool) -> Result<()> {
    match command {
        DocCommand::List => {
            let docs: Vec<Value> = engine
                .docs()
                .iter()
                .map(|doc| json!({ "id": doc.id, "title": doc.title, "kind": doc.kind.as_str() }))
                .collect();
            if json_output {
                return output::print_json(&json!({ "ok": true, "docs": docs }));
            }
            for doc in engine.docs() {
                println!("{}\t{}\t{}", doc.id, doc.title, doc.kind.label());
            }
            Ok(())
        }
        DocCommand::Create { title } => {
            let outcome = engine.execute(Command::CreateDoc {
                title,
                parent: None,
                location: None,
            })?;
            print_notice(outcome.notice.as_deref(), "Doc created", json_output)
        }
        DocCommand::Get { id } => {
            let doc = engine
                .doc(&id)
                .ok_or_else(|| crate::error::CliError::new(format!("No Doc with id '{id}'")))?;
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "doc": { "id": doc.id, "title": doc.title, "body": doc.body },
                }));
            }
            println!("{}", doc.body);
            Ok(())
        }
    }
}

fn run_forms(engine: &mut Engine, command: FormCommand, json_output: bool) -> Result<()> {
    match command {
        FormCommand::List => {
            let forms: Vec<Value> = engine
                .forms()
                .iter()
                .map(|form| json!({ "id": form.id, "name": form.name, "open": form.open }))
                .collect();
            if json_output {
                return output::print_json(&json!({ "ok": true, "forms": forms }));
            }
            for form in engine.forms() {
                println!(
                    "{}\t{}\t{}",
                    form.id,
                    form.name,
                    if form.open { "open" } else { "closed" }
                );
            }
            Ok(())
        }
        FormCommand::Create { name } => {
            let outcome = engine.execute(Command::CreateForm {
                form: maham_engine::Form::new(name),
            })?;
            print_notice(outcome.notice.as_deref(), "Form created", json_output)
        }
        FormCommand::Submit {
            form,
            title,
            description,
        } => {
            let mut values = std::collections::BTreeMap::new();
            values.insert("title".to_owned(), title);
            if let Some(description) = description {
                values.insert("description".to_owned(), description);
            }
            let outcome = engine.execute(Command::SubmitForm {
                form_id: form,
                values,
            })?;
            print_notice(outcome.notice.as_deref(), "Form submitted", json_output)
        }
    }
}

fn run_chat(engine: &mut Engine, command: ChatCommand, json_output: bool) -> Result<()> {
    match command {
        ChatCommand::Channels => {
            let channels: Vec<Value> = engine
                .chat_channels()
                .iter()
                .map(|channel| {
                    json!({
                        "id": channel.id,
                        "name": channel.name,
                        "unread": engine.chat_unread_count(&channel.id),
                    })
                })
                .collect();
            if json_output {
                return output::print_json(&json!({ "ok": true, "channels": channels }));
            }
            for channel in engine.chat_channels() {
                println!(
                    "{}\t#{}\t{} unread",
                    channel.id,
                    channel.name,
                    engine.chat_unread_count(&channel.id)
                );
            }
            Ok(())
        }
        ChatCommand::CreateChannel { name } => {
            let outcome = engine.execute(Command::CreateChatChannel {
                name,
                private: false,
            })?;
            print_notice(outcome.notice.as_deref(), "Channel created", json_output)
        }
        ChatCommand::Send { channel, body } => {
            let outcome = engine.execute(Command::SendChatMessage {
                channel,
                body,
                parent: None,
            })?;
            print_notice(outcome.notice.as_deref(), "Message sent", json_output)
        }
    }
}

fn run_sprints(engine: &mut Engine, command: SprintCommand, json_output: bool) -> Result<()> {
    match command {
        SprintCommand::List => {
            let sprints: Vec<Value> = engine
                .sprints()
                .iter()
                .map(|sprint| {
                    json!({ "id": sprint.id, "name": sprint.name, "status": sprint.status })
                })
                .collect();
            if json_output {
                return output::print_json(&json!({ "ok": true, "sprints": sprints }));
            }
            for sprint in engine.sprints() {
                println!("{}\t{}\t{}", sprint.id, sprint.name, sprint.status);
            }
            Ok(())
        }
        SprintCommand::Create { name } => {
            let outcome = engine.execute(Command::CreateSprint {
                sprint: maham_engine::Sprint::new(name),
            })?;
            print_notice(outcome.notice.as_deref(), "Sprint created", json_output)
        }
    }
}

fn run_tasks(engine: &mut Engine, command: TaskCommand, json_output: bool) -> Result<()> {
    match command {
        TaskCommand::List(args) => list_tasks(engine, args, json_output),
        TaskCommand::Get { key } => get_task(engine, &key, json_output),
        TaskCommand::Create(args) => create_task(engine, args, json_output),
        TaskCommand::Update(args) => update_task(engine, args, json_output),
        TaskCommand::SetStatus { key, status } => set_status(engine, &key, status, json_output),
        TaskCommand::Toggle { key } => toggle_task(engine, &key, json_output),
        TaskCommand::Move(args) => move_task(engine, args, json_output),
        TaskCommand::Delete { key, yes } => delete_task(engine, &key, yes, json_output),
    }
}

fn list_tasks(engine: &mut Engine, args: TaskListArgs, json_output: bool) -> Result<()> {
    apply_task_filters(engine, &args)?;
    let mut tasks: Vec<Task> = engine.visible_tasks().into_iter().cloned().collect();
    if let Some(limit) = args.limit {
        tasks.truncate(limit);
    }

    if json_output {
        let values: Vec<Value> = tasks.iter().map(output::task_summary).collect();
        return output::print_json(&json!({
            "ok": true,
            "tasks": values,
            "count": tasks.len(),
        }));
    }

    output::print_task_table(&tasks);
    Ok(())
}

fn get_task(engine: &Engine, raw: &str, json_output: bool) -> Result<()> {
    let task = resolve_task(engine, raw)?;
    if json_output {
        return output::print_json(&json!({
            "ok": true,
            "task": output::task_detail(&task),
        }));
    }
    output::print_task_detail(&task);
    Ok(())
}

fn resolve_status_id(engine: &Engine, raw: &str, list: Option<&str>) -> Option<String> {
    let requested = raw.trim();
    let canonical = maham_engine::canonical_status_key(requested);
    engine
        .config()
        .statuses_for_list(list)
        .iter()
        .find(|status| {
            status.id == requested
                || status.id.eq_ignore_ascii_case(requested)
                || status.name.eq_ignore_ascii_case(requested)
                || status.id == canonical
        })
        .map(|status| status.id.clone())
}

fn create_task(engine: &mut Engine, args: CreateTaskArgs, json_output: bool) -> Result<()> {
    let today = engine.today();
    let list = list_target(engine, args.list.as_deref())?;

    // Validate and read every optional input before creating the file, so a bad
    // date or body path cannot leave a half-configured task behind.
    let mut patch = TaskPatch::default();
    if let Some(status) = args.status {
        let resolved = resolve_status_id(engine, &status, list.as_deref())
            .ok_or_else(|| CliError::new(format!("Unknown status \"{status}\"")))?;
        patch.status = Some(resolved);
    }
    if let Some(priority) = args.priority {
        patch.priority = Some(priority.into());
    }
    if let Some(rank) = args.rank {
        if !rank.is_finite() {
            return Err(CliError::new("Rank must be a finite number."));
        }
        patch.rank = Some(Some(rank));
    }
    if let Some(raw) = args.due.as_deref() {
        patch.due_date = Some(parse_due(raw, today)?);
    }
    if !args.tags.is_empty() {
        patch.tags = Some(args.tags.clone());
    }
    if let Some(body) = read_body(args.body.as_deref(), args.body_file.as_deref())? {
        patch.body = Some(body);
    }

    let outcome = engine.execute(Command::CreateTask {
        title: args.title,
        list,
    })?;
    let key = outcome
        .task
        .ok_or_else(|| CliError::new("The engine did not report the created task."))?;

    if !patch.is_empty() {
        engine.execute(Command::UpdateTask {
            key: key.clone(),
            patch,
        })?;
    }

    let task = engine
        .task(&key)
        .cloned()
        .ok_or_else(|| CliError::new(format!("Created task '{key}' could not be reloaded.")))?;
    output::print_task_result(&task, "Created", outcome.notice.as_deref(), json_output)
}

fn update_task(engine: &mut Engine, args: UpdateTaskArgs, json_output: bool) -> Result<()> {
    let task = resolve_task(engine, &args.key)?;
    let original_key = task.key();
    let today = engine.today();

    let mut patch = TaskPatch::default();
    if let Some(title) = args.title {
        patch.title = Some(title);
    }
    if let Some(status) = args.status {
        patch.status = Some(status);
    }
    if let Some(priority) = args.priority {
        patch.priority = Some(priority.into());
    }
    if let Some(rank) = args.rank {
        if !rank.is_finite() {
            return Err(CliError::new("Rank must be a finite number."));
        }
        patch.rank = Some(Some(rank));
    }
    if args.clear_rank {
        patch.rank = Some(None);
    }
    if let Some(raw) = args.due.as_deref() {
        patch.due_date = Some(parse_due(raw, today)?);
    }
    if args.clear_due {
        patch.due_date = Some(None);
    }
    if args.clear_tags {
        patch.tags = Some(Vec::new());
    } else if !args.tags.is_empty() {
        patch.tags = Some(args.tags);
    }
    if let Some(body) = read_body(args.body.as_deref(), args.body_file.as_deref())? {
        patch.body = Some(body);
    }

    if patch.is_empty() {
        return Err(CliError::new(
            "Nothing to update. Pass at least one field, such as --title or --status.",
        ));
    }

    let outcome = engine.execute(Command::UpdateTask {
        key: original_key,
        patch,
    })?;
    let task = reload_task(engine, outcome.task, "updated")?;
    output::print_task_result(&task, "Updated", outcome.notice.as_deref(), json_output)
}

fn set_status(engine: &mut Engine, raw: &str, status: String, json_output: bool) -> Result<()> {
    let task = resolve_task(engine, raw)?;
    let key = task.key();
    let outcome = engine.execute(Command::UpdateTask {
        key,
        patch: TaskPatch {
            status: Some(status),
            ..Default::default()
        },
    })?;
    let task = reload_task(engine, outcome.task, "updated")?;
    output::print_task_result(&task, "Updated", outcome.notice.as_deref(), json_output)
}

fn toggle_task(engine: &mut Engine, raw: &str, json_output: bool) -> Result<()> {
    let task = resolve_task(engine, raw)?;
    let key = task.key();
    let outcome = engine.execute(Command::ToggleStatus { key })?;
    let task = reload_task(engine, outcome.task, "updated")?;
    output::print_task_result(&task, "Updated", outcome.notice.as_deref(), json_output)
}

fn move_task(engine: &mut Engine, args: MoveTaskArgs, json_output: bool) -> Result<()> {
    let task = resolve_task(engine, &args.key)?;
    let key = task.key();
    let target = if args.inbox {
        None
    } else {
        list_target(engine, args.list.as_deref())?
    };

    let outcome = engine.execute(Command::MoveTaskToList { key, list: target })?;
    let task = reload_task(engine, outcome.task, "moved")?;
    output::print_task_result(&task, "Moved", outcome.notice.as_deref(), json_output)
}

fn delete_task(engine: &mut Engine, raw: &str, confirmed: bool, json_output: bool) -> Result<()> {
    if !confirmed {
        return Err(CliError::new("Refusing to delete a task without --yes."));
    }

    let task = resolve_task(engine, raw)?;
    let key = task.key();
    let outcome = engine.execute(Command::DeleteTask { key: key.clone() })?;
    let notice = outcome.notice.unwrap_or_else(|| format!("Deleted {key}"));

    if json_output {
        return output::print_json(&json!({
            "ok": true,
            "deleted": key,
            "notice": notice,
        }));
    }
    output::print_notice(&notice, false)
}

fn run_lists(engine: &mut Engine, command: ListCommand, json_output: bool) -> Result<()> {
    match command {
        ListCommand::List => {
            let lists = engine.list_summaries();
            let inbox = engine.inbox_count();
            if json_output {
                let values: Vec<Value> = lists
                    .iter()
                    .map(|(key, count)| {
                        json!({
                            "space": list_space(key),
                            "folder": list_folder(key),
                            "list": list_name(key),
                            "key": key,
                            "count": count,
                        })
                    })
                    .collect();
                return output::print_json(&json!({
                    "ok": true,
                    "lists": values,
                    "inbox": inbox,
                }));
            }
            output::print_list_table(&lists, inbox);
            Ok(())
        }
        ListCommand::Move {
            from,
            space,
            folder,
        } => {
            let from = canonical_list(engine, &from)?;
            let space = space
                .or_else(|| list_space(&from).map(str::to_owned))
                .ok_or_else(|| {
                    CliError::new("Pass --space to move an unfiled list into a space.")
                })?;
            let folder = folder
                .map(|folder| folder.trim().to_owned())
                .filter(|folder| !folder.is_empty());
            let outcome = engine.execute(Command::MoveList {
                from: from.clone(),
                space: space.clone(),
                folder: folder.clone(),
            })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("List '{from}' moved"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "from": from,
                    "space": space,
                    "folder": folder,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
        ListCommand::Create {
            name,
            space,
            folder,
        } => {
            let space = match space {
                Some(space) => space,
                None => match engine.spaces().first() {
                    Some(space) => space.clone(),
                    None => {
                        engine.execute(Command::CreateSpace {
                            name: "My Space".to_owned(),
                        })?;
                        "My Space".to_owned()
                    }
                },
            };
            let folder = folder
                .map(|folder| folder.trim().to_owned())
                .filter(|folder| !folder.is_empty());
            let outcome = engine.execute(Command::CreateList {
                space: space.clone(),
                folder: folder.clone(),
                name: name.clone(),
            })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("List '{name}' created"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "space": space,
                    "folder": folder,
                    "list": name,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
        ListCommand::Rename { from, to } => {
            let from = canonical_list(engine, &from)?;
            let outcome = engine.execute(Command::RenameList {
                from: from.clone(),
                to: to.clone(),
            })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("Renamed '{from}' to '{to}'"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "from": from,
                    "to": to,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
        ListCommand::Delete { name, yes } => {
            if !yes {
                return Err(CliError::new("Refusing to delete a list without --yes."));
            }
            let name = canonical_list(engine, &name)?;
            let outcome = engine.execute(Command::DeleteList { name: name.clone() })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("List '{name}' deleted"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "deleted": name,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
    }
}

fn run_spaces(engine: &mut Engine, command: SpaceCommand, json_output: bool) -> Result<()> {
    match command {
        SpaceCommand::List => {
            let spaces = engine.spaces().to_vec();
            let folders = engine.folders().to_vec();
            let lists = engine.list_summaries();
            if json_output {
                let values: Vec<Value> = spaces
                    .iter()
                    .map(|space| {
                        let owned_folders: Vec<Value> = folders
                            .iter()
                            .filter(|folder| list_space(folder) == Some(space.as_str()))
                            .map(|folder| {
                                json!({
                                    "folder": list_name(folder),
                                    "key": folder,
                                })
                            })
                            .collect();
                        let owned_lists: Vec<Value> = lists
                            .iter()
                            .filter(|(list, _)| list_space(list) == Some(space.as_str()))
                            .map(|(list, count)| {
                                json!({
                                    "folder": list_folder(list),
                                    "list": list_name(list),
                                    "key": list,
                                    "count": count,
                                })
                            })
                            .collect();
                        json!({
                            "space": space,
                            "folders": owned_folders,
                            "lists": owned_lists,
                        })
                    })
                    .collect();
                return output::print_json(&json!({
                    "ok": true,
                    "spaces": values,
                }));
            }
            if spaces.is_empty() {
                output::print_notice("No spaces yet.", false)?;
            } else {
                for space in &spaces {
                    output::print_notice(space, false)?;
                }
            }
            Ok(())
        }
        SpaceCommand::Create { name } => {
            let outcome = engine.execute(Command::CreateSpace { name: name.clone() })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("Space '{name}' created"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "space": name,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
        SpaceCommand::Rename { from, to } => {
            let from = canonical_space(engine, &from)?;
            let outcome = engine.execute(Command::RenameSpace {
                from: from.clone(),
                to: to.clone(),
            })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("Renamed space '{from}' to '{to}'"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "from": from,
                    "to": to,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
        SpaceCommand::Delete { name, yes } => {
            if !yes {
                return Err(CliError::new("Refusing to delete a space without --yes."));
            }
            let name = canonical_space(engine, &name)?;
            let outcome = engine.execute(Command::DeleteSpace { name: name.clone() })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("Space '{name}' deleted"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "deleted": name,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
    }
}

fn canonical_space(engine: &Engine, name: &str) -> Result<String> {
    let name = list_name(name);
    engine
        .spaces()
        .iter()
        .find(|space| space.eq_ignore_ascii_case(name))
        .cloned()
        .ok_or_else(|| {
            CliError::new(format!(
                "Space '{name}' was not found. Available spaces: {}",
                engine.spaces().join(", ")
            ))
        })
}

fn run_folders(engine: &mut Engine, command: FolderCommand, json_output: bool) -> Result<()> {
    match command {
        FolderCommand::List => {
            let folders = engine.folders().to_vec();
            let lists = engine.list_summaries();
            if json_output {
                let values: Vec<Value> = folders
                    .iter()
                    .map(|key| {
                        let owned: Vec<Value> = lists
                            .iter()
                            .filter(|(list, _)| {
                                list_space(list) == list_space(key)
                                    && list_folder(list) == Some(list_name(key))
                            })
                            .map(|(list, count)| {
                                json!({
                                    "list": list_name(list),
                                    "key": list,
                                    "count": count,
                                })
                            })
                            .collect();
                        json!({
                            "space": list_space(key),
                            "folder": list_name(key),
                            "key": key,
                            "lists": owned,
                        })
                    })
                    .collect();
                return output::print_json(&json!({
                    "ok": true,
                    "folders": values,
                }));
            }
            if folders.is_empty() {
                output::print_notice("No folders yet.", false)?;
            } else {
                for folder in &folders {
                    output::print_notice(folder, false)?;
                }
            }
            Ok(())
        }
        FolderCommand::Create { name, space } => {
            let space = match space {
                Some(space) => space,
                None => match engine.spaces().first() {
                    Some(space) => space.clone(),
                    None => {
                        engine.execute(Command::CreateSpace {
                            name: "My Space".to_owned(),
                        })?;
                        "My Space".to_owned()
                    }
                },
            };
            let outcome = engine.execute(Command::CreateFolder {
                space: space.clone(),
                name: name.clone(),
            })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("Folder '{name}' created"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "space": space,
                    "folder": name,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
        FolderCommand::Rename { from, to } => {
            let from = canonical_folder(engine, &from)?;
            let outcome = engine.execute(Command::RenameFolder {
                from: from.clone(),
                to: to.clone(),
            })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("Renamed folder '{from}' to '{to}'"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "from": from,
                    "to": to,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
        FolderCommand::Delete { name, yes } => {
            if !yes {
                return Err(CliError::new("Refusing to delete a folder without --yes."));
            }
            let name = canonical_folder(engine, &name)?;
            let outcome = engine.execute(Command::DeleteFolder { name: name.clone() })?;
            let notice = outcome
                .notice
                .unwrap_or_else(|| format!("Folder '{name}' deleted"));
            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "deleted": name,
                    "notice": notice,
                }));
            }
            output::print_notice(&notice, false)
        }
    }
}

fn canonical_folder(engine: &Engine, name: &str) -> Result<String> {
    if let Some((Some(_), rest)) = split_list_key(name) {
        if rest.contains('/') {
            return Err(CliError::new(format!(
                "'{name}' is a list, not a folder. Pass Space/Folder."
            )));
        }
        return engine
            .folders()
            .iter()
            .find(|folder| folder.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| {
                CliError::new(format!(
                    "Folder '{name}' was not found. Available folders: {}",
                    engine.folders().join(", ")
                ))
            });
    }
    let matches: Vec<&String> = engine
        .folders()
        .iter()
        .filter(|folder| list_name(folder).eq_ignore_ascii_case(name))
        .collect();
    match matches.as_slice() {
        [only] => Ok((*only).clone()),
        [] => Err(CliError::new(format!(
            "Folder '{name}' was not found. Available folders: {}",
            engine.folders().join(", ")
        ))),
        _ => Err(CliError::new(format!(
            "Folder name '{name}' is ambiguous. Use one of: {}",
            matches
                .iter()
                .map(|folder| folder.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

fn run_workspace(engine: &Engine, json_output: bool) -> Result<()> {
    let workspace = engine
        .workspace()
        .ok_or_else(|| CliError::new("No workspace is open."))?;
    let root = workspace
        .root
        .as_ref()
        .map(|path| output::display_path(path));
    let kind = match workspace.kind {
        StoreKind::Filesystem => "filesystem",
        StoreKind::Memory => "memory",
        StoreKind::GitHub => "github",
    };

    if json_output {
        return output::print_json(&json!({
            "ok": true,
            "label": workspace.label,
            "kind": kind,
            "root": root,
            "tasks": engine.tasks().len(),
            "lists": engine.lists().len(),
            "inbox": engine.inbox_count(),
        }));
    }

    println!("Label:  {}", workspace.label);
    if let Some(root) = &root {
        println!("Root:   {root}");
    }
    println!("Kind:   {kind}");
    println!("Tasks:  {}", engine.tasks().len());
    println!("Lists:  {}", engine.lists().len());
    println!("Inbox:  {}", engine.inbox_count());
    Ok(())
}

fn run_summary(engine: &Engine, json_output: bool) -> Result<()> {
    let counts = engine.counts();
    let open = counts.all.saturating_sub(counts.done);
    let lists = engine.list_summaries();
    let inbox = engine.inbox_count();

    if json_output {
        let list_values: Vec<Value> = lists
            .iter()
            .map(|(name, count)| json!({ "name": name, "count": count }))
            .collect();
        return output::print_json(&json!({
            "ok": true,
            "workspace": engine.workspace().map(|workspace| workspace.label.clone()),
            "tasks": {
                "all": counts.all,
                "open": open,
                "todo": counts.todo,
                "in_progress": counts.in_progress,
                "done": counts.done,
                "today": counts.today,
            },
            "lists": list_values,
            "inbox": inbox,
        }));
    }

    if let Some(workspace) = engine.workspace() {
        println!("Workspace: {}", workspace.label);
    }
    println!(
        "Tasks:     {} ({} open, {} done)",
        counts.all, open, counts.done
    );
    println!("To do:     {}", counts.todo);
    println!("Progress:  {}", counts.in_progress);
    println!("Done:      {}", counts.done);
    println!("Today:     {} due or overdue", counts.today);
    if lists.is_empty() {
        println!("Lists:     none");
    } else {
        println!(
            "Lists:     {}",
            lists
                .iter()
                .map(|(name, count)| format!("{name} ({count})"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    println!("Inbox:     {inbox}");
    Ok(())
}

fn run_audit(engine: &mut Engine, command: AuditCommand, json_output: bool) -> Result<()> {
    match command {
        AuditCommand::List(args) => {
            let filter = args.filter.as_deref().map(AuditFilter::new);
            let entries = engine.audit_entries(args.limit, filter.as_ref());
            let status = engine.audit_status();

            if json_output {
                return output::print_json(&json!({
                    "ok": true,
                    "entries": entries,
                    "count": entries.len(),
                    "audit": {
                        "path": status.path.as_deref().map(output::display_path),
                        "errors": status.errors,
                        "malformed": status.malformed,
                        "total": status.entries,
                        "last_error": status.last_error,
                    },
                }));
            }

            output::print_audit_table(&entries);
            if status.errors > 0 {
                eprintln!(
                    "warning: {} audit write(s) failed. Last error: {}",
                    status.errors,
                    status.last_error.as_deref().unwrap_or("unknown")
                );
            }
            if status.malformed > 0 {
                eprintln!(
                    "warning: skipped {} malformed audit line(s)",
                    status.malformed
                );
            }
            Ok(())
        }
        AuditCommand::Clear { yes } => {
            if !yes {
                return Err(CliError::new(
                    "Refusing to clear the audit log without --yes.",
                ));
            }
            let outcome = engine.execute(Command::ClearAuditLog)?;
            output::print_notice(
                outcome.notice.as_deref().unwrap_or("Audit log cleared"),
                json_output,
            )
        }
    }
}

fn run_sync_git(engine: &mut Engine, json_output: bool) -> Result<()> {
    if !engine.can_sync_git() {
        return Err(CliError::new(
            "Git sync is only available for a local workspace.",
        ));
    }

    engine.execute(Command::GitSync)?;
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        engine.poll();
        match engine.git_status() {
            GitStatus::Synced => {
                let detail = engine.git_detail().unwrap_or("Synced with Git").to_owned();
                if json_output {
                    return output::print_json(&json!({
                        "ok": true,
                        "status": "synced",
                        "detail": detail,
                    }));
                }
                println!("{detail}");
                return Ok(());
            }
            GitStatus::Error(message) => return Err(CliError::new(message.clone())),
            GitStatus::Idle | GitStatus::Syncing => {
                if Instant::now() >= deadline {
                    return Err(CliError::new("Git sync timed out after 120 seconds."));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn apply_task_filters(engine: &mut Engine, args: &TaskListArgs) -> Result<()> {
    let filter = if args.due_today {
        Filter::Today
    } else {
        Filter::All
    };
    engine.execute(Command::SetFilter { filter })?;

    let status_filter = if let Some(raw) = args.status.as_deref() {
        let requested = raw.trim();
        let canonical = maham_engine::canonical_status_key(requested);
        let status = engine.config().all_statuses().into_iter().find(|status| {
            status.id == requested
                || status.id.eq_ignore_ascii_case(requested)
                || status.name.eq_ignore_ascii_case(requested)
                || status.id == canonical
        });
        match status {
            Some(status) => Some(status.id.clone()),
            None => {
                return Err(CliError::new(format!("Unknown status \"{raw}\"")));
            }
        }
    } else {
        None
    };
    engine.execute(Command::SetStatusFilter {
        status: status_filter,
    })?;

    let list = match (args.inbox, args.list.as_deref()) {
        (true, _) => ListFilter::Inbox,
        (false, Some(name)) if name.eq_ignore_ascii_case("inbox") => ListFilter::Inbox,
        (false, Some(name)) => ListFilter::List(canonical_list(engine, name)?),
        (false, None) => ListFilter::Any,
    };
    engine.execute(Command::SetListFilter { list })?;
    engine.execute(Command::SetTagFilter {
        tag: args.tag.clone(),
    })?;
    engine.execute(Command::SetQuery {
        query: args.query.clone().unwrap_or_default(),
    })?;
    Ok(())
}

fn canonical_list(engine: &Engine, name: &str) -> Result<String> {
    if let Some((Some(_), _)) = split_list_key(name) {
        return engine
            .lists()
            .iter()
            .find(|list| list.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| {
                CliError::new(format!(
                    "List '{name}' was not found. Available lists: {}",
                    engine.lists().join(", ")
                ))
            });
    }
    let matches: Vec<&String> = engine
        .lists()
        .iter()
        .filter(|list| list_name(list).eq_ignore_ascii_case(name))
        .collect();
    match matches.as_slice() {
        [only] => Ok((*only).clone()),
        [] => {
            let available = if engine.lists().is_empty() {
                "none".to_owned()
            } else {
                engine.lists().join(", ")
            };
            Err(CliError::new(format!(
                "List '{name}' was not found. Available lists: {available}"
            )))
        }
        _ => Err(CliError::new(format!(
            "List '{name}' is ambiguous. Use one of: {}",
            matches
                .iter()
                .map(|list| list.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

fn list_target(engine: &Engine, name: Option<&str>) -> Result<Option<String>> {
    match name {
        None => Ok(None),
        Some(name) if name.eq_ignore_ascii_case("inbox") => Ok(None),
        Some(name) => canonical_list(engine, name).map(Some),
    }
}

fn resolve_task(engine: &Engine, raw: &str) -> Result<Task> {
    if let Some(task) = engine.task(raw) {
        return Ok(task.clone());
    }

    let candidates: Vec<&Task> = engine
        .tasks()
        .iter()
        .filter(|task| {
            task.id.eq_ignore_ascii_case(raw)
                || (!task.custom_id.trim().is_empty() && task.custom_id.eq_ignore_ascii_case(raw))
        })
        .collect();
    match candidates.as_slice() {
        [task] => Ok((*task).clone()),
        [] => Err(CliError::new(format!(
            "Task '{raw}' was not found. Use a task key (list/id), task id, or custom_id; run `maham-cli tasks list --json` to see task keys."
        ))),
        _ => Err(CliError::new(format!(
            "Task key '{raw}' matches more than one task. Use one of: {}",
            candidates
                .iter()
                .map(|task| task.key())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

fn reload_task(engine: &Engine, key: Option<String>, verb: &str) -> Result<Task> {
    let key =
        key.ok_or_else(|| CliError::new(format!("The engine did not report the {verb} task.")))?;
    engine
        .task(&key)
        .cloned()
        .ok_or_else(|| CliError::new(format!("The {verb} task '{key}' could not be reloaded.")))
}

fn parse_due(raw: &str, today: NaiveDate) -> Result<Option<NaiveDate>> {
    let value = raw.trim();
    if value.eq_ignore_ascii_case("none") || value.eq_ignore_ascii_case("clear") {
        return Ok(None);
    }
    if value.eq_ignore_ascii_case("today") {
        return Ok(Some(today));
    }
    if value.eq_ignore_ascii_case("tomorrow") {
        return Ok(Some(today + chrono::Days::new(1)));
    }
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map(Some)
        .map_err(|_| {
            CliError::new(format!(
                "Invalid due date '{raw}'. Use YYYY-MM-DD, today, tomorrow, or none."
            ))
        })
}

fn read_body(body: Option<&str>, file: Option<&Path>) -> Result<Option<String>> {
    match (body, file) {
        (Some(_), Some(_)) => Err(CliError::new(
            "Pass either --body or --body-file, not both.",
        )),
        (Some(text), None) => Ok(Some(text.to_owned())),
        (None, Some(path)) if path == Path::new("-") => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            Ok(Some(text))
        }
        (None, Some(path)) => std::fs::read_to_string(path)
            .map(Some)
            .map_err(|error| CliError::new(format!("Could not read {}: {error}", path.display()))),
        (None, None) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_relative_and_absolute_due_dates() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        let next = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let later = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();

        assert_eq!(parse_due("today", today).unwrap(), Some(today));
        assert_eq!(parse_due("TOMORROW", today).unwrap(), Some(next));
        assert_eq!(parse_due("2026-12-01", today).unwrap(), Some(later));
        assert_eq!(parse_due("none", today).unwrap(), None);
        assert!(parse_due("next week", today).is_err());
    }

    #[test]
    fn resolves_unique_bare_ids() {
        let engine = Engine::sample();
        let task = engine.tasks().first().expect("sample workspace has tasks");
        let resolved = resolve_task(&engine, &task.id).unwrap();
        assert_eq!(resolved.key(), task.key());
    }

    #[test]
    fn resolves_custom_ids_case_insensitively() {
        let mut engine = Engine::sample();
        let key = engine
            .execute(Command::CreateTask {
                title: "Custom id lookup".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .expect("task created");
        let task = engine.task(&key).unwrap().clone();
        assert!(!task.custom_id.is_empty());
        let resolved = resolve_task(&engine, &task.custom_id.to_lowercase()).unwrap();
        assert_eq!(resolved.key(), task.key());
    }
}
