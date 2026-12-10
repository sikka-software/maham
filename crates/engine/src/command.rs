//! The complete mutation vocabulary of the engine.
//!
//! The UI never edits state directly. Every user action is represented here
//! and executed by [`crate::Engine::execute`].

use std::path::PathBuf;

use crate::backup::{ExportFormat, ImportFormat};
use crate::engine::Theme;
use crate::filter::{Filter, ListFilter};
use crate::model::{
    DocExportFormat, DocPatch, DocVersion, FieldValue, GoalPatch, StatusDef, TaskKey, TaskPatch,
};
use crate::view::{ColumnConfig, ListMeta, ViewKind};

#[derive(Debug, Clone)]
pub enum Command {
    CreateTask {
        title: String,
        /// Target list folder. `None` creates an unfiled task in the inbox.
        list: Option<String>,
    },
    SaveTaskAsTemplate {
        key: String,
        name: String,
    },
    DeleteTaskTemplate {
        id: String,
    },
    SaveChecklistTemplate {
        key: TaskKey,
        checklist_id: String,
        name: Option<String>,
    },
    DeleteChecklistTemplate {
        id: String,
    },
    AddChecklistFromTemplate {
        key: TaskKey,
        template: String,
    },
    CreateTaskFromTemplate {
        template: String,
        list: Option<String>,
        title: Option<String>,
    },
    SaveListAsTemplate {
        list: String,
        name: String,
        description: String,
        /// Shift captured dates so the earliest due date lands on today.
        shift_dates: bool,
    },
    DeleteListTemplate {
        id: String,
    },
    CreateListFromTemplate {
        template: String,
        space: String,
        folder: Option<String>,
        name: Option<String>,
        shift_dates: bool,
    },
    SaveFolderAsTemplate {
        folder: String,
        name: String,
        description: String,
        shift_dates: bool,
    },
    DeleteFolderTemplate {
        id: String,
    },
    CreateFolderFromTemplate {
        template: String,
        space: String,
        name: Option<String>,
        shift_dates: bool,
    },
    SaveSpaceAsTemplate {
        space: String,
        name: String,
        description: String,
        shift_dates: bool,
    },
    DeleteSpaceTemplate {
        id: String,
    },
    CreateSpaceFromTemplate {
        template: String,
        name: Option<String>,
        shift_dates: bool,
    },
    CreateDoc {
        title: String,
        parent: Option<String>,
        /// Optional `space:`, `folder:`, or `list:` location key.
        location: Option<String>,
    },
    UpdateDoc {
        id: String,
        patch: DocPatch,
    },
    DeleteDoc {
        id: String,
    },
    /// Toggles the current person in a Doc page's watchers (follow /
    /// unfollow). An empty `person` uses the current person.
    ToggleDocWatcher {
        doc_id: String,
        person: String,
    },
    /// Archives or restores a Doc page without deleting its Markdown file.
    SetDocArchived {
        doc_id: String,
        archived: bool,
    },
    /// Copies a Doc page under a fresh id, optionally into another parent.
    DuplicateDoc {
        doc_id: String,
        parent: Option<String>,
    },
    /// Reads the saved versions of a Doc for the history drawer.
    ListDocVersions {
        doc_id: String,
    },
    /// Replaces a Doc's title and body with a saved version.
    RestoreDocVersion {
        doc_id: String,
        version_id: String,
    },
    /// Deletes every saved version of a Doc.
    ClearDocHistory {
        doc_id: String,
    },
    /// Writes one Doc as a Markdown file into a chosen folder.
    ExportDoc {
        doc_id: String,
        destination: PathBuf,
        format: DocExportFormat,
    },
    /// Saves a Doc's title, body, and icon as a reusable page template.
    SaveDocAsTemplate {
        doc_id: String,
        name: String,
    },
    /// Removes a saved Docs page template.
    DeleteDocTemplate {
        id: String,
    },
    /// Creates a new Doc from a saved page template.
    CreateDocFromTemplate {
        template_id: String,
        parent: Option<String>,
    },
    /// Appends a local comment to a Doc page.
    AddDocComment {
        doc_id: String,
        body: String,
    },
    /// Adds a Doc comment anchored to a char range of the page body.
    AddAnchoredDocComment {
        doc_id: String,
        body: String,
        anchor_start: usize,
        anchor_end: usize,
    },
    /// Edits the body of an existing Doc comment.
    UpdateDocComment {
        doc_id: String,
        comment_id: String,
        body: String,
    },
    /// Removes one comment from a Doc page.
    DeleteDocComment {
        doc_id: String,
        comment_id: String,
    },
    CreateGoal {
        name: String,
    },
    UpdateGoal {
        id: String,
        patch: GoalPatch,
    },
    DeleteGoal {
        id: String,
    },
    AddGoalTarget {
        goal: String,
        name: String,
        target: f64,
    },
    SetGoalTarget {
        goal: String,
        target: String,
        current: f64,
    },
    /// Replaces a goal's target list (used by the goal editor).
    SetGoalTargets {
        goal: String,
        targets: Vec<crate::model::GoalTarget>,
    },
    AddGoalUpdate {
        goal: String,
        text: String,
    },
    DeleteGoalUpdate {
        goal: String,
        update: String,
    },
    ToggleFavoriteList {
        list: String,
    },
    /// Creates a child task in the parent's list.
    CreateSubtask {
        parent: TaskKey,
        title: String,
    },
    /// Replaces the tasks this task is waiting on.
    SetDependencies {
        key: TaskKey,
        waiting_on: Vec<TaskKey>,
    },
    /// Replaces this task's non-blocking related-task links.
    SetRelated {
        key: TaskKey,
        related: Vec<TaskKey>,
    },
    /// Replaces this task's linked Doc page ids.
    SetLinkedDocs {
        key: TaskKey,
        linked_docs: Vec<String>,
    },
    /// Restores the previous snapshot of the last edited task.
    UndoTaskEdit,
    /// Reapplies the last undone task snapshot.
    RedoTaskEdit,
    /// Moves the last created task to the trash.
    UndoLastCreate,
    /// Restores the task moved to trash by UndoLastCreate.
    RedoLastCreate,
    /// Copies a task into the same list under a new id with the quick defaults.
    DuplicateTask {
        key: TaskKey,
    },
    /// Merges the source task into the target and moves the source to trash.
    MergeTasks {
        source: TaskKey,
        target: TaskKey,
        options: crate::model::MergeOptions,
    },
    /// Copies a task, optionally with subtasks, comments, attachments, and
    /// time entries, into the same or another list.
    DuplicateTaskWithOptions {
        key: TaskKey,
        options: crate::model::DuplicateOptions,
    },
    /// Hides or restores a task without deleting its file.
    SetTaskArchived {
        key: TaskKey,
        archived: bool,
    },
    /// Changes a task's parent, or clears it to make the task top-level.
    SetTaskParent {
        key: TaskKey,
        parent: Option<TaskKey>,
    },
    /// Copies a local file into the workspace asset store and links it.
    AttachFile {
        key: TaskKey,
        path: PathBuf,
    },
    /// Stores raw bytes as a workspace asset and links it to the task.
    AttachBytes {
        key: TaskKey,
        name: String,
        bytes: Vec<u8>,
    },
    /// Copies every attachment of a task to `<workspace>/exports/<task>/`.
    ExportAttachments {
        key: TaskKey,
    },
    /// Removes an attachment by id and deletes its stored asset.
    RemoveAttachment {
        key: TaskKey,
        attachment: String,
    },
    /// Sets or clears the task cover using an attachment path.
    SetCover {
        key: TaskKey,
        cover: Option<String>,
    },
    /// Starts a timer and stops any other running timer in the workspace.
    StartTimer {
        key: TaskKey,
    },
    /// Stops the running timer on this task.
    StopTimer {
        key: TaskKey,
    },
    /// Adds a completed time entry.
    AddTimeEntry {
        key: TaskKey,
        start: chrono::DateTime<chrono::Utc>,
        duration: u64,
        description: String,
        billable: bool,
        tags: Vec<String>,
    },
    /// Edits a completed time entry.
    UpdateTimeEntry {
        key: TaskKey,
        entry: String,
        start: chrono::DateTime<chrono::Utc>,
        duration: u64,
        description: String,
        billable: bool,
        tags: Vec<String>,
    },
    /// Removes a time entry, stopping it first when it is running.
    DeleteTimeEntry {
        key: TaskKey,
        entry: String,
    },
    UpdateTask {
        key: TaskKey,
        patch: TaskPatch,
    },
    /// Applies one patch to many tasks transactionally: every key and the
    /// patch's status/task-type references are validated before any task is
    /// written, and a mid-batch failure rolls back applied tasks.
    BulkUpdateTasks {
        keys: Vec<TaskKey>,
        patch: TaskPatch,
    },
    /// Renames one checklist. Names are trimmed and must not be empty.
    RenameChecklist {
        key: TaskKey,
        checklist_id: String,
        name: String,
    },
    /// Appends a checklist with a generated id to a task.
    AddChecklist {
        key: TaskKey,
        name: String,
    },
    /// Removes a checklist and every item it contains.
    DeleteChecklist {
        key: TaskKey,
        checklist_id: String,
    },
    /// Moves a checklist earlier or later; `offset` is normally -1 or 1.
    ReorderChecklist {
        key: TaskKey,
        checklist_id: String,
        offset: isize,
    },
    /// Appends an item with a generated id to one checklist.
    AddChecklistItem {
        key: TaskKey,
        checklist_id: String,
        text: String,
    },
    /// Renames one checklist item. Text is trimmed and must not be empty.
    RenameChecklistItem {
        key: TaskKey,
        checklist_id: String,
        item_id: String,
        text: String,
    },
    SetChecklistItemDone {
        key: TaskKey,
        checklist_id: String,
        item_id: String,
        done: bool,
    },
    /// Assigns or clears one item's assignee. Names are kept as plain text.
    SetChecklistItemAssignee {
        key: TaskKey,
        checklist_id: String,
        item_id: String,
        assignee: Option<String>,
    },
    /// Sets or clears one item's due date. `Some` values must be ISO
    /// `YYYY-MM-DD`; an empty string clears the date.
    SetChecklistItemDue {
        key: TaskKey,
        checklist_id: String,
        item_id: String,
        due: Option<String>,
    },
    DeleteChecklistItem {
        key: TaskKey,
        checklist_id: String,
        item_id: String,
    },
    /// Moves an item earlier or later inside its checklist.
    ReorderChecklistItem {
        key: TaskKey,
        checklist_id: String,
        item_id: String,
        offset: isize,
    },
    /// Moves one checklist item into the same list as a child task and
    /// removes it from the checklist. Assignee and due date move with it.
    /// Returns the new subtask key in [`Outcome::created`].
    ConvertChecklistItemToSubtask {
        key: TaskKey,
        checklist_id: String,
        item_id: String,
    },
    /// Appends a checklist item using a child task's title, assignee, and due
    /// date, then moves the child to the trash. The parent is unchanged when
    /// `checklist_id` is `None` and it owns exactly one checklist; a task with
    /// no checklists gets a new "Checklist". Tasks with several checklists
    /// must name one.
    ConvertSubtaskToChecklistItem {
        parent: TaskKey,
        child: TaskKey,
        checklist_id: Option<String>,
    },
    /// Promotes a subtask to a top-level task in the same list.
    ConvertToTask {
        key: TaskKey,
    },
    /// Copies a task to another List (status and fields are remapped).
    CopyTaskToList {
        key: TaskKey,
        list: Option<String>,
    },
    /// Converts a task into a List named after it; its subtasks become the
    /// new List's tasks and the original task is trashed.
    ConvertTaskToList {
        key: TaskKey,
    },
    /// Converts a List into a task; its tasks become checklist items.
    ConvertListToTask {
        list: String,
    },
    ToggleStatus {
        key: TaskKey,
    },
    DeleteTask {
        key: TaskKey,
    },
    /// Reloads the workspace trash listing.
    ListTrash,
    /// Restores a trashed task to its original list, or a fresh id when the
    /// original path is occupied.
    RestoreTask {
        trash_id: String,
    },
    /// Restores the newest task in the trash.
    UndoLastDelete,
    /// Permanently removes one trashed task and its metadata.
    PurgeTask {
        trash_id: String,
    },
    /// Permanently removes everything in the trash.
    EmptyTrash,
    /// Restores every item currently in the trash.
    RestoreAllTrash,
    /// Sets how long trashed items are kept (`None` keeps them indefinitely).
    /// Changing the setting applies it to the current trash immediately.
    SetTrashRetention {
        days: Option<u32>,
    },
    /// Deletes stored attachments that no task or Doc references.
    CleanupUnusedAssets,
    /// Files a task under `list` (a folder inside `tasks/`), or moves it back
    /// to the inbox when `list` is `None`.
    MoveTaskToList {
        key: TaskKey,
        list: Option<String>,
    },
    CreateList {
        space: String,
        /// Optional folder inside the space.
        folder: Option<String>,
        name: String,
    },
    RenameList {
        from: String,
        to: String,
    },
    /// Moves a list to another space, or into a folder inside it. The list
    /// keeps its name; task keys follow the new location.
    MoveList {
        from: String,
        /// Destination space identity.
        space: String,
        /// Destination folder identity (`Space/Folder`) or folder name. `None`
        /// places the list directly in the space.
        folder: Option<String>,
    },
    /// Saves local List Info metadata for a list.
    SetListMeta {
        list: String,
        meta: ListMeta,
    },
    /// Deletes an empty list. Any tasks it contained are moved to the inbox
    /// first.
    DeleteList {
        name: String,
    },
    CreateFolder {
        space: String,
        name: String,
    },
    /// Creates a subfolder inside a top-level folder.
    CreateSubfolder {
        /// Parent folder identity (`Space/Folder`).
        folder: String,
        name: String,
    },
    RenameFolder {
        from: String,
        to: String,
    },
    /// Moves a folder and its lists into another Space.
    MoveFolder {
        /// Folder identity (`Space/Folder`).
        from: String,
        space: String,
    },
    /// Moves a subfolder into another top-level folder in the same Space.
    MoveSubfolder {
        /// Subfolder identity (`Space/Folder/Subfolder`).
        from: String,
        /// Destination top-level folder identity (`Space/Folder`).
        folder: String,
    },
    /// Deletes an empty folder. Its lists must be removed or moved first.
    DeleteFolder {
        name: String,
    },
    /// Hides a folder and its lists/tasks without deleting files.
    ArchiveFolder {
        folder: String,
    },
    /// Moves an archived folder back into its Space.
    RestoreFolder {
        folder: String,
    },
    /// Copies a folder, its lists, metadata, and tasks into a new folder.
    DuplicateFolder {
        folder: String,
    },
    CreateSpace {
        name: String,
    },
    /// Sets local description, colour, and icon for a Space.
    SetSpaceMeta {
        space: String,
        description: String,
        color: String,
        icon: String,
        id_prefix: Option<String>,
        default_view: Option<String>,
        view_order: Vec<String>,
        required_views: Vec<String>,
        default_task_type: Option<String>,
        required_fields: Vec<String>,
        field_order: Vec<String>,
        hidden_fields: Vec<String>,
    },
    RenameSpace {
        from: String,
        to: String,
    },
    /// Deletes an empty space.
    DeleteSpace {
        name: String,
    },
    /// Hides a whole space from the workspace without deleting its files.
    ArchiveSpace {
        name: String,
    },
    /// Sets the local-only private label on a Space.
    SetSpacePrivate {
        space: String,
        private: bool,
    },
    /// Moves an archived space back into the live workspace.
    RestoreSpace {
        name: String,
    },
    /// Copies a space, its folders, lists, metadata, and tasks into a new space.
    DuplicateSpace {
        space: String,
    },
    /// Hides one list and its tasks without deleting files.
    ArchiveList {
        name: String,
    },
    /// Copies one list, its tasks, and its List Info into a new list.
    DuplicateList {
        name: String,
    },
    /// Moves an archived list back into its Space or Folder.
    RestoreList {
        name: String,
    },
    /// Sets the local-only private label on a List.
    SetListPrivate {
        list: String,
        private: bool,
    },
    /// Saves local Folder description, colour, and icon.
    SetFolderMeta {
        folder: String,
        description: String,
        color: String,
        icon: String,
        default_view: Option<String>,
        view_order: Vec<String>,
        required_views: Vec<String>,
        default_task_type: Option<String>,
        required_fields: Vec<String>,
        field_order: Vec<String>,
        hidden_fields: Vec<String>,
    },
    /// Sets the local-only private label on a Folder.
    SetFolderPrivate {
        folder: String,
        private: bool,
    },
    SelectTask {
        key: Option<TaskKey>,
    },
    SetFilter {
        filter: Filter,
    },
    /// Limits the view to one catalogue status id; `None` clears it.
    SetStatusFilter {
        status: Option<String>,
    },
    SetListFilter {
        list: ListFilter,
    },
    SetQuery {
        query: String,
    },
    SetTagFilter {
        tag: Option<String>,
    },
    /// Restricts the active view to tasks assigned to one person.
    SetAssigneeFilter {
        assignee: Option<String>,
    },
    /// Restricts the active view to one priority.
    SetPriorityFilter {
        priority: Option<crate::model::Priority>,
    },
    /// Restricts the active view with a due-date condition.
    SetDueFilter {
        due: Option<crate::filter::DueFilter>,
    },
    /// Restricts the active view to tasks of one workspace task type.
    SetTaskTypeFilter {
        task_type: Option<String>,
    },
    /// Replaces the active view's whole condition list, including watcher
    /// and custom-field conditions the single-value setters cannot express.
    SetFilterConditions {
        conditions: Vec<crate::filter::FilterCondition>,
        match_any: bool,
    },
    /// Replaces the active view's nested OR groups (each group is OR-ed,
    /// groups are ANDed with the flat condition list).
    SetConditionGroups {
        groups: Vec<Vec<crate::filter::FilterCondition>>,
    },
    /// Sets the active view's manual task order (task keys).
    SetManualOrder {
        keys: Vec<String>,
    },
    /// Me Mode: restrict every view to the current user's tasks.
    SetMeMode {
        on: bool,
    },
    /// Everything view: ignore the current List scope.
    SetEverythingView {
        on: bool,
    },
    /// Sets the manual Space order (sidebar drag-reorder).
    SetSpaceOrder {
        spaces: Vec<String>,
    },
    /// Sets a view's tab icon (None clears it back to the kind icon).
    SetViewIcon {
        view_id: String,
        icon: Option<String>,
    },
    /// Sets a view's tab colour (None clears the tint).
    SetViewColor {
        view_id: String,
        color: Option<String>,
    },
    /// Restricts a view to the given Lists (empty = shown everywhere).
    SetViewLinkedLists {
        view_id: String,
        lists: Vec<String>,
    },
    /// Shows or hides completed tasks in the active view.
    SetShowClosed {
        show: bool,
    },
    /// Applies a recurrence rule to every occurrence of a series. With
    /// `from_due` set, only occurrences due on or after that date change
    /// (future occurrences); without it, the whole series changes. A
    /// `None` rule clears the recurrence. Each occurrence keeps its own
    /// remaining-occurrence count.
    UpdateRecurrenceSeries {
        series: String,
        from_due: Option<chrono::NaiveDate>,
        rule: Option<crate::model::Recurrence>,
    },
    /// Moves every occurrence of a recurrence series to the trash. With
    /// `from_due` set, only occurrences due on or after that date go
    /// (future occurrences); without it, the whole series goes.
    DeleteRecurrenceSeries {
        series: String,
        from_due: Option<chrono::NaiveDate>,
    },
    /// Removes this occurrence from its recurrence series (the rule stays,
    /// only the series link is cleared).
    DetachRecurrence {
        key: TaskKey,
    },
    /// Saves the current filter state under a generated id and the given name.
    SaveFilter {
        name: String,
    },
    /// Replaces the current filters with a saved snapshot.
    ApplySavedFilter {
        id: String,
    },
    /// Renames a saved filter. Names are unique case-insensitively.
    RenameSavedFilter {
        id: String,
        name: String,
    },
    /// Removes a saved filter from the workspace config.
    DeleteSavedFilter {
        id: String,
    },
    /// Replaces the list-view column order, visibility, and widths.
    SetColumns {
        columns: Vec<ColumnConfig>,
    },
    /// Sets the saved Name-column width, or `None` to fill the available space.
    SetTitleWidth {
        width: Option<f32>,
    },
    /// Adds a saved view of `kind` with a generated name and id. Pinned
    /// views are inserted at the front of the tab strip; private views are
    /// flagged in the workspace config.
    AddView {
        kind: ViewKind,
        pinned: bool,
        private: bool,
    },
    /// Renames a saved view.
    RenameView {
        id: String,
        name: String,
    },
    /// Removes a saved view. At least one view always remains.
    DeleteView {
        id: String,
    },
    /// Copies a saved view and its settings into a new tab.
    DuplicateView {
        id: String,
    },
    /// Moves a saved view earlier or later; `offset` is normally -1 or 1.
    MoveView {
        id: String,
        offset: isize,
    },
    /// Moves a saved view directly before another view.
    MoveViewBefore {
        id: String,
        before: String,
    },
    /// Moves a saved view directly after another view.
    MoveViewAfter {
        id: String,
        after: String,
    },
    /// Pins a view to the front of the tab strip.
    SetViewPinned {
        id: String,
        pinned: bool,
    },
    /// Protects a view from rename and delete actions.
    SetViewProtected {
        id: String,
        protected: bool,
    },
    /// Marks a view private in the workspace config.
    SetViewPrivate {
        id: String,
        private: bool,
    },
    /// Adds a status to the workspace catalogue or one Space catalogue.
    AddStatus {
        space: Option<String>,
        name: String,
        color: String,
        kind: crate::model::Status,
    },
    /// Renames or recolours an existing status. Its id never changes.
    UpdateStatus {
        space: Option<String>,
        id: String,
        name: String,
        color: String,
        kind: crate::model::Status,
    },
    /// Removes a status and reassigns its tasks to the default status.
    DeleteStatus {
        space: Option<String>,
        id: String,
    },
    /// Moves a status earlier or later in the catalogue.
    ReorderStatus {
        space: Option<String>,
        id: String,
        offset: isize,
    },
    /// Advances a task to the next status in its effective catalogue.
    AdvanceTaskStatus {
        key: TaskKey,
    },
    /// Applies a status to many tasks, mapping by kind where the target id is
    /// absent from a task's own catalogue.
    SetTasksStatus {
        keys: Vec<TaskKey>,
        status: String,
        kind: crate::model::Status,
    },
    /// Marks one status as the default for new tasks.
    SetDefaultStatus {
        space: Option<String>,
        id: String,
    },
    /// Drops a Space catalogue so the Space inherits the workspace statuses.
    ResetStatuses {
        space: String,
    },
    /// Adds a status to one List catalogue.
    AddListStatus {
        list: String,
        name: String,
        color: String,
        kind: crate::model::Status,
    },
    /// Renames or recolours an existing list status.
    UpdateListStatus {
        list: String,
        id: String,
        name: String,
        color: String,
        kind: crate::model::Status,
    },
    /// Removes a list status and reassigns its tasks to the list default.
    DeleteListStatus {
        list: String,
        id: String,
    },
    /// Moves a list status earlier or later.
    ReorderListStatus {
        list: String,
        id: String,
        offset: isize,
    },
    /// Marks one list status as the default for new tasks.
    SetDefaultListStatus {
        list: String,
        id: String,
    },
    /// Drops a List catalogue so the list inherits its Space or workspace.
    ResetListStatuses {
        list: String,
    },
    /// Adds a status to one Folder catalogue.
    AddFolderStatus {
        folder: String,
        name: String,
        color: String,
        kind: crate::model::Status,
    },
    /// Renames or recolours an existing folder status.
    UpdateFolderStatus {
        folder: String,
        id: String,
        name: String,
        color: String,
        kind: crate::model::Status,
    },
    /// Removes a folder status and reassigns its tasks to the folder default.
    DeleteFolderStatus {
        folder: String,
        id: String,
    },
    /// Moves a folder status earlier or later.
    ReorderFolderStatus {
        folder: String,
        id: String,
        offset: isize,
    },
    /// Marks one folder status as the default for new tasks.
    SetDefaultFolderStatus {
        folder: String,
        id: String,
    },
    /// Drops a Folder catalogue so the folder inherits its Space or workspace.
    ResetFolderStatuses {
        folder: String,
    },
    /// Saves a status catalogue as a reusable template.
    SaveStatusTemplate {
        name: String,
        statuses: Vec<StatusDef>,
    },
    /// Removes a saved status template.
    DeleteStatusTemplate {
        id: String,
    },
    /// Replaces one scope's catalogue with a saved status template.
    ApplyStatusTemplate {
        id: String,
        space: Option<String>,
        folder: Option<String>,
        list: Option<String>,
    },
    /// Adds a task type with a generated stable id. Scope fields keep it local
    /// to a Space, folder, or list; all `None` adds a workspace type.
    AddTaskType {
        name: String,
        color: String,
        icon: String,
        space: Option<String>,
        folder: Option<String>,
        list: Option<String>,
    },
    /// Renames or restyles a task type. Its id never changes.
    UpdateTaskType {
        id: String,
        name: String,
        color: String,
        icon: String,
    },
    /// Removes a task type and reassigns its tasks to the built-in `task`
    /// type. The built-in type itself cannot be deleted.
    DeleteTaskType {
        id: String,
    },
    /// Moves a task type earlier or later in the catalogue.
    ReorderTaskType {
        id: String,
        offset: isize,
    },
    /// Renames a tag everywhere it is used. Filters that referenced the old
    /// name follow the rename, and tasks that already carried both spellings
    /// keep a single tag.
    RenameTag {
        from: String,
        to: String,
    },
    /// Removes a tag from every task and clears filters that referenced it.
    DeleteTag {
        tag: String,
    },
    /// Merges one tag into an existing tag, keeping the target's spelling.
    MergeTags {
        from: String,
        into: String,
    },
    /// Adds a person to the local workspace registry.
    AddPerson {
        name: String,
        email: String,
        title: String,
        color: String,
    },
    /// Updates a person's profile. Renaming updates task assignments.
    UpdatePerson {
        id: String,
        name: String,
        email: String,
        title: String,
        color: String,
    },
    /// Deactivates or reactivates a person without touching existing task
    /// assignments or the person's profile.
    SetPersonActive {
        id: String,
        active: bool,
    },
    /// Marks a local registry person as a human or an AI agent.
    SetPersonKind {
        id: String,
        kind: String,
    },
    /// Removes a person and clears their assignments from every task.
    DeletePerson {
        id: String,
    },
    /// Creates a whiteboard and returns its id.
    CreateWhiteboard {
        name: String,
    },
    /// Persists a whiteboard's name, background, and nodes.
    UpdateWhiteboard {
        board: crate::model::Whiteboard,
    },
    /// Deletes a whiteboard by id.
    DeleteWhiteboard {
        id: String,
    },
    /// Creates an automation with one trigger, optional conditions, and one
    /// or more actions applied in order.
    AddAutomation {
        name: String,
        trigger: crate::model::AutomationTrigger,
        actions: Vec<crate::model::AutomationAction>,
        conditions: Vec<crate::model::AutomationCondition>,
        match_all_conditions: bool,
    },
    /// Copies an automation with a fresh id, a "copy" name suffix, and no
    /// run history.
    DuplicateAutomation {
        id: String,
    },
    /// Replaces an automation definition.
    UpdateAutomation {
        automation: crate::model::Automation,
    },
    /// Enables or pauses an automation.
    SetAutomationEnabled {
        id: String,
        enabled: bool,
    },
    /// Deletes an automation.
    DeleteAutomation {
        id: String,
    },
    /// Clears one automation's recorded run history.
    ClearAutomationRuns {
        id: String,
    },
    /// Persists one view's grouping, filter, sort, column, and display state.
    SaveViewSettings {
        id: String,
        settings: crate::view::ViewSettings,
    },
    /// Adds a workspace custom field and a visible list column for it.
    AddField {
        field: crate::view::FieldSpec,
    },
    /// Renames or reconfigures an existing custom field.
    UpdateField {
        id: String,
        field: crate::view::FieldSpec,
    },
    /// Removes a custom field and clears its values from every task.
    DeleteField {
        id: String,
    },
    /// Sets or clears one custom field value on a task.
    SetTaskField {
        key: TaskKey,
        field: String,
        value: Option<FieldValue>,
    },
    /// Appends a local comment to the task's frontmatter.
    AddComment {
        key: TaskKey,
        body: String,
    },
    /// Adds a comment that stays hidden until `at`, then becomes visible when
    /// the engine processes due scheduled comments on the next command.
    ScheduleComment {
        key: TaskKey,
        body: String,
        at: chrono::DateTime<chrono::Utc>,
    },
    /// Appends a threaded reply to a top-level comment.
    AddReply {
        key: TaskKey,
        parent: String,
        body: String,
    },
    /// Edits the body of an existing comment.
    EditComment {
        key: TaskKey,
        comment: String,
        body: String,
    },
    /// Toggles one emoji reaction by the local user.
    ToggleCommentReaction {
        key: TaskKey,
        comment: String,
        emoji: String,
    },
    /// Assigns or clears a comment's local assignee.
    AssignComment {
        key: TaskKey,
        comment: String,
        assignee: Option<String>,
    },
    /// Marks a comment resolved or open.
    ResolveComment {
        key: TaskKey,
        comment: String,
        resolved: bool,
    },
    /// Removes one comment by id.
    DeleteComment {
        key: TaskKey,
        comment: String,
    },
    /// Attaches bytes to an existing task comment.
    AttachCommentBytes {
        key: TaskKey,
        comment: String,
        name: String,
        bytes: Vec<u8>,
    },
    /// Removes an attachment from a task comment.
    RemoveCommentAttachment {
        key: TaskKey,
        comment: String,
        attachment: String,
    },
    /// Sorts the list by a column, or restores the default ordering.
    SetSort {
        column: Option<String>,
        descending: bool,
        #[allow(missing_docs)]
        then_by: Vec<crate::view::SortSpec>,
    },
    /// Appends a tie-breaker sort after the current primary sort.
    AddSort {
        column: String,
        descending: bool,
    },
    /// Assigns a manual order to the listed tasks, in display order.
    SetTaskOrder {
        keys: Vec<TaskKey>,
    },
    OpenWorkspace {
        path: PathBuf,
    },
    /// Copies `tasks/` into a timestamped folder under `.maham-backups/`.
    CreateBackup,
    /// Writes a view as a printable/public HTML page grouped by status.
    ExportViewHtml {
        destination: PathBuf,
        title: String,
        kind: crate::view::ViewKind,
    },
    /// Writes one task as a printable HTML page (print to PDF from a browser).
    ExportTaskHtml {
        key: TaskKey,
        destination: PathBuf,
    },
    /// Writes every live task to `destination` as CSV or JSON.
    ExportTasks {
        destination: PathBuf,
        format: ExportFormat,
    },
    /// Writes one list's tasks to a CSV or JSON file.
    ExportList {
        list: String,
        destination: PathBuf,
        format: ExportFormat,
    },
    /// Writes one folder's tasks to a CSV or JSON file.
    ExportFolder {
        folder: String,
        destination: PathBuf,
        format: ExportFormat,
    },
    /// Writes one space's tasks to a CSV or JSON file.
    ExportSpace {
        space: String,
        destination: PathBuf,
        format: ExportFormat,
    },
    /// Imports tasks from CSV or JSON content. Rows whose title already
    /// exists in the target list are skipped and reported in the notice.
    ImportTasks {
        content: String,
        format: ImportFormat,
    },
    /// Imports tasks from an Excel `.xlsx` workbook's first worksheet.
    ImportXlsx {
        bytes: Vec<u8>,
    },
    /// Imports tasks from a named third-party export (`todoist`, `trello`,
    /// or `asana`).
    ImportTasksNamed {
        content: String,
        kind: String,
    },
    /// Imports HTML documents as Docs pages.
    ImportHtmlDocs {
        files: Vec<(String, String)>,
    },
    /// Imports Word `.docx` documents as Docs pages.
    ImportDocxFiles {
        files: Vec<(String, Vec<u8>)>,
    },
    /// Imports a workspace ZIP archive over the current workspace (native).
    ImportWorkspaceZip {
        path: PathBuf,
    },
    /// Imports Markdown files (Obsidian-style vaults) as tasks. Each entry is
    /// `(file name, file content)`; frontmatter supplies title/tags/due.
    ImportMarkdownFiles {
        files: Vec<(String, String)>,
    },
    /// Exports the calendar as an `.ics` file (tasks with a start/due date).
    ExportCalendarIcs {
        destination: PathBuf,
    },
    /// Imports calendar events from `.ics` content as tasks.
    ImportCalendarIcs {
        content: String,
    },
    /// Exports the whole workspace `tasks/` tree as a ZIP archive.
    ExportWorkspaceZip {
        destination: PathBuf,
    },
    /// Restores a named backup over the workspace (a safety backup of the
    /// current state is taken first). Desktop/local workspaces only.
    RestoreBackup {
        name: String,
    },
    /// Creates, updates, or deletes a local-first Form.
    CreateForm {
        form: crate::model::Form,
    },
    UpdateForm {
        form: crate::model::Form,
    },
    DeleteForm {
        id: String,
    },
    /// Submits a Form: validates required fields and creates the destination
    /// task. Returns the created task key in the outcome.
    SubmitForm {
        form_id: String,
        values: std::collections::BTreeMap<String, String>,
    },
    /// Writes a standalone static HTML page for a Form.
    ExportFormHtml {
        form_id: String,
        destination: PathBuf,
    },
    /// Creates, updates, or deletes a Sprint over a List backlog.
    CreateSprint {
        sprint: crate::model::Sprint,
    },
    UpdateSprint {
        sprint: crate::model::Sprint,
    },
    DeleteSprint {
        id: String,
    },
    /// Creates a personal (non-task) reminder.
    CreatePersonalReminder {
        reminder: crate::model::PersonalReminder,
    },
    /// Moves a personal reminder to a new instant (snooze/edit).
    ReschedulePersonalReminder {
        id: String,
        at: chrono::DateTime<chrono::Utc>,
    },
    /// Completes a personal reminder; recurring ones advance instead.
    CompletePersonalReminder {
        id: String,
    },
    /// Marks a personal reminder as fired (delivery acknowledgement).
    FirePersonalReminder {
        id: String,
    },
    /// Deletes a personal reminder.
    DeletePersonalReminder {
        id: String,
    },
    /// Moves a task into or out of a Sprint.
    SetTaskSprint {
        key: TaskKey,
        sprint: Option<String>,
    },
    /// Local Chat: create a channel and exchange messages.
    CreateChatChannel {
        name: String,
        private: bool,
    },
    SendChatMessage {
        channel: String,
        body: String,
        parent: Option<String>,
    },
    ToggleChatMessageReaction {
        message: String,
        emoji: String,
    },
    DeleteChatMessage {
        message: String,
    },
    MarkChatRead {
        channel: String,
    },
    /// Empties the local audit log. Clearing deliberately records no final
    /// entry, so the log is truly empty afterwards.
    ClearAuditLog,
    Refresh,
    GitSync,
    ToggleTheme,
    /// Sets an explicit theme, used by the settings page and persisted
    /// preferences.
    SetTheme {
        theme: Theme,
    },
}

/// Result of a successful command.
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub created: Option<TaskKey>,
    /// Key of the task created or updated by this command, if any.
    ///
    /// This is the post-command key, which can differ from the input key when a
    /// task moves between lists or its file stem is de-duplicated.
    pub task: Option<TaskKey>,
    /// Id of the saved view created by `AddView`.
    pub view: Option<String>,
    /// Id of the Doc created or updated by this command, if any.
    pub doc: Option<String>,
    /// Saved versions returned by `ListDocVersions`.
    pub doc_versions: Option<Vec<DocVersion>>,
    /// Id of the Goal created or updated by this command, if any.
    pub goal: Option<String>,
    /// Id of the whiteboard created or updated by this command, if any.
    pub whiteboard: Option<String>,
    /// Id of the automation created or updated by this command, if any.
    pub automation: Option<String>,
    pub notice: Option<String>,
}

impl Outcome {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn created(key: TaskKey) -> Self {
        Self {
            created: Some(key.clone()),
            task: Some(key),
            view: None,
            doc: None,
            doc_versions: None,
            goal: None,
            whiteboard: None,
            automation: None,
            notice: None,
        }
    }

    pub fn updated(key: TaskKey) -> Self {
        Self {
            created: None,
            task: Some(key),
            view: None,
            doc: None,
            doc_versions: None,
            goal: None,
            whiteboard: None,
            automation: None,
            notice: None,
        }
    }

    pub fn updated_with_notice(key: TaskKey, message: impl Into<String>) -> Self {
        Self {
            created: None,
            task: Some(key),
            view: None,
            doc: None,
            doc_versions: None,
            goal: None,
            whiteboard: None,
            automation: None,
            notice: Some(message.into()),
        }
    }

    pub fn doc(id: impl Into<String>) -> Self {
        Self {
            doc: Some(id.into()),
            ..Self::default()
        }
    }

    pub fn goal(id: impl Into<String>) -> Self {
        Self {
            goal: Some(id.into()),
            ..Self::default()
        }
    }

    pub fn whiteboard(id: impl Into<String>) -> Self {
        Self {
            whiteboard: Some(id.into()),
            ..Self::default()
        }
    }

    pub fn automation(id: impl Into<String>) -> Self {
        Self {
            automation: Some(id.into()),
            ..Self::default()
        }
    }

    pub fn notice(message: impl Into<String>) -> Self {
        Self {
            created: None,
            task: None,
            view: None,
            doc: None,
            doc_versions: None,
            goal: None,
            whiteboard: None,
            automation: None,
            notice: Some(message.into()),
        }
    }
}
