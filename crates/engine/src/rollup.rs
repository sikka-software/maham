//! Pure subtask rollup and parent breadcrumb helpers.
//!
//! These functions are presentation inputs: they derive counts from the task
//! graph without writing any field back to a task. A task's manual Progress
//! field is never touched by a rollup.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Task, TaskKey};

/// Direct or nested subtask completion for one parent task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SubtaskRollup {
    pub total: usize,
    pub completed: usize,
}

impl SubtaskRollup {
    pub const EMPTY: Self = Self {
        total: 0,
        completed: 0,
    };

    pub const fn new(total: usize, completed: usize) -> Self {
        Self { total, completed }
    }

    /// Completion percentage, rounded to the nearest integer. A parent with no
    /// subtasks reports 0.
    pub fn percent(self) -> u8 {
        if self.total == 0 {
            return 0;
        }
        (((self.completed * 100) + (self.total / 2)) / self.total).min(100) as u8
    }

    pub fn is_empty(self) -> bool {
        self.total == 0
    }

    pub fn is_complete(self) -> bool {
        self.total > 0 && self.completed >= self.total
    }
}

/// Counts the direct, non-archived children of `parent_key`.
///
/// A missing parent yields an empty rollup: dangling children belong to no
/// visible parent and are promoted to roots by the list tree instead.
pub fn direct_subtask_rollup(tasks: &[Task], parent_key: &str) -> SubtaskRollup {
    if !tasks.iter().any(|task| task.key() == parent_key) {
        return SubtaskRollup::EMPTY;
    }
    let mut rollup = SubtaskRollup::EMPTY;
    for task in tasks {
        if task.archived || task.parent.as_deref() != Some(parent_key) {
            continue;
        }
        rollup.total += 1;
        if task.is_done() {
            rollup.completed += 1;
        }
    }
    rollup
}

/// Counts every non-archived descendant of `parent_key` once.
///
/// The visited set makes corrupt parent links safe: a cycle is counted at most
/// once and cannot recurse forever. Archived subtrees are skipped entirely so
/// hidden work does not inflate the panel's "including nested" stat.
pub fn nested_subtask_rollup(tasks: &[Task], parent_key: &str) -> SubtaskRollup {
    if !tasks.iter().any(|task| task.key() == parent_key) {
        return SubtaskRollup::EMPTY;
    }

    let mut children: BTreeMap<TaskKey, Vec<&Task>> = BTreeMap::new();
    for task in tasks {
        if task.archived {
            continue;
        }
        if let Some(parent) = &task.parent {
            children.entry(parent.clone()).or_default().push(task);
        }
    }

    let mut visited = BTreeSet::from([parent_key.to_owned()]);
    let mut stack = vec![parent_key.to_owned()];
    let mut rollup = SubtaskRollup::EMPTY;
    while let Some(current) = stack.pop() {
        let Some(kids) = children.get(&current) else {
            continue;
        };
        for task in kids {
            let key = task.key();
            if !visited.insert(key.clone()) {
                continue;
            }
            rollup.total += 1;
            if task.is_done() {
                rollup.completed += 1;
            }
            stack.push(key);
        }
    }
    rollup
}

/// Sum of effective estimates over the task and every non-archived
/// descendant. Missing tasks contribute nothing.
pub fn estimate_with_subtasks(tasks: &[Task], parent_key: &str) -> Option<u64> {
    let root = tasks.iter().find(|task| task.key() == parent_key)?;
    let mut total = root.effective_time_estimate().unwrap_or(0);
    let mut children: BTreeMap<TaskKey, Vec<&Task>> = BTreeMap::new();
    for task in tasks {
        if task.archived {
            continue;
        }
        if let Some(parent) = &task.parent {
            children.entry(parent.clone()).or_default().push(task);
        }
    }
    let mut visited = BTreeSet::from([parent_key.to_owned()]);
    let mut stack = vec![parent_key.to_owned()];
    while let Some(current) = stack.pop() {
        let Some(kids) = children.get(&current) else {
            continue;
        };
        for task in kids {
            let key = task.key();
            if !visited.insert(key.clone()) {
                continue;
            }
            total = total.saturating_add(task.effective_time_estimate().unwrap_or(0));
            stack.push(key);
        }
    }
    (total > 0).then_some(total)
}

/// Tracked seconds over the task and every descendant, including any
/// running timer. Engine wrapper `tracked_seconds_with_subtasks` uses the
/// same walk for a single keyed task.
pub fn tracked_seconds_with_subtasks(tasks: &[Task], parent_key: &str) -> u64 {
    let Some(root) = tasks.iter().find(|task| task.key() == parent_key) else {
        return 0;
    };
    let mut total = root.tracked_seconds();
    let mut children: BTreeMap<TaskKey, Vec<&Task>> = BTreeMap::new();
    for task in tasks {
        if task.archived {
            continue;
        }
        if let Some(parent) = &task.parent {
            children.entry(parent.clone()).or_default().push(task);
        }
    }
    let mut visited = BTreeSet::from([parent_key.to_owned()]);
    let mut stack = vec![parent_key.to_owned()];
    while let Some(current) = stack.pop() {
        let Some(kids) = children.get(&current) else {
            continue;
        };
        for task in kids {
            let key = task.key();
            if !visited.insert(key.clone()) {
                continue;
            }
            total = total.saturating_add(task.tracked_seconds());
            stack.push(key);
        }
    }
    total
}

/// Sum of effective sprint points over the task and every non-archived
/// descendant. `None` when neither the task nor any descendant is pointed.
pub fn points_with_subtasks(tasks: &[Task], parent_key: &str) -> Option<u32> {
    let root = tasks.iter().find(|task| task.key() == parent_key)?;
    let mut total = root.effective_sprint_points().unwrap_or(0);
    let mut pointed = root.effective_sprint_points().is_some();
    let mut children: BTreeMap<TaskKey, Vec<&Task>> = BTreeMap::new();
    for task in tasks {
        if task.archived {
            continue;
        }
        if let Some(parent) = &task.parent {
            children.entry(parent.clone()).or_default().push(task);
        }
    }
    let mut visited = BTreeSet::from([parent_key.to_owned()]);
    let mut stack = vec![parent_key.to_owned()];
    while let Some(current) = stack.pop() {
        let Some(kids) = children.get(&current) else {
            continue;
        };
        for task in kids {
            let key = task.key();
            if !visited.insert(key.clone()) {
                continue;
            }
            if let Some(points) = task.effective_sprint_points() {
                total = total.saturating_add(points);
                pointed = true;
            }
            stack.push(key);
        }
    }
    pointed.then_some(total)
}

/// One clickable ancestor in a task panel breadcrumb.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreadcrumbEntry {
    pub key: TaskKey,
    pub title: String,
}

/// The ancestor chain shown above a task.
///
/// `ancestors` is ordered root first, so the last entry is the direct parent.
/// When a parent key has no matching task, `missing` records it and the chain
/// stops; the UI shows a muted "Parent unavailable" note instead of a link.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParentBreadcrumb {
    pub ancestors: Vec<BreadcrumbEntry>,
    pub missing: Option<TaskKey>,
}

impl ParentBreadcrumb {
    pub fn has_parent(&self) -> bool {
        !self.ancestors.is_empty() || self.missing.is_some()
    }
}

/// Builds the root-first parent chain for `key`.
///
/// A visited set stops corrupt cycles. A task without a parent, or an unknown
/// key, returns an empty breadcrumb.
pub fn parent_breadcrumb(tasks: &[Task], key: &str) -> ParentBreadcrumb {
    let Some(task) = tasks.iter().find(|task| task.key() == key) else {
        return ParentBreadcrumb::default();
    };
    let Some(first_parent) = task.parent.clone() else {
        return ParentBreadcrumb::default();
    };

    let mut breadcrumb = ParentBreadcrumb::default();
    let mut visited = BTreeSet::from([task.key()]);
    let mut cursor = Some(first_parent);
    while let Some(parent_key) = cursor {
        if !visited.insert(parent_key.clone()) {
            break;
        }
        let Some(parent) = tasks.iter().find(|task| task.key() == parent_key) else {
            breadcrumb.missing = Some(parent_key);
            break;
        };
        breadcrumb.ancestors.push(BreadcrumbEntry {
            key: parent.key(),
            title: parent.title.clone(),
        });
        cursor = parent.parent.clone();
    }
    breadcrumb.ancestors.reverse();
    breadcrumb
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::model::Status;

    fn task(key: &str, title: &str) -> Task {
        let mut task = Task::new(key.to_owned(), title.to_owned(), Utc::now());
        task.list = Some("Work/Projects".to_owned());
        task
    }

    fn done(mut task: Task) -> Task {
        task.status = "done".to_owned();
        task.status_kind = Status::Done;
        task
    }

    fn child_of(mut task: Task, parent: &Task) -> Task {
        task.list = parent.list.clone();
        task.parent = Some(parent.key());
        task
    }

    #[test]
    fn empty_parent_has_zero_percent() {
        let parent = task("root", "Root");
        let rollup = direct_subtask_rollup(std::slice::from_ref(&parent), &parent.key());
        assert_eq!(rollup, SubtaskRollup::EMPTY);
        assert_eq!(rollup.percent(), 0);
        assert_eq!(
            nested_subtask_rollup(std::slice::from_ref(&parent), &parent.key()),
            SubtaskRollup::EMPTY
        );
    }

    #[test]
    fn partial_completion_rounds_to_nearest_percent() {
        let parent = task("root", "Root");
        let first = child_of(task("first", "First"), &parent);
        let second = done(child_of(task("second", "Second"), &parent));
        let third = child_of(task("third", "Third"), &parent);
        let rollup = direct_subtask_rollup(&[parent.clone(), first, second, third], &parent.key());
        assert_eq!(rollup, SubtaskRollup::new(3, 1));
        assert_eq!(rollup.percent(), 33);
        assert!(!rollup.is_complete());
    }

    #[test]
    fn all_complete_reports_one_hundred() {
        let parent = task("root", "Root");
        let first = done(child_of(task("first", "First"), &parent));
        let second = done(child_of(task("second", "Second"), &parent));
        let rollup = direct_subtask_rollup(&[parent.clone(), first, second], &parent.key());
        assert_eq!(rollup, SubtaskRollup::new(2, 2));
        assert_eq!(rollup.percent(), 100);
        assert!(rollup.is_complete());
    }

    #[test]
    fn archived_children_are_not_counted() {
        let parent = task("root", "Root");
        let open = child_of(task("open", "Open"), &parent);
        let archived = done(child_of(task("archived", "Archived"), &parent));
        let mut archived = archived;
        archived.archived = true;
        let rollup =
            direct_subtask_rollup(&[parent.clone(), open, archived.clone()], &parent.key());
        assert_eq!(rollup, SubtaskRollup::new(1, 0));
        let nested = nested_subtask_rollup(&[parent.clone(), archived], &parent.key());
        assert_eq!(nested, SubtaskRollup::new(0, 0));
    }

    #[test]
    fn dangling_parent_has_no_rollup() {
        let orphan = task("orphan", "Orphan");
        let mut orphan = orphan;
        orphan.parent = Some("missing/list/missing".to_owned());
        let rollup = direct_subtask_rollup(&[orphan.clone()], "missing/list/missing");
        assert_eq!(rollup, SubtaskRollup::EMPTY);
        assert_eq!(
            nested_subtask_rollup(&[orphan], "root"),
            SubtaskRollup::EMPTY
        );
    }

    #[test]
    fn nested_rollup_counts_each_descendant_once_and_stops_cycles() {
        let root = task("root", "Root");
        let child = child_of(task("child", "Child"), &root);
        let grandchild = done(child_of(task("grandchild", "Grandchild"), &child));
        // A corrupt cycle back to the root must not recurse forever.
        let mut cycled = child.clone();
        cycled.parent = Some(grandchild.key());
        let rollup = nested_subtask_rollup(&[root.clone(), child, grandchild, cycled], &root.key());
        assert_eq!(rollup, SubtaskRollup::new(2, 1));
        assert_eq!(rollup.percent(), 50);
    }

    #[test]
    fn direct_rollup_ignores_nested_grandchildren() {
        let root = task("root", "Root");
        let child = child_of(task("child", "Child"), &root);
        let grandchild = done(child_of(task("grandchild", "Grandchild"), &child));
        let rollup = direct_subtask_rollup(&[root.clone(), child, grandchild], &root.key());
        assert_eq!(rollup, SubtaskRollup::new(1, 0));
    }

    #[test]
    fn breadcrumb_lists_ancestors_root_first() {
        let root = task("root", "Root");
        let child = child_of(task("child", "Child"), &root);
        let leaf = child_of(task("leaf", "Leaf"), &child);
        let tasks = vec![root, child, leaf.clone()];
        let breadcrumb = parent_breadcrumb(&tasks, &leaf.key());
        assert!(breadcrumb.has_parent());
        assert_eq!(
            breadcrumb
                .ancestors
                .iter()
                .map(|entry| entry.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Root", "Child"]
        );
        assert_eq!(breadcrumb.missing, None);
    }

    #[test]
    fn breadcrumb_marks_a_missing_parent() {
        let mut leaf = task("leaf", "Leaf");
        leaf.parent = Some("deleted/list/parent".to_owned());
        let breadcrumb = parent_breadcrumb(&[leaf.clone()], &leaf.key());
        assert!(breadcrumb.has_parent());
        assert!(breadcrumb.ancestors.is_empty());
        assert_eq!(breadcrumb.missing.as_deref(), Some("deleted/list/parent"));
    }

    #[test]
    fn breadcrumb_stops_at_a_cycle_and_top_level_has_none() {
        let mut first = task("first", "First");
        let mut second = task("second", "Second");
        first.parent = Some(second.key());
        second.parent = Some(first.key());
        let breadcrumb = parent_breadcrumb(&[first.clone(), second], &first.key());
        assert_eq!(breadcrumb.ancestors.len(), 1);
        assert_eq!(breadcrumb.ancestors[0].key, "Work/Projects/second");
        assert_eq!(breadcrumb.missing, None);

        let top = task("top", "Top");
        assert!(!parent_breadcrumb(std::slice::from_ref(&top), &top.key()).has_parent());
    }
}
