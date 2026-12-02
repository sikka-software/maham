//! Presentation helpers. JSON output is the stable agent interface; human
//! output is only a convenience for people using the same commands.

use std::path::Path;

use chrono::SecondsFormat;
use maham_engine::Task;
use serde_json::{json, Value};

use crate::error::Result;

/// Display a path without the Windows verbatim prefix that `canonicalize`
/// adds. The path remains fully qualified and usable.
pub fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\")
        .map(str::to_owned)
        .unwrap_or(text)
}

pub fn task_summary(task: &Task) -> Value {
    json!({
        "key": task.key(),
        "id": task.id,
        "list": task.list,
        "title": task.title,
        "status": task.status.as_str(),
        "priority": task.priority.as_str(),
        "tags": task.tags,
        "due_date": task.due_date.map(|date| date.to_string()),
        "file": task.relative_file_path(),
    })
}

pub fn task_detail(task: &Task) -> Value {
    let mut value = task_summary(task);
    value["created_at"] = json!(task.created_at.to_rfc3339_opts(SecondsFormat::Secs, true));
    value["body"] = json!(task.body);
    value
}

pub fn print_json(value: &Value) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

pub fn print_task_table(tasks: &[Task]) {
    if tasks.is_empty() {
        println!("No tasks.");
        return;
    }

    let key_width = tasks
        .iter()
        .map(|task| task.key().len())
        .max()
        .unwrap_or(3)
        .clamp(3, 48);
    println!(
        "{:<key_width$}  {:<11}  {:<8}  {:<10}  TITLE",
        "KEY", "STATUS", "PRIORITY", "DUE"
    );

    for task in tasks {
        let due = task
            .due_date
            .map(|date| date.to_string())
            .unwrap_or_default();
        println!(
            "{:<key_width$}  {:<11}  {:<8}  {:<10}  {}",
            task.key(),
            task.status.label(),
            task.priority.label(),
            due,
            task.title
        );
    }
}

pub fn print_task_detail(task: &Task) {
    println!("Key:       {}", task.key());
    println!("Title:     {}", task.title);
    println!("Status:    {}", task.status.label());
    println!("Priority:  {}", task.priority.label());
    println!(
        "Due:       {}",
        task.due_date
            .map(|date| date.to_string())
            .unwrap_or_else(|| "None".to_owned())
    );
    println!(
        "Tags:      {}",
        if task.tags.is_empty() {
            "None".to_owned()
        } else {
            task.tags
                .iter()
                .map(|tag| format!("#{tag}"))
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    println!("List:      {}", task.list.as_deref().unwrap_or("Inbox"));
    println!("File:      tasks/{}", task.relative_file_path());
    println!(
        "Created:   {}",
        task.created_at.to_rfc3339_opts(SecondsFormat::Secs, true)
    );

    if !task.body.trim().is_empty() {
        println!();
        println!("{}", task.body.trim_end());
    }
}

pub fn print_task_result(
    task: &Task,
    action: &str,
    notice: Option<&str>,
    json_output: bool,
) -> Result<()> {
    if json_output {
        let mut value = json!({
            "ok": true,
            "task": task_detail(task),
        });
        if let Some(notice) = notice {
            value["notice"] = json!(notice);
        }
        return print_json(&value);
    }

    println!(
        "{} {} — {} ({})",
        action,
        task.key(),
        task.title,
        task.status.label()
    );
    Ok(())
}

pub fn print_notice(notice: &str, json_output: bool) -> Result<()> {
    if json_output {
        return print_json(&json!({ "ok": true, "notice": notice }));
    }
    println!("{notice}");
    Ok(())
}

pub fn print_list_table(lists: &[(String, usize)], inbox: usize) {
    let display = |key: &str| match key.split_once('/') {
        Some((space, list)) => format!("{space} / {list}"),
        None => key.to_owned(),
    };
    let name_width = lists
        .iter()
        .map(|(key, _)| display(key).len())
        .chain(std::iter::once("Inbox".len()))
        .max()
        .unwrap_or(4)
        .clamp(4, 60);
    println!("{:<name_width$}  TASKS", "LIST");
    for (key, count) in lists {
        println!("{:<name_width$}  {count}", display(key));
    }
    println!("{:<name_width$}  {inbox}", "Inbox");
}
