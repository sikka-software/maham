//! Extended MCP tools: workspace structure, catalogues, bulk operations, Docs
//! writing, attachments, comments, checklists, trash, import/export, and more.
//!
//! Everything here routes through `Engine::execute`; no file is edited
//! directly and stdout stays reserved for JSON-RPC.

use std::path::PathBuf;

use chrono::{DateTime, NaiveDate, Utc};
use maham_engine::{
    DocExportFormat, DocKind, DocPatch, DuplicateOptions, Engine, ExportFormat, FieldSpec,
    FolderMeta, Goal, GoalTargetKind, ImportFormat, ListMeta, MergeOptions, SpaceMeta, Sprint,
    Status, StatusDef, Task, TaskTypeDef,
};
use serde_json::{json, Value};

use crate::server::{
    doc_detail, list_target, optional_string, parse_field_kind, parse_optional_date,
    required_string, resolve_checklist_id, resolve_checklist_item_id, resolve_doc,
    resolve_goal_id, resolve_task, string_list, task_detail, task_summary, Server,
};

impl Server {
    pub(crate) fn call_extra_tool(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            // Structure
            "space_create" => self.space_create(args),
            "space_update" => self.space_update(args),
            "space_delete" => self.space_delete(args),
            "space_archive" => self.space_archive(args),
            "space_restore" => self.space_restore(args),
            "space_duplicate" => self.space_duplicate(args),
            "folder_create" => self.folder_create(args),
            "subfolder_create" => self.subfolder_create(args),
            "folder_rename" => self.folder_rename(args),
            "folder_move" => self.folder_move(args),
            "subfolder_move" => self.subfolder_move(args),
            "folder_meta" => self.folder_meta(args),
            "folder_archive" => self.folder_archive(args),
            "folder_restore" => self.folder_restore(args),
            "folder_delete" => self.folder_delete(args),
            "folder_duplicate" => self.folder_duplicate(args),
            "list_create" => self.list_create(args),
            "list_rename" => self.list_rename(args),
            "list_move" => self.list_move(args),
            "list_meta" => self.list_meta(args),
            "list_archive" => self.list_archive(args),
            "list_restore" => self.list_restore(args),
            "list_delete" => self.list_delete(args),
            "list_duplicate" => self.list_duplicate(args),
            "list_favorite" => self.list_favorite(args),
            // Catalogues
            "statuses_list" => self.statuses_list(args),
            "status_add" => self.status_add(args),
            "status_update" => self.status_update(args),
            "status_delete" => self.status_delete(args),
            "status_reorder" => self.status_reorder(args),
            "status_set_default" => self.status_set_default(args),
            "status_reset" => self.status_reset(args),
            "task_types_list" => self.task_types_list(),
            "task_type_add" => self.task_type_add(args),
            "task_type_update" => self.task_type_update(args),
            "task_type_delete" => self.task_type_delete(args),
            "tags_list" => self.tags_list(),
            "tag_rename" => self.tag_rename(args),
            "tag_delete" => self.tag_delete(args),
            "tag_merge" => self.tag_merge(args),
            "people_list" => self.people_list(),
            "person_add" => self.person_add(args),
            "person_update" => self.person_update(args),
            "person_delete" => self.person_delete(args),
            // Tasks
            "task_set_parent" => self.task_set_parent(args),
            "task_archive" => self.task_archive(args),
            "task_duplicate" => self.task_duplicate(args),
            "task_merge" => self.task_merge(args),
            "task_copy_to_list" => self.task_copy_to_list(args),
            "task_convert_to_list" => self.task_convert_to_list(args),
            "list_convert_to_task" => self.list_convert_to_task(args),
            "task_set_linked_docs" => self.task_set_linked_docs(args),
            "task_set_sprint" => self.task_set_sprint(args),
            "tasks_create" => self.tasks_create(args),
            "tasks_update" => self.tasks_update(args),
            "tasks_move" => self.tasks_move(args),
            "tasks_delete" => self.tasks_delete(args),
            "task_checklist_rename" => self.task_checklist_rename(args),
            "task_checklist_delete" => self.task_checklist_delete(args),
            "task_checklist_reorder" => self.task_checklist_reorder(args),
            "task_checklist_item_rename" => self.task_checklist_item_rename(args),
            "task_checklist_item_delete" => self.task_checklist_item_delete(args),
            "task_checklist_item_reorder" => self.task_checklist_item_reorder(args),
            "task_checklist_item_assign" => self.task_checklist_item_assign(args),
            "task_checklist_item_due" => self.task_checklist_item_due(args),
            "task_checklist_item_to_subtask" => self.task_checklist_item_to_subtask(args),
            "task_subtask_to_checklist_item" => self.task_subtask_to_checklist_item(args),
            "task_comment_update" => self.task_comment_update(args),
            "task_comment_delete" => self.task_comment_delete(args),
            "task_comment_reply" => self.task_comment_reply(args),
            "task_comment_react" => self.task_comment_react(args),
            "task_comment_assign" => self.task_comment_assign(args),
            "task_comment_resolve" => self.task_comment_resolve(args),
            "task_comment_schedule" => self.task_comment_schedule(args),
            "task_time_update" => self.task_time_update(args),
            "task_time_delete" => self.task_time_delete(args),
            "task_attach_file" => self.task_attach_file(args),
            "task_attach_bytes" => self.task_attach_bytes(args),
            "task_attachment_remove" => self.task_attachment_remove(args),
            "task_attachment_export" => self.task_attachment_export(args),
            "task_set_cover" => self.task_set_cover(args),
            "field_update" => self.field_update(args),
            // Docs
            "doc_create" => self.doc_create(args),
            "doc_update" => self.doc_update(args),
            "doc_delete" => self.doc_delete(args),
            "doc_archive" => self.doc_archive(args),
            "doc_duplicate" => self.doc_duplicate(args),
            "doc_comment_add" => self.doc_comment_add(args),
            "doc_comment_update" => self.doc_comment_update(args),
            "doc_comment_delete" => self.doc_comment_delete(args),
            "doc_versions_list" => self.doc_versions_list(args),
            "doc_version_restore" => self.doc_version_restore(args),
            "doc_history_clear" => self.doc_history_clear(args),
            "doc_watcher_toggle" => self.doc_watcher_toggle(args),
            "doc_export" => self.doc_export(args),
            "doc_templates_list" => self.doc_templates_list(),
            "doc_template_save" => self.doc_template_save(args),
            "doc_template_delete" => self.doc_template_delete(args),
            "doc_template_create" => self.doc_template_create(args),
            // Goals
            "goal_delete" => self.goal_delete(args),
            "goal_target_add" => self.goal_target_add(args),
            "goal_target_update" => self.goal_target_update(args),
            "goal_target_delete" => self.goal_target_delete(args),
            "goal_update_add" => self.goal_update_add(args),
            "goal_update_delete" => self.goal_update_delete(args),
            // Trash
            "trash_list" => self.trash_list(),
            "task_restore" => self.task_restore(args),
            "task_purge" => self.task_purge(args),
            "trash_empty" => self.trash_empty(args),
            "trash_restore_all" => self.trash_restore_all(),
            "trash_set_retention" => self.trash_set_retention(args),
            // Import / export / backup
            "import_tasks" => self.import_tasks(args),
            "export_tasks" => self.export_tasks(args),
            "export_workspace_zip" => self.export_workspace_zip(args),
            "import_workspace_zip" => self.import_workspace_zip(args),
            "export_calendar_ics" => self.export_calendar_ics(args),
            "import_calendar_ics" => self.import_calendar_ics(args),
            "backup_create" => self.backup_create(),
            "backups_list" => self.backups_list(),
            "backup_restore" => self.backup_restore(args),
            // Sprints
            "sprints_list" => self.sprints_list(),
            "sprint_create" => self.sprint_create(args),
            "sprint_update" => self.sprint_update(args),
            "sprint_delete" => self.sprint_delete(args),
            other => Err(format!("Unknown tool: {other}")),
        }
    }

    // ------------------------------------------------------------------
    // Workspace structure
    // ------------------------------------------------------------------

    fn space_create(&mut self, args: &Value) -> Result<Value, String> {
        let name = required_string(args, "name")?.to_owned();
        let outcome = self.execute(maham_engine::Command::CreateSpace { name: name.clone() })?;
        let engine = self.engine()?;
        let canonical = engine
            .spaces()
            .iter()
            .find(|space| space.eq_ignore_ascii_case(name.trim()))
            .cloned()
            .unwrap_or(name);
        Ok(json!({ "space": space_entry(engine, &canonical), "notice": outcome.notice }))
    }

    fn space_update(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "space")?.to_owned();
        let canonical = {
            let engine = self.engine()?;
            canonical_space(engine, &raw)?
        };
        let mut current = canonical.clone();
        if let Some(new_name) = optional_string(args, "name") {
            if !new_name.eq_ignore_ascii_case(&canonical) {
                self.execute(maham_engine::Command::RenameSpace {
                    from: canonical.clone(),
                    to: new_name.to_owned(),
                })?;
                current = new_name.to_owned();
            }
        }
        let existing = space_meta_for(self.engine()?, &current);
        let meta_keys = [
            "description",
            "color",
            "icon",
            "id_prefix",
            "default_view",
            "default_task_type",
        ];
        let meta_touched = meta_keys.iter().any(|key| args.get(*key).is_some());
        if meta_touched {
            let description =
                string_arg(args, "description", existing.description.clone())?;
            let color = string_arg(args, "color", existing.color.clone())?;
            let icon = string_arg(args, "icon", existing.icon.clone())?;
            let id_prefix = opt_string_arg(args, "id_prefix", existing.id_prefix.clone())?;
            let default_view =
                opt_string_arg(args, "default_view", existing.default_view.clone())?;
            let default_task_type = opt_string_arg(
                args,
                "default_task_type",
                existing.default_task_type.clone(),
            )?;
            self.execute(maham_engine::Command::SetSpaceMeta {
                space: current.clone(),
                description,
                color,
                icon,
                id_prefix,
                default_view,
                view_order: existing.view_order.clone(),
                required_views: existing.required_views.clone(),
                default_task_type,
                required_fields: existing.required_fields.clone(),
                field_order: existing.field_order.clone(),
                hidden_fields: existing.hidden_fields.clone(),
            })?;
        }
        if let Some(private) = args.get("private") {
            let private = private
                .as_bool()
                .ok_or_else(|| "'private' must be a boolean.".to_owned())?;
            self.execute(maham_engine::Command::SetSpacePrivate {
                space: current.clone(),
                private,
            })?;
        }
        let engine = self.engine()?;
        Ok(json!({ "space": space_entry(engine, &current) }))
    }

    fn space_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "space")?.to_owned();
        let space = {
            let engine = self.engine()?;
            canonical_space(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::DeleteSpace {
            name: space.clone(),
        })?;
        Ok(json!({ "deleted": space, "notice": outcome.notice }))
    }

    fn space_archive(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "space")?.to_owned();
        let space = {
            let engine = self.engine()?;
            canonical_space(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::ArchiveSpace {
            name: space.clone(),
        })?;
        Ok(json!({ "archived": space, "notice": outcome.notice }))
    }

    fn space_restore(&mut self, args: &Value) -> Result<Value, String> {
        let space = required_string(args, "space")?.to_owned();
        let outcome = self.execute(maham_engine::Command::RestoreSpace {
            name: space.clone(),
        })?;
        Ok(json!({ "restored": space, "notice": outcome.notice }))
    }

    fn space_duplicate(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "space")?.to_owned();
        let space = {
            let engine = self.engine()?;
            canonical_space(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::DuplicateSpace {
            space: space.clone(),
        })?;
        let engine = self.engine()?;
        let spaces: Vec<Value> = engine
            .spaces()
            .iter()
            .map(|name| space_entry(engine, name))
            .collect();
        Ok(json!({ "source": space, "spaces": spaces, "notice": outcome.notice }))
    }

    fn folder_create(&mut self, args: &Value) -> Result<Value, String> {
        let space_raw = required_string(args, "space")?.to_owned();
        let name = required_string(args, "name")?.to_owned();
        let space = {
            let engine = self.engine()?;
            canonical_space(engine, &space_raw)?
        };
        let outcome = self.execute(maham_engine::Command::CreateFolder {
            space: space.clone(),
            name: name.clone(),
        })?;
        let engine = self.engine()?;
        let identity = format!("{space}/{}", name.trim());
        let canonical = engine
            .folders()
            .iter()
            .find(|folder| folder.eq_ignore_ascii_case(&identity))
            .cloned()
            .unwrap_or(identity);
        Ok(json!({ "folder": folder_entry(engine, &canonical), "notice": outcome.notice }))
    }

    fn subfolder_create(&mut self, args: &Value) -> Result<Value, String> {
        let folder_raw = required_string(args, "folder")?.to_owned();
        let name = required_string(args, "name")?.to_owned();
        let folder = {
            let engine = self.engine()?;
            folder_target(engine, &folder_raw)?
        };
        let outcome = self.execute(maham_engine::Command::CreateSubfolder {
            folder: folder.clone(),
            name: name.clone(),
        })?;
        let engine = self.engine()?;
        let identity = format!("{folder}/{}", name.trim());
        let canonical = engine
            .folders()
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(&identity))
            .cloned()
            .unwrap_or(identity);
        Ok(json!({ "folder": folder_entry(engine, &canonical), "notice": outcome.notice }))
    }

    fn folder_rename(&mut self, args: &Value) -> Result<Value, String> {
        let folder_raw = required_string(args, "folder")?.to_owned();
        let name = required_string(args, "name")?.trim().to_owned();
        let folder = {
            let engine = self.engine()?;
            folder_target(engine, &folder_raw)?
        };
        let outcome = self.execute(maham_engine::Command::RenameFolder {
            from: folder.clone(),
            to: name,
        })?;
        let engine = self.engine()?;
        let folders: Vec<Value> = engine
            .folders()
            .iter()
            .map(|identity| folder_entry(engine, identity))
            .collect();
        Ok(json!({ "folders": folders, "notice": outcome.notice }))
    }

    fn folder_move(&mut self, args: &Value) -> Result<Value, String> {
        let folder_raw = required_string(args, "folder")?.to_owned();
        let space_raw = required_string(args, "space")?.to_owned();
        let (folder, space) = {
            let engine = self.engine()?;
            (folder_target(engine, &folder_raw)?, canonical_space(engine, &space_raw)?)
        };
        let outcome = self.execute(maham_engine::Command::MoveFolder {
            from: folder,
            space,
        })?;
        let engine = self.engine()?;
        let folders: Vec<Value> = engine
            .folders()
            .iter()
            .map(|identity| folder_entry(engine, identity))
            .collect();
        Ok(json!({ "folders": folders, "notice": outcome.notice }))
    }

    fn subfolder_move(&mut self, args: &Value) -> Result<Value, String> {
        let folder_raw = required_string(args, "folder")?.to_owned();
        let parent_raw = required_string(args, "parent_folder")?.to_owned();
        let (folder, parent) = {
            let engine = self.engine()?;
            (folder_target(engine, &folder_raw)?, folder_target(engine, &parent_raw)?)
        };
        let outcome = self.execute(maham_engine::Command::MoveSubfolder {
            from: folder,
            folder: parent,
        })?;
        let engine = self.engine()?;
        let folders: Vec<Value> = engine
            .folders()
            .iter()
            .map(|identity| folder_entry(engine, identity))
            .collect();
        Ok(json!({ "folders": folders, "notice": outcome.notice }))
    }

    fn folder_meta(&mut self, args: &Value) -> Result<Value, String> {
        let folder_raw = required_string(args, "folder")?.to_owned();
        let folder = {
            let engine = self.engine()?;
            folder_target(engine, &folder_raw)?
        };
        let existing = folder_meta_for(self.engine()?, &folder);
        let meta_keys = [
            "description",
            "color",
            "icon",
            "default_view",
            "default_task_type",
        ];
        if meta_keys.iter().any(|key| args.get(*key).is_some()) {
            let description = string_arg(args, "description", existing.description.clone())?;
            let color = string_arg(args, "color", existing.color.clone())?;
            let icon = string_arg(args, "icon", existing.icon.clone())?;
            let default_view =
                opt_string_arg(args, "default_view", existing.default_view.clone())?;
            let default_task_type = opt_string_arg(
                args,
                "default_task_type",
                existing.default_task_type.clone(),
            )?;
            self.execute(maham_engine::Command::SetFolderMeta {
                folder: folder.clone(),
                description,
                color,
                icon,
                default_view,
                view_order: existing.view_order.clone(),
                required_views: existing.required_views.clone(),
                default_task_type,
                required_fields: existing.required_fields.clone(),
                field_order: existing.field_order.clone(),
                hidden_fields: existing.hidden_fields.clone(),
            })?;
        }
        if let Some(private) = args.get("private") {
            let private = private
                .as_bool()
                .ok_or_else(|| "'private' must be a boolean.".to_owned())?;
            self.execute(maham_engine::Command::SetFolderPrivate {
                folder: folder.clone(),
                private,
            })?;
        }
        let engine = self.engine()?;
        Ok(json!({ "folder": folder_entry(engine, &folder) }))
    }

    fn folder_archive(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "folder")?.to_owned();
        let folder = {
            let engine = self.engine()?;
            folder_target(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::ArchiveFolder {
            folder: folder.clone(),
        })?;
        Ok(json!({ "archived": folder, "notice": outcome.notice }))
    }

    fn folder_restore(&mut self, args: &Value) -> Result<Value, String> {
        let folder = required_string(args, "folder")?.to_owned();
        let outcome = self.execute(maham_engine::Command::RestoreFolder {
            folder: folder.clone(),
        })?;
        Ok(json!({ "restored": folder, "notice": outcome.notice }))
    }

    fn folder_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "folder")?.to_owned();
        let folder = {
            let engine = self.engine()?;
            folder_target(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::DeleteFolder {
            name: folder.clone(),
        })?;
        Ok(json!({ "deleted": folder, "notice": outcome.notice }))
    }

    fn folder_duplicate(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "folder")?.to_owned();
        let folder = {
            let engine = self.engine()?;
            folder_target(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::DuplicateFolder {
            folder: folder.clone(),
        })?;
        let engine = self.engine()?;
        let folders: Vec<Value> = engine
            .folders()
            .iter()
            .map(|identity| folder_entry(engine, identity))
            .collect();
        Ok(json!({ "source": folder, "folders": folders, "notice": outcome.notice }))
    }

    fn list_create(&mut self, args: &Value) -> Result<Value, String> {
        let space_raw = required_string(args, "space")?.to_owned();
        let name = required_string(args, "name")?.to_owned();
        let folder_raw = optional_string(args, "folder").map(str::to_owned);
        let (space, folder) = {
            let engine = self.engine()?;
            let space = canonical_space(engine, &space_raw)?;
            let folder = match folder_raw {
                Some(raw) => Some(folder_in_space(engine, &space, &raw)?),
                None => None,
            };
            (space, folder)
        };
        let outcome = self.execute(maham_engine::Command::CreateList {
            space: space.clone(),
            folder: folder.clone(),
            name: name.clone(),
        })?;
        let engine = self.engine()?;
        let identity = maham_engine::list_key_in(&space, folder.as_deref(), &name);
        let canonical = engine
            .lists()
            .iter()
            .find(|list| list.eq_ignore_ascii_case(&identity))
            .cloned()
            .unwrap_or(identity);
        Ok(json!({ "list": list_entry(engine, &canonical), "notice": outcome.notice }))
    }

    fn list_rename(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "list")?.to_owned();
        let name = required_string(args, "name")?.trim().to_owned();
        let list = {
            let engine = self.engine()?;
            list_identity(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::RenameList {
            from: list.clone(),
            to: name,
        })?;
        let engine = self.engine()?;
        let lists: Vec<Value> = engine
            .lists()
            .iter()
            .map(|identity| list_entry(engine, identity))
            .collect();
        Ok(json!({ "lists": lists, "notice": outcome.notice }))
    }

    fn list_move(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "list")?.to_owned();
        let space_raw = required_string(args, "space")?.to_owned();
        let folder_raw = optional_string(args, "folder").map(str::to_owned);
        let (list, space, folder) = {
            let engine = self.engine()?;
            let list = list_identity(engine, &raw)?;
            let space = canonical_space(engine, &space_raw)?;
            let folder = match folder_raw {
                Some(raw) => Some(folder_in_space(engine, &space, &raw)?),
                None => None,
            };
            (list, space, folder)
        };
        let outcome = self.execute(maham_engine::Command::MoveList {
            from: list,
            space,
            folder,
        })?;
        let engine = self.engine()?;
        let lists: Vec<Value> = engine
            .lists()
            .iter()
            .map(|identity| list_entry(engine, identity))
            .collect();
        Ok(json!({ "lists": lists, "notice": outcome.notice }))
    }

    fn list_meta(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "list")?.to_owned();
        let list = {
            let engine = self.engine()?;
            list_identity(engine, &raw)?
        };
        let existing = list_meta_for(self.engine()?, &list);
        let meta_keys = [
            "description",
            "color",
            "icon",
            "start_date",
            "due_date",
            "assignee",
            "default_view",
            "default_task_type",
            "id_prefix",
            "required_fields",
            "field_order",
            "hidden_fields",
        ];
        if meta_keys.iter().any(|key| args.get(*key).is_some()) {
            let description = string_arg(args, "description", existing.description.clone())?;
            let color = string_arg(args, "color", existing.color.clone())?;
            let icon = string_arg(args, "icon", existing.icon.clone())?;
            let start_date = nullable_date_arg(args, "start_date", existing.start_date)?;
            let due_date = nullable_date_arg(args, "due_date", existing.due_date)?;
            let assignee = match args.get("assignee") {
                None => existing.assignee.clone(),
                Some(Value::Null) => None,
                Some(Value::String(text)) if text.trim().is_empty() => None,
                Some(Value::String(text)) => {
                    let raw_person = text.trim();
                    let engine = self.engine()?;
                    Some(
                        engine
                            .people()
                            .iter()
                            .find(|person| {
                                person.id.eq_ignore_ascii_case(raw_person)
                                    || person.name.eq_ignore_ascii_case(raw_person)
                            })
                            .map(|person| person.id.clone())
                            .unwrap_or_else(|| raw_person.to_owned()),
                    )
                }
                Some(_) => return Err("'assignee' must be a person id or name, or null.".to_owned()),
            };
            let default_view =
                opt_string_arg(args, "default_view", existing.default_view.clone())?;
            let default_task_type = opt_string_arg(
                args,
                "default_task_type",
                existing.default_task_type.clone(),
            )?;
            let id_prefix = opt_string_arg(args, "id_prefix", existing.id_prefix.clone())?;
            let required_fields =
                string_list_arg(args, "required_fields", existing.required_fields.clone())?;
            let field_order =
                string_list_arg(args, "field_order", existing.field_order.clone())?;
            let hidden_fields =
                string_list_arg(args, "hidden_fields", existing.hidden_fields.clone())?;
            let _ = &icon;
            let meta = ListMeta {
                description,
                color,
                icon,
                start_date,
                due_date,
                assignee,
                required_fields,
                field_order,
                hidden_fields,
                default_task_type,
                default_view,
                view_order: existing.view_order.clone(),
                required_views: existing.required_views.clone(),
                id_prefix,
                private: existing.private,
            };
            self.execute(maham_engine::Command::SetListMeta {
                list: list.clone(),
                meta,
            })?;
        }
        if let Some(private) = args.get("private") {
            let private = private
                .as_bool()
                .ok_or_else(|| "'private' must be a boolean.".to_owned())?;
            self.execute(maham_engine::Command::SetListPrivate {
                list: list.clone(),
                private,
            })?;
        }
        let engine = self.engine()?;
        Ok(json!({ "list": list_entry(engine, &list) }))
    }

    fn list_archive(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "list")?.to_owned();
        let list = {
            let engine = self.engine()?;
            list_identity(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::ArchiveList {
            name: list.clone(),
        })?;
        Ok(json!({ "archived": list, "notice": outcome.notice }))
    }

    fn list_restore(&mut self, args: &Value) -> Result<Value, String> {
        let list = required_string(args, "list")?.to_owned();
        let outcome = self.execute(maham_engine::Command::RestoreList {
            name: list.clone(),
        })?;
        Ok(json!({ "restored": list, "notice": outcome.notice }))
    }

    fn list_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "list")?.to_owned();
        let list = {
            let engine = self.engine()?;
            list_identity(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::DeleteList {
            name: list.clone(),
        })?;
        Ok(json!({ "deleted": list, "notice": outcome.notice }))
    }

    fn list_duplicate(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "list")?.to_owned();
        let list = {
            let engine = self.engine()?;
            list_identity(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::DuplicateList {
            name: list.clone(),
        })?;
        let engine = self.engine()?;
        let lists: Vec<Value> = engine
            .lists()
            .iter()
            .map(|identity| list_entry(engine, identity))
            .collect();
        Ok(json!({ "source": list, "lists": lists, "notice": outcome.notice }))
    }

    fn list_favorite(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "list")?.to_owned();
        let list = {
            let engine = self.engine()?;
            list_identity(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::ToggleFavoriteList {
            list: list.clone(),
        })?;
        let engine = self.engine()?;
        Ok(json!({ "list": list_entry(engine, &list), "notice": outcome.notice }))
    }

    // ------------------------------------------------------------------
    // Catalogues: statuses, task types, tags, people
    // ------------------------------------------------------------------

    fn statuses_list(&self, args: &Value) -> Result<Value, String> {
        let engine = self.engine()?;
        let scope = status_scope(engine, args)?;
        let statuses = catalogue(engine, &scope);
        let list: Vec<Value> = statuses.iter().map(status_entry).collect();
        let customized = match &scope {
            StatusScope::Workspace => true,
            StatusScope::Space(space) => engine
                .config()
                .space_statuses
                .keys()
                .any(|name| name.eq_ignore_ascii_case(space)),
            StatusScope::Folder(folder) => engine
                .config()
                .folder_statuses
                .keys()
                .any(|name| name.eq_ignore_ascii_case(folder)),
            StatusScope::List(list) => engine
                .config()
                .list_statuses
                .keys()
                .any(|name| name.eq_ignore_ascii_case(list)),
        };
        Ok(json!({
            "scope": scope_json(&scope),
            "customized": customized,
            "statuses": list,
            "count": list.len()
        }))
    }

    fn status_add(&mut self, args: &Value) -> Result<Value, String> {
        let name = required_string(args, "name")?.trim().to_owned();
        let kind = match optional_string(args, "kind") {
            Some(raw) => parse_status_kind(raw)?,
            None => Status::Todo,
        };
        let color = optional_string(args, "color")
            .map(str::to_owned)
            .unwrap_or_else(|| kind.default_color().to_owned());
        let scope = {
            let engine = self.engine()?;
            status_scope(engine, args)?
        };
        let command = match &scope {
            StatusScope::Workspace => maham_engine::Command::AddStatus {
                space: None,
                name: name.clone(),
                color,
                kind,
            },
            StatusScope::Space(space) => maham_engine::Command::AddStatus {
                space: Some(space.clone()),
                name: name.clone(),
                color,
                kind,
            },
            StatusScope::Folder(folder) => maham_engine::Command::AddFolderStatus {
                folder: folder.clone(),
                name: name.clone(),
                color,
                kind,
            },
            StatusScope::List(list) => maham_engine::Command::AddListStatus {
                list: list.clone(),
                name: name.clone(),
                color,
                kind,
            },
        };
        let outcome = self.execute(command)?;
        let engine = self.engine()?;
        let added = catalogue(engine, &scope)
            .iter()
            .find(|status| status.name.eq_ignore_ascii_case(name.trim()))
            .map(status_entry);
        Ok(json!({ "status": added, "notice": outcome.notice }))
    }

    fn status_update(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let scope = {
            let engine = self.engine()?;
            status_scope(engine, args)?
        };
        let existing = {
            let engine = self.engine()?;
            catalogue(engine, &scope)
                .iter()
                .find(|status| {
                    status.id.eq_ignore_ascii_case(&id_raw)
                        || status.name.eq_ignore_ascii_case(&id_raw)
                })
                .cloned()
                .ok_or_else(|| format!("Status '{id_raw}' was not found in this scope."))?
        };
        let name = optional_string(args, "name")
            .map(|value| value.trim().to_owned())
            .unwrap_or_else(|| existing.name.clone());
        let color = optional_string(args, "color")
            .map(str::to_owned)
            .unwrap_or_else(|| existing.color.clone());
        let kind = match optional_string(args, "kind") {
            Some(raw) => parse_status_kind(raw)?,
            None => existing.kind,
        };
        let id = existing.id.clone();
        let command = match &scope {
            StatusScope::Workspace => maham_engine::Command::UpdateStatus {
                space: None,
                id: id.clone(),
                name,
                color,
                kind,
            },
            StatusScope::Space(space) => maham_engine::Command::UpdateStatus {
                space: Some(space.clone()),
                id: id.clone(),
                name,
                color,
                kind,
            },
            StatusScope::Folder(folder) => maham_engine::Command::UpdateFolderStatus {
                folder: folder.clone(),
                id: id.clone(),
                name,
                color,
                kind,
            },
            StatusScope::List(list) => maham_engine::Command::UpdateListStatus {
                list: list.clone(),
                id: id.clone(),
                name,
                color,
                kind,
            },
        };
        let outcome = self.execute(command)?;
        let engine = self.engine()?;
        let updated = catalogue(engine, &scope)
            .iter()
            .find(|status| status.id == id)
            .map(status_entry);
        Ok(json!({ "status": updated, "notice": outcome.notice }))
    }

    fn status_delete(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let scope = {
            let engine = self.engine()?;
            status_scope(engine, args)?
        };
        let id = {
            let engine = self.engine()?;
            catalogue(engine, &scope)
                .iter()
                .find(|status| {
                    status.id.eq_ignore_ascii_case(&id_raw)
                        || status.name.eq_ignore_ascii_case(&id_raw)
                })
                .map(|status| status.id.clone())
                .ok_or_else(|| format!("Status '{id_raw}' was not found in this scope."))?
        };
        let command = match &scope {
            StatusScope::Workspace => maham_engine::Command::DeleteStatus {
                space: None,
                id: id.clone(),
            },
            StatusScope::Space(space) => maham_engine::Command::DeleteStatus {
                space: Some(space.clone()),
                id: id.clone(),
            },
            StatusScope::Folder(folder) => maham_engine::Command::DeleteFolderStatus {
                folder: folder.clone(),
                id: id.clone(),
            },
            StatusScope::List(list) => maham_engine::Command::DeleteListStatus {
                list: list.clone(),
                id: id.clone(),
            },
        };
        let outcome = self.execute(command)?;
        Ok(json!({ "deleted": id, "notice": outcome.notice }))
    }

    fn status_reorder(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let offset = args.get("offset").and_then(Value::as_i64).unwrap_or(1) as isize;
        let scope = {
            let engine = self.engine()?;
            status_scope(engine, args)?
        };
        let id = {
            let engine = self.engine()?;
            catalogue(engine, &scope)
                .iter()
                .find(|status| {
                    status.id.eq_ignore_ascii_case(&id_raw)
                        || status.name.eq_ignore_ascii_case(&id_raw)
                })
                .map(|status| status.id.clone())
                .ok_or_else(|| format!("Status '{id_raw}' was not found in this scope."))?
        };
        let command = match &scope {
            StatusScope::Workspace => maham_engine::Command::ReorderStatus {
                space: None,
                id,
                offset,
            },
            StatusScope::Space(space) => maham_engine::Command::ReorderStatus {
                space: Some(space.clone()),
                id,
                offset,
            },
            StatusScope::Folder(folder) => maham_engine::Command::ReorderFolderStatus {
                folder: folder.clone(),
                id,
                offset,
            },
            StatusScope::List(list) => maham_engine::Command::ReorderListStatus {
                list: list.clone(),
                id,
                offset,
            },
        };
        let outcome = self.execute(command)?;
        let engine = self.engine()?;
        let statuses: Vec<Value> = catalogue(engine, &scope).iter().map(status_entry).collect();
        Ok(json!({ "statuses": statuses, "notice": outcome.notice }))
    }

    fn status_set_default(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let scope = {
            let engine = self.engine()?;
            status_scope(engine, args)?
        };
        let id = {
            let engine = self.engine()?;
            catalogue(engine, &scope)
                .iter()
                .find(|status| {
                    status.id.eq_ignore_ascii_case(&id_raw)
                        || status.name.eq_ignore_ascii_case(&id_raw)
                })
                .map(|status| status.id.clone())
                .ok_or_else(|| format!("Status '{id_raw}' was not found in this scope."))?
        };
        let command = match &scope {
            StatusScope::Workspace => maham_engine::Command::SetDefaultStatus {
                space: None,
                id: id.clone(),
            },
            StatusScope::Space(space) => maham_engine::Command::SetDefaultStatus {
                space: Some(space.clone()),
                id: id.clone(),
            },
            StatusScope::Folder(folder) => maham_engine::Command::SetDefaultFolderStatus {
                folder: folder.clone(),
                id: id.clone(),
            },
            StatusScope::List(list) => maham_engine::Command::SetDefaultListStatus {
                list: list.clone(),
                id: id.clone(),
            },
        };
        let outcome = self.execute(command)?;
        Ok(json!({ "default": id, "notice": outcome.notice }))
    }

    fn status_reset(&mut self, args: &Value) -> Result<Value, String> {
        let scope = {
            let engine = self.engine()?;
            status_scope(engine, args)?
        };
        let command = match &scope {
            StatusScope::Workspace => {
                return Err("Pass a space, folder, or list to reset its status catalogue.".to_owned())
            }
            StatusScope::Space(space) => maham_engine::Command::ResetStatuses {
                space: space.clone(),
            },
            StatusScope::Folder(folder) => {
                maham_engine::Command::ResetFolderStatuses {
                    folder: folder.clone(),
                }
            }
            StatusScope::List(list) => maham_engine::Command::ResetListStatuses {
                list: list.clone(),
            },
        };
        let outcome = self.execute(command)?;
        let engine = self.engine()?;
        let statuses: Vec<Value> = catalogue(engine, &scope).iter().map(status_entry).collect();
        Ok(json!({ "statuses": statuses, "notice": outcome.notice }))
    }

    fn task_types_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let types: Vec<Value> = engine
            .config()
            .task_types
            .iter()
            .map(task_type_entry)
            .collect();
        Ok(json!({ "task_types": types, "count": types.len() }))
    }

    fn task_type_add(&mut self, args: &Value) -> Result<Value, String> {
        let name = required_string(args, "name")?.trim().to_owned();
        let color = optional_string(args, "color")
            .unwrap_or("#7B68EE")
            .to_owned();
        let icon = optional_string(args, "icon").unwrap_or("list").to_owned();
        let space = optional_string(args, "space").map(str::to_owned);
        let folder = optional_string(args, "folder").map(str::to_owned);
        let list = optional_string(args, "list").map(str::to_owned);
        let outcome = self.execute(maham_engine::Command::AddTaskType {
            name: name.clone(),
            color,
            icon,
            space,
            folder,
            list,
        })?;
        let engine = self.engine()?;
        let added = engine
            .config()
            .task_types
            .iter()
            .find(|task_type| task_type.name.eq_ignore_ascii_case(name.trim()))
            .map(task_type_entry);
        Ok(json!({ "task_type": added, "notice": outcome.notice }))
    }

    fn task_type_update(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let existing: TaskTypeDef = {
            let engine = self.engine()?;
            engine
                .config()
                .task_types
                .iter()
                .find(|task_type| {
                    task_type.id.eq_ignore_ascii_case(&id_raw)
                        || task_type.name.eq_ignore_ascii_case(&id_raw)
                })
                .cloned()
                .ok_or_else(|| format!("Task type '{id_raw}' was not found."))?
        };
        let name = optional_string(args, "name")
            .map(|value| value.trim().to_owned())
            .unwrap_or_else(|| existing.name.clone());
        let color = optional_string(args, "color")
            .map(str::to_owned)
            .unwrap_or_else(|| existing.color.clone());
        let icon = optional_string(args, "icon")
            .map(str::to_owned)
            .unwrap_or_else(|| existing.icon.clone());
        let id = existing.id.clone();
        let outcome = self.execute(maham_engine::Command::UpdateTaskType {
            id: id.clone(),
            name,
            color,
            icon,
        })?;
        let engine = self.engine()?;
        let updated = engine
            .config()
            .task_types
            .iter()
            .find(|task_type| task_type.id == id)
            .map(task_type_entry);
        Ok(json!({ "task_type": updated, "notice": outcome.notice }))
    }

    fn task_type_delete(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let id = {
            let engine = self.engine()?;
            engine
                .config()
                .task_types
                .iter()
                .find(|task_type| {
                    task_type.id.eq_ignore_ascii_case(&id_raw)
                        || task_type.name.eq_ignore_ascii_case(&id_raw)
                })
                .map(|task_type| task_type.id.clone())
                .ok_or_else(|| format!("Task type '{id_raw}' was not found."))?
        };
        let outcome = self.execute(maham_engine::Command::DeleteTaskType { id: id.clone() })?;
        Ok(json!({ "deleted": id, "notice": outcome.notice }))
    }

    fn tags_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let tags: Vec<Value> = engine
            .tags()
            .into_iter()
            .map(|tag| {
                let count = engine
                    .tasks()
                    .iter()
                    .filter(|task| {
                        task.tags
                            .iter()
                            .any(|candidate| candidate.eq_ignore_ascii_case(&tag))
                    })
                    .count();
                json!({ "name": tag, "tasks": count })
            })
            .collect();
        Ok(json!({ "tags": tags, "count": tags.len() }))
    }

    fn tag_rename(&mut self, args: &Value) -> Result<Value, String> {
        let from = required_string(args, "from")?.to_owned();
        let to = required_string(args, "to")?.to_owned();
        let outcome = self.execute(maham_engine::Command::RenameTag {
            from: from.clone(),
            to: to.clone(),
        })?;
        Ok(json!({ "from": from, "to": to, "notice": outcome.notice }))
    }

    fn tag_delete(&mut self, args: &Value) -> Result<Value, String> {
        let tag = required_string(args, "tag")?.to_owned();
        let outcome = self.execute(maham_engine::Command::DeleteTag { tag: tag.clone() })?;
        Ok(json!({ "deleted": tag, "notice": outcome.notice }))
    }

    fn tag_merge(&mut self, args: &Value) -> Result<Value, String> {
        let from = required_string(args, "from")?.to_owned();
        let into = required_string(args, "into")?.to_owned();
        let outcome = self.execute(maham_engine::Command::MergeTags {
            from: from.clone(),
            into: into.clone(),
        })?;
        Ok(json!({ "from": from, "into": into, "notice": outcome.notice }))
    }

    fn people_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let people: Vec<Value> = engine.people().iter().map(person_entry).collect();
        Ok(json!({ "people": people, "count": people.len() }))
    }

    fn person_add(&mut self, args: &Value) -> Result<Value, String> {
        let name = required_string(args, "name")?.trim().to_owned();
        let email = optional_string(args, "email").unwrap_or("").to_owned();
        let title = optional_string(args, "title").unwrap_or("").to_owned();
        let color = optional_string(args, "color")
            .unwrap_or("#7B68EE")
            .to_owned();
        let outcome = self.execute(maham_engine::Command::AddPerson {
            name: name.clone(),
            email,
            title,
            color,
        })?;
        let engine = self.engine()?;
        let added = engine
            .people()
            .iter()
            .find(|person| person.name.eq_ignore_ascii_case(name.trim()))
            .map(person_entry);
        Ok(json!({ "person": added, "notice": outcome.notice }))
    }

    fn person_update(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let existing = {
            let engine = self.engine()?;
            engine
                .people()
                .iter()
                .find(|person| {
                    person.id.eq_ignore_ascii_case(&id_raw)
                        || person.name.eq_ignore_ascii_case(&id_raw)
                })
                .cloned()
                .ok_or_else(|| format!("Person '{id_raw}' was not found."))?
        };
        let name = optional_string(args, "name")
            .map(|value| value.trim().to_owned())
            .unwrap_or_else(|| existing.name.clone());
        let email = string_arg(args, "email", existing.email.clone())?;
        let title = string_arg(args, "title", existing.title.clone())?;
        let color = optional_string(args, "color")
            .map(str::to_owned)
            .unwrap_or_else(|| existing.color.clone());
        let id = existing.id.clone();
        let outcome = self.execute(maham_engine::Command::UpdatePerson {
            id: id.clone(),
            name,
            email,
            title,
            color,
        })?;
        let mut notice = outcome.notice;
        if let Some(active) = args.get("active") {
            let active = active
                .as_bool()
                .ok_or_else(|| "'active' must be a boolean.".to_owned())?;
            if active != existing.active {
                let outcome = self.execute(maham_engine::Command::SetPersonActive {
                    id: id.clone(),
                    active,
                })?;
                notice = notice.or(outcome.notice);
            }
        }
        if let Some(kind) = optional_string(args, "kind") {
            let kind = kind.to_ascii_lowercase();
            if kind != "person" && kind != "agent" {
                return Err("'kind' must be 'person' or 'agent'.".to_owned());
            }
            if kind != existing.kind {
                let outcome = self.execute(maham_engine::Command::SetPersonKind {
                    id: id.clone(),
                    kind,
                })?;
                notice = notice.or(outcome.notice);
            }
        }
        let engine = self.engine()?;
        let updated = engine
            .people()
            .iter()
            .find(|person| person.id == id)
            .map(person_entry);
        Ok(json!({ "person": updated, "notice": notice }))
    }

    fn person_delete(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let id = {
            let engine = self.engine()?;
            engine
                .people()
                .iter()
                .find(|person| {
                    person.id.eq_ignore_ascii_case(&id_raw)
                        || person.name.eq_ignore_ascii_case(&id_raw)
                })
                .map(|person| person.id.clone())
                .ok_or_else(|| format!("Person '{id_raw}' was not found."))?
        };
        let outcome = self.execute(maham_engine::Command::DeletePerson { id: id.clone() })?;
        Ok(json!({ "deleted": id, "notice": outcome.notice }))
    }

    // ------------------------------------------------------------------
    // Task extras, bulk, checklist, comments, time, attachments, fields
    // ------------------------------------------------------------------

    fn reload_task(&self, key: &str) -> Result<Value, String> {
        let task = self
            .engine()?
            .task(key)
            .ok_or_else(|| format!("Task '{key}' could not be reloaded."))?;
        Ok(task_detail(task))
    }

    fn resolve_key(&self, raw: &str) -> Result<String, String> {
        Ok(resolve_task(self.engine()?, raw)?.key())
    }

    fn task_set_parent(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let parent = match args.get("parent") {
            None => {
                return Err(
                    "Missing 'parent'. Pass a task key or id, or null to make it top-level."
                        .to_owned(),
                )
            }
            Some(Value::Null) => None,
            Some(Value::String(text))
                if text.trim().is_empty() || text.eq_ignore_ascii_case("none") =>
            {
                None
            }
            Some(Value::String(text)) => Some(resolve_task(self.engine()?, text)?.key()),
            Some(_) => return Err("'parent' must be a task key or id, or null.".to_owned()),
        };
        let outcome = self.execute(maham_engine::Command::SetTaskParent {
            key: key.clone(),
            parent,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_archive(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let archived = bool_arg(args, "archived", true)?;
        let outcome = self.execute(maham_engine::Command::SetTaskArchived {
            key: key.clone(),
            archived,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_duplicate(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let mut options = DuplicateOptions::default();
        options.include_subtasks = bool_arg(args, "include_subtasks", options.include_subtasks)?;
        options.include_comments = bool_arg(args, "include_comments", options.include_comments)?;
        options.include_attachments =
            bool_arg(args, "include_attachments", options.include_attachments)?;
        options.include_checklists =
            bool_arg(args, "include_checklists", options.include_checklists)?;
        options.include_fields = bool_arg(args, "include_fields", options.include_fields)?;
        options.include_time = bool_arg(args, "include_time", options.include_time)?;
        if let Some(value) = args.get("destination_list") {
            options.destination_list = match value {
                Value::Null => None,
                Value::String(text) if text.trim().is_empty() => None,
                Value::String(text) => Some({
                    let engine = self.engine()?;
                    list_identity(engine, text)?
                }),
                _ => {
                    return Err(
                        "'destination_list' must be a list identity or name, or null.".to_owned(),
                    )
                }
            };
        }
        let outcome = self.execute(maham_engine::Command::DuplicateTaskWithOptions {
            key: key.clone(),
            options,
        })?;
        let new_key = outcome
            .task
            .clone()
            .or_else(|| outcome.created.clone())
            .ok_or_else(|| "The engine did not report the duplicated task.".to_owned())?;
        let task = self.reload_task(&new_key)?;
        Ok(json!({
            "task": task,
            "key": new_key,
            "source": key,
            "notice": outcome.notice
        }))
    }

    fn task_merge(&mut self, args: &Value) -> Result<Value, String> {
        let source = self.resolve_key(required_string(args, "source")?)?;
        let target = self.resolve_key(required_string(args, "target")?)?;
        let mut options = MergeOptions::default();
        options.comments = bool_arg(args, "comments", options.comments)?;
        options.attachments = bool_arg(args, "attachments", options.attachments)?;
        options.checklists = bool_arg(args, "checklists", options.checklists)?;
        options.time = bool_arg(args, "time", options.time)?;
        options.body = bool_arg(args, "body", options.body)?;
        options.source_fields_win =
            bool_arg(args, "source_fields_win", options.source_fields_win)?;
        let outcome = self.execute(maham_engine::Command::MergeTasks {
            source: source.clone(),
            target: target.clone(),
            options,
        })?;
        let task = self.reload_task(&target)?;
        Ok(json!({ "task": task, "source": source, "target": target, "notice": outcome.notice }))
    }

    fn task_copy_to_list(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let list = match args.get("list") {
            None => return Err("Missing 'list'. Pass a list identity or name, or 'inbox'.".to_owned()),
            Some(Value::Null) => None,
            Some(Value::String(text))
                if text.trim().is_empty() || text.eq_ignore_ascii_case("inbox") =>
            {
                None
            }
            Some(Value::String(text)) => {
                let engine = self.engine()?;
                list_target(engine, text)?
            }
            Some(_) => return Err("'list' must be a list identity or name.".to_owned()),
        };
        let outcome = self.execute(maham_engine::Command::CopyTaskToList {
            key: key.clone(),
            list,
        })?;
        let new_key = outcome.task.clone().or_else(|| outcome.created.clone());
        let task = match &new_key {
            Some(new_key) => self.reload_task(new_key)?,
            None => Value::Null,
        };
        Ok(json!({ "task": task, "key": new_key, "source": key, "notice": outcome.notice }))
    }

    fn task_convert_to_list(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let outcome = self.execute(maham_engine::Command::ConvertTaskToList { key })?;
        let engine = self.engine()?;
        let lists: Vec<Value> = engine
            .lists()
            .iter()
            .map(|identity| list_entry(engine, identity))
            .collect();
        Ok(json!({ "lists": lists, "notice": outcome.notice }))
    }

    fn list_convert_to_task(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "list")?.to_owned();
        let list = {
            let engine = self.engine()?;
            list_identity(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::ConvertListToTask {
            list: list.clone(),
        })?;
        let new_key = outcome.task.clone().or_else(|| outcome.created.clone());
        let task = match &new_key {
            Some(new_key) => self.reload_task(new_key)?,
            None => Value::Null,
        };
        Ok(json!({ "task": task, "key": new_key, "source_list": list, "notice": outcome.notice }))
    }

    fn task_set_linked_docs(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let Some(value) = args.get("docs") else {
            return Err("Missing 'docs' (an array of doc ids or titles).".to_owned());
        };
        let raw_docs = if value.is_null() {
            Vec::new()
        } else {
            string_list(value)?
        };
        let docs: Vec<String> = {
            let engine = self.engine()?;
            raw_docs
                .iter()
                .map(|raw| resolve_doc(engine, raw).map(|doc| doc.id.clone()))
                .collect::<Result<Vec<_>, _>>()?
        };
        let outcome = self.execute(maham_engine::Command::SetLinkedDocs {
            key: key.clone(),
            linked_docs: docs,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_set_sprint(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let sprint = match args.get("sprint") {
            None => {
                return Err(
                    "Missing 'sprint'. Pass a sprint id or name, or null to clear.".to_owned(),
                )
            }
            Some(Value::Null) => None,
            Some(Value::String(text)) if text.trim().is_empty() => None,
            Some(Value::String(text)) => {
                let engine = self.engine()?;
                let sprint = engine
                    .sprints()
                    .iter()
                    .find(|sprint| {
                        sprint.id.eq_ignore_ascii_case(text.trim())
                            || sprint.name.eq_ignore_ascii_case(text.trim())
                    })
                    .cloned()
                    .ok_or_else(|| format!("Sprint '{text}' was not found."))?;
                Some(sprint.id)
            }
            Some(_) => return Err("'sprint' must be a sprint id or name, or null.".to_owned()),
        };
        let outcome = self.execute(maham_engine::Command::SetTaskSprint {
            key: key.clone(),
            sprint,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn tasks_create(&mut self, args: &Value) -> Result<Value, String> {
        let Some(items) = args.get("tasks").and_then(Value::as_array) else {
            return Err("'tasks' must be an array of task objects.".to_owned());
        };
        let continue_on_error = args
            .get("continue_on_error")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut created: Vec<Value> = Vec::new();
        let mut errors: Vec<Value> = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if !item.is_object() {
                let message = "Each entry in 'tasks' must be an object.".to_owned();
                if !continue_on_error {
                    return Err(format!("Task {index} failed: {message}"));
                }
                errors.push(json!({ "index": index, "title": Value::Null, "error": message }));
                continue;
            }
            match self.task_create(item) {
                Ok(value) => {
                    created.push(value.get("task").cloned().unwrap_or(value));
                }
                Err(error) => {
                    if !continue_on_error {
                        return Err(format!("Task {index} failed: {error}"));
                    }
                    errors.push(json!({
                        "index": index,
                        "title": item.get("title").and_then(Value::as_str),
                        "error": error
                    }));
                }
            }
        }
        Ok(json!({
            "created": created,
            "created_count": created.len(),
            "errors": errors,
            "failed_count": errors.len()
        }))
    }

    fn tasks_update(&mut self, args: &Value) -> Result<Value, String> {
        let Some(raw_keys) = args.get("keys") else {
            return Err("Missing 'keys' (an array of task keys or ids).".to_owned());
        };
        let raw_keys = string_list(raw_keys)?;
        if raw_keys.is_empty() {
            return Err("'keys' must not be empty.".to_owned());
        }
        let keys: Vec<String> = {
            let engine = self.engine()?;
            raw_keys
                .iter()
                .map(|raw| resolve_task(engine, raw).map(|task| task.key()))
                .collect::<Result<Vec<_>, _>>()?
        };
        let list = self.engine()?.task(&keys[0]).and_then(|task| task.list.clone());
        let (patch, _) = self.task_patch_from_args(args, list.as_deref())?;
        let has_fields = args.get("fields").is_some();
        if patch.is_empty() && !has_fields {
            return Err("Nothing to update. Pass at least one field.".to_owned());
        }
        let mut notice = None;
        if !patch.is_empty() {
            let outcome = self.execute(maham_engine::Command::BulkUpdateTasks {
                keys: keys.clone(),
                patch,
            })?;
            notice = outcome.notice;
        }
        if has_fields {
            let fields = args.get("fields").cloned().unwrap_or(Value::Null);
            let single = json!({ "fields": fields });
            for key in &keys {
                self.apply_fields_map(key, &single)?;
            }
        }
        let engine = self.engine()?;
        let updated: Vec<Value> = keys
            .iter()
            .filter_map(|key| engine.task(key).map(task_summary))
            .collect();
        Ok(json!({
            "updated": updated,
            "count": updated.len(),
            "notice": notice
        }))
    }

    fn tasks_move(&mut self, args: &Value) -> Result<Value, String> {
        let Some(raw_keys) = args.get("keys") else {
            return Err("Missing 'keys' (an array of task keys or ids).".to_owned());
        };
        let raw_keys = string_list(raw_keys)?;
        if raw_keys.is_empty() {
            return Err("'keys' must not be empty.".to_owned());
        }
        let keys: Vec<String> = {
            let engine = self.engine()?;
            raw_keys
                .iter()
                .map(|raw| resolve_task(engine, raw).map(|task| task.key()))
                .collect::<Result<Vec<_>, _>>()?
        };
        let target = match args.get("list") {
            None => return Err("Missing 'list'. Use 'inbox' for the inbox.".to_owned()),
            Some(Value::Null) => None,
            Some(Value::String(text))
                if text.trim().is_empty() || text.eq_ignore_ascii_case("inbox") =>
            {
                None
            }
            Some(Value::String(text)) => {
                let engine = self.engine()?;
                list_target(engine, text)?
            }
            Some(_) => return Err("'list' must be a list identity or name.".to_owned()),
        };
        let mut moved: Vec<Value> = Vec::new();
        let mut errors: Vec<Value> = Vec::new();
        for key in keys {
            match self.execute(maham_engine::Command::MoveTaskToList {
                key: key.clone(),
                list: target.clone(),
            }) {
                Ok(outcome) => moved.push(json!({
                    "previous_key": key,
                    "key": outcome.task,
                    "notice": outcome.notice
                })),
                Err(error) => errors.push(json!({ "key": key, "error": error })),
            }
        }
        Ok(json!({
            "moved": moved,
            "moved_count": moved.len(),
            "errors": errors,
            "failed_count": errors.len()
        }))
    }

    fn tasks_delete(&mut self, args: &Value) -> Result<Value, String> {
        if !args
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err("Pass confirm: true to move tasks to the trash.".to_owned());
        }
        let Some(raw_keys) = args.get("keys") else {
            return Err("Missing 'keys' (an array of task keys or ids).".to_owned());
        };
        let raw_keys = string_list(raw_keys)?;
        if raw_keys.is_empty() {
            return Err("'keys' must not be empty.".to_owned());
        }
        let keys: Vec<String> = {
            let engine = self.engine()?;
            raw_keys
                .iter()
                .map(|raw| resolve_task(engine, raw).map(|task| task.key()))
                .collect::<Result<Vec<_>, _>>()?
        };
        let mut deleted: Vec<String> = Vec::new();
        let mut errors: Vec<Value> = Vec::new();
        for key in keys {
            match self.execute(maham_engine::Command::DeleteTask { key: key.clone() }) {
                Ok(_) => deleted.push(key),
                Err(error) => errors.push(json!({ "key": key, "error": error })),
            }
        }
        Ok(json!({
            "deleted": deleted,
            "deleted_count": deleted.len(),
            "errors": errors,
            "failed_count": errors.len()
        }))
    }

    fn task_checklist_rename(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let name = required_string(args, "name")?.trim().to_owned();
        let checklist_id = {
            let task = self.reload_task_task(&key)?;
            resolve_checklist_id(&task, &checklist_raw)?
        };
        let outcome = self.execute(maham_engine::Command::RenameChecklist {
            key: key.clone(),
            checklist_id,
            name,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_checklist_delete(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let checklist_id = {
            let task = self.reload_task_task(&key)?;
            resolve_checklist_id(&task, &checklist_raw)?
        };
        let outcome = self.execute(maham_engine::Command::DeleteChecklist {
            key: key.clone(),
            checklist_id,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_checklist_reorder(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let offset = args.get("offset").and_then(Value::as_i64).unwrap_or(1) as isize;
        let checklist_id = {
            let task = self.reload_task_task(&key)?;
            resolve_checklist_id(&task, &checklist_raw)?
        };
        let outcome = self.execute(maham_engine::Command::ReorderChecklist {
            key: key.clone(),
            checklist_id,
            offset,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_checklist_item_rename(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let item_raw = required_string(args, "item")?.to_owned();
        let text = required_string(args, "text")?.trim().to_owned();
        let (checklist_id, item_id) = {
            let task = self.reload_task_task(&key)?;
            let checklist_id = resolve_checklist_id(&task, &checklist_raw)?;
            let item_id = resolve_checklist_item_id(&task, &checklist_id, &item_raw)?;
            (checklist_id, item_id)
        };
        let outcome = self.execute(maham_engine::Command::RenameChecklistItem {
            key: key.clone(),
            checklist_id,
            item_id,
            text,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_checklist_item_delete(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let item_raw = required_string(args, "item")?.to_owned();
        let (checklist_id, item_id) = {
            let task = self.reload_task_task(&key)?;
            let checklist_id = resolve_checklist_id(&task, &checklist_raw)?;
            let item_id = resolve_checklist_item_id(&task, &checklist_id, &item_raw)?;
            (checklist_id, item_id)
        };
        let outcome = self.execute(maham_engine::Command::DeleteChecklistItem {
            key: key.clone(),
            checklist_id,
            item_id,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_checklist_item_reorder(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let item_raw = required_string(args, "item")?.to_owned();
        let offset = args.get("offset").and_then(Value::as_i64).unwrap_or(1) as isize;
        let (checklist_id, item_id) = {
            let task = self.reload_task_task(&key)?;
            let checklist_id = resolve_checklist_id(&task, &checklist_raw)?;
            let item_id = resolve_checklist_item_id(&task, &checklist_id, &item_raw)?;
            (checklist_id, item_id)
        };
        let outcome = self.execute(maham_engine::Command::ReorderChecklistItem {
            key: key.clone(),
            checklist_id,
            item_id,
            offset,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_checklist_item_assign(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let item_raw = required_string(args, "item")?.to_owned();
        let assignee = match args.get("assignee") {
            None => {
                return Err("Missing 'assignee'. Pass a name or null to clear.".to_owned())
            }
            Some(Value::Null) => None,
            Some(Value::String(text)) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            }
            Some(_) => return Err("'assignee' must be a name or null.".to_owned()),
        };
        let (checklist_id, item_id) = {
            let task = self.reload_task_task(&key)?;
            let checklist_id = resolve_checklist_id(&task, &checklist_raw)?;
            let item_id = resolve_checklist_item_id(&task, &checklist_id, &item_raw)?;
            (checklist_id, item_id)
        };
        let outcome = self.execute(maham_engine::Command::SetChecklistItemAssignee {
            key: key.clone(),
            checklist_id,
            item_id,
            assignee,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_checklist_item_due(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let item_raw = required_string(args, "item")?.to_owned();
        let due = match args.get("due") {
            None => {
                return Err("Missing 'due'. Pass YYYY-MM-DD or null to clear.".to_owned())
            }
            Some(Value::Null) => None,
            Some(value) => parse_optional_date(value, "due")?.map(|date| date.to_string()),
        };
        let (checklist_id, item_id) = {
            let task = self.reload_task_task(&key)?;
            let checklist_id = resolve_checklist_id(&task, &checklist_raw)?;
            let item_id = resolve_checklist_item_id(&task, &checklist_id, &item_raw)?;
            (checklist_id, item_id)
        };
        let outcome = self.execute(maham_engine::Command::SetChecklistItemDue {
            key: key.clone(),
            checklist_id,
            item_id,
            due,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_checklist_item_to_subtask(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let checklist_raw = required_string(args, "checklist")?.to_owned();
        let item_raw = required_string(args, "item")?.to_owned();
        let (checklist_id, item_id) = {
            let task = self.reload_task_task(&key)?;
            let checklist_id = resolve_checklist_id(&task, &checklist_raw)?;
            let item_id = resolve_checklist_item_id(&task, &checklist_id, &item_raw)?;
            (checklist_id, item_id)
        };
        let outcome = self.execute(maham_engine::Command::ConvertChecklistItemToSubtask {
            key: key.clone(),
            checklist_id,
            item_id,
        })?;
        let new_key = outcome.task.clone().or_else(|| outcome.created.clone());
        let task = self.reload_task(&key)?;
        let subtask = match &new_key {
            Some(new_key) => self.reload_task(new_key)?,
            None => Value::Null,
        };
        Ok(json!({ "task": task, "subtask": subtask, "key": new_key, "notice": outcome.notice }))
    }

    fn task_subtask_to_checklist_item(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let parent = match optional_string(args, "parent") {
            Some(raw) => self.resolve_key(raw)?,
            None => {
                let task = self.reload_task_task(&key)?;
                task.parent
                    .clone()
                    .ok_or_else(|| "That task is not a subtask. Pass 'parent' explicitly.".to_owned())?
            }
        };
        let checklist_id = match optional_string(args, "checklist") {
            Some(raw) => {
                let parent_task = self.reload_task_task(&parent)?;
                Some(resolve_checklist_id(&parent_task, raw)?)
            }
            None => None,
        };
        let outcome = self.execute(maham_engine::Command::ConvertSubtaskToChecklistItem {
            parent: parent.clone(),
            child: key,
            checklist_id,
        })?;
        let task = self.reload_task(&parent)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_comment_update(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let comment = required_string(args, "comment")?.to_owned();
        let body = required_string(args, "body")?.trim().to_owned();
        let outcome = self.execute(maham_engine::Command::EditComment {
            key: key.clone(),
            comment,
            body,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_comment_delete(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let comment = required_string(args, "comment")?.to_owned();
        let outcome = self.execute(maham_engine::Command::DeleteComment {
            key: key.clone(),
            comment,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_comment_reply(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let parent = required_string(args, "parent")?.to_owned();
        let body = required_string(args, "body")?.trim().to_owned();
        let outcome = self.execute(maham_engine::Command::AddReply {
            key: key.clone(),
            parent,
            body,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_comment_react(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let comment = required_string(args, "comment")?.to_owned();
        let emoji = required_string(args, "emoji")?.to_owned();
        let outcome = self.execute(maham_engine::Command::ToggleCommentReaction {
            key: key.clone(),
            comment,
            emoji,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_comment_assign(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let comment = required_string(args, "comment")?.to_owned();
        let assignee = match args.get("assignee") {
            None => {
                return Err("Missing 'assignee'. Pass a name or null to clear.".to_owned())
            }
            Some(Value::Null) => None,
            Some(Value::String(text)) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            }
            Some(_) => return Err("'assignee' must be a name or null.".to_owned()),
        };
        let outcome = self.execute(maham_engine::Command::AssignComment {
            key: key.clone(),
            comment,
            assignee,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_comment_resolve(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let comment = required_string(args, "comment")?.to_owned();
        let resolved = bool_arg(args, "resolved", true)?;
        let outcome = self.execute(maham_engine::Command::ResolveComment {
            key: key.clone(),
            comment,
            resolved,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_comment_schedule(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let body = required_string(args, "body")?.trim().to_owned();
        let at_raw = required_string(args, "at")?;
        let at = parse_datetime(at_raw, "at")?;
        let outcome = self.execute(maham_engine::Command::ScheduleComment {
            key: key.clone(),
            body,
            at,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_time_update(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let entry_id = required_string(args, "entry")?.to_owned();
        let existing = {
            let task = self.reload_task_task(&key)?;
            task.time_entries
                .iter()
                .find(|entry| entry.id.eq_ignore_ascii_case(&entry_id))
                .cloned()
                .ok_or_else(|| format!("Time entry '{entry_id}' was not found on this task."))?
        };
        let start = match args.get("start") {
            None => existing.start,
            Some(value) => {
                let raw = value
                    .as_str()
                    .ok_or_else(|| "'start' must be an RFC 3339 timestamp.".to_owned())?;
                parse_datetime(raw, "start")?
            }
        };
        let duration = match args.get("duration") {
            None => existing.duration,
            Some(value) => value
                .as_u64()
                .ok_or_else(|| "'duration' must be seconds as a whole number.".to_owned())?,
        };
        let description = string_arg(args, "description", existing.description.clone())?;
        let billable = bool_arg(args, "billable", existing.billable)?;
        let tags = string_list_arg(args, "tags", existing.tags.clone())?;
        let outcome = self.execute(maham_engine::Command::UpdateTimeEntry {
            key: key.clone(),
            entry: existing.id.clone(),
            start,
            duration,
            description,
            billable,
            tags,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_time_delete(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let entry_id = required_string(args, "entry")?.to_owned();
        let entry = {
            let task = self.reload_task_task(&key)?;
            task.time_entries
                .iter()
                .find(|entry| entry.id.eq_ignore_ascii_case(&entry_id))
                .map(|entry| entry.id.clone())
                .ok_or_else(|| format!("Time entry '{entry_id}' was not found on this task."))?
        };
        let outcome = self.execute(maham_engine::Command::DeleteTimeEntry {
            key: key.clone(),
            entry,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_attach_file(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let path = PathBuf::from(required_string(args, "path")?);
        let outcome = self.execute(maham_engine::Command::AttachFile {
            key: key.clone(),
            path,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_attach_bytes(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let name = required_string(args, "name")?.trim().to_owned();
        let encoded = required_string(args, "content_base64")?;
        let bytes = base64_decode(encoded)?;
        let outcome = self.execute(maham_engine::Command::AttachBytes {
            key: key.clone(),
            name,
            bytes,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_attachment_remove(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let raw = required_string(args, "attachment")?.to_owned();
        let attachment = {
            let task = self.reload_task_task(&key)?;
            task.attachments
                .iter()
                .find(|item| {
                    item.id.eq_ignore_ascii_case(&raw) || item.name.eq_ignore_ascii_case(&raw)
                })
                .map(|item| item.id.clone())
                .ok_or_else(|| format!("Attachment '{raw}' was not found on this task."))?
        };
        let outcome = self.execute(maham_engine::Command::RemoveAttachment {
            key: key.clone(),
            attachment,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn task_attachment_export(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let outcome = self.execute(maham_engine::Command::ExportAttachments { key })?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn task_set_cover(&mut self, args: &Value) -> Result<Value, String> {
        let key = self.resolve_key(required_string(args, "key")?)?;
        let cover = match args.get("cover") {
            None => return Err("Missing 'cover'. Pass an attachment path, or null to clear.".to_owned()),
            Some(Value::Null) => None,
            Some(Value::String(text)) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            }
            Some(_) => return Err("'cover' must be an attachment path or null.".to_owned()),
        };
        let outcome = self.execute(maham_engine::Command::SetCover {
            key: key.clone(),
            cover,
        })?;
        let task = self.reload_task(&key)?;
        Ok(json!({ "task": task, "notice": outcome.notice }))
    }

    fn field_update(&mut self, args: &Value) -> Result<Value, String> {
        let id_raw = required_string(args, "id")?.to_owned();
        let existing = {
            let engine = self.engine()?;
            engine
                .fields()
                .iter()
                .find(|field| {
                    field.id.eq_ignore_ascii_case(&id_raw)
                        || field.name.eq_ignore_ascii_case(&id_raw)
                })
                .cloned()
                .ok_or_else(|| format!("Custom field '{id_raw}' was not found."))?
        };
        let kind = match optional_string(args, "kind") {
            Some(raw) => parse_field_kind(raw)?,
            None => existing.kind,
        };
        let field = FieldSpec {
            name: optional_string(args, "name")
                .map(|value| value.trim().to_owned())
                .unwrap_or_else(|| existing.name.clone()),
            kind,
            options: string_list_arg(args, "options", existing.options.clone())?,
            option_colors: existing.option_colors.clone(),
            description: string_arg(args, "description", existing.description.clone())?,
            required: bool_arg(args, "required", existing.required)?,
            default_value: existing.default_value.clone(),
            formula: string_arg(args, "formula", existing.formula.clone())?,
            rollup_field: string_arg(args, "rollup_field", existing.rollup_field.clone())?,
            rollup_op: string_arg(args, "rollup_op", existing.rollup_op.clone())?,
            rollup_over: string_arg(args, "rollup_over", existing.rollup_over.clone())?,
            rollup_link_field: string_arg(
                args,
                "rollup_link_field",
                existing.rollup_link_field.clone(),
            )?,
            space: opt_string_arg(args, "space", existing.space.clone())?,
            folder: opt_string_arg(args, "folder", existing.folder.clone())?,
            list: opt_string_arg(args, "list", existing.list.clone())?,
        };
        let id = existing.id.clone();
        let outcome = self.execute(maham_engine::Command::UpdateField {
            id: id.clone(),
            field,
        })?;
        let engine = self.engine()?;
        let updated = engine
            .fields()
            .iter()
            .find(|field| field.id == id)
            .cloned()
            .ok_or_else(|| format!("Custom field '{id}' could not be reloaded."))?;
        Ok(json!({ "field": updated, "notice": outcome.notice }))
    }

    // ------------------------------------------------------------------
    // Docs
    // ------------------------------------------------------------------

    fn doc_create(&mut self, args: &Value) -> Result<Value, String> {
        let title = required_string(args, "title")?.trim().to_owned();
        let parent = optional_string(args, "parent").map(str::to_owned);
        let location = optional_string(args, "location").map(str::to_owned);
        let outcome = self.execute(maham_engine::Command::CreateDoc {
            title,
            parent,
            location,
        })?;
        let id = outcome
            .doc
            .clone()
            .ok_or_else(|| "The engine did not report the created Doc.".to_owned())?;
        let mut patch = DocPatch::default();
        let mut touched = false;
        if let Some(value) = args.get("body") {
            patch.body = Some(
                value
                    .as_str()
                    .ok_or_else(|| "'body' must be a string.".to_owned())?
                    .to_owned(),
            );
            touched = true;
        }
        if let Some(value) = args.get("tags") {
            patch.tags = Some(if value.is_null() {
                Vec::new()
            } else {
                string_list(value)?
            });
            touched = true;
        }
        if let Some(value) = args.get("wiki") {
            patch.wiki = Some(
                value
                    .as_bool()
                    .ok_or_else(|| "'wiki' must be a boolean.".to_owned())?,
            );
            touched = true;
        }
        if let Some(raw) = optional_string(args, "kind") {
            patch.kind = Some(parse_doc_kind(raw)?);
            touched = true;
        }
        if let Some(value) = nullable_string_patch(args, "icon")? {
            patch.icon = Some(value);
            touched = true;
        }
        if touched {
            self.execute(maham_engine::Command::UpdateDoc {
                id: id.clone(),
                patch,
            })?;
        }
        let engine = self.engine()?;
        let doc = engine
            .doc(&id)
            .ok_or_else(|| "The created Doc could not be reloaded.".to_owned())?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    fn doc_update(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "id")?.to_owned();
        let id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let mut patch = DocPatch::default();
        let mut touched = false;
        if let Some(value) = args.get("title") {
            let title = value
                .as_str()
                .ok_or_else(|| "'title' must be a string.".to_owned())?
                .trim()
                .to_owned();
            if title.is_empty() {
                return Err("A Doc title cannot be empty.".to_owned());
            }
            patch.title = Some(title);
            touched = true;
        }
        if let Some(value) = args.get("body") {
            patch.body = Some(
                value
                    .as_str()
                    .ok_or_else(|| "'body' must be a string.".to_owned())?
                    .to_owned(),
            );
            touched = true;
        }
        if let Some(value) = nullable_string_patch(args, "parent")? {
            patch.parent = Some(value);
            touched = true;
        }
        if let Some(value) = nullable_string_patch(args, "location")? {
            patch.location = Some(value);
            touched = true;
        }
        if let Some(value) = nullable_string_patch(args, "icon")? {
            patch.icon = Some(value);
            touched = true;
        }
        if let Some(value) = nullable_string_patch(args, "cover")? {
            patch.cover = Some(value);
            touched = true;
        }
        if let Some(value) = args.get("favorite") {
            patch.favorite = Some(
                value
                    .as_bool()
                    .ok_or_else(|| "'favorite' must be a boolean.".to_owned())?,
            );
            touched = true;
        }
        if let Some(value) = args.get("wiki") {
            patch.wiki = Some(
                value
                    .as_bool()
                    .ok_or_else(|| "'wiki' must be a boolean.".to_owned())?,
            );
            touched = true;
        }
        if let Some(raw) = optional_string(args, "kind") {
            patch.kind = Some(parse_doc_kind(raw)?);
            touched = true;
        }
        if let Some(value) = args.get("tags") {
            patch.tags = Some(if value.is_null() {
                Vec::new()
            } else {
                string_list(value)?
            });
            touched = true;
        }
        if let Some(value) = args.get("watchers") {
            patch.watchers = Some(if value.is_null() {
                Vec::new()
            } else {
                string_list(value)?
            });
            touched = true;
        }
        if !touched {
            return Err("Nothing to update. Pass at least one Doc field.".to_owned());
        }
        let outcome = self.execute(maham_engine::Command::UpdateDoc {
            id: id.clone(),
            patch,
        })?;
        let engine = self.engine()?;
        let doc = engine
            .doc(&id)
            .ok_or_else(|| format!("Updated Doc '{id}' could not be reloaded."))?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    fn doc_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "id")?.to_owned();
        let id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let outcome = self.execute(maham_engine::Command::DeleteDoc { id: id.clone() })?;
        Ok(json!({ "deleted": id, "notice": outcome.notice }))
    }

    fn doc_archive(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "id")?.to_owned();
        let id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let archived = bool_arg(args, "archived", true)?;
        let outcome = self.execute(maham_engine::Command::SetDocArchived {
            doc_id: id.clone(),
            archived,
        })?;
        let engine = self.engine()?;
        let doc = engine
            .doc(&id)
            .ok_or_else(|| format!("Doc '{id}' could not be reloaded."))?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    fn doc_duplicate(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "id")?.to_owned();
        let doc_id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let parent = optional_string(args, "parent").map(str::to_owned);
        let outcome = self.execute(maham_engine::Command::DuplicateDoc {
            doc_id,
            parent,
        })?;
        let new_id = outcome
            .doc
            .clone()
            .ok_or_else(|| "The engine did not report the duplicated Doc.".to_owned())?;
        let engine = self.engine()?;
        let doc = engine
            .doc(&new_id)
            .ok_or_else(|| "The duplicated Doc could not be reloaded.".to_owned())?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    fn doc_comment_add(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "doc")?.to_owned();
        let doc_id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let body = required_string(args, "body")?.trim().to_owned();
        let start = args.get("anchor_start").and_then(Value::as_u64);
        let end = args.get("anchor_end").and_then(Value::as_u64);
        let outcome = match (start, end) {
            (Some(start), Some(end)) => {
                if start >= end {
                    return Err("'anchor_start' must be before 'anchor_end'.".to_owned());
                }
                self.execute(maham_engine::Command::AddAnchoredDocComment {
                    doc_id: doc_id.clone(),
                    body,
                    anchor_start: start as usize,
                    anchor_end: end as usize,
                })?
            }
            (None, None) => self.execute(maham_engine::Command::AddDocComment {
                doc_id: doc_id.clone(),
                body,
            })?,
            _ => {
                return Err(
                    "Pass both 'anchor_start' and 'anchor_end', or neither.".to_owned(),
                )
            }
        };
        let engine = self.engine()?;
        let doc = engine
            .doc(&doc_id)
            .ok_or_else(|| "The Doc could not be reloaded.".to_owned())?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    fn doc_comment_update(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "doc")?.to_owned();
        let doc_id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let comment_id = resolve_doc_comment_id(self.engine()?, &doc_id, required_string(args, "comment")?)?;
        let body = required_string(args, "body")?.trim().to_owned();
        let outcome = self.execute(maham_engine::Command::UpdateDocComment {
            doc_id: doc_id.clone(),
            comment_id,
            body,
        })?;
        let engine = self.engine()?;
        let doc = engine
            .doc(&doc_id)
            .ok_or_else(|| "The Doc could not be reloaded.".to_owned())?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    fn doc_comment_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "doc")?.to_owned();
        let doc_id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let comment_id = resolve_doc_comment_id(self.engine()?, &doc_id, required_string(args, "comment")?)?;
        let outcome = self.execute(maham_engine::Command::DeleteDocComment {
            doc_id: doc_id.clone(),
            comment_id,
        })?;
        let engine = self.engine()?;
        let doc = engine
            .doc(&doc_id)
            .ok_or_else(|| "The Doc could not be reloaded.".to_owned())?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    fn doc_versions_list(&self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "doc")?.to_owned();
        let engine = self.engine()?;
        let doc_id = resolve_doc(engine, &raw)?.id.clone();
        let versions = engine.doc_versions(&doc_id);
        Ok(json!({ "versions": versions, "count": versions.len() }))
    }

    fn doc_version_restore(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "doc")?.to_owned();
        let doc_id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let version_id = required_string(args, "version")?.to_owned();
        let outcome = self.execute(maham_engine::Command::RestoreDocVersion {
            doc_id: doc_id.clone(),
            version_id,
        })?;
        let engine = self.engine()?;
        let doc = engine
            .doc(&doc_id)
            .ok_or_else(|| "The Doc could not be reloaded.".to_owned())?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    fn doc_history_clear(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "doc")?.to_owned();
        let doc_id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let outcome = self.execute(maham_engine::Command::ClearDocHistory {
            doc_id: doc_id.clone(),
        })?;
        Ok(json!({ "doc": doc_id, "notice": outcome.notice }))
    }

    fn doc_watcher_toggle(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "doc")?.to_owned();
        let doc_id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let person = optional_string(args, "person").unwrap_or("").to_owned();
        let outcome = self.execute(maham_engine::Command::ToggleDocWatcher {
            doc_id: doc_id.clone(),
            person,
        })?;
        let engine = self.engine()?;
        let doc = engine
            .doc(&doc_id)
            .ok_or_else(|| "The Doc could not be reloaded.".to_owned())?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    fn doc_export(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "doc")?.to_owned();
        let doc_id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let destination = PathBuf::from(required_string(args, "destination")?);
        let format = match optional_string(args, "format")
            .unwrap_or("markdown")
            .to_ascii_lowercase()
            .as_str()
        {
            "markdown" | "md" => DocExportFormat::Markdown,
            "html" => DocExportFormat::Html,
            other => {
                return Err(format!(
                    "Unknown Doc export format '{other}' (use markdown or html)."
                ))
            }
        };
        let outcome = self.execute(maham_engine::Command::ExportDoc {
            doc_id,
            destination,
            format,
        })?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn doc_templates_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let templates: Vec<Value> = engine
            .config()
            .doc_templates
            .iter()
            .map(|template| {
                json!({
                    "id": template.id,
                    "name": template.name,
                    "title": template.title,
                    "body": template.body,
                    "tags": template.tags,
                    "wiki": template.wiki,
                    "icon": template.icon
                })
            })
            .collect();
        Ok(json!({ "templates": templates, "count": templates.len() }))
    }

    fn doc_template_save(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "doc")?.to_owned();
        let doc_id = {
            let engine = self.engine()?;
            resolve_doc(engine, &raw)?.id.clone()
        };
        let name = required_string(args, "name")?.trim().to_owned();
        let outcome = self.execute(maham_engine::Command::SaveDocAsTemplate {
            doc_id,
            name: name.clone(),
        })?;
        let engine = self.engine()?;
        let saved = engine
            .config()
            .doc_templates
            .iter()
            .find(|template| template.name.eq_ignore_ascii_case(&name))
            .map(|template| {
                json!({
                    "id": template.id,
                    "name": template.name,
                    "title": template.title,
                    "tags": template.tags,
                    "wiki": template.wiki,
                    "icon": template.icon
                })
            });
        Ok(json!({ "template": saved, "notice": outcome.notice }))
    }

    fn doc_template_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "id")?.to_owned();
        let id = {
            let engine = self.engine()?;
            engine
                .config()
                .doc_templates
                .iter()
                .find(|template| {
                    template.id.eq_ignore_ascii_case(&raw)
                        || template.name.eq_ignore_ascii_case(&raw)
                })
                .map(|template| template.id.clone())
                .ok_or_else(|| format!("Doc template '{raw}' was not found."))?
        };
        let outcome = self.execute(maham_engine::Command::DeleteDocTemplate { id: id.clone() })?;
        Ok(json!({ "deleted": id, "notice": outcome.notice }))
    }

    fn doc_template_create(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "template")?.to_owned();
        let template_id = {
            let engine = self.engine()?;
            engine
                .config()
                .doc_templates
                .iter()
                .find(|template| {
                    template.id.eq_ignore_ascii_case(&raw)
                        || template.name.eq_ignore_ascii_case(&raw)
                })
                .map(|template| template.id.clone())
                .ok_or_else(|| format!("Doc template '{raw}' was not found."))?
        };
        let parent = optional_string(args, "parent").map(str::to_owned);
        let outcome = self.execute(maham_engine::Command::CreateDocFromTemplate {
            template_id,
            parent,
        })?;
        let new_id = outcome
            .doc
            .clone()
            .ok_or_else(|| "The engine did not report the created Doc.".to_owned())?;
        let engine = self.engine()?;
        let doc = engine
            .doc(&new_id)
            .ok_or_else(|| "The created Doc could not be reloaded.".to_owned())?;
        Ok(json!({ "doc": doc_detail(doc), "notice": outcome.notice }))
    }

    // ------------------------------------------------------------------
    // Goals
    // ------------------------------------------------------------------

    fn goal_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "id")?.to_owned();
        let id = {
            let engine = self.engine()?;
            resolve_goal_id(engine, &raw)?
        };
        let outcome = self.execute(maham_engine::Command::DeleteGoal { id: id.clone() })?;
        Ok(json!({ "deleted": id, "notice": outcome.notice }))
    }

    fn goal_target_add(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "goal")?.to_owned();
        let goal_id = {
            let engine = self.engine()?;
            resolve_goal_id(engine, &raw)?
        };
        let name = required_string(args, "name")?.trim().to_owned();
        let value = args
            .get("target")
            .ok_or_else(|| "Missing 'target' (the target amount).".to_owned())?;
        let target_amount = number_arg(value, "target")?;
        let unit = string_arg(args, "unit", String::new())?;
        let kind = match optional_string(args, "kind") {
            Some(raw) => parse_goal_target_kind(raw)?,
            None => GoalTargetKind::Number,
        };
        let start = match args.get("start") {
            Some(value) => number_arg(value, "start")?,
            None => 0.0,
        };
        let current = match args.get("current") {
            Some(value) => number_arg(value, "current")?,
            None => 0.0,
        };
        let linked_list = resolve_linked_list(self.engine()?, args)?;
        let linked_task = resolve_linked_task(self.engine()?, args)?;
        let include_subtasks = bool_arg(args, "include_subtasks", true)?;
        let outcome = self.execute(maham_engine::Command::AddGoalTarget {
            goal: goal_id.clone(),
            name: name.clone(),
            target: target_amount,
        })?;
        let goal = self
            .engine()?
            .goal(&goal_id)
            .cloned()
            .ok_or_else(|| "The Goal could not be reloaded.".to_owned())?;
        let Some(index) = goal.targets.iter().rposition(|target| {
            target.name.eq_ignore_ascii_case(name.trim())
        }) else {
            return Err("The new goal target could not be found.".to_owned());
        };
        let mut targets = goal.targets.clone();
        let target = &mut targets[index];
        target.unit = unit;
        target.kind = kind;
        target.start = start;
        target.current = current;
        target.linked_list = linked_list;
        target.linked_task = linked_task;
        target.include_subtasks = include_subtasks;
        self.execute(maham_engine::Command::SetGoalTargets {
            goal: goal_id.clone(),
            targets,
        })?;
        let engine = self.engine()?;
        let goal = engine
            .goal(&goal_id)
            .ok_or_else(|| "The Goal could not be reloaded.".to_owned())?;
        Ok(json!({ "goal": goal_detail(engine, goal), "notice": outcome.notice }))
    }

    fn goal_target_update(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "goal")?.to_owned();
        let goal_id = {
            let engine = self.engine()?;
            resolve_goal_id(engine, &raw)?
        };
        let target_raw = required_string(args, "target")?.to_owned();
        let goal = self
            .engine()?
            .goal(&goal_id)
            .cloned()
            .ok_or_else(|| "The Goal could not be reloaded.".to_owned())?;
        let index = goal_target_index(&goal, &target_raw)?;
        let mut targets = goal.targets.clone();
        let target = &mut targets[index];
        if let Some(name) = optional_string(args, "name") {
            target.name = name.trim().to_owned();
        }
        if let Some(unit) = args.get("unit") {
            target.unit = string_arg(args, "unit", target.unit.clone())?;
            let _ = unit;
        }
        if let Some(raw) = optional_string(args, "kind") {
            target.kind = parse_goal_target_kind(raw)?;
        }
        if let Some(value) = args.get("start") {
            target.start = number_arg(value, "start")?;
        }
        if let Some(value) = args.get("total") {
            target.target = number_arg(value, "total")?;
        }
        if let Some(value) = args.get("current") {
            target.current = number_arg(value, "current")?;
        }
        if let Some(value) = args.get("linked_list") {
            target.linked_list = match value {
                Value::Null => None,
                Value::String(text) if text.trim().is_empty() => None,
                Value::String(text) => Some({
                    let engine = self.engine()?;
                    list_identity(engine, text)?
                }),
                _ => return Err("'linked_list' must be a list identity or null.".to_owned()),
            };
        }
        if let Some(value) = args.get("linked_task") {
            target.linked_task = match value {
                Value::Null => None,
                Value::String(text) if text.trim().is_empty() => None,
                Value::String(text) => Some(resolve_task(self.engine()?, text)?.key()),
                _ => return Err("'linked_task' must be a task key/id or null.".to_owned()),
            };
        }
        if let Some(value) = args.get("include_subtasks") {
            target.include_subtasks = value
                .as_bool()
                .ok_or_else(|| "'include_subtasks' must be a boolean.".to_owned())?;
        }
        let outcome = self.execute(maham_engine::Command::SetGoalTargets {
            goal: goal_id.clone(),
            targets,
        })?;
        let engine = self.engine()?;
        let goal = engine
            .goal(&goal_id)
            .ok_or_else(|| "The Goal could not be reloaded.".to_owned())?;
        Ok(json!({ "goal": goal_detail(engine, goal), "notice": outcome.notice }))
    }

    fn goal_target_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "goal")?.to_owned();
        let goal_id = {
            let engine = self.engine()?;
            resolve_goal_id(engine, &raw)?
        };
        let target_raw = required_string(args, "target")?.to_owned();
        let goal = self
            .engine()?
            .goal(&goal_id)
            .cloned()
            .ok_or_else(|| "The Goal could not be reloaded.".to_owned())?;
        let index = goal_target_index(&goal, &target_raw)?;
        let mut targets = goal.targets.clone();
        targets.remove(index);
        let outcome = self.execute(maham_engine::Command::SetGoalTargets {
            goal: goal_id.clone(),
            targets,
        })?;
        let engine = self.engine()?;
        let goal = engine
            .goal(&goal_id)
            .ok_or_else(|| "The Goal could not be reloaded.".to_owned())?;
        Ok(json!({ "goal": goal_detail(engine, goal), "notice": outcome.notice }))
    }

    fn goal_update_add(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "goal")?.to_owned();
        let goal_id = {
            let engine = self.engine()?;
            resolve_goal_id(engine, &raw)?
        };
        let text = required_string(args, "text")?.trim().to_owned();
        let outcome = self.execute(maham_engine::Command::AddGoalUpdate {
            goal: goal_id.clone(),
            text,
        })?;
        let engine = self.engine()?;
        let goal = engine
            .goal(&goal_id)
            .ok_or_else(|| "The Goal could not be reloaded.".to_owned())?;
        Ok(json!({ "goal": goal_detail(engine, goal), "notice": outcome.notice }))
    }

    fn goal_update_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "goal")?.to_owned();
        let goal_id = {
            let engine = self.engine()?;
            resolve_goal_id(engine, &raw)?
        };
        let update_raw = required_string(args, "update")?.to_owned();
        let update_id = {
            let engine = self.engine()?;
            engine
                .goal(&goal_id)
                .and_then(|goal| {
                    goal.updates.iter().find(|update| {
                        update.id.eq_ignore_ascii_case(&update_raw)
                            || update.text.eq_ignore_ascii_case(&update_raw)
                    })
                })
                .map(|update| update.id.clone())
                .ok_or_else(|| format!("Goal update '{update_raw}' was not found."))?
        };
        let outcome = self.execute(maham_engine::Command::DeleteGoalUpdate {
            goal: goal_id.clone(),
            update: update_id,
        })?;
        let engine = self.engine()?;
        let goal = engine
            .goal(&goal_id)
            .ok_or_else(|| "The Goal could not be reloaded.".to_owned())?;
        Ok(json!({ "goal": goal_detail(engine, goal), "notice": outcome.notice }))
    }

    // ------------------------------------------------------------------
    // Trash
    // ------------------------------------------------------------------

    fn trash_list(&mut self) -> Result<Value, String> {
        self.execute(maham_engine::Command::ListTrash)?;
        let engine = self.engine()?;
        let entries: Vec<Value> = engine
            .trash_entries()
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.id,
                    "task_id": entry.task_id,
                    "title": entry.title,
                    "list": entry.list,
                    "list_label": entry.list_label(),
                    "key": entry.key,
                    "original_path": entry.original_path,
                    "deleted_at": entry.deleted_at.to_rfc3339(),
                    "kind": entry.kind,
                    "deleted_by": entry.deleted_by
                })
            })
            .collect();
        Ok(json!({
            "entries": entries,
            "count": entries.len(),
            "retention_days": engine.trash_retention_days()
        }))
    }

    fn task_restore(&mut self, args: &Value) -> Result<Value, String> {
        let trash_id = required_string(args, "trash_id")?.to_owned();
        let outcome = self.execute(maham_engine::Command::RestoreTask {
            trash_id,
        })?;
        let task = match &outcome.task {
            Some(key) => self.reload_task(key).ok(),
            None => None,
        };
        Ok(json!({
            "key": outcome.task,
            "task": task,
            "notice": outcome.notice
        }))
    }

    fn task_purge(&mut self, args: &Value) -> Result<Value, String> {
        if !args
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err("Pass confirm: true to permanently delete a trashed item.".to_owned());
        }
        let trash_id = required_string(args, "trash_id")?.to_owned();
        let outcome = self.execute(maham_engine::Command::PurgeTask {
            trash_id: trash_id.clone(),
        })?;
        Ok(json!({ "purged": trash_id, "notice": outcome.notice }))
    }

    fn trash_empty(&mut self, args: &Value) -> Result<Value, String> {
        if !args
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err("Pass confirm: true to permanently delete everything in the trash.".to_owned());
        }
        let outcome = self.execute(maham_engine::Command::EmptyTrash)?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn trash_restore_all(&mut self) -> Result<Value, String> {
        let outcome = self.execute(maham_engine::Command::RestoreAllTrash)?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn trash_set_retention(&mut self, args: &Value) -> Result<Value, String> {
        let days = match args.get("days") {
            None => {
                return Err(
                    "Missing 'days'. Pass a whole number of days, or null to keep trash indefinitely."
                        .to_owned(),
                )
            }
            Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_u64()
                    .and_then(|days| u32::try_from(days).ok())
                    .ok_or_else(|| "'days' must be a whole number of days or null.".to_owned())?,
            ),
        };
        let outcome = self.execute(maham_engine::Command::SetTrashRetention { days })?;
        Ok(json!({ "retention_days": days, "notice": outcome.notice }))
    }

    // ------------------------------------------------------------------
    // Import / export / backup
    // ------------------------------------------------------------------

    fn import_tasks(&mut self, args: &Value) -> Result<Value, String> {
        let content_arg = optional_string(args, "content").map(str::to_owned);
        let path_arg = optional_string(args, "path").map(str::to_owned);
        if content_arg.is_some() && path_arg.is_some() {
            return Err("Pass either 'content' or 'path', not both.".to_owned());
        }
        let path_extension = path_arg
            .as_deref()
            .and_then(|path| std::path::Path::new(path).extension())
            .and_then(|ext| ext.to_str())
            .map(str::to_owned);
        let content = match (content_arg, path_arg.as_deref()) {
            (Some(content), _) => content,
            (None, Some(path)) => std::fs::read_to_string(path)
                .map_err(|error| format!("Could not read {path}: {error}"))?,
            (None, None) => {
                return Err("Missing 'content' or 'path' with the export data to import.".to_owned())
            }
        };
        if let Some(kind) = optional_string(args, "kind") {
            let kind = kind.to_ascii_lowercase();
            if !matches!(kind.as_str(), "todoist" | "trello" | "asana") {
                return Err(format!(
                    "Unknown import kind '{kind}' (use todoist, trello, or asana; for ClickUp JSON use format json)."
                ));
            }
            let outcome = self.execute(maham_engine::Command::ImportTasksNamed {
                content,
                kind,
            })?;
            return Ok(json!({ "notice": outcome.notice }));
        }
        let format = match optional_string(args, "format") {
            Some(raw) => match raw.to_ascii_lowercase().as_str() {
                "csv" => ImportFormat::Csv,
                "json" => ImportFormat::Json,
                other => {
                    return Err(format!(
                        "Unknown import format '{other}' (use csv or json)."
                    ))
                }
            },
            None => match path_extension.as_deref().map(str::to_ascii_lowercase).as_deref() {
                Some("csv") => ImportFormat::Csv,
                _ => ImportFormat::Json,
            },
        };
        let outcome = self.execute(maham_engine::Command::ImportTasks {
            content,
            format,
        })?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn export_tasks(&mut self, args: &Value) -> Result<Value, String> {
        let destination = PathBuf::from(required_string(args, "destination")?);
        let format = match optional_string(args, "format")
            .unwrap_or("csv")
            .to_ascii_lowercase()
            .as_str()
        {
            "csv" => ExportFormat::Csv,
            "json" => ExportFormat::Json,
            other => {
                return Err(format!(
                    "Unknown export format '{other}' (use csv or json)."
                ))
            }
        };
        let list = optional_string(args, "list").map(str::to_owned);
        let folder = optional_string(args, "folder").map(str::to_owned);
        let space = optional_string(args, "space").map(str::to_owned);
        let scopes = [list.is_some(), folder.is_some(), space.is_some()]
            .into_iter()
            .filter(|present| *present)
            .count();
        if scopes > 1 {
            return Err("Pass at most one of 'list', 'folder', or 'space'.".to_owned());
        }
        let command = if let Some(raw) = list {
            let list = {
                let engine = self.engine()?;
                list_identity(engine, &raw)?
            };
            maham_engine::Command::ExportList {
                list,
                destination,
                format,
            }
        } else if let Some(raw) = folder {
            let folder = {
                let engine = self.engine()?;
                folder_target(engine, &raw)?
            };
            maham_engine::Command::ExportFolder {
                folder,
                destination,
                format,
            }
        } else if let Some(raw) = space {
            let space = {
                let engine = self.engine()?;
                canonical_space(engine, &raw)?
            };
            maham_engine::Command::ExportSpace {
                space,
                destination,
                format,
            }
        } else {
            maham_engine::Command::ExportTasks {
                destination,
                format,
            }
        };
        let outcome = self.execute(command)?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn export_workspace_zip(&mut self, args: &Value) -> Result<Value, String> {
        let destination = PathBuf::from(required_string(args, "destination")?);
        let outcome = self.execute(maham_engine::Command::ExportWorkspaceZip {
            destination,
        })?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn import_workspace_zip(&mut self, args: &Value) -> Result<Value, String> {
        if !args
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err("Pass confirm: true to import a workspace ZIP over the current workspace.".to_owned());
        }
        let path = PathBuf::from(required_string(args, "path")?);
        let outcome = self.execute(maham_engine::Command::ImportWorkspaceZip { path })?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn export_calendar_ics(&mut self, args: &Value) -> Result<Value, String> {
        let destination = PathBuf::from(required_string(args, "destination")?);
        let outcome = self.execute(maham_engine::Command::ExportCalendarIcs {
            destination,
        })?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn import_calendar_ics(&mut self, args: &Value) -> Result<Value, String> {
        let content = required_string(args, "content")?.to_owned();
        let outcome = self.execute(maham_engine::Command::ImportCalendarIcs {
            content,
        })?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn backup_create(&mut self) -> Result<Value, String> {
        let outcome = self.execute(maham_engine::Command::CreateBackup)?;
        Ok(json!({ "notice": outcome.notice }))
    }

    fn backups_list(&self) -> Result<Value, String> {
        let root = self
            .engine()?
            .workspace()
            .and_then(|info| info.root.clone())
            .ok_or_else(|| "Backups need a local workspace folder.".to_owned())?;
        let backups = maham_engine::backup::list_backups(&root).map_err(|error| error.to_string())?;
        let list: Vec<Value> = backups
            .iter()
            .map(|backup| {
                json!({
                    "name": backup.name,
                    "path": backup.path.display().to_string(),
                    "created_at": backup.created_at.map(|date| date.to_rfc3339()),
                    "task_count": backup.task_count,
                    "size_bytes": backup.size_bytes
                })
            })
            .collect();
        Ok(json!({ "backups": list, "count": list.len() }))
    }

    fn backup_restore(&mut self, args: &Value) -> Result<Value, String> {
        if !args
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err("Pass confirm: true to restore a backup over the workspace.".to_owned());
        }
        let name = required_string(args, "name")?.to_owned();
        let outcome = self.execute(maham_engine::Command::RestoreBackup {
            name: name.clone(),
        })?;
        Ok(json!({ "restored": name, "notice": outcome.notice }))
    }

    // ------------------------------------------------------------------
    // Sprints
    // ------------------------------------------------------------------

    fn sprints_list(&self) -> Result<Value, String> {
        let engine = self.engine()?;
        let sprints: Vec<Value> = engine.sprints().iter().map(sprint_entry).collect();
        Ok(json!({ "sprints": sprints, "count": sprints.len() }))
    }

    fn sprint_create(&mut self, args: &Value) -> Result<Value, String> {
        let name = required_string(args, "name")?.trim().to_owned();
        let mut sprint = Sprint::new(name.clone());
        sprint.list = resolve_sprint_list(self.engine()?, args, sprint.list.clone())?;
        sprint.start = nullable_date_arg(args, "start", sprint.start)?;
        sprint.end = nullable_date_arg(args, "end", sprint.end)?;
        sprint.goal = string_arg(args, "goal", sprint.goal.clone())?;
        sprint.capacity_points = nullable_u32_arg(args, "capacity_points", sprint.capacity_points)?;
        if let Some(status) = optional_string(args, "status") {
            sprint.status = parse_sprint_status(status)?;
        }
        let outcome = self.execute(maham_engine::Command::CreateSprint {
            sprint: sprint.clone(),
        })?;
        let engine = self.engine()?;
        let created = engine
            .sprints()
            .iter()
            .rev()
            .find(|candidate| candidate.name.eq_ignore_ascii_case(name.trim()))
            .map(sprint_entry);
        Ok(json!({ "sprint": created, "notice": outcome.notice }))
    }

    fn sprint_update(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "id")?.to_owned();
        let existing = {
            let engine = self.engine()?;
            engine
                .sprints()
                .iter()
                .find(|sprint| {
                    sprint.id.eq_ignore_ascii_case(&raw)
                        || sprint.name.eq_ignore_ascii_case(&raw)
                })
                .cloned()
                .ok_or_else(|| format!("Sprint '{raw}' was not found."))?
        };
        let mut sprint = existing;
        if let Some(name) = optional_string(args, "name") {
            sprint.name = name.trim().to_owned();
        }
        sprint.list = resolve_sprint_list(self.engine()?, args, sprint.list.clone())?;
        sprint.start = nullable_date_arg(args, "start", sprint.start)?;
        sprint.end = nullable_date_arg(args, "end", sprint.end)?;
        sprint.goal = string_arg(args, "goal", sprint.goal.clone())?;
        sprint.capacity_points = nullable_u32_arg(args, "capacity_points", sprint.capacity_points)?;
        if let Some(status) = optional_string(args, "status") {
            sprint.status = parse_sprint_status(status)?;
        }
        let id = sprint.id.clone();
        let outcome = self.execute(maham_engine::Command::UpdateSprint { sprint })?;
        let engine = self.engine()?;
        let updated = engine
            .sprints()
            .iter()
            .find(|sprint| sprint.id == id)
            .map(sprint_entry);
        Ok(json!({ "sprint": updated, "notice": outcome.notice }))
    }

    fn sprint_delete(&mut self, args: &Value) -> Result<Value, String> {
        let raw = required_string(args, "id")?.to_owned();
        let id = {
            let engine = self.engine()?;
            engine
                .sprints()
                .iter()
                .find(|sprint| {
                    sprint.id.eq_ignore_ascii_case(&raw)
                        || sprint.name.eq_ignore_ascii_case(&raw)
                })
                .map(|sprint| sprint.id.clone())
                .ok_or_else(|| format!("Sprint '{raw}' was not found."))?
        };
        let outcome = self.execute(maham_engine::Command::DeleteSprint { id: id.clone() })?;
        Ok(json!({ "deleted": id, "notice": outcome.notice }))
    }

    fn reload_task_task(&self, key: &str) -> Result<Task, String> {
        self.engine()?
            .task(key)
            .cloned()
            .ok_or_else(|| format!("Task '{key}' could not be reloaded."))
    }

    // @@APPEND_HANDLERS@@
}

// @@APPEND_HELPERS@@

pub(crate) fn extra_tool_definitions() -> Vec<Value> {
    crate::extra_defs::definitions()
}

// ----------------------------------------------------------------------
// Helpers
// ----------------------------------------------------------------------

fn string_arg(args: &Value, key: &str, current: String) -> Result<String, String> {
    match args.get(key) {
        None => Ok(current),
        Some(Value::Null) => Ok(String::new()),
        Some(Value::String(text)) => Ok(text.trim().to_owned()),
        Some(_) => Err(format!("'{key}' must be a string or null.")),
    }
}

fn opt_string_arg(
    args: &Value,
    key: &str,
    current: Option<String>,
) -> Result<Option<String>, String> {
    match args.get(key) {
        None => Ok(current),
        Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let trimmed = text.trim().to_owned();
            Ok(if trimmed.is_empty() { None } else { Some(trimmed) })
        }
        Some(_) => Err(format!("'{key}' must be a string or null.")),
    }
}

fn bool_arg(args: &Value, key: &str, current: bool) -> Result<bool, String> {
    match args.get(key) {
        None => Ok(current),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| format!("'{key}' must be a boolean.")),
    }
}

fn string_list_arg(
    args: &Value,
    key: &str,
    current: Vec<String>,
) -> Result<Vec<String>, String> {
    match args.get(key) {
        None => Ok(current),
        Some(Value::Null) => Ok(Vec::new()),
        Some(value) => string_list(value),
    }
}

fn nullable_date_arg(
    args: &Value,
    key: &str,
    current: Option<NaiveDate>,
) -> Result<Option<NaiveDate>, String> {
    match args.get(key) {
        None => Ok(current),
        Some(value) => parse_optional_date(value, key),
    }
}

fn nullable_u32_arg(args: &Value, key: &str, current: Option<u32>) -> Result<Option<u32>, String> {
    match args.get(key) {
        None => Ok(current),
        Some(Value::Null) => Ok(None),
        Some(value) => Ok(Some(
            value
                .as_u64()
                .and_then(|number| u32::try_from(number).ok())
                .ok_or_else(|| format!("'{key}' must be a whole number or null."))?,
        )),
    }
}

fn number_arg(value: &Value, key: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("'{key}' must be a finite number."))
}

fn nullable_string_patch(args: &Value, key: &str) -> Result<Option<Option<String>>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(text)) => {
            let trimmed = text.trim().to_owned();
            Ok(Some(if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }))
        }
        Some(_) => Err(format!("'{key}' must be a string or null.")),
    }
}

fn parse_datetime(raw: &str, key: &str) -> Result<DateTime<Utc>, String> {
    DateTime::parse_from_rfc3339(raw.trim())
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| format!("'{key}' must be an RFC 3339 timestamp such as 2026-12-18T09:00:00Z."))
}

fn parse_status_kind(raw: &str) -> Result<Status, String> {
    match raw.trim().to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
        "todo" | "to_do" | "open" | "not_started" | "pending" => Ok(Status::Todo),
        "in_progress" | "inprogress" | "doing" | "active" => Ok(Status::InProgress),
        "done" | "complete" | "completed" | "closed" => Ok(Status::Done),
        other => Err(format!(
            "Unknown status kind '{other}' (use todo, in_progress, or done)."
        )),
    }
}

fn parse_goal_target_kind(raw: &str) -> Result<GoalTargetKind, String> {
    match raw.to_ascii_lowercase().replace(['-', ' ', '_'], "").as_str() {
        "number" | "numeric" => Ok(GoalTargetKind::Number),
        "currency" | "money" => Ok(GoalTargetKind::Currency),
        "boolean" | "bool" | "truefalse" => Ok(GoalTargetKind::Boolean),
        "tasks" | "task" | "taskcompletion" => Ok(GoalTargetKind::Tasks),
        other => Err(format!(
            "Unknown goal target kind '{other}' (use number, currency, boolean, or tasks)."
        )),
    }
}

fn parse_doc_kind(raw: &str) -> Result<DocKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "page" => Ok(DocKind::Page),
        "notepad" | "note" => Ok(DocKind::Notepad),
        "sheet" | "spreadsheet" => Ok(DocKind::Sheet),
        other => Err(format!(
            "Unknown Doc kind '{other}' (use page, notepad, or sheet)."
        )),
    }
}

fn parse_sprint_status(raw: &str) -> Result<String, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "planned" => Ok("planned".to_owned()),
        "active" => Ok("active".to_owned()),
        "closed" => Ok("closed".to_owned()),
        other => Err(format!(
            "Unknown sprint status '{other}' (use planned, active, or closed)."
        )),
    }
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut lookup = [255u8; 256];
    for (index, byte) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        lookup[*byte as usize] = index as u8;
    }
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    let mut padding = 0usize;
    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            padding += 1;
            continue;
        }
        let value = lookup[byte as usize];
        if value == 255 {
            return Err("'content_base64' is not valid base64.".to_owned());
        }
        if padding > 0 {
            return Err("'content_base64' has characters after its padding.".to_owned());
        }
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    if padding > 2 || (padding > 0 && bits == 0 && out.is_empty() && !input.trim().is_empty()) {
        return Err("'content_base64' is not valid base64.".to_owned());
    }
    Ok(out)
}

fn canonical_space(engine: &Engine, raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    engine
        .spaces()
        .iter()
        .find(|space| space.eq_ignore_ascii_case(raw))
        .cloned()
        .ok_or_else(|| format!("Space '{raw}' was not found."))
}

fn folder_target(engine: &Engine, raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if let Some(folder) = engine
        .folders()
        .iter()
        .find(|folder| folder.eq_ignore_ascii_case(raw))
    {
        return Ok(folder.clone());
    }
    let matches: Vec<&String> = engine
        .folders()
        .iter()
        .filter(|folder| maham_engine::list_name(folder).eq_ignore_ascii_case(raw))
        .collect();
    match matches.as_slice() {
        [folder] => Ok((*folder).clone()),
        [] => Err(format!("Folder '{raw}' was not found.")),
        _ => Err(format!(
            "Folder name '{raw}' is ambiguous; use the full Space/Folder identity."
        )),
    }
}

fn folder_in_space(engine: &Engine, space: &str, raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if let Some(folder) = engine
        .folders()
        .iter()
        .find(|folder| folder.eq_ignore_ascii_case(raw))
    {
        let prefix = format!("{space}/");
        if folder.len() > prefix.len() && folder[..prefix.len()].eq_ignore_ascii_case(&prefix) {
            return Ok(folder[prefix.len()..].to_owned());
        }
        return Ok(maham_engine::list_name(folder).to_owned());
    }
    Ok(raw.to_owned())
}

fn list_identity(engine: &Engine, raw: &str) -> Result<String, String> {
    match list_target(engine, raw)? {
        Some(identity) => Ok(identity),
        None => Err(format!("List '{raw}' was not found.")),
    }
}

fn space_meta_for(engine: &Engine, space: &str) -> SpaceMeta {
    engine
        .config()
        .space_meta
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(space))
        .map(|(_, meta)| meta.clone())
        .unwrap_or_default()
}

fn folder_meta_for(engine: &Engine, folder: &str) -> FolderMeta {
    engine
        .config()
        .folder_meta
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(folder))
        .map(|(_, meta)| meta.clone())
        .unwrap_or_default()
}

fn list_meta_for(engine: &Engine, list: &str) -> ListMeta {
    engine
        .config()
        .list_meta
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(list))
        .map(|(_, meta)| meta.clone())
        .unwrap_or_default()
}

fn space_entry(engine: &Engine, space: &str) -> Value {
    let meta = space_meta_for(engine, space);
    let lists = engine
        .list_summaries()
        .into_iter()
        .filter(|(list, _)| maham_engine::list_space(list) == Some(space))
        .count();
    json!({
        "name": space,
        "lists": lists,
        "description": meta.description,
        "color": meta.color,
        "icon": meta.icon,
        "private": meta.private,
        "id_prefix": meta.id_prefix,
        "default_view": meta.default_view,
        "default_task_type": meta.default_task_type
    })
}

fn folder_entry(engine: &Engine, folder: &str) -> Value {
    let meta = folder_meta_for(engine, folder);
    let parent = folder
        .rsplit_once('/')
        .map(|(parent, _)| parent)
        .unwrap_or("");
    json!({
        "identity": folder,
        "name": maham_engine::list_name(folder),
        "space": maham_engine::list_space(folder),
        "parent": parent,
        "subfolder": maham_engine::list_subfolder(folder).is_some(),
        "description": meta.description,
        "color": meta.color,
        "icon": meta.icon,
        "private": meta.private,
        "default_view": meta.default_view,
        "default_task_type": meta.default_task_type
    })
}

pub(crate) fn list_entry(engine: &Engine, identity: &str) -> Value {
    let meta = list_meta_for(engine, identity);
    let count = engine
        .tasks()
        .iter()
        .filter(|task| task.list.as_deref() == Some(identity))
        .count();
    let favorite = engine
        .config()
        .favorite_lists
        .iter()
        .any(|list| list.eq_ignore_ascii_case(identity));
    json!({
        "identity": identity,
        "name": maham_engine::list_name(identity),
        "space": maham_engine::list_space(identity),
        "folder": maham_engine::list_folder(identity),
        "subfolder": maham_engine::list_subfolder(identity),
        "tasks": count,
        "favorite": favorite,
        "description": meta.description,
        "color": meta.color,
        "icon": meta.icon,
        "start_date": meta.start_date.map(|date| date.to_string()),
        "due_date": meta.due_date.map(|date| date.to_string()),
        "assignee": meta.assignee,
        "private": meta.private,
        "id_prefix": meta.id_prefix,
        "default_view": meta.default_view,
        "default_task_type": meta.default_task_type
    })
}

enum StatusScope {
    Workspace,
    Space(String),
    Folder(String),
    List(String),
}

fn status_scope(engine: &Engine, args: &Value) -> Result<StatusScope, String> {
    if let Some(raw) = optional_string(args, "list") {
        return Ok(StatusScope::List(list_identity(engine, raw)?));
    }
    if let Some(raw) = optional_string(args, "folder") {
        return Ok(StatusScope::Folder(folder_target(engine, raw)?));
    }
    if let Some(raw) = optional_string(args, "space") {
        return Ok(StatusScope::Space(canonical_space(engine, raw)?));
    }
    Ok(StatusScope::Workspace)
}

fn catalogue<'a>(engine: &'a Engine, scope: &StatusScope) -> &'a [StatusDef] {
    match scope {
        StatusScope::Workspace => &engine.config().statuses,
        StatusScope::Space(space) => engine.config().statuses_for_space(space),
        StatusScope::Folder(folder) => engine.config().statuses_for_folder(folder),
        StatusScope::List(list) => engine.config().statuses_for_list(Some(list)),
    }
}

fn scope_json(scope: &StatusScope) -> Value {
    match scope {
        StatusScope::Workspace => json!({ "kind": "workspace" }),
        StatusScope::Space(space) => json!({ "kind": "space", "space": space }),
        StatusScope::Folder(folder) => json!({ "kind": "folder", "folder": folder }),
        StatusScope::List(list) => json!({ "kind": "list", "list": list }),
    }
}

fn status_entry(status: &StatusDef) -> Value {
    json!({
        "id": status.id,
        "name": status.name,
        "color": status.color,
        "kind": status.kind.as_str(),
        "kind_label": status.kind.label(),
        "order": status.order,
        "default": status.default
    })
}

fn task_type_entry(task_type: &TaskTypeDef) -> Value {
    json!({
        "id": task_type.id,
        "name": task_type.name,
        "color": task_type.color,
        "icon": task_type.icon,
        "space": task_type.space,
        "folder": task_type.folder,
        "list": task_type.list
    })
}

fn person_entry(person: &maham_engine::Person) -> Value {
    json!({
        "id": person.id,
        "name": person.name,
        "email": person.email,
        "title": person.title,
        "color": person.color,
        "kind": person.kind,
        "active": person.active,
        "archived": person.archived
    })
}

fn goal_target_index(goal: &Goal, raw: &str) -> Result<usize, String> {
    let raw = raw.trim();
    goal.targets
        .iter()
        .position(|target| {
            target.id.eq_ignore_ascii_case(raw) || target.name.eq_ignore_ascii_case(raw)
        })
        .ok_or_else(|| format!("Goal target '{raw}' was not found."))
}

fn goal_kind_key(kind: GoalTargetKind) -> &'static str {
    match kind {
        GoalTargetKind::Number => "number",
        GoalTargetKind::Currency => "currency",
        GoalTargetKind::Boolean => "boolean",
        GoalTargetKind::Tasks => "tasks",
    }
}

pub(crate) fn goal_detail(engine: &Engine, goal: &Goal) -> Value {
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
                "kind_key": goal_kind_key(target.kind),
                "start": target.start,
                "current": current,
                "target": total,
                "stored_current": target.current,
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
        "archived": goal.archived,
        "progress": engine.goal_progress(goal),
        "targets": targets,
        "updates": goal.updates,
        "created_at": goal.created_at.to_rfc3339(),
        "updated_at": goal.updated_at.to_rfc3339()
    })
}

fn resolve_linked_list(engine: &Engine, args: &Value) -> Result<Option<String>, String> {
    match args.get("linked_list") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => Ok(Some(list_identity(engine, text)?)),
        Some(_) => Err("'linked_list' must be a list identity or name, or null.".to_owned()),
    }
}

fn resolve_linked_task(engine: &Engine, args: &Value) -> Result<Option<String>, String> {
    match args.get("linked_task") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => Ok(Some(resolve_task(engine, text)?.key())),
        Some(_) => Err("'linked_task' must be a task key or id, or null.".to_owned()),
    }
}

fn resolve_doc_comment_id(engine: &Engine, doc_id: &str, raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    engine
        .doc(doc_id)
        .and_then(|doc| {
            doc.comments
                .iter()
                .find(|comment| comment.id.eq_ignore_ascii_case(raw))
        })
        .map(|comment| comment.id.clone())
        .ok_or_else(|| format!("Doc comment '{raw}' was not found."))
}

fn sprint_entry(sprint: &Sprint) -> Value {
    json!({
        "id": sprint.id,
        "name": sprint.name,
        "list": sprint.list,
        "start": sprint.start.map(|date| date.to_string()),
        "end": sprint.end.map(|date| date.to_string()),
        "goal": sprint.goal,
        "capacity_points": sprint.capacity_points,
        "status": sprint.status,
        "created_at": sprint.created_at.to_rfc3339()
    })
}

fn resolve_sprint_list(
    engine: &Engine,
    args: &Value,
    current: Option<String>,
) -> Result<Option<String>, String> {
    match args.get("list") {
        None => Ok(current),
        Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => Ok(Some(list_identity(engine, text)?)),
        Some(_) => Err("'list' must be a list identity or name, or null.".to_owned()),
    }
}
