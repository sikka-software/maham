//! Filtering vocabulary shared by the engine and the UI.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::Task;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    #[default]
    All,
    Today,
    Todo,
    InProgress,
    Done,
}

impl Filter {
    /// Pills shown in the top bar, in this order.
    pub const QUICK: [Filter; 4] = [Filter::All, Filter::Today, Filter::Todo, Filter::Done];

    /// Every filter, including the one only exposed in the sidebar.
    pub const ALL: [Filter; 5] = [
        Filter::All,
        Filter::Today,
        Filter::Todo,
        Filter::InProgress,
        Filter::Done,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Today => "Today",
            Filter::Todo => "To do",
            Filter::InProgress => "In progress",
            Filter::Done => "Done",
        }
    }

    pub fn matches(self, task: &Task, today: NaiveDate) -> bool {
        match self {
            Filter::All => true,
            // "Today" is an action view: overdue work belongs here too.
            Filter::Today => !task.is_done() && task.due_date.is_some_and(|due| due <= today),
            Filter::Todo => task.status_kind == crate::model::Status::Todo,
            Filter::InProgress => task.status_kind == crate::model::Status::InProgress,
            Filter::Done => task.is_done(),
        }
    }
}

/// Due-date conditions used by the filter builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DueFilter {
    Today,
    Overdue,
    ThisWeek,
    NoDate,
}

impl DueFilter {
    pub const ALL: [DueFilter; 4] = [
        DueFilter::Today,
        DueFilter::Overdue,
        DueFilter::ThisWeek,
        DueFilter::NoDate,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DueFilter::Today => "Today",
            DueFilter::Overdue => "Overdue",
            DueFilter::ThisWeek => "This week",
            DueFilter::NoDate => "No date",
        }
    }

    /// Stable storage key used in view settings.
    pub fn key(self) -> &'static str {
        match self {
            DueFilter::Today => "today",
            DueFilter::Overdue => "overdue",
            DueFilter::ThisWeek => "this_week",
            DueFilter::NoDate => "no_date",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "today" => Some(DueFilter::Today),
            "overdue" => Some(DueFilter::Overdue),
            "this_week" => Some(DueFilter::ThisWeek),
            "no_date" => Some(DueFilter::NoDate),
            _ => None,
        }
    }

    pub fn matches(self, task: &Task, today: NaiveDate) -> bool {
        match self {
            DueFilter::Today => task.due_date == Some(today),
            DueFilter::Overdue => !task.is_done() && task.due_date.is_some_and(|due| due < today),
            DueFilter::ThisWeek => task
                .due_date
                .is_some_and(|due| due >= today && due <= today + chrono::Duration::days(7)),
            DueFilter::NoDate => task.due_date.is_none(),
        }
    }
}

/// One filter condition in a view's condition list. The single-value
/// accessors on `Engine` (`status_filter`, `tag_filter`, …) are derived from
/// the first condition of each kind so existing chips and prefill keep
/// working while the panel can stack several conditions, including
/// custom-field ones, combined with match-all or match-any.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FilterCondition {
    Status {
        status: String,
    },
    Priority {
        priority: crate::model::Priority,
    },
    Due {
        due: DueFilter,
    },
    Assignee {
        person: String,
    },
    Watcher {
        person: String,
    },
    /// Tasks created by this person; `"me"` resolves to the current user.
    Creator {
        person: String,
    },
    /// Tasks with a comment assigned to this person.
    CommentAssignee {
        person: String,
    },
    Tag {
        tag: String,
    },
    TaskType {
        task_type: String,
    },
    FieldEquals {
        field: String,
        value: String,
    },
    FieldNotEquals {
        field: String,
        value: String,
    },
    FieldContains {
        field: String,
        value: String,
    },
    FieldIsEmpty {
        field: String,
    },
    FieldIsNotEmpty {
        field: String,
    },
}

impl FilterCondition {
    /// Short label for chips and panel rows. `field_name` resolves a custom
    /// field id to its display name when the catalogue is available.
    pub fn label(&self) -> String {
        match self {
            FilterCondition::Status { status } => format!("Status: {status}"),
            FilterCondition::Priority { priority } => {
                format!("Priority: {}", priority.label())
            }
            FilterCondition::Due { due } => format!("Due: {}", due.label()),
            FilterCondition::Assignee { person } => format!("Assignee: {person}"),
            FilterCondition::Watcher { person } => format!("Watcher: {person}"),
            FilterCondition::Creator { person } => format!("Creator: {person}"),
            FilterCondition::CommentAssignee { person } => {
                format!("Comment assignee: {person}")
            }
            FilterCondition::Tag { tag } => format!("Tag: #{tag}"),
            FilterCondition::TaskType { task_type } => format!("Type: {task_type}"),
            FilterCondition::FieldEquals { field, value } => format!("{field} is {value}"),
            FilterCondition::FieldNotEquals { field, value } => {
                format!("{field} is not {value}")
            }
            FilterCondition::FieldContains { field, value } => {
                format!("{field} contains {value}")
            }
            FilterCondition::FieldIsEmpty { field } => format!("{field} is empty"),
            FilterCondition::FieldIsNotEmpty { field } => format!("{field} is not empty"),
        }
    }

    /// Discriminant key used to replace same-kind conditions.
    pub fn kind_key(&self) -> &'static str {
        match self {
            FilterCondition::Status { .. } => "status",
            FilterCondition::Priority { .. } => "priority",
            FilterCondition::Due { .. } => "due",
            FilterCondition::Assignee { .. } => "assignee",
            FilterCondition::Watcher { .. } => "watcher",
            FilterCondition::Creator { .. } => "creator",
            FilterCondition::CommentAssignee { .. } => "comment_assignee",
            FilterCondition::Tag { .. } => "tag",
            FilterCondition::TaskType { .. } => "task_type",
            FilterCondition::FieldEquals { field, .. } => {
                let _ = field;
                "field"
            }
            FilterCondition::FieldNotEquals { .. } => "field",
            FilterCondition::FieldContains { .. } => "field",
            FilterCondition::FieldIsEmpty { .. } => "field",
            FilterCondition::FieldIsNotEmpty { .. } => "field",
        }
    }

    /// Whether two conditions belong to the same replaceable group: same
    /// kind, and for custom-field conditions, the same field.
    pub fn is_same_group(&self, other: &FilterCondition) -> bool {
        if self.kind_key() != other.kind_key() {
            return false;
        }
        fn field_of<'a>(condition: &'a FilterCondition) -> Option<&'a str> {
            match condition {
                FilterCondition::FieldEquals { field, .. }
                | FilterCondition::FieldNotEquals { field, .. }
                | FilterCondition::FieldContains { field, .. }
                | FilterCondition::FieldIsEmpty { field }
                | FilterCondition::FieldIsNotEmpty { field } => Some(field.as_str()),
                _ => None,
            }
        }
        match (field_of(self), field_of(other)) {
            (Some(left), Some(right)) => left.eq_ignore_ascii_case(right),
            _ => true,
        }
    }

    /// Replaces a `"me"` person value with the current user's name.
    pub fn resolved_me(&self, me: &str) -> FilterCondition {
        let resolve = |person: &str| {
            if person.eq_ignore_ascii_case("me") {
                me.to_owned()
            } else {
                person.to_owned()
            }
        };
        match self {
            FilterCondition::Assignee { person } => FilterCondition::Assignee {
                person: resolve(person),
            },
            FilterCondition::Watcher { person } => FilterCondition::Watcher {
                person: resolve(person),
            },
            FilterCondition::Creator { person } => FilterCondition::Creator {
                person: resolve(person),
            },
            FilterCondition::CommentAssignee { person } => FilterCondition::CommentAssignee {
                person: resolve(person),
            },
            other => other.clone(),
        }
    }

    pub fn matches(
        &self,
        task: &Task,
        today: NaiveDate,
        fields: &[crate::view::FieldDef],
        tasks: &[Task],
    ) -> bool {
        match self {
            FilterCondition::Status { status } => {
                task.status.eq_ignore_ascii_case(status)
                    || task.status_name.eq_ignore_ascii_case(status)
            }
            FilterCondition::Priority { priority } => task.priority == *priority,
            FilterCondition::Due { due } => due.matches(task, today),
            FilterCondition::Assignee { person } => task
                .assignees
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(person)),
            FilterCondition::Watcher { person } => task
                .watchers
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(person)),
            FilterCondition::Creator { person } => task.created_by.eq_ignore_ascii_case(person),
            FilterCondition::CommentAssignee { person } => task.comments.iter().any(|comment| {
                comment
                    .assigned_to
                    .as_deref()
                    .is_some_and(|assignee| assignee.eq_ignore_ascii_case(person))
            }),
            FilterCondition::Tag { tag } => task
                .tags
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(tag.trim_start_matches('#'))),
            FilterCondition::TaskType { task_type } => {
                task.task_type.eq_ignore_ascii_case(task_type)
            }
            FilterCondition::FieldEquals { field, value } => {
                field_display(task, fields, tasks, field)
                    .is_some_and(|current| current.eq_ignore_ascii_case(value))
            }
            FilterCondition::FieldNotEquals { field, value } => {
                field_display(task, fields, tasks, field)
                    .is_none_or(|current| !current.eq_ignore_ascii_case(value))
            }
            FilterCondition::FieldContains { field, value } => {
                { field_display(task, fields, tasks, field) }
                    .is_some_and(|current| current.to_lowercase().contains(&value.to_lowercase()))
            }
            FilterCondition::FieldIsEmpty { field } => field_display(task, fields, tasks, field)
                .is_none_or(|current| current.trim().is_empty()),
            FilterCondition::FieldIsNotEmpty { field } => field_display(task, fields, tasks, field)
                .is_some_and(|current| !current.trim().is_empty()),
        }
    }
}

fn field_display(
    task: &Task,
    fields: &[crate::view::FieldDef],
    tasks: &[Task],
    field_ref: &str,
) -> Option<String> {
    let def = fields.iter().find(|field| {
        field.id.eq_ignore_ascii_case(field_ref) || field.name.eq_ignore_ascii_case(field_ref)
    });
    match def {
        Some(def) if def.kind == crate::view::FieldKind::Relationship => {
            let keys = match task.fields.get(&def.id) {
                Some(crate::model::FieldValue::List(values)) => values.clone(),
                Some(crate::model::FieldValue::Text(text)) => text
                    .split(',')
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .collect(),
                _ => Vec::new(),
            };
            let titles: Vec<String> = keys
                .iter()
                .filter_map(|key| {
                    tasks
                        .iter()
                        .find(|candidate| candidate.key() == *key)
                        .map(|candidate| candidate.title.clone())
                })
                .collect();
            (!titles.is_empty()).then(|| titles.join(", "))
        }
        Some(def) => crate::model::resolved_field_value(task, def, fields, tasks)
            .map(|value| value.display_text()),
        None => task.fields.get(field_ref).map(|value| value.display_text()),
    }
}

/// Whether a task passes a condition list: every condition when
/// `match_any` is false, at least one when true. An empty list passes.
pub fn conditions_match(
    conditions: &[FilterCondition],
    match_any: bool,
    task: &Task,
    today: NaiveDate,
    fields: &[crate::view::FieldDef],
    tasks: &[Task],
) -> bool {
    if conditions.is_empty() {
        return true;
    }
    if match_any {
        conditions
            .iter()
            .any(|condition| condition.matches(task, today, fields, tasks))
    } else {
        conditions
            .iter()
            .all(|condition| condition.matches(task, today, fields, tasks))
    }
}

/// Full view-condition evaluation: the flat condition list (match-all or
/// match-any) ANDed with each OR group (a task passes a group when any of
/// its conditions matches). `"me"` person values resolve against `me`.
pub fn conditions_and_groups_match(
    conditions: &[FilterCondition],
    match_any: bool,
    groups: &[Vec<FilterCondition>],
    task: &Task,
    today: NaiveDate,
    fields: &[crate::view::FieldDef],
    tasks: &[Task],
    me: &str,
) -> bool {
    let resolved: Vec<FilterCondition> = conditions.iter().map(|c| c.resolved_me(me)).collect();
    if !conditions_match(&resolved, match_any, task, today, fields, tasks) {
        return false;
    }
    groups.iter().all(|group| {
        group.is_empty()
            || group.iter().any(|condition| {
                condition
                    .resolved_me(me)
                    .matches(task, today, fields, tasks)
            })
    })
}

/// A declarative task query: conditions (+ OR groups), list scope, free-text
/// search, visibility flags, and pagination. Evaluated by [`query_tasks`]
/// and exposed on the engine as `query_task_keys`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum QuerySort {
    #[default]
    WorkspaceOrder,
    Title,
    DueDate,
    CreatedAt,
    Status,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TaskQuery {
    pub conditions: Vec<FilterCondition>,
    pub match_any: bool,
    pub groups: Vec<Vec<FilterCondition>>,
    pub list_filter: ListFilter,
    pub search: String,
    pub include_archived: bool,
    pub include_subtasks: bool,
    pub include_done: bool,
    pub sort: QuerySort,
    pub sort_descending: bool,
    pub offset: usize,
    pub limit: Option<usize>,
}

/// Runs a [`TaskQuery`] over `tasks`, returning matching task keys in input
/// order (callers sort). Archived/subtask/done visibility follows the query.
pub fn query_tasks(
    tasks: &[Task],
    fields: &[crate::view::FieldDef],
    query: &TaskQuery,
    today: NaiveDate,
    me: &str,
) -> Vec<String> {
    let mut matched: Vec<&Task> = tasks
        .iter()
        .filter(|task| query.include_archived || !task.archived)
        .filter(|task| query.include_subtasks || task.parent.is_none())
        .filter(|task| query.include_done || !task.is_done())
        .filter(|task| query.list_filter.matches(task))
        .filter(|task| {
            conditions_and_groups_match(
                &query.conditions,
                query.match_any,
                &query.groups,
                task,
                today,
                fields,
                tasks,
                me,
            )
        })
        .filter(|task| task.matches_query(&query.search))
        .collect();
    let descending = query.sort_descending;
    match query.sort {
        QuerySort::WorkspaceOrder => {}
        QuerySort::Title => matched.sort_by(|a, b| {
            let cmp = a.title.to_lowercase().cmp(&b.title.to_lowercase());
            if descending {
                cmp.reverse()
            } else {
                cmp
            }
        }),
        QuerySort::DueDate => matched.sort_by(|a, b| {
            let cmp = (a.due_date, a.due_time)
                .cmp(&(b.due_date, b.due_time))
                .then_with(|| a.created_at.cmp(&b.created_at));
            if descending {
                cmp.reverse()
            } else {
                cmp
            }
        }),
        QuerySort::CreatedAt => matched.sort_by(|a, b| {
            let cmp = a.created_at.cmp(&b.created_at);
            if descending {
                cmp.reverse()
            } else {
                cmp
            }
        }),
        QuerySort::Status => matched.sort_by(|a, b| {
            let cmp = a
                .status_name
                .to_lowercase()
                .cmp(&b.status_name.to_lowercase())
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
            if descending {
                cmp.reverse()
            } else {
                cmp
            }
        }),
    }
    let mut keys: Vec<String> = matched.iter().map(|task| task.key()).collect();
    if query.offset > 0 {
        keys.drain(..query.offset.min(keys.len()));
    }
    if let Some(limit) = query.limit {
        keys.truncate(limit);
    }
    keys
}

/// Optional list scope applied on top of the status filter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum ListFilter {
    /// Tasks from every list, including unfiled tasks.
    #[default]
    Any,
    /// Only tasks that do not live in a list folder.
    Inbox,
    /// Only tasks whose list lives inside the named space.
    Space(String),
    /// Only tasks whose list lives inside the named folder.
    Folder { space: String, folder: String },
    /// Only tasks whose file lives in the named list folder.
    List(String),
}

impl ListFilter {
    pub fn matches(&self, task: &Task) -> bool {
        match self {
            ListFilter::Any => true,
            ListFilter::Inbox => task.list.is_none(),
            ListFilter::Space(space) => task
                .list
                .as_deref()
                .and_then(crate::model::list_space)
                .is_some_and(|existing| existing.eq_ignore_ascii_case(space)),
            ListFilter::Folder { space, folder } => task.list.as_deref().is_some_and(|list| {
                crate::model::list_space(list).is_some_and(|s| s.eq_ignore_ascii_case(space))
                    && match folder.split_once('/') {
                        Some((top, subfolder)) => {
                            crate::model::list_folder(list)
                                .is_some_and(|f| f.eq_ignore_ascii_case(top))
                                && crate::model::list_subfolder(list)
                                    .is_some_and(|f| f.eq_ignore_ascii_case(subfolder))
                        }
                        None => crate::model::list_folder(list)
                            .is_some_and(|f| f.eq_ignore_ascii_case(folder)),
                    }
            }),
            ListFilter::List(name) => task.list.as_deref() == Some(name.as_str()),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            ListFilter::Any => "All lists",
            ListFilter::Inbox => "Inbox",
            ListFilter::Space(space) => space,
            ListFilter::Folder { folder, .. } => folder,
            ListFilter::List(name) => name,
        }
    }

    pub fn is_active(&self) -> bool {
        !matches!(self, ListFilter::Any)
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            ListFilter::List(name) => Some(name),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub all: usize,
    pub today: usize,
    pub todo: usize,
    pub in_progress: usize,
    pub done: usize,
}

impl Counts {
    /// Counts a borrowed task stream without cloning every task first.
    pub fn from_tasks<'a>(tasks: impl IntoIterator<Item = &'a Task>, today: NaiveDate) -> Self {
        let mut counts = Counts::default();
        for task in tasks {
            counts.all += 1;
            if task.is_done() {
                counts.done += 1;
            }
            if task.status_kind == crate::model::Status::Todo {
                counts.todo += 1;
            }
            if task.status_kind == crate::model::Status::InProgress {
                counts.in_progress += 1;
            }
            if Filter::Today.matches(task, today) {
                counts.today += 1;
            }
        }
        counts
    }

    pub fn open(&self) -> usize {
        self.todo + self.in_progress
    }

    pub fn for_filter(&self, filter: Filter) -> usize {
        match filter {
            Filter::All => self.all,
            Filter::Today => self.today,
            Filter::Todo => self.todo,
            Filter::InProgress => self.in_progress,
            Filter::Done => self.done,
        }
    }
}

/// Shared ordering: active tasks first, then due date, priority, recency.
pub fn compare_tasks(a: &Task, b: &Task) -> std::cmp::Ordering {
    match (a.order, b.order) {
        (Some(left), Some(right)) => return left.total_cmp(&right),
        (Some(_), None) => return std::cmp::Ordering::Greater,
        (None, Some(_)) => return std::cmp::Ordering::Less,
        (None, None) => {}
    }
    a.is_done()
        .cmp(&b.is_done())
        .then_with(|| a.due_rank().cmp(&b.due_rank()))
        .then_with(|| match (a.rank, b.rank) {
            (Some(left), Some(right)) => right.total_cmp(&left),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        })
        .then_with(|| b.priority.rank().cmp(&a.priority.rank()))
        .then_with(|| b.created_at.cmp(&a.created_at))
        .then_with(|| a.title.cmp(&b.title))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    #[test]
    fn legacy_view_settings_singles_become_conditions() {
        let mut settings = crate::view::ViewSettings {
            status_filter: Some("todo".to_owned()),
            priority_filter: Some(crate::model::Priority::High),
            due_filter: Some("overdue".to_owned()),
            tag_filter: Some("bug".to_owned()),
            ..Default::default()
        };
        let conditions = settings.effective_conditions();
        assert_eq!(conditions.len(), 4);
        assert!(matches!(conditions[0], FilterCondition::Status { .. }));
        assert!(matches!(
            conditions[1],
            FilterCondition::Priority {
                priority: crate::model::Priority::High
            }
        ));
        assert!(matches!(conditions[2], FilterCondition::Due { .. }));
        assert!(matches!(conditions[3], FilterCondition::Tag { .. }));

        // Normalization folds the singles into the stored list.
        settings.conditions = settings.effective_conditions();
        assert_eq!(settings.effective_conditions().len(), 4);
    }

    #[test]
    fn conditions_match_field_and_watcher() {
        use crate::model::FieldValue;
        use std::collections::BTreeMap;
        let mut task = Task::new("a", "A", chrono::Utc::now());
        task.watchers = vec!["Ada".to_owned()];
        task.fields = BTreeMap::from([("stage".to_owned(), FieldValue::Text("build".into()))]);
        let today = date(10);
        let fields = vec![crate::view::FieldDef::new(
            "stage",
            "Stage",
            crate::view::FieldKind::Text,
        )];
        assert!(FilterCondition::Watcher {
            person: "ada".into()
        }
        .matches(&task, today, &fields, &[]));
        assert!(FilterCondition::FieldContains {
            field: "Stage".into(),
            value: "BUIL".into()
        }
        .matches(&task, today, &fields, &[]));
        assert!(!FilterCondition::FieldIsEmpty {
            field: "stage".into()
        }
        .matches(&task, today, &fields, &[]));
        assert!(conditions_match(
            &[
                FilterCondition::Watcher {
                    person: "Ada".into()
                },
                FilterCondition::FieldIsEmpty {
                    field: "stage".into()
                },
            ],
            true,
            &task,
            today,
            &fields,
            &[],
        ));
    }

    #[test]
    fn task_query_filters_paginates_and_respects_visibility() {
        let mut done = Task::new("done", "Done needle", chrono::Utc::now());
        done.status = "done".to_owned();
        done.status_name = "Done".to_owned();
        done.status_kind = crate::model::Status::Done;
        let mut open = Task::new("open", "Open needle", chrono::Utc::now());
        open.status = "todo".to_owned();
        let mut archived = Task::new("arch", "Archived needle", chrono::Utc::now());
        archived.archived = true;
        let tasks = vec![done, open, archived];
        let query = TaskQuery {
            search: "needle".to_owned(),
            limit: Some(1),
            ..Default::default()
        };
        let keys = query_tasks(&tasks, &[], &query, date(10), "You");
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].contains("open"), true);
        let with_done = TaskQuery {
            include_done: true,
            include_archived: true,
            ..Default::default()
        };
        assert_eq!(
            query_tasks(&tasks, &[], &with_done, date(10), "You").len(),
            3
        );
        let paged = TaskQuery {
            include_done: true,
            include_archived: true,
            offset: 2,
            limit: Some(1),
            ..Default::default()
        };
        assert_eq!(query_tasks(&tasks, &[], &paged, date(10), "You").len(), 1);
        let sorted = TaskQuery {
            include_done: true,
            include_archived: true,
            sort: QuerySort::Title,
            sort_descending: true,
            ..Default::default()
        };
        let keys = query_tasks(&tasks, &[], &sorted, date(10), "You");
        assert!(keys[0].contains("open"), "{keys:?}");
        assert!(keys[2].contains("arch"), "{keys:?}");
    }

    #[test]
    fn creator_comment_assignee_me_and_or_groups() {
        let mut task = Task::new("a", "A", chrono::Utc::now());
        task.created_by = "Ada".to_owned();
        task.comments.push(crate::model::Comment {
            assigned_to: Some("Ada".to_owned()),
            ..crate::model::Comment::new("note")
        });
        let today = date(10);
        assert!(FilterCondition::Creator {
            person: "me".into()
        }
        .resolved_me("Ada")
        .matches(&task, today, &[], &[]));
        assert!(FilterCondition::CommentAssignee {
            person: "Ada".into()
        }
        .matches(&task, today, &[], &[]));
        // Flat list empty, one OR group: status matches OR priority matches.
        let groups = vec![vec![
            FilterCondition::Status {
                status: "done".into(),
            },
            FilterCondition::Creator {
                person: "me".into(),
            },
        ]];
        assert!(conditions_and_groups_match(
            &[],
            false,
            &groups,
            &task,
            today,
            &[],
            &[],
            "Ada",
        ));
        let miss = vec![vec![FilterCondition::Status {
            status: "done".into(),
        }]];
        assert!(!conditions_and_groups_match(
            &[],
            false,
            &miss,
            &task,
            today,
            &[],
            &[],
            "Ada",
        ));
    }

    #[test]
    fn explicit_order_sorts_after_default_tasks() {
        let now = chrono::Utc::now();
        let first = Task::new("a", "A", now);
        let mut ordered = Task::new("b", "B", now);
        ordered.order = Some(2.0);
        assert_eq!(compare_tasks(&first, &ordered), std::cmp::Ordering::Less);
        let mut later = Task::new("c", "C", now);
        later.order = Some(3.0);
        assert_eq!(compare_tasks(&ordered, &later), std::cmp::Ordering::Less);
    }

    #[test]
    fn today_includes_overdue_but_not_done() {
        let today = date(10);
        let mut task = Task::new("a", "A", chrono::Utc::now());
        task.due_date = Some(date(9));
        assert!(Filter::Today.matches(&task, today));
        task.status = "done".to_owned();
        task.status_kind = Status::Done;
        assert!(!Filter::Today.matches(&task, today));
        task.status = "todo".to_owned();
        task.status_kind = Status::Todo;
        task.due_date = Some(date(11));
        assert!(!Filter::Today.matches(&task, today));
    }

    #[test]
    fn counts_are_consistent() {
        let today = date(10);
        let mut a = Task::new("a", "A", chrono::Utc::now());
        a.due_date = Some(today);
        let mut b = Task::new("b", "B", chrono::Utc::now());
        b.status = "in_progress".to_owned();
        b.status_kind = Status::InProgress;
        let mut c = Task::new("c", "C", chrono::Utc::now());
        c.status = "done".to_owned();
        c.status_kind = Status::Done;
        let counts = Counts::from_tasks(&[a, b, c], today);
        assert_eq!(counts.all, 3);
        assert_eq!(counts.today, 1);
        assert_eq!(counts.todo, 1);
        assert_eq!(counts.in_progress, 1);
        assert_eq!(counts.done, 1);
        assert_eq!(counts.open(), 2);
    }
}
