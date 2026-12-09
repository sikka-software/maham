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
    pub fn from_tasks(tasks: &[Task], today: NaiveDate) -> Self {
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
