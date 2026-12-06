//! State and labels for the task duplication dialog.

use maham_engine::{list_folder, list_name, list_space, DuplicateOptions};

/// Values collected by the Duplicate… dialog before the app dispatches
/// [`maham_engine::Command::DuplicateTaskWithOptions`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateDialogState {
    pub key: String,
    pub title: String,
    /// The source list, or `None` for an inbox task.
    pub source_list: Option<String>,
    pub destination: Option<String>,
    pub include_subtasks: bool,
    pub include_comments: bool,
    pub include_attachments: bool,
    pub include_checklists: bool,
    pub include_fields: bool,
    pub include_time: bool,
}

impl DuplicateDialogState {
    pub fn new(key: &str, title: &str, current_list: Option<&str>) -> Self {
        let defaults = DuplicateOptions::default();
        Self {
            key: key.to_owned(),
            title: title.to_owned(),
            source_list: current_list.map(str::to_owned),
            destination: current_list.map(str::to_owned),
            include_subtasks: defaults.include_subtasks,
            include_comments: defaults.include_comments,
            include_attachments: defaults.include_attachments,
            include_checklists: defaults.include_checklists,
            include_fields: defaults.include_fields,
            include_time: defaults.include_time,
        }
    }

    pub fn options(&self) -> DuplicateOptions {
        DuplicateOptions {
            include_subtasks: self.include_subtasks,
            include_comments: self.include_comments,
            include_attachments: self.include_attachments,
            include_checklists: self.include_checklists,
            include_fields: self.include_fields,
            include_time: self.include_time,
            destination_list: self.destination.clone(),
        }
    }

    /// An inbox source duplicates back into the inbox, which is not a list in
    /// [`maham_engine::Engine::lists`], so it needs its own check.
    pub fn can_duplicate(&self, lists: &[String]) -> bool {
        (self.source_list.is_none() && self.destination.is_none())
            || duplicate_enabled(self.destination.as_deref(), lists)
    }
}

/// One heading in the destination picker. Lists inside a space folder share a
/// heading such as `Work / Website`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateListGroup {
    pub label: String,
    pub lists: Vec<String>,
}

/// Full display label for a list identity: `Space / Folder / List`.
pub fn destination_label(list: &str) -> String {
    match (list_space(list), list_folder(list)) {
        (Some(space), Some(folder)) => {
            format!("{space} / {folder} / {}", list_name(list))
        }
        (Some(space), None) => format!("{space} / {}", list_name(list)),
        _ => list_name(list).to_owned(),
    }
}

/// Heading shared by every list in the same space and optional folder.
pub fn group_label(list: &str) -> String {
    match (list_space(list), list_folder(list)) {
        (Some(space), Some(folder)) => format!("{space} / {folder}"),
        (Some(space), None) => space.to_owned(),
        _ => "Other lists".to_owned(),
    }
}

/// Groups list identities in engine order so the picker mirrors the sidebar.
pub fn grouped_destinations(lists: &[String]) -> Vec<DuplicateListGroup> {
    let mut groups: Vec<DuplicateListGroup> = Vec::new();
    for list in lists {
        let label = group_label(list);
        match groups.last_mut() {
            Some(group) if group.label == label => group.lists.push(list.clone()),
            _ => groups.push(DuplicateListGroup {
                label,
                lists: vec![list.clone()],
            }),
        }
    }
    groups
}

/// The Duplicate button stays disabled until a known list is selected.
pub fn duplicate_enabled(destination: Option<&str>, lists: &[String]) -> bool {
    destination.is_some_and(|destination| lists.iter().any(|list| list == destination))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists() -> Vec<String> {
        vec![
            "Personal/Errands".to_owned(),
            "Work/Projects".to_owned(),
            "Work/Website/Design".to_owned(),
            "Work/Website/Engineering".to_owned(),
            "Legacy".to_owned(),
        ]
    }

    #[test]
    fn labels_use_space_folder_and_list_names() {
        assert_eq!(
            destination_label("Work/Website/Design"),
            "Work / Website / Design"
        );
        assert_eq!(destination_label("Work/Projects"), "Work / Projects");
        assert_eq!(destination_label("Legacy"), "Legacy");
        assert_eq!(group_label("Work/Website/Design"), "Work / Website");
        assert_eq!(group_label("Work/Projects"), "Work");
        assert_eq!(group_label("Legacy"), "Other lists");
    }

    #[test]
    fn grouping_follows_engine_order_and_keeps_folders_together() {
        let groups = grouped_destinations(&lists());
        let labels: Vec<&str> = groups.iter().map(|group| group.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Personal", "Work", "Work / Website", "Other lists"]
        );
        assert_eq!(groups[2].lists.len(), 2);
        assert_eq!(groups[2].lists[0], "Work/Website/Design");
        assert_eq!(groups[2].lists[1], "Work/Website/Engineering");
    }

    #[test]
    fn duplicate_is_disabled_without_a_known_destination() {
        let lists = lists();
        assert!(!duplicate_enabled(None, &lists));
        assert!(!duplicate_enabled(Some("Missing/List"), &lists));
        assert!(!duplicate_enabled(Some("Work/Projects"), &[]));
        assert!(duplicate_enabled(Some("Work/Projects"), &lists));
    }

    #[test]
    fn dialog_defaults_match_engine_defaults_and_preselect_the_current_list() {
        let dialog =
            DuplicateDialogState::new("Work/Projects/1-task", "Task", Some("Work/Projects"));
        assert_eq!(dialog.destination.as_deref(), Some("Work/Projects"));
        assert_eq!(
            dialog.options(),
            DuplicateOptions {
                destination_list: Some("Work/Projects".to_owned()),
                ..Default::default()
            }
        );
        assert!(!dialog.include_subtasks);
        assert!(!dialog.include_comments);
        assert!(dialog.include_attachments);
        assert!(dialog.include_checklists);
        assert!(dialog.include_fields);
        assert!(!dialog.include_time);

        let inbox = DuplicateDialogState::new("1-task", "Task", None);
        assert_eq!(inbox.destination, None);
        assert!(!duplicate_enabled(inbox.destination.as_deref(), &lists()));
        assert!(
            inbox.can_duplicate(&lists()),
            "an inbox task can duplicate back into the inbox"
        );
        assert!(
            !dialog.can_duplicate(&[]),
            "a listed task still needs a destination list"
        );
        assert!(dialog.can_duplicate(&lists()));
    }
}
