//! The composed Maham application.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::{Datelike, NaiveDate, Timelike};

use egui::{
    Align, Align2, CentralPanel, Color32, ComboBox, CornerRadius, CursorIcon, Frame, Key, Layout,
    Margin, Modifiers, Panel, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, TextEdit,
    Ui, UiBuilder, WidgetInfo,
};
use maham_engine::{
    list_folder, list_name, list_space, ColumnConfig, Command, DueFilter, Engine, FieldValue,
    Filter, GitStatus, ListFilter, Priority, SearchFilters, SearchHit, SearchKind, Status,
    StatusDef, Task, TaskPatch, TaskTypeDef, Theme, ViewKind, ViewSettings, COL_TITLE,
};

use crate::automations::AutomationsPage;
use crate::columns::{CellEditorAction, CellEditorState, ColumnManagerAction, ColumnManagerState};
use crate::docs_format::FormatAction;
use crate::editor::EditorState;
use crate::fonts;
use crate::palette::{
    ListEditAction, ListEditorState, NewTaskDraft, NewTaskOutcome, NewTaskState, PaletteAction,
    PaletteState, TaskAction,
};
use crate::people::{PeoplePage, PeoplePageAction};
use crate::platform::{Platform, WebPlatform};
use crate::settings::{
    Preferences, SettingsAction, SettingsCapabilities, SettingsPage, WeekStart, WhatsNewDialog,
    RELEASE_NOTES_URL, USER_GUIDE_URL,
};
use crate::shortcuts::{self, ShortcutAction};
use crate::statuses::StatusManager;
use crate::table;
use crate::tags::TagManager;
use crate::task_types::TaskTypeManager;
use crate::theme::{
    self, AccentScheme, Tokens, CONTROL_HEIGHT, INSPECTOR_WIDTH, MENU_BAR_HEIGHT, RADIUS_LG,
    RADIUS_MD, RADIUS_SM, RADIUS_XL, RAIL_WIDTH, RECENT_STRIP_HEIGHT, SIDEBAR_ROW_HEIGHT,
    SIDEBAR_WIDTH, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_5, SPACE_6, TITLE_BAR_HEIGHT,
    WORKSPACE_BAR_HEIGHT,
};
use crate::whiteboards::WhiteboardsPage;
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const CENTRAL_PAD_LEFT: f32 = 16.0;
const CENTRAL_PAD_RIGHT: f32 = 8.0;

/// How close to a Gantt/Timeline bar edge the pointer must be to resize it.
const GANTT_EDGE_ZONE: f32 = 4.0;

/// Length of the agenda window, in days.
const AGENDA_DAYS: i64 = 30;

/// ClickUp tints its menu icons by object type.
const MENU_BLUE: Color32 = Color32::from_rgb(74, 158, 255);
const MENU_PURPLE: Color32 = Color32::from_rgb(168, 85, 247);
const MENU_ORANGE: Color32 = Color32::from_rgb(249, 115, 22);

/// Card catalogue for Home. Order here is the order in the manage-cards menu,
/// not the display order; display order lives in preferences.
const HOME_CARD_DEFS: [(&str, &str, &str); 7] = [
    ("recents", "Recents", "Recently created tasks"),
    ("agenda", "Agenda", "Upcoming calendar events"),
    ("my_work", "My Work", "Open work assigned to you"),
    ("assigned", "Assigned to me", "Tasks assigned to you"),
    ("docs", "Docs", "Recently updated Docs"),
    ("goals", "Goals", "Progress on your goals"),
    ("time", "Time tracked", "Recent time entries"),
];

const DASHBOARD_CARD_DEFS: [(&str, &str, &str); 12] = [
    ("stats", "Summary", "Total, open, completed, and overdue"),
    (
        "status",
        "Tasks by status",
        "Distribution across the status catalogue",
    ),
    (
        "priority",
        "Tasks by priority",
        "Distribution across priorities",
    ),
    ("workload", "Workload", "Open work per person"),
    ("activity", "Recent activity", "Latest task changes"),
    ("goals", "Goals", "Progress across active goals"),
    ("tags", "Tasks by tag", "Usage across task tags"),
    (
        "completed_week",
        "Completed this week",
        "Tasks closed in the current week",
    ),
    (
        "status_workload",
        "Workload by status",
        "Per-status workload in the catalogue",
    ),
    (
        "assignment",
        "Assigned and unassigned",
        "Tasks with and without assignees",
    ),
    ("notes", "Notes", "A local note saved with preferences"),
    ("bookmark", "Bookmark", "A saved link with a title"),
];

const DASHBOARD_TEMPLATES: [(&str, &[&str]); 4] = [
    (
        "Overview",
        &[
            "stats", "status", "priority", "goals", "workload", "activity",
        ],
    ),
    ("Delivery", &["stats", "status", "priority", "activity"]),
    (
        "Team workload",
        &["stats", "workload", "priority", "activity"],
    ),
    ("Goals", &["goals", "stats", "activity"]),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CalendarMode {
    Day,
    Week,
    Month,
    Year,
    Agenda,
}

impl CalendarMode {
    const ALL: [Self; 5] = [Self::Day, Self::Week, Self::Month, Self::Year, Self::Agenda];

    fn label(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Year => "Year",
            Self::Agenda => "Agenda",
        }
    }
}

/// Which edge of a Gantt/Timeline bar is being resized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GanttEdge {
    Start,
    End,
}

/// Live resize of one Gantt/Timeline bar edge.
struct GanttResizeDrag {
    key: String,
    edge: GanttEdge,
    /// Horizontal pixels moved, accumulated from per-frame drag deltas.
    moved: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommentPage {
    Assigned,
    Replies,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InboxFilter {
    All,
    Assigned,
    Comments,
    Updates,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChromeAction {
    NewTask,
    NewList,
    OpenWorkspace,
    Reload,
    Save,
    Find,
    Palette,
    ToggleTheme,
    Settings,
    ToggleDone,
    DeleteTask,
    CloseTask,
    ListView,
    BoardView,
    CalendarView,
    WorkloadView,
    GanttView,
    TimelineView,
    ActivityView,
    ToggleGrouping,
    SyncGit,
    Minimize,
    Maximize,
    CloseWindow,
    #[cfg(debug_assertions)]
    DebugInspector,
}

enum ViewPickerAction {
    Add(ViewKind),
    Docs,
    Whiteboards,
}

pub struct MahamApp {
    engine: Engine,
    platform: Box<dyn Platform>,
    editor: EditorState,
    palette: PaletteState,
    new_task: NewTaskState,
    list_editor: ListEditorState,
    settings: SettingsPage,
    whats_new: WhatsNewDialog,
    status_manager: StatusManager,
    task_type_manager: TaskTypeManager,
    tag_manager: TagManager,
    column_manager: ColumnManagerState,
    cell_editor: Option<CellEditorState>,
    prefs: Preferences,
    saved_prefs: Preferences,
    applied: Option<(Theme, AccentScheme, f32)>,
    toast: ToastState,
    tokens: Tokens,
    search_draft: String,
    focus_search: bool,
    search_open: bool,
    global_query: String,
    global_filter: Option<SearchKind>,
    global_task_filters: SearchFilters,
    global_selected: usize,
    global_focus: bool,
    group_add: Option<GroupAddState>,
    board_add: Option<BoardAddState>,
    group_field_menu: bool,
    group_panel_open: bool,
    group_panel_anchor: Option<Rect>,
    customize_view_open: bool,
    collapsed_groups: HashSet<String>,
    selected_tasks: HashSet<String>,
    last_selected_task: Option<String>,
    quick_subtask_target: Option<String>,
    quick_subtask_rect: Option<Rect>,
    quick_subtask_draft: String,
    /// Live horizontal drag of a Gantt/Timeline bar: task key and pixels moved.
    gantt_drag: Option<(String, f32)>,
    /// Live resize of a Gantt/Timeline bar edge.
    gantt_resize: Option<GanttResizeDrag>,
    filter_search: String,
    filter_focus: bool,
    filter_add_open: bool,
    /// Screen rect of the floating field menu, so clicking it does not count
    /// as clicking outside the Filters panel.
    filter_menu_rect: Option<Rect>,
    /// Field whose compact value menu is open in the filter builder.
    filter_value_open: Option<String>,
    /// Screen rect of the open value menu, so clicking it does not count as
    /// clicking outside the Filters panel.
    filter_value_rect: Option<Rect>,
    filter_saved_open: bool,
    /// Saved filter being renamed inline in the filter panel.
    filter_saved_rename: Option<FilterRenameState>,
    filter_panel_open: bool,
    filter_anchor: Option<Rect>,
    status_menu_target: Option<String>,
    status_menu_rect: Option<Rect>,
    status_menu_search: String,
    status_menu_tab: StatusMenuTab,
    status_menu_focus: bool,
    bulk_assignee: String,
    bulk_date: String,
    bulk_tag: String,
    bulk_field: Option<String>,
    bulk_field_value: String,
    collapsed_spaces: HashSet<String>,
    home_view: bool,
    home_task_open: bool,
    home_cards_open: bool,
    dashboard_cards_open: bool,
    view_picker_open: bool,
    /// View that was active when the picker opened. Switching tabs closes it.
    view_picker_from: String,
    view_picker_scope: ListFilter,
    view_picker_focus: bool,
    view_picker_search: String,
    view_picker_private: bool,
    view_picker_pin: bool,
    dashboard_filters: DashboardFilters,
    dashboard_drill: Option<DashboardDrill>,
    goal_editor: Option<GoalEditor>,
    goal_updates: Option<String>,
    goal_update_text: String,
    goal_search: String,
    goal_show_archived: bool,
    task_expanded: bool,
    inbox_view: bool,
    inbox_task_open: bool,
    inbox_filter: InboxFilter,
    dashboard_view: bool,
    docs_view: bool,
    people_view: bool,
    people_page: PeoplePage,
    selected_doc: Option<String>,
    doc_title: String,
    doc_body: String,
    doc_dirty: bool,
    doc_search: String,
    doc_preview: bool,
    doc_body_id: Option<egui::Id>,
    doc_body_focus: bool,
    doc_title_focus: bool,
    collapsed_docs: HashSet<String>,
    doc_selection: Option<(usize, usize)>,
    doc_last_edit: Option<Instant>,
    last_reminder_check: Option<Instant>,
    comment_page: Option<CommentPage>,
    goals_view: bool,
    whiteboards_view: bool,
    whiteboards_page: WhiteboardsPage,
    automations_view: bool,
    automations_page: AutomationsPage,
    new_goal_name: String,
    calendar_month: NaiveDate,
    calendar_anchor: NaiveDate,
    calendar_mode: CalendarMode,
    calendar_show_weekends: bool,
    last_tabs_bottom: f32,
    last_git_status: GitStatus,
    last_view_id: Option<String>,
    last_view_workspace: String,
    rename_view: Option<RenameViewState>,
    rename_view_focus: bool,
    tree_edit: Option<TreeEditState>,
    tree_edit_focus: bool,
    collapsed_folders: HashSet<String>,
    collapsed_subtasks: HashSet<String>,
    sidebar_collapsed: bool,
    #[cfg(debug_assertions)]
    debug_inspector: bool,
}

#[derive(Debug, Default)]
struct RenameViewState {
    id: String,
    name: String,
}

#[derive(Debug, Default)]
struct FilterRenameState {
    id: String,
    name: String,
    focus: bool,
}

type ReminderFiring = (
    String,
    String,
    Option<NaiveDate>,
    Vec<maham_engine::Reminder>,
    String,
);

#[derive(Debug, Clone, Default)]
struct DashboardFilters {
    status: Option<String>,
    priority: Option<Priority>,
    assignee: Option<String>,
    list: Option<ListFilter>,
}

impl DashboardFilters {
    fn is_empty(&self) -> bool {
        self.status.is_none()
            && self.priority.is_none()
            && self.assignee.is_none()
            && self.list.is_none()
    }

    fn matches(&self, task: &Task) -> bool {
        if let Some(status) = &self.status {
            if !task.status.eq_ignore_ascii_case(status)
                && !task.status_name.eq_ignore_ascii_case(status)
            {
                return false;
            }
        }
        if let Some(priority) = self.priority {
            if task.priority != priority {
                return false;
            }
        }
        if let Some(assignee) = &self.assignee {
            if !task
                .assignees
                .iter()
                .any(|person| person.eq_ignore_ascii_case(assignee))
            {
                return false;
            }
        }
        if let Some(list) = &self.list {
            let matches = match list {
                ListFilter::Any => true,
                ListFilter::Inbox => task.list.is_none(),
                ListFilter::Space(space) => {
                    task.list.as_deref().and_then(list_space) == Some(space.as_str())
                }
                ListFilter::Folder { space, folder } => task.list.as_deref().is_some_and(|key| {
                    list_space(key) == Some(space.as_str())
                        && list_folder(key) == Some(folder.as_str())
                }),
                ListFilter::List(key) => task.list.as_deref() == Some(key.as_str()),
            };
            if !matches {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone)]
enum DashboardDrillKind {
    All,
    Open,
    Completed,
    Overdue,
    Status(String),
    Priority(Priority),
    Assignee(String),
    Unassigned,
    Tag(String),
    CompletedThisWeek,
}

impl DashboardDrillKind {
    fn matches(&self, task: &Task, today: chrono::NaiveDate, week_start: WeekStart) -> bool {
        match self {
            DashboardDrillKind::All => true,
            DashboardDrillKind::Open => !task.is_done(),
            DashboardDrillKind::Completed => task.is_done(),
            DashboardDrillKind::Overdue => {
                !task.is_done() && task.due_date.is_some_and(|date| date < today)
            }
            DashboardDrillKind::Status(id) => task.status.eq_ignore_ascii_case(id),
            DashboardDrillKind::Priority(priority) => task.priority == *priority,
            DashboardDrillKind::Assignee(name) => task
                .assignees
                .iter()
                .any(|assignee| assignee.eq_ignore_ascii_case(name)),
            DashboardDrillKind::Unassigned => task.assignees.is_empty(),
            DashboardDrillKind::Tag(tag) => task
                .tags
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(tag)),
            DashboardDrillKind::CompletedThisWeek => {
                task_completed_in_week(task, week_start.start_of_week(today))
            }
        }
    }
}

#[derive(Debug, Clone)]
struct DashboardDrill {
    title: String,
    kind: DashboardDrillKind,
}

#[derive(Debug, Clone, Default)]
struct GoalEditor {
    id: Option<String>,
    name: String,
    description: String,
    owner: Option<String>,
    folder: String,
    parent: Option<String>,
    start_text: String,
    due_text: String,
    targets: Vec<GoalTargetDraft>,
    focus: bool,
    error: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct GoalTargetDraft {
    id: Option<String>,
    name: String,
    kind: maham_engine::GoalTargetKind,
    linked_list: Option<String>,
    target: String,
    current: String,
}

impl GoalEditor {
    fn new() -> Self {
        Self {
            focus: true,
            ..Default::default()
        }
    }

    fn edit(goal: &maham_engine::Goal) -> Self {
        let targets = goal
            .targets
            .iter()
            .map(|target| GoalTargetDraft {
                id: Some(target.id.clone()),
                name: target.name.clone(),
                kind: target.kind,
                linked_list: target.linked_list.clone(),
                target: format!("{:.0}", target.target),
                current: format!("{:.0}", target.current),
            })
            .collect();
        Self {
            id: Some(goal.id.clone()),
            name: goal.name.clone(),
            description: goal.description.clone(),
            owner: goal.owner.clone(),
            folder: goal.folder.clone().unwrap_or_default(),
            parent: goal.parent.clone(),
            start_text: goal
                .start_date
                .map(|date| date.format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
            due_text: goal
                .due_date
                .map(|date| date.format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
            targets,
            focus: true,
            error: None,
        }
    }
}

#[derive(Clone)]
enum FilterChange {
    Status(Filter),
    StatusId(Option<String>),
    Priority(Option<Priority>),
    Due(Option<DueFilter>),
    Assignee(Option<String>),
    Tag(Option<String>),
    TaskType(Option<String>),
    ClearAll,
}

enum FilterRowAction {
    Select(usize),
    Remove,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum StatusMenuTab {
    #[default]
    Status,
    TaskType,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum TreeKind {
    #[default]
    Space,
    Folder,
}

#[derive(Debug, Default)]
struct TreeEditState {
    kind: TreeKind,
    from: Option<String>,
    parent_space: Option<String>,
    name: String,
    description: String,
}

impl MahamApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut engine: Engine,
        mut platform: Box<dyn Platform>,
    ) -> Self {
        fonts::install(&cc.egui_ctx);

        let prefs = platform
            .load_preferences()
            .and_then(|raw| Preferences::from_json(&raw))
            .unwrap_or_default();
        let _ = engine.execute(Command::SetTheme { theme: prefs.theme });
        theme::apply(&cc.egui_ctx, prefs.theme, prefs.accent);
        cc.egui_ctx.set_zoom_factor(prefs.scale);

        let last_workspace = if engine.has_workspace() {
            None
        } else {
            platform.last_workspace()
        };

        let tokens = Tokens::for_theme(prefs.theme, prefs.accent);
        let last_git_status = engine.git_status().clone();
        let search_draft = engine.query().to_owned();
        let saved_prefs = prefs.clone();
        let collapsed_spaces: HashSet<String> = prefs.collapsed_spaces.iter().cloned().collect();
        let collapsed_folders: HashSet<String> = prefs.collapsed_folders.iter().cloned().collect();
        let applied = Some((prefs.theme, prefs.accent, prefs.scale));
        let mut app = Self {
            engine,
            platform,
            editor: EditorState::default(),
            palette: PaletteState::default(),
            new_task: NewTaskState::default(),
            list_editor: ListEditorState::default(),
            settings: SettingsPage::default(),
            // The UI lab must not open the window on its own; a scenario can
            // click What's new when it wants the screenshot.
            whats_new: WhatsNewDialog::new(&prefs, !cfg!(feature = "ui-lab")),
            status_manager: StatusManager::new(),
            task_type_manager: TaskTypeManager::new(),
            tag_manager: TagManager::new(),
            column_manager: ColumnManagerState::default(),
            cell_editor: None,
            prefs,
            saved_prefs,
            applied,
            toast: ToastState::default(),
            tokens,
            search_draft,
            focus_search: false,
            search_open: false,
            global_query: String::new(),
            global_filter: None,
            global_task_filters: SearchFilters::default(),
            global_selected: 0,
            global_focus: false,
            group_add: None,
            board_add: None,
            group_field_menu: false,
            group_panel_open: false,
            group_panel_anchor: None,
            customize_view_open: false,
            collapsed_groups: HashSet::new(),
            selected_tasks: HashSet::new(),
            last_selected_task: None,
            quick_subtask_target: None,
            quick_subtask_rect: None,
            quick_subtask_draft: String::new(),
            gantt_drag: None,
            gantt_resize: None,
            filter_search: String::new(),
            filter_focus: false,
            filter_add_open: false,
            filter_menu_rect: None,
            filter_value_open: None,
            filter_value_rect: None,
            filter_saved_open: false,
            filter_saved_rename: None,
            filter_panel_open: false,
            filter_anchor: None,
            status_menu_target: None,
            status_menu_rect: None,
            status_menu_search: String::new(),
            status_menu_tab: StatusMenuTab::Status,
            status_menu_focus: false,
            bulk_assignee: String::new(),
            bulk_date: String::new(),
            bulk_tag: String::new(),
            bulk_field: None,
            bulk_field_value: String::new(),
            collapsed_spaces,
            home_view: true,
            home_task_open: false,
            home_cards_open: false,
            dashboard_cards_open: false,
            view_picker_open: false,
            view_picker_from: String::new(),
            view_picker_scope: ListFilter::Any,
            view_picker_focus: false,
            view_picker_search: String::new(),
            view_picker_private: false,
            view_picker_pin: false,
            dashboard_filters: DashboardFilters::default(),
            dashboard_drill: None,
            goal_editor: None,
            goal_updates: None,
            goal_update_text: String::new(),
            goal_search: String::new(),
            goal_show_archived: false,
            task_expanded: false,
            inbox_view: false,
            inbox_task_open: false,
            inbox_filter: InboxFilter::All,
            dashboard_view: false,
            docs_view: false,
            people_view: false,
            people_page: PeoplePage::new(),
            selected_doc: None,
            doc_title: String::new(),
            doc_body: String::new(),
            doc_dirty: false,
            doc_search: String::new(),
            doc_preview: false,
            doc_body_id: None,
            doc_body_focus: false,
            doc_title_focus: false,
            collapsed_docs: HashSet::new(),
            doc_selection: None,
            doc_last_edit: None,
            last_reminder_check: None,
            comment_page: None,
            goals_view: false,
            whiteboards_view: false,
            whiteboards_page: WhiteboardsPage::new(),
            automations_view: false,
            automations_page: AutomationsPage::new(),
            new_goal_name: String::new(),
            calendar_month: {
                let today = chrono::Local::now().date_naive();
                NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today)
            },
            calendar_anchor: chrono::Local::now().date_naive(),
            calendar_mode: CalendarMode::Month,
            calendar_show_weekends: true,
            last_tabs_bottom: 190.0,
            last_git_status,
            last_view_id: None,
            last_view_workspace: String::new(),
            rename_view: None,
            rename_view_focus: false,
            tree_edit: None,
            tree_edit_focus: false,
            collapsed_folders,
            collapsed_subtasks: HashSet::new(),
            sidebar_collapsed: false,
            #[cfg(debug_assertions)]
            debug_inspector: false,
        };

        if let Some(path) = last_workspace {
            if path.exists() {
                if let Err(err) = app.engine.execute(Command::OpenWorkspace { path }) {
                    app.report_open_error(err);
                }
            }
        }
        if let Some(key) = app.platform.initial_task() {
            app.home_view = false;
            app.inbox_view = false;
            app.dashboard_view = false;
            app.docs_view = false;
            app.goals_view = false;
            app.people_view = false;
            app.whiteboards_view = false;
            app.comment_page = None;
            app.prefs.board_view = false;
            app.prefs.calendar_view = false;
            let _ = app.engine.execute(Command::SetFilter {
                filter: Filter::All,
            });
            let _ = app.engine.execute(Command::SetListFilter {
                list: ListFilter::Any,
            });
            if app.engine.task(&key).is_some() {
                let _ = app.engine.execute(Command::SelectTask { key: Some(key) });
                app.task_expanded = true;
                app.editor.set_expanded(true);
            }
        }
        app
    }

    fn report_open_error(&mut self, err: maham_engine::EngineError) {
        let mut message = format!("Could not open folder: {err}");
        if err.is_permission_denied() {
            message.push_str(
                "\n\nWindows denied access. Choose a folder you can write to, or allow Maham through Windows Security > Virus & threat protection > Ransomware protection > Controlled folder access.",
            );
            #[cfg(not(target_arch = "wasm32"))]
            if let Ok(executable) = std::env::current_exe() {
                message.push_str(&format!(
                    "\n\nAllow this exact file in Controlled folder access:\n{}",
                    executable.display()
                ));
            }
        }
        self.toast.error(message);
    }

    pub fn for_web(cc: &eframe::CreationContext<'_>) -> Self {
        Self::new(cc, Engine::sample(), Box::new(WebPlatform))
    }

    fn open_workspace_dialog(&mut self) {
        if !self.platform.supports_folder_picking() {
            self.toast
                .info("Folder picking is only available in the desktop app");
            return;
        }
        let Some(path) = self.platform.pick_workspace_folder() else {
            return;
        };
        self.open_path(path);
    }

    fn open_path(&mut self, path: PathBuf) {
        if !path.exists() {
            self.toast.error("That folder no longer exists");
            return;
        }
        match self.engine.execute(Command::OpenWorkspace { path }) {
            Ok(_) => {
                if let Some(root) = self
                    .engine
                    .workspace()
                    .and_then(|workspace| workspace.root.clone())
                {
                    self.platform.remember_workspace(&root);
                }
                self.editor.clear();
                self.palette.close();
                self.new_task.close();
                self.list_editor.close();
                self.column_manager.close();
                self.cell_editor = None;
                if let Some(error) = self.engine.config_error() {
                    self.toast.error(format!(
                        "Workspace opened, but tasks/.maham.yaml could not be read: {error}"
                    ));
                } else {
                    self.toast.info("Workspace opened");
                }
            }
            Err(err) => {
                self.report_open_error(err);
            }
        }
    }

    /// New tasks default to the list the user is currently looking at.
    fn default_list(&self) -> Option<String> {
        if !self.prefs.new_tasks_in_current_list {
            return None;
        }
        match self.engine.list_filter() {
            ListFilter::List(name) => Some(name.clone()),
            ListFilter::Folder { space, folder } => self
                .engine
                .lists()
                .iter()
                .find(|list| {
                    list_space(list) == Some(space.as_str())
                        && list_folder(list) == Some(folder.as_str())
                })
                .cloned(),
            _ => None,
        }
    }

    fn status_scope_space(&self) -> Option<String> {
        match self.engine.list_filter() {
            ListFilter::Space(space) => return Some(space.clone()),
            ListFilter::Folder { space, .. } => return Some(space.clone()),
            ListFilter::List(list) => {
                if let Some(space) = list_space(list) {
                    return Some(space.to_owned());
                }
            }
            _ => {}
        }
        self.engine
            .selected_key()
            .and_then(|key| self.engine.task(key))
            .and_then(|task| task.list.as_deref().and_then(list_space))
            .map(str::to_owned)
    }

    /// Catalogue used by the current view. Cross-space views merge the
    /// workspace and every Space catalogue, keeping one entry per status id.
    fn scope_statuses(&self) -> Vec<StatusDef> {
        let config = self.engine.config();
        match self.engine.list_filter() {
            ListFilter::List(name) => config.statuses_for_list(Some(name)).to_vec(),
            ListFilter::Space(space) => config.statuses_for_space(space).to_vec(),
            ListFilter::Folder { space, .. } => config.statuses_for_space(space).to_vec(),
            ListFilter::Inbox => config.statuses.clone(),
            ListFilter::Any => config.all_statuses(),
        }
    }

    fn default_list_for_status(&self, status: &str) -> Option<String> {
        let config = self.engine.config();
        let preferred = self.default_list();
        if let Some(list) = &preferred {
            if config
                .statuses_for_list(Some(list))
                .iter()
                .any(|candidate| candidate.id == status)
            {
                return preferred;
            }
        }
        self.engine
            .lists()
            .iter()
            .find(|list| {
                config
                    .statuses_for_list(Some(list))
                    .iter()
                    .any(|candidate| candidate.id == status)
            })
            .cloned()
    }

    fn create_task(&mut self, draft: NewTaskDraft) {
        let NewTaskDraft {
            title,
            list,
            status,
            task_type,
            assignees,
            priority,
            due_date,
            tags,
            notes,
            another,
        } = draft;

        let default_status = self
            .engine
            .config()
            .default_status_for_list(list.as_deref())
            .id
            .clone();
        match self.engine.execute(Command::CreateTask { title, list }) {
            Ok(outcome) => {
                let Some(key) = outcome.task else {
                    self.toast
                        .error("Could not create task: the engine did not report it");
                    return;
                };
                let patch = TaskPatch {
                    status: (status != default_status).then_some(status),
                    task_type: (task_type != "task").then_some(task_type),
                    assignees: (!assignees.is_empty()).then_some(assignees),
                    priority: (priority != Priority::None).then_some(priority),
                    due_date: due_date.map(Some),
                    tags: (!tags.is_empty()).then_some(tags),
                    body: if notes.trim().is_empty() {
                        None
                    } else {
                        Some(notes)
                    },
                    ..Default::default()
                };
                if !patch.is_empty() {
                    if let Err(err) = self.engine.execute(Command::UpdateTask { key, patch }) {
                        self.toast
                            .error(format!("Task created, but details were not saved: {err}"));
                        return;
                    }
                }
                self.toast.success("Task created");
                if another {
                    self.new_task.reopen();
                }
            }
            Err(err) => self.toast.error(format!("Could not create task: {err}")),
        }
    }

    fn open_new_task(&mut self) {
        let list = self.default_list();
        self.open_new_task_in(list);
    }

    fn open_new_task_in(&mut self, list: Option<String>) {
        let config = self.engine.config();
        let default_status = config.default_status().id.clone();
        // Only a concrete status that still exists can prefill the dialog.
        let status = self
            .engine
            .status_filter()
            .filter(|id| {
                config
                    .all_statuses()
                    .iter()
                    .any(|status| status.id.as_str() == *id)
            })
            .map(str::to_owned);
        let priority = self.engine.priority_filter();
        let assignee = self.engine.assignee_filter().map(str::to_owned);
        let tag = self.engine.tag_filter().map(str::to_owned);
        let task_type = self.engine.task_type_filter().map(str::to_owned);
        let due_today = self.engine.due_filter() == Some(DueFilter::Today);

        self.new_task.open(list);
        self.new_task
            .apply_filter_defaults(status, priority, assignee, tag, task_type, due_today);
        self.new_task.apply_default_status(default_status);
    }

    fn open_new_list(&mut self, space: Option<String>) {
        self.open_new_list_in(space, None);
    }

    fn open_new_list_in(&mut self, space: Option<String>, folder: Option<String>) {
        let spaces = self.engine.spaces().to_vec();
        if spaces.is_empty() {
            self.open_new_space();
            return;
        }
        let folders = self.engine.folders().to_vec();
        self.list_editor.open_create(spaces, folders, space, folder);
    }

    fn open_new_space(&mut self) {
        self.tree_edit = Some(TreeEditState {
            kind: TreeKind::Space,
            ..Default::default()
        });
        self.tree_edit_focus = true;
    }

    fn open_rename_space(&mut self, name: &str) {
        self.tree_edit = Some(TreeEditState {
            kind: TreeKind::Space,
            from: Some(name.to_owned()),
            parent_space: None,
            name: name.to_owned(),
            description: String::new(),
        });
        self.tree_edit_focus = true;
    }

    fn open_new_folder(&mut self, space: &str) {
        self.tree_edit = Some(TreeEditState {
            kind: TreeKind::Folder,
            from: None,
            parent_space: Some(space.to_owned()),
            name: String::new(),
            description: String::new(),
        });
        self.tree_edit_focus = true;
    }

    fn open_rename_folder(&mut self, identity: &str) {
        self.tree_edit = Some(TreeEditState {
            kind: TreeKind::Folder,
            from: Some(identity.to_owned()),
            parent_space: maham_engine::list_space(identity).map(str::to_owned),
            name: maham_engine::list_name(identity).to_owned(),
            description: String::new(),
        });
        self.tree_edit_focus = true;
    }

    fn run_list_action(&mut self, action: ListEditAction) {
        match action {
            ListEditAction::Create {
                space,
                folder,
                name,
            } => {
                match self.engine.execute(Command::CreateList {
                    space,
                    folder,
                    name,
                }) {
                    Ok(outcome) => {
                        if let Some(notice) = outcome.notice {
                            self.toast.info(notice);
                        }
                    }
                    Err(err) => self.toast.error(format!("Could not create list: {err}")),
                }
            }
            ListEditAction::Rename { from, to } => {
                self.editor.flush(&mut self.engine, &mut self.toast);
                match self.engine.execute(Command::RenameList { from, to }) {
                    Ok(outcome) => {
                        if let Some(notice) = outcome.notice {
                            self.toast.info(notice);
                        }
                    }
                    Err(err) => self.toast.error(format!("Could not rename list: {err}")),
                }
            }
        }
    }

    fn delete_list(&mut self, name: String) {
        self.editor.flush(&mut self.engine, &mut self.toast);
        match self.engine.execute(Command::DeleteList { name }) {
            Ok(outcome) => {
                if let Some(notice) = outcome.notice {
                    self.toast.info(notice);
                }
            }
            Err(err) => self.toast.error(format!("Could not delete list: {err}")),
        }
    }

    fn delete_space(&mut self, name: String) {
        match self.engine.execute(Command::DeleteSpace { name }) {
            Ok(outcome) => {
                if let Some(notice) = outcome.notice {
                    self.toast.info(notice);
                }
            }
            Err(err) => self.toast.error(format!("Could not delete space: {err}")),
        }
    }

    fn delete_folder(&mut self, name: String) {
        match self.engine.execute(Command::DeleteFolder { name }) {
            Ok(outcome) => {
                if let Some(notice) = outcome.notice {
                    self.toast.info(notice);
                }
            }
            Err(err) => self.toast.error(format!("Could not delete folder: {err}")),
        }
    }

    fn sync_git(&mut self) {
        if self.engine.git_status().is_syncing() {
            return;
        }
        if !self.engine.can_sync_git() {
            self.toast
                .info("Git sync is available in the desktop app with a local folder");
            return;
        }
        match self.engine.execute(Command::GitSync) {
            Ok(_) => self.toast.info("Syncing with Git…"),
            Err(err) => self.toast.error(err.to_string()),
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // The task type and tag managers own Escape and block app shortcuts
        // while their modals are open.
        if self.task_type_manager.is_open() || self.tag_manager.is_open() {
            return;
        }

        // The shortcut editor listens for the next combination itself. Global
        // actions stay out of the way until it saves or cancels.
        if self.settings.is_capturing_shortcut() {
            return;
        }

        // The release notes window is non-blocking, but Escape should dismiss
        // it before it reaches the Settings page behind it.
        if self.whats_new.is_open()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.whats_new.dismiss(&mut self.prefs);
            return;
        }

        if self.settings.is_open()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.settings.close();
        }

        if self.column_manager.is_open()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.column_manager.close();
        }

        if shortcuts::consume_action(ctx, ShortcutAction::OpenSettings, &self.prefs.shortcuts) {
            if self.settings.is_open() {
                self.settings.close();
            } else {
                self.palette.close();
                self.new_task.close();
                self.list_editor.close();
                self.settings.open();
            }
        }

        if self.settings.is_open() {
            return;
        }

        if shortcuts::consume_action(ctx, ShortcutAction::CommandPalette, &self.prefs.shortcuts) {
            if self.palette.is_open() {
                self.palette.close();
            } else if !self.new_task.is_open() && !self.list_editor.is_open() {
                self.palette.open();
            }
        }

        if shortcuts::consume_action(ctx, ShortcutAction::NewTask, &self.prefs.shortcuts)
            && self.engine.has_workspace()
            && !self.new_task.is_open()
            && !self.list_editor.is_open()
        {
            self.palette.close();
            self.open_new_task();
        }

        if self.task_expanded
            && !self.palette.is_open()
            && !self.new_task.is_open()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.task_expanded = false;
            self.editor.set_expanded(false);
        }

        if shortcuts::consume_action(ctx, ShortcutAction::SaveDoc, &self.prefs.shortcuts) {
            if self.docs_view {
                self.save_doc();
            } else {
                let was_dirty = self.editor.is_dirty();
                self.editor.flush(&mut self.engine, &mut self.toast);
                if was_dirty && !self.editor.is_dirty() {
                    self.toast.success("Saved");
                }
            }
        }

        if shortcuts::consume_action(ctx, ShortcutAction::SearchWorkspace, &self.prefs.shortcuts) {
            let query = (!self.search_draft.trim().is_empty()).then(|| self.search_draft.clone());
            self.open_search(query);
        }

        if shortcuts::consume_action(
            ctx,
            ShortcutAction::OpenWorkspaceFolder,
            &self.prefs.shortcuts,
        ) && self.platform.supports_folder_picking()
        {
            self.open_workspace_dialog();
        }

        if shortcuts::consume_action(ctx, ShortcutAction::ToggleTheme, &self.prefs.shortcuts) {
            self.prefs.theme = self.prefs.theme.toggled();
        }

        if shortcuts::consume_action(ctx, ShortcutAction::ToggleSidebar, &self.prefs.shortcuts)
            && self.engine.has_workspace()
        {
            self.sidebar_collapsed = !self.sidebar_collapsed;
        }

        if shortcuts::consume_action(ctx, ShortcutAction::OpenInbox, &self.prefs.shortcuts)
            && self.engine.has_workspace()
        {
            self.open_inbox();
        }

        if shortcuts::consume_action(ctx, ShortcutAction::OpenDocs, &self.prefs.shortcuts)
            && self.engine.has_workspace()
        {
            self.open_docs();
        }

        if shortcuts::consume_action(ctx, ShortcutAction::OpenCalendar, &self.prefs.shortcuts)
            && self.engine.has_workspace()
        {
            self.open_calendar();
        }
    }

    fn handle_git_transition(&mut self) {
        let status = self.engine.git_status().clone();
        if self.last_git_status == status {
            return;
        }
        if matches!(self.last_git_status, GitStatus::Syncing) {
            match &status {
                GitStatus::Synced => {
                    let detail = self
                        .engine
                        .git_detail()
                        .map(str::to_owned)
                        .unwrap_or_else(|| "Synced with Git".to_owned());
                    self.toast.success(detail);
                }
                GitStatus::Error(err) => self.toast.error(err.clone()),
                _ => {}
            }
        }
        self.last_git_status = status;
    }

    fn handle_palette_action(&mut self, ctx: &egui::Context, action: PaletteAction) {
        match action {
            PaletteAction::NewTask => {
                if self.engine.has_workspace() {
                    self.open_new_task();
                }
            }
            PaletteAction::NewList => {
                if self.engine.has_workspace() {
                    self.open_new_list(None);
                }
            }
            PaletteAction::NewDoc => {
                if self.engine.has_workspace() {
                    self.open_docs();
                    self.create_doc_page(None);
                }
            }
            PaletteAction::NewWhiteboard => {
                if self.engine.has_workspace() {
                    self.open_whiteboards();
                    self.whiteboards_page.open_create();
                }
            }
            PaletteAction::NewDashboard => {
                if self.engine.has_workspace() {
                    self.open_dashboard();
                    self.dashboard_cards_open = true;
                }
            }
            PaletteAction::NewGoal => {
                if self.engine.has_workspace() {
                    self.open_goals();
                    self.goal_editor = Some(GoalEditor::new());
                }
            }
            PaletteAction::NewPerson => {
                if self.engine.has_workspace() {
                    self.open_people();
                    self.people_page.open_add();
                }
            }
            PaletteAction::NewAutomation => {
                if self.engine.has_workspace() {
                    self.open_automations();
                    self.automations_page.open_new();
                }
            }
            PaletteAction::Home => {
                if self.engine.has_workspace() {
                    self.open_home();
                }
            }
            PaletteAction::Inbox => {
                if self.engine.has_workspace() {
                    self.open_inbox();
                }
            }
            PaletteAction::Docs => {
                if self.engine.has_workspace() {
                    self.open_docs();
                }
            }
            PaletteAction::Dashboards => {
                if self.engine.has_workspace() {
                    self.open_dashboard();
                }
            }
            PaletteAction::Goals => {
                if self.engine.has_workspace() {
                    self.open_goals();
                }
            }
            PaletteAction::OpenWorkspace => self.open_workspace_dialog(),
            PaletteAction::SyncGit => self.sync_git(),
            PaletteAction::ToggleTheme => {
                self.prefs.theme = self.prefs.theme.toggled();
            }
            PaletteAction::OpenSettings => {
                self.settings.open();
            }
            PaletteAction::ManageStatuses => {
                let space = self.status_scope_space();
                self.status_manager.open_for(space);
            }
            PaletteAction::ManageTaskTypes => self.task_type_manager.open(),
            PaletteAction::Search => {
                self.open_search(None);
            }
            PaletteAction::People => {
                self.open_people();
            }
            PaletteAction::Whiteboards => {
                self.open_whiteboards();
            }
            PaletteAction::Automations => {
                self.open_automations();
            }
            PaletteAction::Refresh => match self.engine.execute(Command::Refresh) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.info(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not refresh: {err}")),
            },
            PaletteAction::Filter(filter) => {
                let _ = self.engine.execute(Command::SetFilter { filter });
            }
            PaletteAction::List(list) => {
                let _ = self.engine.execute(Command::SetListFilter { list });
            }
            PaletteAction::SelectTask(key) => {
                let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
            }
            PaletteAction::Task(action) => self.handle_task_action(ctx, action),
        }
    }

    /// Runs a palette command against the task currently selected in the engine.
    /// The engine remains the only writer: these arms delegate to the same
    /// commands the task panel and bulk bar use.
    fn handle_task_action(&mut self, ctx: &egui::Context, action: TaskAction) {
        let Some(key) = self.engine.selected_key().map(str::to_owned) else {
            self.toast.info("Select a task first");
            return;
        };
        self.editor.flush(&mut self.engine, &mut self.toast);
        let Some(task) = self.engine.task(&key).cloned() else {
            self.toast.info("Select a task first");
            return;
        };

        match action {
            TaskAction::ToggleStatus => {
                let was_done = task.is_done();
                match self.engine.execute(Command::ToggleStatus { key }) {
                    Ok(_) if was_done => self.toast.success("Task reopened"),
                    Ok(_) => self.toast.success("Task completed"),
                    Err(err) => self.toast.error(format!("Could not update task: {err}")),
                }
            }
            TaskAction::AssignToMe => {
                let Some(person) = self.engine.active_current_person().map(|p| p.name.clone())
                else {
                    self.toast.info("This workspace has no current person");
                    return;
                };
                if task
                    .assignees
                    .iter()
                    .any(|assignee| assignee.eq_ignore_ascii_case(&person))
                {
                    self.toast.info(format!("Already assigned to {person}"));
                    return;
                }
                let mut assignees = task.assignees;
                assignees.push(person.clone());
                match self.engine.execute(Command::UpdateTask {
                    key,
                    patch: TaskPatch {
                        assignees: Some(assignees),
                        ..Default::default()
                    },
                }) {
                    Ok(_) => self.toast.success(format!("Assigned to {person}")),
                    Err(err) => self.toast.error(format!("Could not assign task: {err}")),
                }
            }
            TaskAction::DueToday | TaskAction::DueTomorrow => {
                let today = chrono::Local::now().date_naive();
                let due = if action == TaskAction::DueTomorrow {
                    today + chrono::Duration::days(1)
                } else {
                    today
                };
                match self.engine.execute(Command::UpdateTask {
                    key,
                    patch: TaskPatch {
                        due_date: Some(Some(due)),
                        ..Default::default()
                    },
                }) {
                    Ok(_) => self.toast.success(format!(
                        "Due date set to {}",
                        if action == TaskAction::DueTomorrow {
                            "tomorrow"
                        } else {
                            "today"
                        }
                    )),
                    Err(err) => self
                        .toast
                        .error(format!("Could not set the due date: {err}")),
                }
            }
            TaskAction::ToggleWatch => {
                let Some(person) = self.engine.active_current_person().map(|p| p.name.clone())
                else {
                    self.toast.info("This workspace has no current person");
                    return;
                };
                let mut watchers = task.watchers;
                let watching = watchers
                    .iter()
                    .position(|watcher| watcher.eq_ignore_ascii_case(&person));
                let now_watching = match watching {
                    Some(index) => {
                        watchers.remove(index);
                        false
                    }
                    None => {
                        watchers.push(person);
                        true
                    }
                };
                match self.engine.execute(Command::UpdateTask {
                    key,
                    patch: TaskPatch {
                        watchers: Some(watchers),
                        ..Default::default()
                    },
                }) {
                    Ok(_) if now_watching => self.toast.success("Watching task"),
                    Ok(_) => self.toast.success("Stopped watching task"),
                    Err(err) => self
                        .toast
                        .error(format!("Could not update watchers: {err}")),
                }
            }
            TaskAction::Duplicate => match self.engine.execute(Command::DuplicateTask { key }) {
                Ok(_) => self.toast.success("Task duplicated"),
                Err(err) => self.toast.error(format!("Could not duplicate task: {err}")),
            },
            TaskAction::Archive => {
                match self.engine.execute(Command::SetTaskArchived {
                    key,
                    archived: true,
                }) {
                    Ok(_) => self.toast.success("Task archived"),
                    Err(err) => self.toast.error(format!("Could not archive task: {err}")),
                }
            }
            TaskAction::CopyKey => {
                ctx.copy_text(key);
                self.toast.info("Task key copied");
            }
            TaskAction::Delete => {
                // The inspector owns the delete confirmation; this only opens
                // it, so a single Enter in the palette can never delete a task.
                self.editor.request_delete();
            }
        }
    }

    // -----------------------------------------------------------------------
    // Frame

    fn show_chrome(&mut self, ui: &mut Ui) {
        self.show_title_bar(ui);
        self.show_menu_bar(ui);
        self.show_workspace_bar(ui);
    }

    /// Frameless windows lose the OS resize grip; recreate it from the edge
    /// pixels so the app still behaves like a native window.
    #[cfg(not(target_arch = "wasm32"))]
    fn handle_window_edges(&self, ctx: &egui::Context) {
        let Some(pos) = ctx.pointer_latest_pos() else {
            return;
        };
        let rect = ctx.content_rect();
        let border = 4.0;
        let controls = Rect::from_min_size(
            egui::pos2(rect.right() - 138.0, rect.top()),
            egui::vec2(138.0, TITLE_BAR_HEIGHT),
        );
        if controls.contains(pos) {
            return;
        }
        let left = pos.x <= rect.left() + border;
        let right = pos.x >= rect.right() - border;
        let top = pos.y <= rect.top() + border;
        let bottom = pos.y >= rect.bottom() - border;
        let direction = match (left, right, top, bottom) {
            (true, _, true, _) => Some(egui::ResizeDirection::NorthWest),
            (_, true, true, _) => Some(egui::ResizeDirection::NorthEast),
            (true, _, _, true) => Some(egui::ResizeDirection::SouthWest),
            (_, true, _, true) => Some(egui::ResizeDirection::SouthEast),
            (true, _, _, _) => Some(egui::ResizeDirection::West),
            (_, true, _, _) => Some(egui::ResizeDirection::East),
            (_, _, true, _) => Some(egui::ResizeDirection::North),
            (_, _, _, true) => Some(egui::ResizeDirection::South),
            _ => None,
        };
        if let Some(direction) = direction {
            ctx.set_cursor_icon(match direction {
                egui::ResizeDirection::NorthWest | egui::ResizeDirection::SouthEast => {
                    egui::CursorIcon::ResizeNwSe
                }
                egui::ResizeDirection::NorthEast | egui::ResizeDirection::SouthWest => {
                    egui::CursorIcon::ResizeNeSw
                }
                egui::ResizeDirection::North | egui::ResizeDirection::South => {
                    egui::CursorIcon::ResizeVertical
                }
                egui::ResizeDirection::East | egui::ResizeDirection::West => {
                    egui::CursorIcon::ResizeHorizontal
                }
            });
            if ctx.input(|input| input.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
            }
        }
    }

    /// ClickUp keeps the last two visited locations as chips in the 28 px
    /// strip above the rail and sidebar. They overlap the workspace bar by
    /// 3 px, so the chips are painted with an expanded clip rect.
    fn show_recent_strip(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let mut chosen: Option<ListFilter> = None;
        Panel::top("recent-strip")
            .exact_size(RECENT_STRIP_HEIGHT)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                let strip = ui.max_rect();
                let clip = ui.ctx().content_rect();
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Middle,
                    egui::Id::unique("recent-chips"),
                ));
                let painter = painter.with_clip_rect(clip);
                // ClickUp closes the whole top chrome with a full-width rule;
                // the sidebar and content both start below it. There is no
                // rule above the recent strip, so the workspace bar and chips
                // share one uninterrupted surface.
                painter.hline(
                    strip.x_range(),
                    strip.bottom(),
                    Stroke::new(1.0, tokens.border),
                );
                let active = self.engine.list_filter().clone();
                let first_label = match &active {
                    ListFilter::Any => "All tasks".to_owned(),
                    ListFilter::Inbox => "Inbox".to_owned(),
                    ListFilter::Space(space) => space.clone(),
                    ListFilter::Folder { folder, .. } => folder.clone(),
                    ListFilter::List(name) => list_name(name).to_owned(),
                };
                let second = self
                    .engine
                    .list_summaries()
                    .into_iter()
                    .map(|(name, _)| name)
                    .find(|name| !matches!(&active, ListFilter::List(current) if current == name));
                let mut chips: Vec<(String, Icon, Color32, ListFilter)> = vec![(
                    first_label,
                    Icon::Doc,
                    Color32::from_rgb(74, 158, 255),
                    active.clone(),
                )];
                if let Some(name) = second {
                    chips.push((
                        list_name(&name).to_owned(),
                        Icon::List,
                        tokens.text_muted,
                        ListFilter::List(name),
                    ));
                }

                let mut x = 6.0;
                for (index, (label, icon, icon_color, target)) in chips.iter().enumerate() {
                    let text = painter.layout_no_wrap(
                        label.clone(),
                        fonts::regular(13.0),
                        tokens.text_muted,
                    );
                    let width = 5.0 + 14.0 + 6.0 + text.size().x + 6.0;
                    let rect = Rect::from_min_size(
                        egui::pos2(x, strip.top() - 3.0),
                        egui::vec2(width, 26.0),
                    );
                    let response = ui.interact(
                        rect,
                        ui.scope_id().with(("recent-chip", index)),
                        Sense::click(),
                    );
                    painter.rect(
                        rect,
                        CornerRadius::same(8),
                        if response.hovered() {
                            tokens.panel_hover
                        } else {
                            tokens.panel
                        },
                        Stroke::new(1.0, tokens.pill_border),
                        egui::StrokeKind::Inside,
                    );
                    widgets::paint_icon(
                        &painter,
                        Rect::from_center_size(
                            egui::pos2(rect.left() + 5.0 + 7.0, rect.center().y),
                            egui::vec2(14.0, 14.0),
                        ),
                        *icon,
                        *icon_color,
                        Color32::TRANSPARENT,
                    );
                    painter.galley(
                        egui::pos2(rect.left() + 25.0, rect.center().y - text.size().y / 2.0),
                        text,
                        tokens.text_muted,
                    );
                    if response.clicked() {
                        chosen = Some(target.clone());
                    }
                    x = rect.right() + 6.0;
                }
            });

        if let Some(list) = chosen {
            self.enter_list(list);
        }
    }

    fn workspace_label(&self) -> String {
        let folder_label = self
            .engine
            .workspace()
            .map(|workspace| workspace.label.as_str())
            .unwrap_or("Maham");
        self.prefs.workspace_name(folder_label)
    }

    /// The saved workspace avatar colour, when it is a valid hex value.
    fn workspace_color(&self) -> Option<Color32> {
        crate::theme::parse_color(&self.prefs.workspace_color)
    }

    fn view_name(&self) -> String {
        self.header_copy(0).0
    }

    fn show_title_bar(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        Panel::top("titlebar")
            .exact_size(TITLE_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(tokens.chrome_title))
            .show(ui, |ui| {
                let rect = ui.max_rect();
                let controls_width = if cfg!(target_arch = "wasm32") {
                    0.0
                } else {
                    138.0
                };
                let drag_rect = Rect::from_min_max(
                    rect.min,
                    egui::pos2(rect.right() - controls_width, rect.bottom()),
                );
                let drag = ui.interact(
                    drag_rect,
                    ui.scope_id().with("titlebar-drag"),
                    Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    let maximized = ui
                        .ctx()
                        .input(|input| input.viewport().maximized.unwrap_or(false));
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }

                let active_is_table = self
                    .engine
                    .config()
                    .views
                    .iter()
                    .find(|view| view.id == self.prefs.active_view)
                    .is_some_and(|view| view.kind == ViewKind::Table);
                let kind = if active_is_table {
                    "Table"
                } else if self.prefs.timeline_view {
                    "Timeline"
                } else if self.prefs.activity_view {
                    "Activity"
                } else if self.prefs.gantt_view {
                    "Gantt"
                } else if self.prefs.workload_view {
                    "Workload"
                } else if self.prefs.calendar_view {
                    "Calendar"
                } else if self.prefs.board_view {
                    "Board"
                } else {
                    "List"
                };
                let title = if self.home_view {
                    format!("My Tasks | {}", self.workspace_label())
                } else if self.inbox_view {
                    format!("Inbox | {}", self.workspace_label())
                } else if self.dashboard_view {
                    format!("Dashboard | {}", self.workspace_label())
                } else if self.docs_view {
                    format!("Docs | {}", self.workspace_label())
                } else if let Some(page) = self.comment_page {
                    format!(
                        "{} | {}",
                        match page {
                            CommentPage::Assigned => "Assigned Comments",
                            CommentPage::Replies => "Replies",
                        },
                        self.workspace_label()
                    )
                } else if self.goals_view {
                    format!("Goals | {}", self.workspace_label())
                } else if self.whiteboards_view {
                    format!("Whiteboards | {}", self.workspace_label())
                } else if self.automations_view {
                    format!("Automations | {}", self.workspace_label())
                } else if self.people_view {
                    format!("People | {}", self.workspace_label())
                } else {
                    format!(
                        "{} | {} ({})",
                        self.view_name(),
                        self.workspace_label(),
                        kind
                    )
                };
                let icon_rect = Rect::from_center_size(
                    egui::pos2(rect.left() + 10.0, rect.center().y),
                    egui::vec2(14.0, 14.0),
                );
                ui.painter()
                    .rect_filled(icon_rect, CornerRadius::same(3), tokens.accent);
                ui.painter().text(
                    icon_rect.center(),
                    Align2::CENTER_CENTER,
                    "M",
                    fonts::semibold(9.0),
                    tokens.on_accent,
                );
                ui.painter().text(
                    egui::pos2(rect.left() + 23.0, rect.center().y - 1.0),
                    Align2::LEFT_CENTER,
                    title,
                    fonts::semibold(12.0),
                    tokens.text,
                );

                #[cfg(not(target_arch = "wasm32"))]
                self.window_controls(ui, rect);
            });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn window_controls(&mut self, ui: &mut Ui, rect: Rect) {
        let tokens = self.tokens;
        let maximized = ui
            .ctx()
            .input(|input| input.viewport().maximized.unwrap_or(false));
        let commands = [
            ("minimize", egui::ViewportCommand::Minimized(true)),
            ("maximize", egui::ViewportCommand::Maximized(!maximized)),
            ("close", egui::ViewportCommand::Close),
        ];
        for (index, (kind, command)) in commands.into_iter().enumerate() {
            let control = Rect::from_min_size(
                egui::pos2(rect.right() - 46.0 * (3 - index) as f32, rect.top()),
                egui::vec2(46.0, rect.height()),
            );
            let response = ui.interact(
                control,
                ui.scope_id().with(("window-control", kind)),
                Sense::click(),
            );
            let closing = kind == "close" && response.hovered();
            if closing {
                ui.painter().rect_filled(
                    control,
                    CornerRadius::ZERO,
                    Color32::from_rgb(232, 17, 35),
                );
            } else if response.hovered() {
                ui.painter().rect_filled(
                    control,
                    CornerRadius::ZERO,
                    Color32::from_white_alpha(18),
                );
            }
            let color = if closing {
                Color32::WHITE
            } else {
                tokens.text_muted
            };
            let center = control.center();
            let painter = ui.painter();
            match kind {
                "minimize" => {
                    painter.hline(
                        center.x - 5.0..=center.x + 5.0,
                        center.y + 0.5,
                        Stroke::new(1.0, color),
                    );
                }
                "maximize" => {
                    painter.rect_stroke(
                        Rect::from_center_size(center, egui::vec2(10.0, 10.0)),
                        CornerRadius::ZERO,
                        Stroke::new(1.0, color),
                        egui::StrokeKind::Inside,
                    );
                }
                _ => {
                    painter.line_segment(
                        [
                            center + egui::vec2(-5.0, -5.0),
                            center + egui::vec2(5.0, 5.0),
                        ],
                        Stroke::new(1.0, color),
                    );
                    painter.line_segment(
                        [
                            center + egui::vec2(5.0, -5.0),
                            center + egui::vec2(-5.0, 5.0),
                        ],
                        Stroke::new(1.0, color),
                    );
                }
            }
            if response.clicked() {
                ui.ctx().send_viewport_cmd(command);
            }
        }
    }

    fn show_menu_bar(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let mut action = None;
        Panel::top("menubar")
            .exact_size(MENU_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(tokens.chrome_menu).inner_margin(Margin {
                left: 0,
                right: 0,
                top: 0,
                bottom: 2,
            }))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.spacing_mut().button_padding = egui::vec2(6.0, 4.0);
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.style_mut()
                        .text_styles
                        .insert(egui::TextStyle::Button, fonts::regular(12.0));
                    ui.style_mut()
                        .text_styles
                        .insert(egui::TextStyle::Body, fonts::regular(12.0));
                    let widgets = &mut ui.style_mut().visuals.widgets;
                    widgets.inactive.bg_fill = Color32::TRANSPARENT;
                    widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                    widgets.inactive.bg_stroke = Stroke::NONE;
                    widgets.hovered.bg_fill = tokens.panel_alt;
                    widgets.hovered.weak_bg_fill = tokens.panel_alt;
                    widgets.hovered.bg_stroke = Stroke::NONE;
                    widgets.active.bg_fill = tokens.panel_alt;
                    widgets.active.weak_bg_fill = tokens.panel_alt;
                    widgets.active.bg_stroke = Stroke::NONE;
                    widgets.open.bg_fill = tokens.panel_alt;
                    widgets.open.weak_bg_fill = tokens.panel_alt;
                    widgets.open.bg_stroke = Stroke::NONE;

                    ui.menu_button("File", |ui| {
                        widgets::menu_ui(ui, &tokens);
                        if ui.button("New task").clicked() {
                            action = Some(ChromeAction::NewTask);
                            ui.close();
                        }
                        if ui.button("New list").clicked() {
                            action = Some(ChromeAction::NewList);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Open folder…").clicked() {
                            action = Some(ChromeAction::OpenWorkspace);
                            ui.close();
                        }
                        if ui.button("Reload from disk").clicked() {
                            action = Some(ChromeAction::Reload);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Save").clicked() {
                            action = Some(ChromeAction::Save);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Close window").clicked() {
                            action = Some(ChromeAction::CloseWindow);
                            ui.close();
                        }
                    });
                    ui.menu_button("Edit", |ui| {
                        widgets::menu_ui(ui, &tokens);
                        if ui.button("Find").clicked() {
                            action = Some(ChromeAction::Find);
                            ui.close();
                        }
                        if ui.button("Command palette").clicked() {
                            action = Some(ChromeAction::Palette);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Toggle task done").clicked() {
                            action = Some(ChromeAction::ToggleDone);
                            ui.close();
                        }
                        if ui.button("Delete task").clicked() {
                            action = Some(ChromeAction::DeleteTask);
                            ui.close();
                        }
                    });
                    ui.menu_button("View", |ui| {
                        widgets::menu_ui(ui, &tokens);
                        if ui.button("List").clicked() {
                            action = Some(ChromeAction::ListView);
                            ui.close();
                        }
                        if ui.button("Board").clicked() {
                            action = Some(ChromeAction::BoardView);
                            ui.close();
                        }
                        if ui.button("Calendar").clicked() {
                            action = Some(ChromeAction::CalendarView);
                            ui.close();
                        }
                        if ui.button("Workload").clicked() {
                            action = Some(ChromeAction::WorkloadView);
                            ui.close();
                        }
                        if ui.button("Gantt").clicked() {
                            action = Some(ChromeAction::GanttView);
                            ui.close();
                        }
                        if ui.button("Timeline").clicked() {
                            action = Some(ChromeAction::TimelineView);
                            ui.close();
                        }
                        if ui.button("Activity").clicked() {
                            action = Some(ChromeAction::ActivityView);
                            ui.close();
                        }
                        ui.separator();
                        if widgets::menu_item_selected(
                            ui,
                            &tokens,
                            Icon::Layers,
                            "Group by status",
                            tokens.text_muted,
                            self.prefs.group_by != "none",
                        )
                        .clicked()
                        {
                            action = Some(ChromeAction::ToggleGrouping);
                            ui.close();
                        }
                        ui.separator();
                        let theme = if self.prefs.theme == Theme::Dark {
                            "Switch to light theme"
                        } else {
                            "Switch to dark theme"
                        };
                        if ui.button(theme).clicked() {
                            action = Some(ChromeAction::ToggleTheme);
                            ui.close();
                        }
                        if ui.button("Settings").clicked() {
                            action = Some(ChromeAction::Settings);
                            ui.close();
                        }
                        #[cfg(debug_assertions)]
                        {
                            ui.separator();
                            if ui.button("Debug inspector").clicked() {
                                action = Some(ChromeAction::DebugInspector);
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button("Close task panel").clicked() {
                            action = Some(ChromeAction::CloseTask);
                            ui.close();
                        }
                    });
                    ui.menu_button("History", |ui| {
                        widgets::menu_ui(ui, &tokens);
                        if ui.button("Reload from disk").clicked() {
                            action = Some(ChromeAction::Reload);
                            ui.close();
                        }
                        if ui.button("Sync Git").clicked() {
                            action = Some(ChromeAction::SyncGit);
                            ui.close();
                        }
                    });
                    ui.menu_button("Window", |ui| {
                        widgets::menu_ui(ui, &tokens);
                        if ui.button("Minimize").clicked() {
                            action = Some(ChromeAction::Minimize);
                            ui.close();
                        }
                        if ui.button("Maximize").clicked() {
                            action = Some(ChromeAction::Maximize);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Close").clicked() {
                            action = Some(ChromeAction::CloseWindow);
                            ui.close();
                        }
                    });
                });
            });

        match action {
            Some(ChromeAction::NewTask) => self.open_new_task(),
            Some(ChromeAction::NewList) => self.open_new_list(None),
            Some(ChromeAction::OpenWorkspace) => {
                if self.platform.supports_folder_picking() {
                    self.open_workspace_dialog();
                } else {
                    self.toast
                        .info("Folder picking is only available in the desktop app");
                }
            }
            Some(ChromeAction::Reload) => match self.engine.execute(Command::Refresh) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.info(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not refresh: {err}")),
            },
            Some(ChromeAction::Save) => {
                let dirty = self.editor.is_dirty();
                self.editor.flush(&mut self.engine, &mut self.toast);
                if dirty && !self.editor.is_dirty() {
                    self.toast.success("Saved");
                }
            }
            Some(ChromeAction::Find) => {
                let query =
                    (!self.search_draft.trim().is_empty()).then(|| self.search_draft.clone());
                self.open_search(query);
            }
            Some(ChromeAction::Palette) => self.palette.open(),
            Some(ChromeAction::ToggleTheme) => {
                self.prefs.theme = self.prefs.theme.toggled();
            }
            Some(ChromeAction::Settings) => self.settings.toggle(),
            #[cfg(debug_assertions)]
            Some(ChromeAction::DebugInspector) => self.debug_inspector = true,
            Some(ChromeAction::ToggleDone) => {
                if let Some(key) = self.engine.selected_key().map(str::to_owned) {
                    let _ = self.engine.execute(Command::ToggleStatus { key });
                } else {
                    self.toast.info("Select a task first");
                }
            }
            Some(ChromeAction::DeleteTask) => {
                if self.engine.selected_key().is_some() {
                    self.editor.request_delete();
                } else {
                    self.toast.info("Select a task first");
                }
            }
            Some(ChromeAction::CloseTask) => {
                let _ = self.engine.execute(Command::SelectTask { key: None });
            }
            Some(ChromeAction::ListView) => {
                self.prefs.board_view = false;
                self.prefs.calendar_view = false;
                self.prefs.workload_view = false;
                self.prefs.gantt_view = false;
                self.prefs.activity_view = false;
                self.prefs.timeline_view = false;
                self.home_view = false;
                self.inbox_view = false;
                self.dashboard_view = false;
                self.docs_view = false;
            }
            Some(ChromeAction::BoardView) => {
                self.prefs.board_view = true;
                self.prefs.calendar_view = false;
                self.prefs.workload_view = false;
                self.prefs.gantt_view = false;
                self.prefs.activity_view = false;
                self.prefs.timeline_view = false;
                self.home_view = false;
                self.inbox_view = false;
                self.dashboard_view = false;
                self.docs_view = false;
            }
            Some(ChromeAction::CalendarView) => {
                self.open_calendar();
            }
            Some(ChromeAction::WorkloadView) => {
                self.prefs.board_view = false;
                self.prefs.calendar_view = false;
                self.prefs.workload_view = true;
                self.prefs.gantt_view = false;
                self.prefs.activity_view = false;
                self.prefs.timeline_view = false;
                self.home_view = false;
                self.inbox_view = false;
                self.dashboard_view = false;
                self.docs_view = false;
            }
            Some(ChromeAction::GanttView) => {
                self.prefs.board_view = false;
                self.prefs.calendar_view = false;
                self.prefs.workload_view = false;
                self.prefs.gantt_view = true;
                self.prefs.activity_view = false;
                self.prefs.timeline_view = false;
                self.home_view = false;
                self.inbox_view = false;
                self.dashboard_view = false;
                self.docs_view = false;
            }
            Some(ChromeAction::ActivityView) => {
                self.prefs.board_view = false;
                self.prefs.calendar_view = false;
                self.prefs.workload_view = false;
                self.prefs.gantt_view = false;
                self.prefs.timeline_view = false;
                self.prefs.activity_view = true;
                self.home_view = false;
                self.inbox_view = false;
                self.dashboard_view = false;
                self.docs_view = false;
            }
            Some(ChromeAction::TimelineView) => {
                self.prefs.board_view = false;
                self.prefs.calendar_view = false;
                self.prefs.workload_view = false;
                self.prefs.gantt_view = false;
                self.prefs.timeline_view = true;
                self.prefs.activity_view = false;
                self.home_view = false;
                self.inbox_view = false;
                self.dashboard_view = false;
                self.docs_view = false;
            }
            Some(ChromeAction::ToggleGrouping) => {
                self.prefs.group_by = if self.prefs.group_by == "none" {
                    "status".to_owned()
                } else {
                    "none".to_owned()
                };
            }
            Some(ChromeAction::SyncGit) => self.sync_git(),
            Some(ChromeAction::Minimize) => {
                #[cfg(not(target_arch = "wasm32"))]
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            Some(ChromeAction::Maximize) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let maximized = ui
                        .ctx()
                        .input(|input| input.viewport().maximized.unwrap_or(false));
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
            }
            Some(ChromeAction::CloseWindow) => {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
    }

    fn show_workspace_bar(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let workspace_color = self.workspace_color();
        Panel::top("workspacebar")
            .exact_size(WORKSPACE_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                let rect = ui.max_rect();
                let center_width = 346.0;
                let center = Rect::from_center_size(
                    egui::pos2(rect.center().x, rect.center().y - 0.5),
                    egui::vec2(center_width, 28.0),
                );

                let pill_width = {
                    let label = self.workspace_label();
                    let name =
                        ui.painter()
                            .layout_no_wrap(label, fonts::semibold(14.0), tokens.text);
                    (31.0 + name.size().x + 28.0).clamp(102.0, 320.0)
                };
                let pill = Rect::from_min_size(
                    egui::pos2(rect.left() + 6.0, rect.center().y - 14.5),
                    egui::vec2(pill_width, 27.0),
                );
                let pill_response = ui.interact(
                    pill,
                    ui.scope_id().with("workspace-switcher"),
                    Sense::click(),
                );
                ui.painter()
                    .rect_filled(pill, CornerRadius::same(8), tokens.pill);
                if let Some(color) = workspace_color {
                    ui.painter().rect_filled(
                        pill,
                        CornerRadius::same(8),
                        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 40),
                    );
                }
                let avatar = Rect::from_center_size(
                    egui::pos2(pill.left() + 15.5, pill.center().y),
                    egui::vec2(18.0, 18.0),
                );
                ui.painter().rect_filled(
                    avatar,
                    CornerRadius::same(4),
                    workspace_color.unwrap_or(Color32::BLACK),
                );
                ui.painter().text(
                    avatar.center(),
                    Align2::CENTER_CENTER,
                    self.workspace_label()
                        .chars()
                        .find(|ch| ch.is_alphanumeric())
                        .unwrap_or('M')
                        .to_uppercase()
                        .to_string(),
                    fonts::semibold(10.0),
                    Color32::WHITE,
                );
                let name = ui.painter().layout_no_wrap(
                    self.workspace_label(),
                    fonts::semibold(14.0),
                    tokens.text,
                );
                ui.painter().with_clip_rect(pill).galley(
                    egui::pos2(pill.left() + 31.0, pill.center().y - name.size().y / 2.0),
                    name,
                    tokens.text,
                );
                widgets::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        egui::pos2(pill.right() - 14.5, pill.center().y),
                        egui::vec2(12.0, 12.0),
                    ),
                    Icon::ChevronDown,
                    tokens.text_muted,
                    Color32::TRANSPARENT,
                );
                if pill_response
                    .on_hover_text("Open workspace folder")
                    .clicked()
                    && self.platform.supports_folder_picking()
                {
                    self.open_workspace_dialog();
                }

                for (offset, icon, tip) in [
                    (44.0, Icon::ArrowLeft, "Back"),
                    (19.0, Icon::ArrowRight, "Forward"),
                ] {
                    let button = Rect::from_center_size(
                        egui::pos2(center.left() - offset, center.center().y),
                        egui::vec2(24.0, 28.0),
                    );
                    let response =
                        ui.interact(button, ui.scope_id().with(("history", tip)), Sense::click());
                    if response.hovered() {
                        ui.painter()
                            .rect_filled(button, CornerRadius::same(5), tokens.panel_alt);
                    }
                    widgets::paint_icon(
                        ui.painter(),
                        Rect::from_center_size(button.center(), egui::vec2(16.0, 16.0)),
                        icon,
                        tokens.text_muted,
                        Color32::TRANSPARENT,
                    );
                    if response.on_hover_text(tip).clicked() {
                        self.toast.info("View history isn't part of Maham yet");
                    }
                }

                ui.scope_builder(egui::UiBuilder::new().max_rect(center), |ui| {
                    self.search_field(ui, &tokens, center.width());
                });

                let avatar_center = egui::pos2(rect.right() - 34.0, rect.center().y);
                let avatar = Rect::from_center_size(avatar_center, egui::vec2(26.0, 26.0));
                let avatar_response = ui.interact(
                    avatar,
                    ui.scope_id().with("workspace-avatar"),
                    Sense::click(),
                );
                ui.painter().circle_filled(
                    avatar_center,
                    13.0,
                    workspace_color.unwrap_or(tokens.accent),
                );
                ui.painter().text(
                    avatar_center,
                    Align2::CENTER_CENTER,
                    self.workspace_label()
                        .chars()
                        .find(|ch| ch.is_alphanumeric())
                        .unwrap_or('M')
                        .to_uppercase()
                        .to_string(),
                    fonts::semibold(11.0),
                    if workspace_color.is_some() {
                        Color32::WHITE
                    } else {
                        tokens.on_accent
                    },
                );
                let presence = avatar_center + egui::vec2(9.5, 9.5);
                ui.painter().circle_filled(presence, 5.0, tokens.bg);
                ui.painter().circle_filled(presence, 3.8, tokens.success);
                widgets::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        avatar_center + egui::vec2(18.0, 0.0),
                        egui::vec2(10.0, 10.0),
                    ),
                    Icon::ChevronDown,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                if avatar_response.on_hover_text("Settings").clicked() {
                    self.settings.open();
                }

                let top_actions: [(Icon, &str); 4] = [
                    (Icon::Clock, "Time tracking"),
                    (Icon::Calendar, "Calendar"),
                    (Icon::Inbox, "Inbox"),
                    (Icon::CheckCircle, "New task"),
                ];
                for (index, (icon, tip)) in top_actions.into_iter().enumerate() {
                    let button = Rect::from_center_size(
                        egui::pos2(
                            avatar_center.x - 34.5 - 26.0 * index as f32,
                            avatar_center.y,
                        ),
                        egui::vec2(26.0, 26.0),
                    );
                    let response = ui.interact(
                        button,
                        ui.scope_id().with(("top-action", tip)),
                        Sense::click(),
                    );
                    if response.hovered() {
                        ui.painter()
                            .rect_filled(button, CornerRadius::same(5), tokens.panel_alt);
                    }
                    widgets::paint_icon(
                        ui.painter(),
                        Rect::from_center_size(button.center(), egui::vec2(14.0, 14.0)),
                        icon,
                        tokens.text_muted,
                        Color32::TRANSPARENT,
                    );
                    if response.on_hover_text(tip).clicked() {
                        match icon {
                            Icon::CheckCircle => self.open_new_task(),
                            Icon::Inbox => self.open_inbox(),
                            Icon::Calendar => {
                                let _ = self.engine.execute(Command::SetFilter {
                                    filter: Filter::Today,
                                });
                                let _ = self.engine.execute(Command::SetListFilter {
                                    list: ListFilter::Any,
                                });
                                self.prefs.board_view = false;
                            }
                            _ => self.toast.info(format!("{tip} isn't part of Maham yet")),
                        }
                    }
                }
            });
    }

    fn open_search(&mut self, query: Option<String>) {
        self.search_open = true;
        self.global_query = query.unwrap_or_default();
        self.global_filter = None;
        self.global_task_filters = SearchFilters::default();
        self.global_selected = 0;
        self.global_focus = true;
    }

    fn open_search_hit(&mut self, hit: SearchHit) {
        self.prefs.push_recent_search(&self.global_query);
        self.search_open = false;
        match hit.kind {
            SearchKind::Task => {
                if self.home_view {
                    self.home_task_open = true;
                }
                if self.inbox_view {
                    self.inbox_task_open = true;
                }
                let _ = self
                    .engine
                    .execute(Command::SelectTask { key: Some(hit.id) });
            }
            SearchKind::Doc => {
                self.open_docs();
                self.select_doc(&hit.id);
            }
            SearchKind::List => {
                self.show_search_location(ListFilter::List(hit.id));
            }
            SearchKind::Space => {
                self.show_search_location(ListFilter::Space(hit.id));
            }
            SearchKind::Goal => self.open_goals(),
            SearchKind::Whiteboard => {
                self.open_whiteboards();
                self.whiteboards_page.open_board(&self.engine, &hit.id);
            }
        }
    }

    fn show_search_location(&mut self, list: ListFilter) {
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = false;
        self.goals_view = false;
        self.comment_page = None;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SelectTask { key: None });
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self
            .engine
            .execute(Command::SetStatusFilter { status: None });
        let _ = self.engine.execute(Command::SetListFilter { list });
    }

    fn show_search_overlay(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        if !self.search_open {
            return;
        }
        let mut task_filters = self.global_task_filters.clone();
        let results = self
            .engine
            .search_filtered(&self.global_query, &task_filters, 120);
        let filtered: Vec<SearchHit> = results
            .hits
            .iter()
            .filter(|hit| self.global_filter.is_none_or(|kind| hit.kind == kind))
            .cloned()
            .collect();
        let assignees = self.engine.assignees();
        let tags = self.engine.tags();
        let lists = self.engine.list_summaries();
        let mut statuses: Vec<String> = self
            .engine
            .tasks()
            .iter()
            .map(|task| task.status_name.clone())
            .filter(|name| !name.is_empty())
            .collect();
        statuses.sort_by_key(|name| name.to_lowercase());
        statuses.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
        if filtered.is_empty() {
            self.global_selected = 0;
        } else {
            self.global_selected = self.global_selected.min(filtered.len() - 1);
        }
        let mut close = ctx.input(|input| input.key_pressed(Key::Escape));
        let down = ctx.input_mut(|input| {
            input.consume_key(Modifiers::NONE, Key::ArrowDown)
                || input.consume_key(Modifiers::COMMAND, Key::ArrowDown)
        });
        let up = ctx.input_mut(|input| {
            input.consume_key(Modifiers::NONE, Key::ArrowUp)
                || input.consume_key(Modifiers::COMMAND, Key::ArrowUp)
        });
        if down && !filtered.is_empty() {
            self.global_selected = (self.global_selected + 1).min(filtered.len() - 1);
        }
        if up && !filtered.is_empty() {
            self.global_selected = self.global_selected.saturating_sub(1);
        }
        let scroll_selected = down || up;
        let enter = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
        let mut open = if enter {
            filtered.get(self.global_selected).cloned()
        } else {
            None
        };
        let mut chosen = None;
        let mut filter_change = None;
        let mut query_choice = None;
        let mut save_current = false;
        let mut remove_saved: Option<String> = None;
        let mut clear_recents = false;

        let modal = egui::Modal::new(egui::Id::unique("global-search"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .inner_margin(Margin::same(18))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                egui::Modal::default_area(egui::Id::unique("global-search"))
                    .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 70.0)),
            );
        modal.show(ctx, |ui| {
            ui.set_width(720.0);
            let search = widgets::search_input(
                ui,
                tokens,
                &mut self.global_query,
                widgets::SearchInput {
                    width: 720.0,
                    height: 38.0,
                    text_size: 15.0,
                    icon_size: 18.0,
                    placeholder: "Search tasks, Docs, Whiteboards, Lists, Spaces, and Goals",
                    hint: Some("Esc"),
                    hint_tooltip: Some("Close search"),
                    id_salt: "global-search-input",
                    focus_ring: true,
                    background: None,
                },
            );
            if self.global_focus {
                search.text.request_focus();
                self.global_focus = false;
            }
            if search.text.changed() {
                self.global_selected = 0;
            }
            if search.hint_clicked {
                close = true;
            }
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                let all_selected = self.global_filter.is_none();
                if widgets::selectable_pill(
                    ui,
                    tokens,
                    &format!("All {}", results.hits.len()),
                    all_selected,
                    tokens.accent,
                )
                .clicked()
                {
                    filter_change = Some(None);
                }
                for kind in [
                    SearchKind::Task,
                    SearchKind::Doc,
                    SearchKind::List,
                    SearchKind::Space,
                    SearchKind::Goal,
                    SearchKind::Whiteboard,
                ] {
                    let count = results.count(kind);
                    if count == 0 && self.global_filter != Some(kind) {
                        continue;
                    }
                    if widgets::selectable_pill(
                        ui,
                        tokens,
                        &format!("{} {count}", search_kind_label(kind, count)),
                        self.global_filter == Some(kind),
                        search_kind_color(kind, tokens),
                    )
                    .clicked()
                    {
                        filter_change = Some(Some(kind));
                    }
                }
                if !self.global_query.trim().is_empty()
                    && toolbar_pill(ui, tokens, Icon::Star, "Save search", false, false).clicked()
                {
                    save_current = true;
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let active = !task_filters.is_empty();
                let filter_button =
                    toolbar_pill(ui, tokens, Icon::Sliders, "Filters", active, false);
                egui::Popup::menu(&filter_button).show(|ui| {
                    ui.set_min_width(200.0);
                    widgets::menu_ui(ui, tokens);
                    ui.menu_button("Assignee", |ui| {
                        widgets::menu_ui(ui, tokens);
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Users,
                            "Anyone",
                            tokens.text_muted,
                            task_filters.assignee.is_none(),
                        )
                        .clicked()
                        {
                            task_filters.assignee = None;
                            ui.close();
                        }
                        for name in &assignees {
                            if widgets::menu_item_selected(
                                ui,
                                tokens,
                                Icon::Users,
                                name,
                                tokens.text,
                                task_filters.assignee.as_deref() == Some(name.as_str()),
                            )
                            .clicked()
                            {
                                task_filters.assignee = Some(name.clone());
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Status", |ui| {
                        widgets::menu_ui(ui, tokens);
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Circle,
                            "Any status",
                            tokens.text_muted,
                            task_filters.status.is_none(),
                        )
                        .clicked()
                        {
                            task_filters.status = None;
                            ui.close();
                        }
                        for name in &statuses {
                            if widgets::menu_item_selected(
                                ui,
                                tokens,
                                Icon::Circle,
                                name,
                                tokens.text,
                                task_filters.status.as_deref() == Some(name.as_str()),
                            )
                            .clicked()
                            {
                                task_filters.status = Some(name.clone());
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Tag", |ui| {
                        widgets::menu_ui(ui, tokens);
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Tag,
                            "Any tag",
                            tokens.text_muted,
                            task_filters.tag.is_none(),
                        )
                        .clicked()
                        {
                            task_filters.tag = None;
                            ui.close();
                        }
                        for name in &tags {
                            if widgets::menu_item_selected(
                                ui,
                                tokens,
                                Icon::Tag,
                                name,
                                tokens.text,
                                task_filters.tag.as_deref() == Some(name.as_str()),
                            )
                            .clicked()
                            {
                                task_filters.tag = Some(name.clone());
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("List", |ui| {
                        widgets::menu_ui(ui, tokens);
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::List,
                            "Any list",
                            tokens.text_muted,
                            task_filters.list.is_none(),
                        )
                        .clicked()
                        {
                            task_filters.list = None;
                            ui.close();
                        }
                        for (key, _) in &lists {
                            if widgets::menu_item_selected(
                                ui,
                                tokens,
                                Icon::List,
                                list_name(key),
                                tokens.text,
                                task_filters.list.as_deref() == Some(key.as_str()),
                            )
                            .clicked()
                            {
                                task_filters.list = Some(key.clone());
                                ui.close();
                            }
                        }
                    });
                });
                if let Some(name) = &task_filters.assignee {
                    if filter_token(ui, tokens, &format!("Assignee: {name}")).clicked() {
                        task_filters.assignee = None;
                    }
                }
                if let Some(name) = &task_filters.status {
                    if filter_token(ui, tokens, &format!("Status: {name}")).clicked() {
                        task_filters.status = None;
                    }
                }
                if let Some(name) = &task_filters.tag {
                    if filter_token(ui, tokens, &format!("Tag: {name}")).clicked() {
                        task_filters.tag = None;
                    }
                }
                if let Some(key) = &task_filters.list {
                    if filter_token(ui, tokens, &format!("List: {}", list_name(key))).clicked() {
                        task_filters.list = None;
                    }
                }
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .id_salt("global-search-results")
                .max_height(430.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.global_query.trim().is_empty() {
                        let has_saved = !self.prefs.saved_searches.is_empty();
                        let has_recent = !self.prefs.recent_searches.is_empty();
                        if !has_saved && !has_recent {
                            ui.add_space(36.0);
                            ui.vertical_centered(|ui| {
                                widgets::paint_icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        ui.cursor().min
                                            + egui::vec2(ui.available_width() / 2.0, 0.0),
                                        egui::vec2(28.0, 28.0),
                                    ),
                                    Icon::Search,
                                    tokens.text_faint,
                                    Color32::TRANSPARENT,
                                );
                                ui.add_space(44.0);
                                ui.label(
                                    RichText::new("Search across the whole workspace")
                                        .font(fonts::medium(13.0))
                                        .color(tokens.text_muted),
                                );
                                ui.label(
                                    RichText::new(
                                        "Tasks, Docs, Lists, Spaces, and Goals are searched as you type.",
                                    )
                                    .font(fonts::regular(11.5))
                                    .color(tokens.text_faint),
                                );
                            });
                        } else {
                            if has_saved {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("Saved searches")
                                        .font(fonts::medium(12.5))
                                        .color(tokens.text_muted),
                                );
                                ui.add_space(2.0);
                                for saved in self.prefs.saved_searches.iter().take(6) {
                                    ui.horizontal(|ui| {
                                        let row_width = (ui.available_width()
                                            - 24.0
                                            - ui.spacing().item_spacing.x)
                                            .max(80.0);
                                        let (rect, response) = ui.allocate_exact_size(
                                            egui::vec2(row_width, 36.0),
                                            Sense::click(),
                                        );
                                        response.widget_info(|| {
                                            egui::WidgetInfo::labeled(
                                                Role::Button,
                                                true,
                                                &saved.name,
                                            )
                                        });
                                        if response.hovered() {
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::same(RADIUS_SM),
                                                tokens.panel_hover,
                                            );
                                        }
                                        let icon_rect = Rect::from_center_size(
                                            egui::pos2(rect.left() + 16.0, rect.center().y),
                                            egui::vec2(15.0, 15.0),
                                        );
                                        widgets::paint_icon(
                                            ui.painter(),
                                            icon_rect,
                                            Icon::Star,
                                            tokens.accent,
                                            Color32::TRANSPARENT,
                                        );
                                        ui.painter().text(
                                            egui::pos2(rect.left() + 32.0, rect.center().y),
                                            Align2::LEFT_CENTER,
                                            truncate_text(&saved.name, 90),
                                            fonts::regular(12.0),
                                            tokens.text,
                                        );
                                        if response.clicked() {
                                            query_choice = Some(saved.query.clone());
                                        }
                                        if widgets::icon_button_sized(
                                            ui,
                                            tokens,
                                            Icon::Trash,
                                            &format!("Delete saved search {}", saved.name),
                                            false,
                                            24.0,
                                        )
                                        .clicked()
                                        {
                                            remove_saved = Some(saved.id.clone());
                                        }
                                    });
                                }
                                ui.add_space(6.0);
                            }
                            if has_recent {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Recent searches")
                                            .font(fonts::medium(12.5))
                                            .color(tokens.text_muted),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if widgets::button(
                                            ui,
                                            tokens,
                                            "Clear",
                                            ButtonStyle::Ghost,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            clear_recents = true;
                                        }
                                    });
                                });
                                ui.add_space(2.0);
                                for query in self.prefs.recent_searches.iter().take(6) {
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 36.0),
                                        Sense::click(),
                                    );
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(Role::Button, true, query)
                                    });
                                    if response.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(RADIUS_SM),
                                            tokens.panel_hover,
                                        );
                                    }
                                    let icon_rect = Rect::from_center_size(
                                        egui::pos2(rect.left() + 16.0, rect.center().y),
                                        egui::vec2(15.0, 15.0),
                                    );
                                    widgets::paint_icon(
                                        ui.painter(),
                                        icon_rect,
                                        Icon::Search,
                                        tokens.text_faint,
                                        Color32::TRANSPARENT,
                                    );
                                    ui.painter().text(
                                        egui::pos2(rect.left() + 32.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        truncate_text(query, 90),
                                        fonts::regular(12.0),
                                        tokens.text,
                                    );
                                    if response.clicked() {
                                        query_choice = Some(query.clone());
                                    }
                                }
                                ui.add_space(4.0);
                            }
                        }
                    } else if filtered.is_empty() {
                        ui.add_space(36.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "No results for “{}”",
                                    self.global_query.trim()
                                ))
                                .font(fonts::medium(13.0))
                                .color(tokens.text_muted),
                            );
                        });
                    } else {
                        for (index, hit) in filtered.iter().enumerate() {
                            let selected = index == self.global_selected;
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 58.0),
                                Sense::click(),
                            );
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    true,
                                    selected,
                                    &hit.title,
                                )
                            });
                            if selected || response.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(RADIUS_SM),
                                    tokens.panel_hover,
                                );
                            }
                            let color = search_kind_color(hit.kind, tokens);
                            let icon_rect = Rect::from_center_size(
                                egui::pos2(rect.left() + 18.0, rect.top() + 20.0),
                                egui::vec2(16.0, 16.0),
                            );
                            widgets::paint_icon(
                                ui.painter(),
                                icon_rect,
                                search_kind_icon(hit.kind),
                                color,
                                Color32::TRANSPARENT,
                            );
                            ui.painter().text(
                                egui::pos2(rect.left() + 36.0, rect.top() + 14.0),
                                Align2::LEFT_CENTER,
                                &hit.title,
                                fonts::medium(13.0),
                                tokens.text,
                            );
                            let meta = if hit.subtitle.is_empty() {
                                hit.kind.label().to_owned()
                            } else {
                                format!("{} · {}", hit.kind.label(), hit.subtitle)
                            };
                            ui.painter().text(
                                egui::pos2(rect.left() + 36.0, rect.top() + 32.0),
                                Align2::LEFT_CENTER,
                                meta,
                                fonts::regular(10.5),
                                tokens.text_faint,
                            );
                            if !hit.snippet.is_empty() {
                                let mut clip = ui.painter().clone();
                                clip.set_clip_rect(
                                    rect.shrink2(egui::vec2(0.0, 0.0))
                                        .translate(egui::vec2(36.0, 0.0)),
                                );
                                clip.text(
                                    egui::pos2(rect.left() + 36.0, rect.top() + 48.0),
                                    Align2::LEFT_CENTER,
                                    truncate_text(&hit.snippet, 110),
                                    fonts::regular(10.5),
                                    tokens.text_muted,
                                );
                            }
                            if selected && scroll_selected {
                                response.scroll_to_me(Some(Align::Center));
                            }
                            if response.clicked() {
                                chosen = Some(hit.clone());
                            }
                        }
                    }
                });
            ui.add_space(6.0);
            ui.label(
                RichText::new("↑↓ navigate    Enter open    Esc close")
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
        });

        if task_filters != self.global_task_filters {
            if !task_filters.is_empty() {
                self.global_filter = None;
            }
            self.global_task_filters = task_filters;
            self.global_selected = 0;
        }
        if let Some(filter) = filter_change {
            self.global_filter = filter;
            self.global_selected = 0;
        }
        if let Some(query) = query_choice {
            self.global_query = query;
            self.global_selected = 0;
            self.global_focus = true;
        }
        if save_current {
            let query = self.global_query.trim().to_owned();
            if self.prefs.save_search(&query) {
                self.toast.success("Search saved");
            } else {
                self.toast.info("Search already saved");
            }
        }
        if let Some(id) = remove_saved {
            self.prefs.remove_saved_search(&id);
        }
        if clear_recents {
            self.prefs.recent_searches.clear();
        }
        if let Some(hit) = chosen.or(open.take()) {
            self.open_search_hit(hit);
        } else if close {
            self.search_open = false;
        }
    }

    fn search_field(&mut self, ui: &mut Ui, tokens: &Tokens, width: f32) {
        let clear_hint = !self.search_draft.is_empty();
        let result = widgets::search_input(
            ui,
            tokens,
            &mut self.search_draft,
            widgets::SearchInput {
                width,
                height: 28.0,
                text_size: 13.5,
                icon_size: 16.0,
                placeholder: "Search",
                hint: Some(if clear_hint { "×" } else { "Ctrl J" }),
                hint_tooltip: Some(if clear_hint {
                    "Clear search"
                } else {
                    "Search (Ctrl J)"
                }),
                id_salt: "top-search",
                focus_ring: true,
                background: None,
            },
        );

        if self.focus_search {
            result.text.request_focus();
            self.focus_search = false;
        }
        if result.text.changed() {
            let query = self.search_draft.clone();
            let _ = self.engine.execute(Command::SetQuery { query });
        }
        if result.text.has_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
            let query = (!self.search_draft.trim().is_empty()).then(|| self.search_draft.clone());
            self.open_search(query);
        }
        if result.hint_clicked && clear_hint {
            self.search_draft.clear();
            let _ = self.engine.execute(Command::SetQuery {
                query: String::new(),
            });
            self.focus_search = true;
        }
    }

    fn show_nav_rail(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let home_active = !self.prefs.spaces_sidebar;
        let spaces_active = self.prefs.spaces_sidebar;
        let open_count = self
            .engine
            .tasks()
            .iter()
            .filter(|task| !task.is_done())
            .count();

        Panel::left("nav-rail")
            .exact_size(RAIL_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(tokens.bg)
                    .inner_margin(Margin::symmetric(6, 0)),
            )
            .show(ui, |ui| {
                let rail = ui.max_rect();
                ui.painter().rect_filled(
                    rail,
                    CornerRadius {
                        nw: 8,
                        ne: 8,
                        sw: 0,
                        se: 0,
                    },
                    tokens.panel,
                );
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                ui.vertical_centered(|ui| {
                    if rail_item(
                        ui,
                        &tokens,
                        Icon::Home,
                        "Home",
                        home_active,
                        Some(open_count),
                    )
                    .clicked()
                    {
                        // ClickUp's active rail icon toggles its sidebar off;
                        // otherwise it only switches sidebars and leaves the
                        // current list or view open.
                        if home_active && !self.sidebar_collapsed {
                            self.sidebar_collapsed = true;
                        } else {
                            self.prefs.spaces_sidebar = false;
                            self.sidebar_collapsed = false;
                            self.task_expanded = false;
                            self.editor.set_expanded(false);
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::All,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::Any,
                            });
                            self.prefs.board_view = false;
                            self.prefs.calendar_view = false;
                            self.prefs.workload_view = false;
                            self.prefs.gantt_view = false;
                            self.prefs.activity_view = false;
                            self.prefs.timeline_view = false;
                            self.home_view = true;
                            self.inbox_view = false;
                            self.dashboard_view = false;
                            self.docs_view = false;
                            self.home_task_open = false;
                            let _ = self.engine.execute(Command::SelectTask { key: None });
                        }
                    }
                    if rail_item(ui, &tokens, Icon::Search, "Search", self.search_open, None)
                        .clicked()
                    {
                        if self.search_open {
                            self.search_open = false;
                        } else {
                            self.open_search(None);
                        }
                    }
                    if rail_item(ui, &tokens, Icon::Planet, "Spaces", spaces_active, None).clicked()
                    {
                        if spaces_active && !self.sidebar_collapsed {
                            self.sidebar_collapsed = true;
                        } else {
                            self.prefs.spaces_sidebar = true;
                            self.sidebar_collapsed = false;
                        }
                    }
                    if rail_item(ui, &tokens, Icon::Doc, "Docs", self.docs_view, None).clicked() {
                        self.open_docs();
                    }
                    if rail_item(
                        ui,
                        &tokens,
                        Icon::Chart,
                        "Dashboard",
                        self.dashboard_view,
                        None,
                    )
                    .clicked()
                    {
                        self.open_dashboard();
                    }
                    if rail_item(
                        ui,
                        &tokens,
                        Icon::Board,
                        "Whiteboards",
                        self.whiteboards_view,
                        None,
                    )
                    .clicked()
                    {
                        self.open_whiteboards();
                    }
                    if rail_item(ui, &tokens, Icon::Trophy, "Goals", self.goals_view, None)
                        .clicked()
                    {
                        self.open_goals();
                    }
                    if rail_item(ui, &tokens, Icon::Users, "People", self.people_view, None)
                        .clicked()
                    {
                        self.open_people();
                    }
                    if rail_item(
                        ui,
                        &tokens,
                        Icon::Sparkles,
                        "Automations",
                        self.automations_view,
                        None,
                    )
                    .clicked()
                    {
                        self.open_automations();
                    }
                    if rail_item(ui, &tokens, Icon::More, "More", false, None).clicked() {
                        self.palette.open();
                    }
                });

                let bottom = Rect::from_min_max(
                    egui::pos2(rail.left(), rail.bottom() - 12.0 - 168.0),
                    egui::pos2(rail.right(), rail.bottom() - 12.0),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(bottom)
                        .layout(Layout::top_down(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                        if rail_item_sized(ui, &tokens, Icon::Flask, "Labs", false, None, 56.0)
                            .clicked()
                        {
                            self.settings.open();
                        }
                        if rail_item_sized(
                            ui,
                            &tokens,
                            Icon::Download,
                            "Install",
                            false,
                            None,
                            56.0,
                        )
                        .clicked()
                        {
                            self.toast
                                .info("Use the Maham installer to update the desktop app");
                        }
                        if rail_item_sized(ui, &tokens, Icon::UserPlus, "Invite", false, None, 56.0)
                            .clicked()
                        {
                            self.toast.info("Invites aren't part of Maham yet");
                        }
                    },
                );
            });
    }

    fn show_sidebar(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let mut create_list = false;
        let mut create_list_space: Option<String> = None;
        let mut create_list_folder: Option<(String, String)> = None;
        let mut create_task = false;
        let mut create_task_in_list: Option<String> = None;
        let mut create_space = false;
        let mut create_folder_space: Option<String> = None;
        let mut new_doc = false;
        let mut pending_rename: Option<String> = None;
        let mut pending_delete: Option<String> = None;
        let mut pending_space_rename: Option<String> = None;
        let mut pending_space_delete: Option<String> = None;
        let mut pending_folder_rename: Option<String> = None;
        let mut pending_folder_delete: Option<String> = None;
        let mut pending_task_move: Option<(String, String)> = None;
        let mut pending_list_move: Option<(String, String, Option<String>)> = None;
        let workspace_label = self.workspace_label();
        let counts = self.engine.counts();
        let active_filter = self.engine.filter();
        let active_list = self.engine.list_filter().clone();
        let personal = self
            .engine
            .list_summaries()
            .into_iter()
            .find(|(name, _)| list_name(name).eq_ignore_ascii_case("Personal"));

        Panel::left("sidebar")
            .resizable(true)
            .default_size(SIDEBAR_WIDTH)
            .min_size(240.0)
            .max_size(330.0)
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(tokens.panel)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin {
                        left: 0,
                        right: 0,
                        top: 0,
                        bottom: 4,
                    }),
            )
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.prefs.spaces_sidebar {
                    self.show_spaces_sidebar(ui, &tokens);
                    return;
                }
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Home")
                            .font(fonts::semibold(16.0))
                            .color(tokens.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(6.0);
                        // ClickUp draws Create and Collapse inside one outlined
                        // 46 x 33 capsule, with a wider Create half. Search
                        // lives in the workspace bar and the sidebar customiser
                        // lives in the footer.
                        let (capsule_hit, _) =
                            ui.allocate_exact_size(egui::vec2(46.0, 24.0), Sense::hover());
                        let capsule = Rect::from_center_size(
                            capsule_hit.center() + egui::vec2(0.0, 1.0),
                            egui::vec2(46.0, 33.0),
                        );
                        let plus_rect =
                            Rect::from_min_size(capsule_hit.min, egui::vec2(26.0, 24.0));
                        let collapse_rect = Rect::from_min_size(
                            egui::pos2(capsule_hit.left() + 26.0, capsule_hit.top()),
                            egui::vec2(20.0, 24.0),
                        );
                        let plus = ui.interact(
                            plus_rect,
                            ui.scope_id().with("sidebar-new"),
                            Sense::click(),
                        );
                        let collapse = ui.interact(
                            collapse_rect,
                            ui.scope_id().with("sidebar-collapse"),
                            Sense::click(),
                        );
                        plus.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, "New")
                        });
                        collapse.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, "Collapse sidebar")
                        });
                        let hovered = plus.hovered() || collapse.hovered();
                        let capsule_fill = if hovered {
                            tokens.panel_hover
                        } else {
                            tokens.bg
                        };
                        ui.painter().rect(
                            capsule,
                            CornerRadius::same(RADIUS_XL),
                            capsule_fill,
                            Stroke::new(1.0, tokens.border),
                            egui::StrokeKind::Inside,
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                plus_rect.center() + egui::vec2(1.0, 1.0),
                                egui::vec2(14.0, 14.0),
                            ),
                            Icon::Plus,
                            tokens.text,
                            capsule_fill,
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                collapse_rect.center() + egui::vec2(-2.0, 1.0),
                                egui::vec2(12.0, 12.0),
                            ),
                            Icon::ChevronDown,
                            if hovered {
                                tokens.text
                            } else {
                                tokens.text_faint
                            },
                            capsule_fill,
                        );
                        egui::Popup::menu(&plus).show(|ui| {
                            widgets::menu_ui(ui, &tokens);
                            if widgets::menu_item(ui, &tokens, Icon::List, "New list", MENU_BLUE)
                                .clicked()
                            {
                                create_list = true;
                                ui.close();
                            }
                            if widgets::menu_item(
                                ui,
                                &tokens,
                                Icon::CheckCircle,
                                "New task",
                                MENU_PURPLE,
                            )
                            .clicked()
                            {
                                create_task = true;
                                ui.close();
                            }
                            if widgets::menu_item(ui, &tokens, Icon::Planet, "New space", MENU_BLUE)
                                .clicked()
                            {
                                create_space = true;
                                ui.close();
                            }
                        });
                        if collapse.clicked() {
                            self.sidebar_collapsed = true;
                        }
                    });
                });
                ui.add_space(7.0);

                let scroll_height = (ui.available_height() - 44.0).max(140.0);
                egui::ScrollArea::vertical()
                    .id_salt("sidebar-scroll")
                    .max_height(scroll_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let all_selected = !self.home_view
                            && !self.inbox_view
                            && !self.prefs.board_view
                            && active_filter == Filter::All
                            && matches!(active_list, ListFilter::Any);
                        if sidebar_row_icon(ui, &tokens, Icon::SquarePen, "New", 0, false, None)
                            .clicked()
                        {
                            create_task = true;
                        }
                        let inbox_selected = self.inbox_view;
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Inbox,
                            "Inbox",
                            self.inbox_badge_count(),
                            inbox_selected,
                            None,
                        )
                        .clicked()
                        {
                            self.open_inbox();
                        }
                        let reply_count: usize = self
                            .engine
                            .tasks()
                            .iter()
                            .flat_map(|task| task.comments.iter())
                            .filter(|comment| comment.parent.is_some())
                            .count();
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Comment,
                            "Replies",
                            reply_count,
                            self.comment_page == Some(CommentPage::Replies),
                            None,
                        )
                        .clicked()
                        {
                            self.open_comment_page(CommentPage::Replies);
                        }
                        let assigned_comment_count: usize = self
                            .engine
                            .tasks()
                            .iter()
                            .flat_map(|task| task.comments.iter())
                            .filter(|comment| comment.assigned_to.is_some() && !comment.resolved)
                            .count();
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::AtSign,
                            "Assigned Comments",
                            assigned_comment_count,
                            self.comment_page == Some(CommentPage::Assigned),
                            None,
                        )
                        .clicked()
                        {
                            self.open_comment_page(CommentPage::Assigned);
                        }
                        if sidebar_row_icon(ui, &tokens, Icon::Planet, "All Spaces", 0, false, None)
                            .clicked()
                        {
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::All,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::Any,
                            });
                            self.prefs.board_view = false;
                            self.home_view = false;
                            self.inbox_view = false;
                            self.dashboard_view = false;
                            self.docs_view = false;
                        }
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::CheckCheck,
                            "All Tasks",
                            self.engine.tasks().len(),
                            all_selected,
                            None,
                        )
                        .clicked()
                        {
                            self.enter_list(ListFilter::Any);
                        }
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::UserCheck,
                            "My Tasks",
                            counts.for_filter(Filter::All),
                            self.home_view,
                            None,
                        )
                        .clicked()
                        {
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::All,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::Any,
                            });
                            self.prefs.board_view = false;
                            self.prefs.calendar_view = false;
                            self.prefs.workload_view = false;
                            self.prefs.gantt_view = false;
                            self.prefs.activity_view = false;
                            self.prefs.timeline_view = false;
                            self.home_view = true;
                            self.inbox_view = false;
                            self.dashboard_view = false;
                            self.docs_view = false;
                            self.home_task_open = false;
                            let _ = self.engine.execute(Command::SelectTask { key: None });
                        }
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Calendar,
                            "Today & Overdue",
                            counts.for_filter(Filter::Today),
                            !self.prefs.board_view && active_filter == Filter::Today,
                            None,
                        )
                        .clicked()
                        {
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::Today,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::Any,
                            });
                            self.prefs.board_view = false;
                            self.home_view = false;
                            self.inbox_view = false;
                            self.dashboard_view = false;
                            self.docs_view = false;
                        }
                        let personal_selected = personal
                            .as_ref()
                            .is_some_and(|(name, _)| active_list == ListFilter::List(name.clone()));
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::List,
                            "Personal List",
                            personal.as_ref().map(|(_, count)| *count).unwrap_or(0),
                            personal_selected,
                            None,
                        )
                        .clicked()
                        {
                            if let Some((name, _)) = &personal {
                                let _ = self.engine.execute(Command::SetFilter {
                                    filter: Filter::All,
                                });
                                let _ = self.engine.execute(Command::SetListFilter {
                                    list: ListFilter::List(name.clone()),
                                });
                                self.prefs.board_view = false;
                                self.home_view = false;
                                self.inbox_view = false;
                                self.dashboard_view = false;
                                self.docs_view = false;
                            } else {
                                self.toast.info("No Personal list yet");
                            }
                        }
                        if sidebar_row_icon(ui, &tokens, Icon::Ellipsis, "More", 0, false, None)
                            .clicked()
                        {
                            self.palette.open();
                        }

                        sidebar_group_divider(ui, &tokens);
                        sidebar_section(ui, &tokens, "Favorites", false);
                        ui.add_space(1.0);
                        let workspace_selected =
                            matches!(active_list, ListFilter::Any) && !self.prefs.board_view;
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Sparkles,
                            &workspace_label,
                            self.engine.tasks().len(),
                            workspace_selected,
                            Some(tokens.accent),
                        )
                        .clicked()
                        {
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::All,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::Any,
                            });
                            self.prefs.board_view = false;
                            self.home_view = false;
                            self.inbox_view = false;
                            self.dashboard_view = false;
                            self.docs_view = false;
                        }

                        let list_counts: HashMap<String, usize> =
                            self.engine.list_summaries().into_iter().collect();
                        for key in self.engine.config().favorite_lists.clone() {
                            if !self.engine.lists().iter().any(|list| list == &key) {
                                continue;
                            }
                            let selected = !self.prefs.board_view
                                && active_list == ListFilter::List(key.clone());
                            if sidebar_row_icon(
                                ui,
                                &tokens,
                                Icon::List,
                                list_name(&key),
                                *list_counts.get(&key).unwrap_or(&0),
                                selected,
                                Some(tokens.accent),
                            )
                            .clicked()
                            {
                                self.enter_list(ListFilter::List(key));
                            }
                        }

                        ui.add_space(8.0);
                        if sidebar_section(ui, &tokens, "Spaces", true) {
                            create_space = true;
                        }
                        ui.add_space(1.0);

                        let workspace_scope = workspace_label.clone();
                        let all_spaces_selected = !self.prefs.board_view
                            && active_filter == Filter::All
                            && matches!(active_list, ListFilter::Any);
                        if sidebar_workspace_row(
                            ui,
                            &tokens,
                            "All Tasks",
                            &workspace_scope,
                            all_spaces_selected,
                        )
                        .clicked()
                        {
                            self.enter_list(ListFilter::Any);
                        }

                        let summaries = self.engine.list_summaries();
                        let spaces = self.engine.spaces().to_vec();
                        let folders = self.engine.folders().to_vec();
                        for space in &spaces {
                            let space_lists: Vec<(String, usize)> = summaries
                                .iter()
                                .filter(|(key, _)| list_space(key) == Some(space.as_str()))
                                .cloned()
                                .collect();
                            let space_folders: Vec<String> = folders
                                .iter()
                                .filter(|folder| list_space(folder) == Some(space.as_str()))
                                .cloned()
                                .collect();
                            let direct_lists: Vec<(String, usize)> = space_lists
                                .iter()
                                .filter(|(key, _)| list_folder(key).is_none())
                                .cloned()
                                .collect();
                            let space_selected = !self.prefs.board_view
                                && active_list == ListFilter::Space(space.clone());
                            let collapsed = self.collapsed_spaces.contains(space);
                            let row = sidebar_indented_space_row(
                                ui,
                                &tokens,
                                space,
                                TreeRowKind::Space,
                                space_selected,
                                collapsed,
                                0.0,
                            );
                            if row.toggle.clicked() {
                                if collapsed {
                                    self.collapsed_spaces.remove(space);
                                } else {
                                    self.collapsed_spaces.insert(space.clone());
                                }
                                let mut names: Vec<String> =
                                    self.collapsed_spaces.iter().cloned().collect();
                                names.sort();
                                self.prefs.collapsed_spaces = names;
                            } else if row.response.clicked() && !row.add.clicked() {
                                let _ = self.engine.execute(Command::SetFilter {
                                    filter: Filter::All,
                                });
                                let _ = self.engine.execute(Command::SetListFilter {
                                    list: ListFilter::Space(space.clone()),
                                });
                                self.prefs.board_view = false;
                            }
                            row.response.context_menu(|ui| {
                                widgets::menu_ui(ui, &tokens);
                                space_menu(
                                    ui,
                                    &tokens,
                                    space,
                                    &mut create_list_space,
                                    &mut create_folder_space,
                                    &mut pending_space_rename,
                                    &mut pending_space_delete,
                                );
                            });
                            egui::Popup::menu(&row.more).show(|ui| {
                                widgets::menu_ui(ui, &tokens);
                                space_menu(
                                    ui,
                                    &tokens,
                                    space,
                                    &mut create_list_space,
                                    &mut create_folder_space,
                                    &mut pending_space_rename,
                                    &mut pending_space_delete,
                                );
                            });
                            egui::Popup::menu(&row.add).show(|ui| {
                                widgets::menu_ui(ui, &tokens);
                                widgets::menu_header(ui, &tokens, &format!("Create in {space}"));
                                widgets::menu_separator(ui, &tokens);
                                if widgets::menu_item(
                                    ui,
                                    &tokens,
                                    Icon::List,
                                    "New list",
                                    MENU_BLUE,
                                )
                                .clicked()
                                {
                                    create_list_space = Some(space.clone());
                                    ui.close();
                                }
                                if widgets::menu_item(
                                    ui,
                                    &tokens,
                                    Icon::Folder,
                                    "New folder",
                                    MENU_BLUE,
                                )
                                .clicked()
                                {
                                    create_folder_space = Some(space.clone());
                                    ui.close();
                                }
                                if widgets::menu_item(
                                    ui,
                                    &tokens,
                                    Icon::CheckCircle,
                                    "New task",
                                    MENU_PURPLE,
                                )
                                .clicked()
                                {
                                    if let Some((key, _)) = space_lists.first() {
                                        create_task_in_list = Some(key.clone());
                                    } else {
                                        create_list_space = Some(space.clone());
                                    }
                                    ui.close();
                                }
                                if widgets::menu_item(ui, &tokens, Icon::Doc, "New doc", MENU_BLUE)
                                    .clicked()
                                {
                                    new_doc = true;
                                    ui.close();
                                }
                            });
                            if let Some(from) = space_row_list_drop(ui, &tokens, &row.response) {
                                pending_list_move = Some((from, space.clone(), None));
                            }

                            if collapsed {
                                continue;
                            }

                            for folder in &space_folders {
                                let folder_name = list_name(folder);
                                let folder_selected = !self.prefs.board_view
                                    && active_list
                                        == ListFilter::Folder {
                                            space: space.clone(),
                                            folder: folder_name.to_owned(),
                                        };
                                let folder_collapsed = self.collapsed_folders.contains(folder);
                                let folder_lists: Vec<(String, usize)> = space_lists
                                    .iter()
                                    .filter(|(key, _)| list_folder(key) == Some(folder_name))
                                    .cloned()
                                    .collect();
                                let folder_row = sidebar_indented_space_row(
                                    ui,
                                    &tokens,
                                    folder_name,
                                    TreeRowKind::Folder,
                                    folder_selected,
                                    folder_collapsed,
                                    20.0,
                                );
                                if folder_row.toggle.clicked() {
                                    if folder_collapsed {
                                        self.collapsed_folders.remove(folder);
                                    } else {
                                        self.collapsed_folders.insert(folder.clone());
                                    }
                                    let mut names: Vec<String> =
                                        self.collapsed_folders.iter().cloned().collect();
                                    names.sort();
                                    self.prefs.collapsed_folders = names;
                                } else if folder_row.response.clicked() && !folder_row.add.clicked()
                                {
                                    let _ = self.engine.execute(Command::SetFilter {
                                        filter: Filter::All,
                                    });
                                    let _ = self.engine.execute(Command::SetListFilter {
                                        list: ListFilter::Folder {
                                            space: space.clone(),
                                            folder: folder_name.to_owned(),
                                        },
                                    });
                                    self.prefs.board_view = false;
                                }
                                folder_row.response.context_menu(|ui| {
                                    widgets::menu_ui(ui, &tokens);
                                    folder_menu(
                                        ui,
                                        &tokens,
                                        space,
                                        folder,
                                        &mut create_list_folder,
                                        &mut pending_folder_rename,
                                        &mut pending_folder_delete,
                                    );
                                });
                                egui::Popup::menu(&folder_row.more).show(|ui| {
                                    widgets::menu_ui(ui, &tokens);
                                    folder_menu(
                                        ui,
                                        &tokens,
                                        space,
                                        folder,
                                        &mut create_list_folder,
                                        &mut pending_folder_rename,
                                        &mut pending_folder_delete,
                                    );
                                });
                                egui::Popup::menu(&folder_row.add).show(|ui| {
                                    widgets::menu_ui(ui, &tokens);
                                    widgets::menu_header(
                                        ui,
                                        &tokens,
                                        &format!("Create in {folder_name}"),
                                    );
                                    widgets::menu_separator(ui, &tokens);
                                    if widgets::menu_item(
                                        ui,
                                        &tokens,
                                        Icon::List,
                                        "New list",
                                        MENU_BLUE,
                                    )
                                    .clicked()
                                    {
                                        create_list_folder = Some((space.clone(), folder.clone()));
                                        ui.close();
                                    }
                                    if widgets::menu_item(
                                        ui,
                                        &tokens,
                                        Icon::CheckCircle,
                                        "New task",
                                        MENU_PURPLE,
                                    )
                                    .clicked()
                                    {
                                        if let Some((key, _)) = folder_lists.first() {
                                            create_task_in_list = Some(key.clone());
                                        } else {
                                            create_list_folder =
                                                Some((space.clone(), folder.clone()));
                                        }
                                        ui.close();
                                    }
                                    if widgets::menu_item(
                                        ui,
                                        &tokens,
                                        Icon::Doc,
                                        "New doc",
                                        MENU_BLUE,
                                    )
                                    .clicked()
                                    {
                                        new_doc = true;
                                        ui.close();
                                    }
                                });
                                if let Some(from) =
                                    space_row_list_drop(ui, &tokens, &folder_row.response)
                                {
                                    pending_list_move =
                                        Some((from, space.clone(), Some(folder_name.to_owned())));
                                }

                                if folder_collapsed {
                                    continue;
                                }
                                for (key, count) in &folder_lists {
                                    let name = list_name(key);
                                    let selected = active_list == ListFilter::List(key.clone());
                                    let list_row = sidebar_list_row_at(
                                        ui,
                                        &tokens,
                                        name,
                                        *count,
                                        selected,
                                        list_color(key),
                                        38.0,
                                    );
                                    begin_list_drag(ui, &list_row.response, key);
                                    if list_row.add.clicked() {
                                        create_task_in_list = Some(key.clone());
                                    } else if list_row.response.clicked() {
                                        let next = if selected {
                                            ListFilter::Any
                                        } else {
                                            ListFilter::List(key.clone())
                                        };
                                        let _ = self.engine.execute(Command::SetFilter {
                                            filter: Filter::All,
                                        });
                                        let _ = self
                                            .engine
                                            .execute(Command::SetListFilter { list: next });
                                        self.prefs.board_view = false;
                                    }
                                    list_row.response.context_menu(|ui| {
                                        widgets::menu_ui(ui, &tokens);
                                        list_menu(
                                            ui,
                                            &tokens,
                                            key,
                                            &mut pending_rename,
                                            &mut pending_delete,
                                        );
                                    });
                                    egui::Popup::menu(&list_row.more).show(|ui| {
                                        widgets::menu_ui(ui, &tokens);
                                        list_menu(
                                            ui,
                                            &tokens,
                                            key,
                                            &mut pending_rename,
                                            &mut pending_delete,
                                        );
                                    });
                                    if let Some(task) = list_row_task_drop(ui, &tokens, &list_row) {
                                        pending_task_move = Some((task, key.clone()));
                                    }
                                }
                            }

                            for (key, count) in &direct_lists {
                                let name = list_name(key);
                                let selected = active_list == ListFilter::List(key.clone());
                                let list_row = sidebar_list_row(
                                    ui,
                                    &tokens,
                                    name,
                                    *count,
                                    selected,
                                    list_color(key),
                                );
                                begin_list_drag(ui, &list_row.response, key);
                                if list_row.add.clicked() {
                                    create_task_in_list = Some(key.clone());
                                } else if list_row.response.clicked() {
                                    let next = if selected {
                                        ListFilter::Any
                                    } else {
                                        ListFilter::List(key.clone())
                                    };
                                    let _ = self.engine.execute(Command::SetFilter {
                                        filter: Filter::All,
                                    });
                                    let _ =
                                        self.engine.execute(Command::SetListFilter { list: next });
                                    self.prefs.board_view = false;
                                }
                                list_row.response.context_menu(|ui| {
                                    widgets::menu_ui(ui, &tokens);
                                    list_menu(
                                        ui,
                                        &tokens,
                                        key,
                                        &mut pending_rename,
                                        &mut pending_delete,
                                    );
                                });
                                egui::Popup::menu(&list_row.more).show(|ui| {
                                    widgets::menu_ui(ui, &tokens);
                                    list_menu(
                                        ui,
                                        &tokens,
                                        key,
                                        &mut pending_rename,
                                        &mut pending_delete,
                                    );
                                });
                                if let Some(task) = list_row_task_drop(ui, &tokens, &list_row) {
                                    pending_task_move = Some((task, key.clone()));
                                }
                            }
                        }

                        let legacy: Vec<(String, usize)> = summaries
                            .into_iter()
                            .filter(|(key, _)| list_space(key).is_none())
                            .collect();
                        if !legacy.is_empty() {
                            ui.add_space(SPACE_2);
                            sidebar_section(ui, &tokens, "Lists", false);
                            for (key, count) in legacy {
                                let name = list_name(&key);
                                let selected = active_list == ListFilter::List(key.clone());
                                let row = sidebar_list_row(
                                    ui,
                                    &tokens,
                                    name,
                                    count,
                                    selected,
                                    list_color(&key),
                                );
                                begin_list_drag(ui, &row.response, &key);
                                if row.add.clicked() {
                                    create_task_in_list = Some(key.clone());
                                } else if row.response.clicked() {
                                    let next = if selected {
                                        ListFilter::Any
                                    } else {
                                        ListFilter::List(key.clone())
                                    };
                                    let _ = self.engine.execute(Command::SetFilter {
                                        filter: Filter::All,
                                    });
                                    let _ =
                                        self.engine.execute(Command::SetListFilter { list: next });
                                    self.prefs.board_view = false;
                                }
                                row.response.context_menu(|ui| {
                                    widgets::menu_ui(ui, &tokens);
                                    list_menu(
                                        ui,
                                        &tokens,
                                        &key,
                                        &mut pending_rename,
                                        &mut pending_delete,
                                    );
                                });
                                egui::Popup::menu(&row.more).show(|ui| {
                                    widgets::menu_ui(ui, &tokens);
                                    list_menu(
                                        ui,
                                        &tokens,
                                        &key,
                                        &mut pending_rename,
                                        &mut pending_delete,
                                    );
                                });
                            }
                        }

                        if sidebar_add_row(ui, &tokens, "New Space", Icon::Plus) {
                            create_space = true;
                        }
                    });

                let panel = ui.max_rect();
                let footer = Rect::from_min_size(
                    egui::pos2(panel.left() + 9.0, panel.bottom() - 40.0),
                    egui::vec2((panel.width() - 18.0).max(80.0), 32.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
                    if widgets::button_icon(
                        ui,
                        &tokens,
                        Icon::Sliders,
                        "Customize Sidebar",
                        ButtonStyle::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        self.toast
                            .info("Sidebar customization isn't part of Maham yet");
                    }
                });
            });

        if create_space {
            self.open_new_space();
        } else if let Some(space) = create_folder_space {
            self.open_new_folder(&space);
        } else if let Some((space, folder)) = create_list_folder {
            self.open_new_list_in(Some(space), Some(folder));
        } else if let Some(space) = create_list_space {
            self.open_new_list(Some(space));
        } else if create_list {
            self.open_new_list(None);
        }
        if let Some(list) = create_task_in_list {
            self.open_new_task_in(Some(list));
        } else if create_task {
            self.open_new_task();
        }
        if new_doc {
            self.toast.info("Docs aren't part of Maham yet");
        }
        if let Some(from) = pending_rename {
            self.list_editor.open_rename(&from);
        }
        if let Some(name) = pending_delete {
            self.delete_list(name);
        }
        if let Some(name) = pending_space_rename {
            self.open_rename_space(&name);
        }
        if let Some(name) = pending_space_delete {
            self.delete_space(name);
        }
        if let Some(name) = pending_folder_rename {
            self.open_rename_folder(&name);
        }
        if let Some(name) = pending_folder_delete {
            self.delete_folder(name);
        }
        if let Some((key, list)) = pending_task_move {
            match self.engine.execute(Command::MoveTaskToList {
                key,
                list: Some(list),
            }) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.info(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not move task: {err}")),
            }
        }
        if let Some((from, space, folder)) = pending_list_move {
            match self.engine.execute(Command::MoveList {
                from,
                space,
                folder,
            }) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.info(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not move list: {err}")),
            }
        }
    }

    /// ClickUp's Spaces sidebar: a hierarchy-only rail with a workspace-level
    /// "All Tasks" row, coloured Space tiles, folders, lists, and a New Space
    /// footer. It shares the tree rows and drag/drop with the Home sidebar.
    fn show_spaces_sidebar(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let mut create_space = false;
        let mut create_folder_space: Option<String> = None;
        let mut create_list_space: Option<String> = None;
        let mut create_list_folder: Option<(String, String)> = None;
        let mut create_task_in_list: Option<String> = None;
        let mut new_doc = false;
        let mut pending_rename: Option<String> = None;
        let mut pending_delete: Option<String> = None;
        let mut pending_space_rename: Option<String> = None;
        let mut pending_space_delete: Option<String> = None;
        let mut pending_folder_rename: Option<String> = None;
        let mut pending_folder_delete: Option<String> = None;
        let mut pending_task_move: Option<(String, String)> = None;
        let mut pending_list_move: Option<(String, String, Option<String>)> = None;

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new("Spaces")
                    .font(fonts::semibold(16.0))
                    .color(tokens.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(52.0, 28.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Create in workspace")
                });
                let hovered = response.hovered();
                ui.painter().rect(
                    rect,
                    CornerRadius::same(8),
                    if hovered {
                        tokens.panel_hover
                    } else {
                        tokens.panel_alt
                    },
                    Stroke::new(1.0, tokens.border_strong),
                    egui::StrokeKind::Inside,
                );
                widgets::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        egui::pos2(rect.left() + 17.0, rect.center().y),
                        egui::vec2(14.0, 14.0),
                    ),
                    Icon::Plus,
                    tokens.text,
                    Color32::TRANSPARENT,
                );
                widgets::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        egui::pos2(rect.right() - 12.0, rect.center().y),
                        egui::vec2(11.0, 11.0),
                    ),
                    Icon::ChevronDown,
                    tokens.text_muted,
                    Color32::TRANSPARENT,
                );
                egui::Popup::menu(&response)
                    .anchor(egui::PopupAnchor::ParentRect(rect))
                    .align(egui::RectAlign::BOTTOM_END)
                    .gap(4.0)
                    .show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        if widgets::menu_item(ui, tokens, Icon::Planet, "New space", MENU_BLUE)
                            .clicked()
                        {
                            create_space = true;
                            ui.close();
                        }
                        if widgets::menu_item(ui, tokens, Icon::Folder, "New folder", MENU_BLUE)
                            .clicked()
                        {
                            if let Some(space) = self.engine.spaces().first().cloned() {
                                create_folder_space = Some(space);
                            } else {
                                create_space = true;
                            }
                            ui.close();
                        }
                        if widgets::menu_item(ui, tokens, Icon::List, "New list", MENU_BLUE)
                            .clicked()
                        {
                            create_list_space = self.engine.spaces().first().cloned();
                            if create_list_space.is_none() {
                                create_space = true;
                            }
                            ui.close();
                        }
                        if widgets::menu_item(ui, tokens, Icon::Doc, "New doc", MENU_BLUE).clicked()
                        {
                            new_doc = true;
                            ui.close();
                        }
                    });
            });
        });
        ui.add_space(4.0);

        let height = (ui.available_height() - 4.0).max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("spaces-sidebar")
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let all_tasks_selected = !self.prefs.board_view
                    && self.engine.filter() == Filter::All
                    && matches!(self.engine.list_filter(), ListFilter::Any);
                if spaces_all_tasks_row(ui, tokens, &self.workspace_label(), all_tasks_selected)
                    .clicked()
                {
                    self.enter_list(ListFilter::Any);
                }
                ui.add_space(2.0);

                let summaries = self.engine.list_summaries();
                let spaces = self.engine.spaces().to_vec();
                let folders = self.engine.folders().to_vec();
                for space in &spaces {
                    let space_lists: Vec<(String, usize)> = summaries
                        .iter()
                        .filter(|(key, _)| list_space(key) == Some(space.as_str()))
                        .cloned()
                        .collect();
                    let space_folders: Vec<String> = folders
                        .iter()
                        .filter(|folder| list_space(folder) == Some(space.as_str()))
                        .cloned()
                        .collect();
                    let direct_lists: Vec<(String, usize)> = space_lists
                        .iter()
                        .filter(|(key, _)| list_folder(key).is_none())
                        .cloned()
                        .collect();
                    let collapsed = self.collapsed_spaces.contains(space);
                    let selected = !self.prefs.board_view
                        && self.engine.list_filter() == &ListFilter::Space(space.clone());
                    let row = sidebar_indented_space_row(
                        ui,
                        tokens,
                        space,
                        TreeRowKind::Space,
                        selected,
                        collapsed,
                        0.0,
                    );
                    if row.toggle.clicked() {
                        if collapsed {
                            self.collapsed_spaces.remove(space);
                        } else {
                            self.collapsed_spaces.insert(space.clone());
                        }
                        let mut names: Vec<String> =
                            self.collapsed_spaces.iter().cloned().collect();
                        names.sort();
                        self.prefs.collapsed_spaces = names;
                    } else if row.response.clicked() && !row.add.clicked() {
                        let _ = self.engine.execute(Command::SetFilter {
                            filter: Filter::All,
                        });
                        let _ = self.engine.execute(Command::SetListFilter {
                            list: ListFilter::Space(space.clone()),
                        });
                        self.prefs.board_view = false;
                    }
                    row.response.context_menu(|ui| {
                        widgets::menu_ui(ui, tokens);
                        space_menu(
                            ui,
                            tokens,
                            space,
                            &mut create_list_space,
                            &mut create_folder_space,
                            &mut pending_space_rename,
                            &mut pending_space_delete,
                        );
                    });
                    egui::Popup::menu(&row.more).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        space_menu(
                            ui,
                            tokens,
                            space,
                            &mut create_list_space,
                            &mut create_folder_space,
                            &mut pending_space_rename,
                            &mut pending_space_delete,
                        );
                    });
                    egui::Popup::menu(&row.add).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        widgets::menu_header(ui, tokens, &format!("Create in {space}"));
                        widgets::menu_separator(ui, tokens);
                        if widgets::menu_item(ui, tokens, Icon::List, "New list", MENU_BLUE)
                            .clicked()
                        {
                            create_list_space = Some(space.clone());
                            ui.close();
                        }
                        if widgets::menu_item(ui, tokens, Icon::Folder, "New folder", MENU_BLUE)
                            .clicked()
                        {
                            create_folder_space = Some(space.clone());
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::CheckCircle,
                            "New task",
                            MENU_PURPLE,
                        )
                        .clicked()
                        {
                            if let Some((key, _)) = space_lists.first() {
                                create_task_in_list = Some(key.clone());
                            } else {
                                create_list_space = Some(space.clone());
                            }
                            ui.close();
                        }
                        if widgets::menu_item(ui, tokens, Icon::Doc, "New doc", MENU_BLUE).clicked()
                        {
                            new_doc = true;
                            ui.close();
                        }
                    });
                    if let Some(from) = space_row_list_drop(ui, tokens, &row.response) {
                        pending_list_move = Some((from, space.clone(), None));
                    }
                    if collapsed {
                        continue;
                    }

                    for folder in &space_folders {
                        let folder_name = list_name(folder);
                        let folder_selected = !self.prefs.board_view
                            && self.engine.list_filter()
                                == &ListFilter::Folder {
                                    space: space.clone(),
                                    folder: folder_name.to_owned(),
                                };
                        let folder_collapsed = self.collapsed_folders.contains(folder);
                        let folder_lists: Vec<(String, usize)> = space_lists
                            .iter()
                            .filter(|(key, _)| list_folder(key) == Some(folder_name))
                            .cloned()
                            .collect();
                        let folder_row = sidebar_indented_space_row(
                            ui,
                            tokens,
                            folder_name,
                            TreeRowKind::Folder,
                            folder_selected,
                            folder_collapsed,
                            20.0,
                        );
                        if folder_row.toggle.clicked() {
                            if folder_collapsed {
                                self.collapsed_folders.remove(folder);
                            } else {
                                self.collapsed_folders.insert(folder.clone());
                            }
                            let mut names: Vec<String> =
                                self.collapsed_folders.iter().cloned().collect();
                            names.sort();
                            self.prefs.collapsed_folders = names;
                        } else if folder_row.response.clicked() && !folder_row.add.clicked() {
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::All,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::Folder {
                                    space: space.clone(),
                                    folder: folder_name.to_owned(),
                                },
                            });
                            self.prefs.board_view = false;
                        }
                        folder_row.response.context_menu(|ui| {
                            widgets::menu_ui(ui, tokens);
                            folder_menu(
                                ui,
                                tokens,
                                space,
                                folder,
                                &mut create_list_folder,
                                &mut pending_folder_rename,
                                &mut pending_folder_delete,
                            );
                        });
                        egui::Popup::menu(&folder_row.more).show(|ui| {
                            widgets::menu_ui(ui, tokens);
                            folder_menu(
                                ui,
                                tokens,
                                space,
                                folder,
                                &mut create_list_folder,
                                &mut pending_folder_rename,
                                &mut pending_folder_delete,
                            );
                        });
                        egui::Popup::menu(&folder_row.add).show(|ui| {
                            widgets::menu_ui(ui, tokens);
                            widgets::menu_header(ui, tokens, &format!("Create in {folder_name}"));
                            widgets::menu_separator(ui, tokens);
                            if widgets::menu_item(ui, tokens, Icon::List, "New list", MENU_BLUE)
                                .clicked()
                            {
                                create_list_folder = Some((space.clone(), folder.clone()));
                                ui.close();
                            }
                            if widgets::menu_item(
                                ui,
                                tokens,
                                Icon::CheckCircle,
                                "New task",
                                MENU_PURPLE,
                            )
                            .clicked()
                            {
                                if let Some((key, _)) = folder_lists.first() {
                                    create_task_in_list = Some(key.clone());
                                } else {
                                    create_list_folder = Some((space.clone(), folder.clone()));
                                }
                                ui.close();
                            }
                            if widgets::menu_item(ui, tokens, Icon::Doc, "New doc", MENU_BLUE)
                                .clicked()
                            {
                                new_doc = true;
                                ui.close();
                            }
                        });
                        if let Some(from) = space_row_list_drop(ui, tokens, &folder_row.response) {
                            pending_list_move =
                                Some((from, space.clone(), Some(folder_name.to_owned())));
                        }
                        if folder_collapsed {
                            continue;
                        }
                        for (key, count) in &folder_lists {
                            let name = list_name(key);
                            let selected =
                                self.engine.list_filter() == &ListFilter::List(key.clone());
                            let list_row = sidebar_list_row_at(
                                ui,
                                tokens,
                                name,
                                *count,
                                selected,
                                if selected {
                                    tokens.text
                                } else {
                                    tokens.text_faint
                                },
                                38.0,
                            );
                            begin_list_drag(ui, &list_row.response, key);
                            if list_row.add.clicked() {
                                create_task_in_list = Some(key.clone());
                            } else if list_row.response.clicked() {
                                let _ = self.engine.execute(Command::SetFilter {
                                    filter: Filter::All,
                                });
                                let _ = self.engine.execute(Command::SetListFilter {
                                    list: ListFilter::List(key.clone()),
                                });
                                self.prefs.board_view = false;
                            }
                            list_row.response.context_menu(|ui| {
                                widgets::menu_ui(ui, tokens);
                                list_menu(
                                    ui,
                                    tokens,
                                    key,
                                    &mut pending_rename,
                                    &mut pending_delete,
                                );
                            });
                            egui::Popup::menu(&list_row.more).show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                list_menu(
                                    ui,
                                    tokens,
                                    key,
                                    &mut pending_rename,
                                    &mut pending_delete,
                                );
                            });
                            if let Some(task) = list_row_task_drop(ui, tokens, &list_row) {
                                pending_task_move = Some((task, key.clone()));
                            }
                        }
                    }

                    for (key, count) in &direct_lists {
                        let name = list_name(key);
                        let selected = self.engine.list_filter() == &ListFilter::List(key.clone());
                        let list_row = sidebar_list_row_at(
                            ui,
                            tokens,
                            name,
                            *count,
                            selected,
                            if selected {
                                tokens.text
                            } else {
                                tokens.text_faint
                            },
                            20.0,
                        );
                        begin_list_drag(ui, &list_row.response, key);
                        if list_row.add.clicked() {
                            create_task_in_list = Some(key.clone());
                        } else if list_row.response.clicked() {
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::All,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::List(key.clone()),
                            });
                            self.prefs.board_view = false;
                        }
                        list_row.response.context_menu(|ui| {
                            widgets::menu_ui(ui, tokens);
                            list_menu(ui, tokens, key, &mut pending_rename, &mut pending_delete);
                        });
                        egui::Popup::menu(&list_row.more).show(|ui| {
                            widgets::menu_ui(ui, tokens);
                            list_menu(ui, tokens, key, &mut pending_rename, &mut pending_delete);
                        });
                        if let Some(task) = list_row_task_drop(ui, tokens, &list_row) {
                            pending_task_move = Some((task, key.clone()));
                        }
                    }
                }

                ui.add_space(4.0);
                if sidebar_add_row(ui, tokens, "New Space", Icon::Plus) {
                    create_space = true;
                }
                ui.add_space(8.0);
            });

        if create_space {
            self.open_new_space();
        }
        if let Some(space) = create_folder_space {
            self.open_new_folder(&space);
        }
        if let Some((space, folder)) = create_list_folder {
            self.open_new_list_in(Some(space), Some(folder));
        }
        if let Some(space) = create_list_space {
            self.open_new_list(Some(space));
        }
        if let Some(list) = create_task_in_list {
            self.open_new_task_in(Some(list));
        }
        if new_doc {
            self.toast.info("Docs aren't part of Maham yet");
        }
        if let Some(from) = pending_rename {
            self.list_editor.open_rename(&from);
        }
        if let Some(name) = pending_delete {
            self.delete_list(name);
        }
        if let Some(name) = pending_space_rename {
            self.open_rename_space(&name);
        }
        if let Some(name) = pending_space_delete {
            self.delete_space(name);
        }
        if let Some(name) = pending_folder_rename {
            self.open_rename_folder(&name);
        }
        if let Some(name) = pending_folder_delete {
            self.delete_folder(name);
        }
        if let Some((key, list)) = pending_task_move {
            match self.engine.execute(Command::MoveTaskToList {
                key,
                list: Some(list),
            }) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.info(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not move task: {err}")),
            }
        }
        if let Some((from, space, folder)) = pending_list_move {
            match self.engine.execute(Command::MoveList {
                from,
                space,
                folder,
            }) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.info(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not move list: {err}")),
            }
        }
    }

    fn open_comment_page(&mut self, page: CommentPage) {
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = false;
        self.comment_page = Some(page);
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self.engine.execute(Command::SetListFilter {
            list: ListFilter::Any,
        });
        let _ = self.engine.execute(Command::SelectTask { key: None });
    }

    fn show_comment_page(&mut self, ui: &mut Ui, tokens: &Tokens, page: CommentPage) {
        let mut items: Vec<(String, String, String, maham_engine::Comment)> = Vec::new();
        for task in self.engine.tasks() {
            for comment in &task.comments {
                let include = match page {
                    CommentPage::Assigned => comment.assigned_to.is_some() && !comment.resolved,
                    CommentPage::Replies => comment.parent.is_some(),
                };
                if include {
                    items.push((
                        task.key(),
                        task.title.clone(),
                        task.list
                            .as_deref()
                            .map(maham_engine::list_name)
                            .unwrap_or("Inbox")
                            .to_owned(),
                        comment.clone(),
                    ));
                }
            }
        }
        items.sort_by_key(|(_, _, _, comment)| std::cmp::Reverse(comment.created_at));
        let title = match page {
            CommentPage::Assigned => "Assigned Comments",
            CommentPage::Replies => "Replies",
        };
        ui.add_space(18.0);
        ui.label(
            RichText::new(title)
                .font(fonts::semibold(20.0))
                .color(tokens.text),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!(
                "{} open thread{}",
                items.len(),
                if items.len() == 1 { "" } else { "s" }
            ))
            .font(fonts::regular(12.0))
            .color(tokens.text_muted),
        );
        ui.add_space(12.0);
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(("comment-page", title))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if items.is_empty() {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| {
                        home_icon(
                            ui,
                            tokens,
                            if page == CommentPage::Replies {
                                Icon::Comment
                            } else {
                                Icon::AtSign
                            },
                            34.0,
                        );
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(match page {
                                CommentPage::Assigned => "No assigned comments",
                                CommentPage::Replies => "No replies yet",
                            })
                            .font(fonts::regular(13.0))
                            .color(tokens.text_muted),
                        );
                    });
                    return;
                }
                let mut chosen: Option<String> = None;
                for (key, task_title, list, comment) in items {
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 64.0),
                        Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("{}: {}", comment.author, comment.body),
                        )
                    });
                    if response.hovered() {
                        ui.painter().rect_filled(
                            rect.shrink2(egui::vec2(2.0, 1.0)),
                            CornerRadius::same(7),
                            tokens.panel_hover,
                        );
                    }
                    let avatar_center = egui::pos2(rect.left() + 22.0, rect.top() + 22.0);
                    ui.painter()
                        .circle_filled(avatar_center, 11.0, tokens.accent);
                    ui.painter().text(
                        avatar_center,
                        Align2::CENTER_CENTER,
                        comment
                            .author
                            .chars()
                            .next()
                            .unwrap_or('Y')
                            .to_uppercase()
                            .to_string(),
                        fonts::medium(9.0),
                        Color32::WHITE,
                    );
                    ui.painter().text(
                        egui::pos2(rect.left() + 42.0, rect.top() + 12.0),
                        Align2::LEFT_TOP,
                        format!("{} · {}", comment.author, task_title),
                        fonts::medium(12.5),
                        tokens.text,
                    );
                    let mut clip = ui.painter().clone();
                    clip.set_clip_rect(Rect::from_min_max(
                        egui::pos2(rect.left() + 42.0, rect.top() + 30.0),
                        egui::pos2(rect.right() - 120.0, rect.bottom()),
                    ));
                    clip.text(
                        egui::pos2(rect.left() + 42.0, rect.top() + 31.0),
                        Align2::LEFT_TOP,
                        &comment.body,
                        fonts::regular(12.0),
                        tokens.text_muted,
                    );
                    ui.painter().text(
                        egui::pos2(rect.left() + 42.0, rect.bottom() - 14.0),
                        Align2::LEFT_BOTTOM,
                        format!("in {list}"),
                        fonts::regular(10.5),
                        tokens.text_faint,
                    );
                    ui.painter().text(
                        egui::pos2(rect.right() - 10.0, rect.top() + 14.0),
                        Align2::RIGHT_TOP,
                        comment
                            .created_at
                            .with_timezone(&chrono::Local)
                            .format("%b %-d, %H:%M")
                            .to_string(),
                        fonts::regular(10.5),
                        tokens.text_faint,
                    );
                    if let Some(person) = &comment.assigned_to {
                        ui.painter().text(
                            egui::pos2(rect.right() - 10.0, rect.bottom() - 14.0),
                            Align2::RIGHT_BOTTOM,
                            format!("@{person}"),
                            fonts::regular(10.5),
                            tokens.accent,
                        );
                    }
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom(),
                        Stroke::new(1.0, tokens.border),
                    );
                    if response.clicked() {
                        chosen = Some(key);
                    }
                }
                if let Some(key) = chosen {
                    let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
                    self.editor.open_comments();
                }
            });
    }

    /// Opens All Tasks filtered to one person, optionally selecting one of
    /// their tasks. The person page owns no task-domain rules, so navigation
    /// and filter changes run through the same commands as the toolbar.
    fn open_person_tasks(&mut self, person: &str, task: Option<String>) {
        self.enter_list(ListFilter::Any);
        let _ = self
            .engine
            .execute(Command::SetStatusFilter { status: None });
        let _ = self
            .engine
            .execute(Command::SetPriorityFilter { priority: None });
        let _ = self.engine.execute(Command::SetTagFilter { tag: None });
        let _ = self.engine.execute(Command::SetDueFilter { due: None });
        let _ = self
            .engine
            .execute(Command::SetTaskTypeFilter { task_type: None });
        let _ = self.engine.execute(Command::SetQuery {
            query: String::new(),
        });
        let _ = self.engine.execute(Command::SetAssigneeFilter {
            assignee: Some(person.to_owned()),
        });
        if let Some(key) = task {
            let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
        }
    }

    /// Switches from any full-page surface to a task list.
    fn enter_list(&mut self, list: ListFilter) {
        if self.docs_view {
            self.save_doc();
        }
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = false;
        self.goals_view = false;
        self.people_view = false;
        self.whiteboards_view = false;
        self.automations_view = false;
        self.comment_page = None;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self.engine.execute(Command::SetListFilter { list });
    }

    fn open_automations(&mut self) {
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = false;
        self.goals_view = false;
        self.people_view = false;
        self.whiteboards_view = false;
        self.whiteboards_page.close_board();
        self.automations_view = true;
        self.comment_page = None;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SelectTask { key: None });
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self
            .engine
            .execute(Command::SetStatusFilter { status: None });
        let _ = self.engine.execute(Command::SetListFilter {
            list: ListFilter::Any,
        });
    }

    fn open_whiteboards(&mut self) {
        self.whiteboards_page.close_board();
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = false;
        self.goals_view = false;
        self.people_view = false;
        self.whiteboards_view = true;
        self.comment_page = None;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SelectTask { key: None });
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self
            .engine
            .execute(Command::SetStatusFilter { status: None });
        let _ = self.engine.execute(Command::SetListFilter {
            list: ListFilter::Any,
        });
    }

    fn open_people(&mut self) {
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = false;
        self.goals_view = false;
        self.people_view = true;
        self.comment_page = None;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SelectTask { key: None });
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self
            .engine
            .execute(Command::SetStatusFilter { status: None });
        let _ = self.engine.execute(Command::SetListFilter {
            list: ListFilter::Any,
        });
    }

    fn open_goals(&mut self) {
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = false;
        self.comment_page = None;
        self.goals_view = true;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self.engine.execute(Command::SetListFilter {
            list: ListFilter::Any,
        });
        let _ = self.engine.execute(Command::SelectTask { key: None });
    }

    fn show_goals(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let goals = self.engine.goals().to_vec();
        let active_count = goals.iter().filter(|goal| !goal.archived).count();
        let archived_count = goals.iter().filter(|goal| goal.archived).count();
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Goals")
                        .font(fonts::semibold(20.0))
                        .color(tokens.text),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(if archived_count > 0 {
                        format!("{active_count} active · {archived_count} archived")
                    } else {
                        format!(
                            "{} goal{}",
                            active_count,
                            if active_count == 1 { "" } else { "s" }
                        )
                    })
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, tokens, "Add goal", ButtonStyle::Primary, false).clicked() {
                    let name = self.new_goal_name.trim().to_owned();
                    if name.is_empty() {
                        self.toast.error("Name the goal first");
                    } else {
                        match self.engine.execute(Command::CreateGoal { name }) {
                            Ok(_) => self.new_goal_name.clear(),
                            Err(err) => self.toast.error(format!("Could not add goal: {err}")),
                        }
                    }
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_goal_name)
                        .hint_text("New goal name")
                        .font(fonts::regular(12.0))
                        .desired_width(180.0)
                        .id_salt("new-goal-name"),
                )
                .accessible_name("New goal name");
                if widgets::icon_button(ui, tokens, Icon::Plus, "New goal", false).clicked() {
                    self.goal_editor = Some(GoalEditor::new());
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.goal_search)
                    .hint_text("Search goals")
                    .font(fonts::regular(12.0))
                    .desired_width(220.0)
                    .id_salt("goal-search"),
            );
            search.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Search goals")
            });
            if widgets::selectable_pill(
                ui,
                tokens,
                &format!("Archived {archived_count}"),
                self.goal_show_archived,
                tokens.accent,
            )
            .clicked()
            {
                self.goal_show_archived = !self.goal_show_archived;
            }
            if !self.goal_search.trim().is_empty()
                && widgets::button(ui, tokens, "Clear", ButtonStyle::Ghost, false).clicked()
            {
                self.goal_search.clear();
            }
        });
        ui.add_space(12.0);

        if goals.is_empty() {
            ui.add_space(50.0);
            ui.vertical_centered(|ui| {
                home_icon(ui, tokens, Icon::Trophy, 38.0);
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Set a goal and track its targets")
                        .font(fonts::semibold(14.0))
                        .color(tokens.text),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Add a goal above, then add measurable targets.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
            });
            self.show_goal_editor(ui.ctx(), tokens);
            self.show_goal_updates(ui.ctx(), tokens);
            return;
        }
        let query = self.goal_search.trim().to_lowercase();
        let visible: Vec<&maham_engine::Goal> = goals
            .iter()
            .filter(|goal| self.goal_show_archived || !goal.archived)
            .filter(|goal| {
                query.is_empty()
                    || goal.name.to_lowercase().contains(&query)
                    || goal.description.to_lowercase().contains(&query)
                    || goal
                        .folder
                        .as_deref()
                        .is_some_and(|folder| folder.to_lowercase().contains(&query))
                    || goal
                        .owner
                        .as_deref()
                        .is_some_and(|owner| owner.to_lowercase().contains(&query))
            })
            .collect();
        if visible.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("No goals match this search")
                        .font(fonts::semibold(13.0))
                        .color(tokens.text_muted),
                );
                ui.label(
                    RichText::new("Try another name, folder, or owner.")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            });
            self.show_goal_editor(ui.ctx(), tokens);
            self.show_goal_updates(ui.ctx(), tokens);
            return;
        }
        let active: Vec<&maham_engine::Goal> = visible
            .iter()
            .copied()
            .filter(|goal| !goal.archived)
            .collect();
        let archived: Vec<&maham_engine::Goal> = visible
            .iter()
            .copied()
            .filter(|goal| goal.archived)
            .collect();
        let active_ids: HashSet<&str> = active.iter().map(|goal| goal.id.as_str()).collect();
        let roots: Vec<&maham_engine::Goal> = active
            .iter()
            .copied()
            .filter(|goal| {
                goal.parent
                    .as_deref()
                    .is_none_or(|parent| !active_ids.contains(parent))
            })
            .collect();
        let gap = 10.0;
        let column_width = ((ui.available_width() - gap) / 2.0).max(260.0);
        let mut folders: Vec<String> = roots
            .iter()
            .filter_map(|goal| goal.folder.clone())
            .collect();
        folders.sort_by_key(|folder| folder.to_lowercase());
        folders.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
        if folders.is_empty() {
            if !roots.is_empty() {
                self.goal_grid(ui, tokens, &roots, column_width, "all");
            }
        } else {
            for folder in &folders {
                let group: Vec<&maham_engine::Goal> = roots
                    .iter()
                    .copied()
                    .filter(|goal| goal.folder.as_deref() == Some(folder.as_str()))
                    .collect();
                if group.is_empty() {
                    continue;
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(folder)
                        .font(fonts::semibold(13.0))
                        .color(tokens.text),
                );
                ui.add_space(6.0);
                self.goal_grid(ui, tokens, &group, column_width, folder);
                ui.add_space(10.0);
            }
            let unfiled: Vec<&maham_engine::Goal> = roots
                .iter()
                .copied()
                .filter(|goal| goal.folder.is_none())
                .collect();
            if !unfiled.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("No folder")
                        .font(fonts::semibold(13.0))
                        .color(tokens.text),
                );
                ui.add_space(6.0);
                self.goal_grid(ui, tokens, &unfiled, column_width, "none");
            }
        }
        if !archived.is_empty() {
            ui.add_space(10.0);
            ui.label(
                RichText::new(format!("Archived ({})", archived.len()))
                    .font(fonts::semibold(13.0))
                    .color(tokens.text_faint),
            );
            ui.add_space(6.0);
            self.goal_grid(ui, tokens, &archived, column_width, "archived");
        }
        self.show_goal_editor(ui.ctx(), tokens);
        self.show_goal_updates(ui.ctx(), tokens);
    }

    fn show_goal_updates(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        let Some(goal_id) = self.goal_updates.clone() else {
            return;
        };
        let Some(goal) = self.engine.goal(&goal_id).cloned() else {
            self.goal_updates = None;
            return;
        };
        let mut close = false;
        let mut post = false;
        let mut delete: Option<String> = None;
        let modal = egui::Modal::new(egui::Id::unique("goal-updates"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .inner_margin(Margin::same(20))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                egui::Modal::default_area(egui::Id::unique("goal-updates"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ctx, |ui| {
            ui.set_width(480.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Goal updates")
                            .font(fonts::semibold(18.0))
                            .color(tokens.text),
                    );
                    ui.label(
                        RichText::new(&goal.name)
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(10.0);
            widgets::divider(ui, tokens);
            ui.add_space(8.0);
            if goal.updates.is_empty() {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No updates yet")
                            .font(fonts::medium(12.5))
                            .color(tokens.text_muted),
                    );
                    ui.label(
                        RichText::new("Share progress, blockers, or a win with your team.")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                });
                ui.add_space(16.0);
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("goal-updates-scroll")
                    .max_height(280.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for update in goal.updates.iter().rev() {
                            ui.horizontal(|ui| {
                                let (avatar, _) =
                                    ui.allocate_exact_size(egui::vec2(24.0, 24.0), Sense::hover());
                                ui.painter()
                                    .circle_filled(avatar.center(), 11.0, tokens.accent);
                                ui.painter().text(
                                    avatar.center(),
                                    Align2::CENTER_CENTER,
                                    person_initials(&update.author),
                                    fonts::semibold(8.5),
                                    Color32::WHITE,
                                );
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(if update.author.is_empty() {
                                                "You"
                                            } else {
                                                &update.author
                                            })
                                            .font(fonts::medium(11.5))
                                            .color(tokens.text),
                                        );
                                        ui.label(
                                            RichText::new(
                                                update
                                                    .created_at
                                                    .with_timezone(&chrono::Local)
                                                    .format("%b %-d, %H:%M")
                                                    .to_string(),
                                            )
                                            .font(fonts::regular(10.0))
                                            .color(tokens.text_faint),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{}%",
                                                (update.progress * 100.0).round() as i32
                                            ))
                                            .font(fonts::medium(10.0))
                                            .color(tokens.accent),
                                        );
                                    });
                                    ui.label(
                                        RichText::new(&update.text)
                                            .font(fonts::regular(12.0))
                                            .color(tokens.text_muted),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::icon_button_sized(
                                        ui,
                                        tokens,
                                        Icon::Trash,
                                        "Delete update",
                                        false,
                                        20.0,
                                    )
                                    .clicked()
                                    {
                                        delete = Some(update.id.clone());
                                    }
                                });
                            });
                            ui.add_space(6.0);
                        }
                    });
            }
            ui.add_space(6.0);
            widgets::divider(ui, tokens);
            ui.add_space(8.0);
            let response = ui.add(
                egui::TextEdit::multiline(&mut self.goal_update_text)
                    .font(fonts::regular(12.0))
                    .hint_text("Share an update on this goal")
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .margin(Margin::symmetric(10, 8))
                    .id_salt("goal-update-text"),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Goal update")
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "Post update", ButtonStyle::Primary, false).clicked()
                {
                    post = true;
                }
                ui.label(
                    RichText::new("The current goal progress is saved with each update.")
                        .font(fonts::regular(10.0))
                        .color(tokens.text_faint),
                );
            });
        });

        if ctx.input(|input| input.key_pressed(Key::Escape)) {
            close = true;
        }
        if close {
            self.goal_updates = None;
            self.goal_update_text.clear();
        }
        if let Some(update) = delete {
            if let Err(err) = self.engine.execute(Command::DeleteGoalUpdate {
                goal: goal_id.clone(),
                update,
            }) {
                self.toast
                    .error(format!("Could not delete goal update: {err}"));
            }
        }
        if post {
            match self.engine.execute(Command::AddGoalUpdate {
                goal: goal_id,
                text: self.goal_update_text.clone(),
            }) {
                Ok(_) => {
                    self.goal_update_text.clear();
                    self.toast.success("Goal update posted");
                }
                Err(err) => self.toast.error(format!("Could not post update: {err}")),
            }
        }
    }

    fn goal_grid(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        goals: &[&maham_engine::Goal],
        column_width: f32,
        salt: &str,
    ) {
        let gap = 10.0;
        egui::Grid::new(format!("goals-grid-{salt}"))
            .num_columns(2)
            .spacing([gap, gap])
            .show(ui, |ui| {
                for (index, goal) in goals.iter().enumerate() {
                    self.goal_card(ui, tokens, goal, column_width);
                    if index % 2 == 1 {
                        ui.end_row();
                    }
                }
                if goals.len() % 2 == 1 {
                    ui.end_row();
                }
            });
    }

    fn goal_card(&mut self, ui: &mut Ui, tokens: &Tokens, goal: &maham_engine::Goal, width: f32) {
        let children: Vec<maham_engine::Goal> = self
            .engine
            .goals()
            .iter()
            .filter(|child| child.parent.as_deref() == Some(goal.id.as_str()) && !child.archived)
            .cloned()
            .collect();
        Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&goal.name).font(fonts::semibold(13.5)).color(
                            if goal.archived {
                                tokens.text_muted
                            } else {
                                tokens.text
                            },
                        ));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::icon_button_sized(
                                ui,
                                tokens,
                                Icon::Trash,
                                "Delete goal",
                                false,
                                20.0,
                            )
                            .clicked()
                            {
                                if let Err(err) = self.engine.execute(Command::DeleteGoal {
                                    id: goal.id.clone(),
                                }) {
                                    self.toast.error(format!("Could not delete goal: {err}"));
                                }
                            }
                            if widgets::icon_button_sized(
                                ui,
                                tokens,
                                Icon::Comment,
                                &format!("Updates for {}", goal.name),
                                false,
                                20.0,
                            )
                            .clicked()
                            {
                                self.goal_updates = Some(goal.id.clone());
                                self.goal_update_text.clear();
                            }
                            if widgets::icon_button_sized(
                                ui,
                                tokens,
                                Icon::Pencil,
                                &format!("Edit {}", goal.name),
                                false,
                                20.0,
                            )
                            .clicked()
                            {
                                self.goal_editor = Some(GoalEditor::edit(goal));
                            }
                            let (archive_icon, archive_label) = if goal.archived {
                                (Icon::ArchiveRestore, "Restore goal")
                            } else {
                                (Icon::Archive, "Archive goal")
                            };
                            if widgets::icon_button_sized(
                                ui,
                                tokens,
                                archive_icon,
                                archive_label,
                                false,
                                20.0,
                            )
                            .clicked()
                            {
                                if let Err(err) = self.engine.execute(Command::UpdateGoal {
                                    id: goal.id.clone(),
                                    patch: maham_engine::GoalPatch {
                                        archived: Some(!goal.archived),
                                        ..Default::default()
                                    },
                                }) {
                                    self.toast.error(format!("Could not archive goal: {err}"));
                                }
                            }
                        });
                    });
                    if let Some(folder) = &goal.folder {
                        ui.label(
                            RichText::new(format!("Folder · {folder}"))
                                .font(fonts::regular(10.5))
                                .color(tokens.text_muted),
                        );
                    }
                    match (goal.start_date, goal.due_date) {
                        (Some(start), Some(due)) => ui.label(
                            RichText::new(format!(
                                "{} – {}",
                                start.format("%b %-d"),
                                due.format("%b %-d, %Y")
                            ))
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                        ),
                        (None, Some(due)) => ui.label(
                            RichText::new(format!("Due {}", due.format("%b %-d, %Y")))
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        ),
                        (Some(start), None) => ui.label(
                            RichText::new(format!("Starts {}", start.format("%b %-d, %Y")))
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        ),
                        (None, None) => ui.label(RichText::new("")),
                    };
                    if let Some(owner) = &goal.owner {
                        ui.horizontal(|ui| {
                            let (avatar, _) =
                                ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
                            ui.painter()
                                .circle_filled(avatar.center(), 8.0, tokens.accent);
                            ui.painter().text(
                                avatar.center(),
                                Align2::CENTER_CENTER,
                                person_initials(owner),
                                fonts::semibold(8.0),
                                Color32::WHITE,
                            );
                            ui.label(
                                RichText::new(owner)
                                    .font(fonts::regular(10.5))
                                    .color(tokens.text_muted),
                            );
                        });
                    }
                    if !goal.description.trim().is_empty() {
                        ui.label(
                            RichText::new(truncate_text(&goal.description, 110))
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                        );
                    }
                    ui.add_space(8.0);
                    let progress = self.engine.goal_progress(goal);
                    let (rect, _) = ui
                        .allocate_exact_size(egui::vec2(ui.available_width(), 8.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(4), tokens.panel_alt);
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            rect.min,
                            egui::vec2(rect.width() * progress, rect.height()),
                        ),
                        CornerRadius::same(4),
                        tokens.accent,
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:.0}%", progress * 100.0))
                                .font(fonts::medium(11.0))
                                .color(tokens.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, tokens, "Add target", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                let mut editor = GoalEditor::edit(goal);
                                editor.targets.push(GoalTargetDraft {
                                    name: String::new(),
                                    target: "100".to_owned(),
                                    current: "0".to_owned(),
                                    ..Default::default()
                                });
                                self.goal_editor = Some(editor);
                            }
                        });
                    });
                    ui.add_space(6.0);
                    for target in &goal.targets {
                        let (current, total) = self.engine.goal_target_values(target);
                        let summary = match target.kind {
                            maham_engine::GoalTargetKind::Tasks => {
                                format!("{current:.0}/{total:.0} tasks")
                            }
                            maham_engine::GoalTargetKind::Boolean => {
                                if current >= 1.0 {
                                    "Done".to_owned()
                                } else {
                                    "Not done".to_owned()
                                }
                            }
                            maham_engine::GoalTargetKind::Currency => {
                                let currency = self.prefs.formats().currency;
                                format!(
                                    "{}/{}",
                                    currency.format_whole(current),
                                    currency.format_whole(total)
                                )
                            }
                            maham_engine::GoalTargetKind::Number => {
                                format!("{current:.0}/{total:.0}")
                            }
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&target.name)
                                    .font(fonts::regular(11.5))
                                    .color(tokens.text_muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(summary)
                                        .font(fonts::regular(10.5))
                                        .color(tokens.text_faint),
                                );
                                if matches!(
                                    target.kind,
                                    maham_engine::GoalTargetKind::Number
                                        | maham_engine::GoalTargetKind::Currency
                                ) {
                                    let mut current = current;
                                    let response = ui.add(
                                        egui::DragValue::new(&mut current)
                                            .speed(1.0)
                                            .range(0.0..=total)
                                            .fixed_decimals(0),
                                    );
                                    if response.changed() {
                                        let _ = self.engine.execute(Command::SetGoalTarget {
                                            goal: goal.id.clone(),
                                            target: target.id.clone(),
                                            current,
                                        });
                                    }
                                }
                            });
                        });
                    }
                    if !children.is_empty() {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!("Sub-goals ({})", children.len()))
                                .font(fonts::medium(10.5))
                                .color(tokens.text_faint),
                        );
                        for child in &children {
                            let child_progress = self.engine.goal_progress(child);
                            ui.horizontal(|ui| {
                                let response = ui.add(
                                    egui::Label::new(
                                        RichText::new(&child.name)
                                            .font(fonts::regular(11.0))
                                            .color(tokens.text_muted),
                                    )
                                    .sense(Sense::click()),
                                );
                                if response.clicked() {
                                    self.goal_editor = Some(GoalEditor::edit(child));
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{:.0}%", child_progress * 100.0))
                                            .font(fonts::regular(10.0))
                                            .color(tokens.text_faint),
                                    );
                                });
                            });
                        }
                    }
                });
            });
    }

    fn show_goal_editor(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        let Some(mut editor) = self.goal_editor.clone() else {
            return;
        };
        let people = self.engine.assignees();
        let lists = self.engine.list_summaries();
        let tasks = self.engine.tasks().to_vec();
        let goals = self.engine.goals().to_vec();
        let mut close = false;
        let mut save = false;
        let mut add_target = false;
        let mut remove_target: Option<usize> = None;
        let modal = egui::Modal::new(egui::Id::unique("goal-editor"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .inner_margin(Margin::same(20))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                egui::Modal::default_area(egui::Id::unique("goal-editor"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ctx, |ui| {
            ui.set_width(540.0);
            ui.label(
                RichText::new(if editor.id.is_some() {
                    "Edit goal"
                } else {
                    "New goal"
                })
                .font(fonts::semibold(18.0))
                .color(tokens.text),
            );
            ui.add_space(SPACE_3);
            ui.label(
                RichText::new("Name")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            let name = ui.add(
                TextEdit::singleline(&mut editor.name)
                    .font(fonts::regular(13.0))
                    .hint_text("Grow revenue")
                    .margin(Margin::symmetric(10, 8))
                    .desired_width(f32::INFINITY)
                    .id_salt("goal-name"),
            );
            name.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Goal name")
            });
            if editor.focus {
                name.request_focus();
                editor.focus = false;
            }
            ui.add_space(SPACE_2);
            ui.label(
                RichText::new("Description")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::multiline(&mut editor.description)
                    .font(fonts::regular(12.5))
                    .hint_text("Why this goal matters")
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .margin(Margin::symmetric(10, 8))
                    .id_salt("goal-description"),
            );
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Owner")
                            .font(fonts::medium(11.0))
                            .color(tokens.text_muted),
                    );
                    ComboBox::from_id_salt("goal-owner")
                        .selected_text(
                            editor
                                .owner
                                .clone()
                                .unwrap_or_else(|| "Unassigned".to_owned()),
                        )
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut editor.owner, None, "Unassigned");
                            for person in &people {
                                ui.selectable_value(
                                    &mut editor.owner,
                                    Some(person.clone()),
                                    person,
                                );
                            }
                        });
                });
                ui.add_space(SPACE_3);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Folder")
                            .font(fonts::medium(11.0))
                            .color(tokens.text_muted),
                    );
                    ui.add(
                        TextEdit::singleline(&mut editor.folder)
                            .font(fonts::regular(12.5))
                            .hint_text("Company OKRs")
                            .desired_width(180.0)
                            .margin(Margin::symmetric(10, 7))
                            .id_salt("goal-folder"),
                    )
                    .accessible_name("Goal folder");
                });
            });
            ui.add_space(SPACE_2);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Parent goal")
                        .font(fonts::medium(11.0))
                        .color(tokens.text_muted),
                );
                let parent_label = editor
                    .parent
                    .as_ref()
                    .and_then(|id| goals.iter().find(|goal| &goal.id == id))
                    .map(|goal| goal.name.clone())
                    .unwrap_or_else(|| "No parent".to_owned());
                let parent_button =
                    widgets::button(ui, tokens, &parent_label, ButtonStyle::Secondary, false);
                egui::Popup::menu(&parent_button).show(|ui| {
                    ui.set_min_width(200.0);
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Trophy,
                        "No parent",
                        tokens.text_muted,
                        editor.parent.is_none(),
                    )
                    .clicked()
                    {
                        editor.parent = None;
                        ui.close();
                    }
                    for goal in &goals {
                        if Some(&goal.id) == editor.id.as_ref() {
                            continue;
                        }
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Trophy,
                            &goal.name,
                            tokens.text,
                            editor.parent.as_deref() == Some(goal.id.as_str()),
                        )
                        .clicked()
                        {
                            editor.parent = Some(goal.id.clone());
                            ui.close();
                        }
                    }
                });
            });
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Start date")
                            .font(fonts::medium(11.0))
                            .color(tokens.text_muted),
                    );
                    ui.add(
                        TextEdit::singleline(&mut editor.start_text)
                            .font(fonts::regular(12.5))
                            .hint_text("YYYY-MM-DD")
                            .desired_width(140.0)
                            .margin(Margin::symmetric(10, 7))
                            .id_salt("goal-start"),
                    );
                });
                ui.add_space(SPACE_3);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Due date")
                            .font(fonts::medium(11.0))
                            .color(tokens.text_muted),
                    );
                    ui.add(
                        TextEdit::singleline(&mut editor.due_text)
                            .font(fonts::regular(12.5))
                            .hint_text("YYYY-MM-DD")
                            .desired_width(140.0)
                            .margin(Margin::symmetric(10, 7))
                            .id_salt("goal-due"),
                    );
                });
            });
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Targets")
                        .font(fonts::medium(11.0))
                        .color(tokens.text_muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, tokens, "Add target", ButtonStyle::Ghost, false)
                        .clicked()
                    {
                        add_target = true;
                    }
                });
            });
            ui.add_space(SPACE_1);
            if editor.targets.is_empty() {
                ui.label(
                    RichText::new("Add one or more measurable targets.")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            }
            for (index, target) in editor.targets.iter_mut().enumerate() {
                Frame::NONE
                    .fill(tokens.panel_alt)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut target.name)
                                    .font(fonts::regular(12.0))
                                    .hint_text("Target name")
                                    .desired_width(180.0)
                                    .margin(Margin::symmetric(8, 6))
                                    .id_salt(("goal-target-name", index)),
                            )
                            .accessible_name("Target name");
                            let kind_button = widgets::button(
                                ui,
                                tokens,
                                target.kind.label(),
                                ButtonStyle::Secondary,
                                false,
                            );
                            egui::Popup::menu(&kind_button).show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                for kind in [
                                    maham_engine::GoalTargetKind::Number,
                                    maham_engine::GoalTargetKind::Currency,
                                    maham_engine::GoalTargetKind::Boolean,
                                    maham_engine::GoalTargetKind::Tasks,
                                ] {
                                    if widgets::menu_item_selected(
                                        ui,
                                        tokens,
                                        Icon::Chart,
                                        kind.label(),
                                        tokens.text,
                                        target.kind == kind,
                                    )
                                    .clicked()
                                    {
                                        target.kind = kind;
                                        ui.close();
                                    }
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button_sized(
                                    ui,
                                    tokens,
                                    Icon::Trash,
                                    "Remove target",
                                    false,
                                    22.0,
                                )
                                .clicked()
                                {
                                    remove_target = Some(index);
                                }
                            });
                        });
                        ui.add_space(4.0);
                        match target.kind {
                            maham_engine::GoalTargetKind::Number
                            | maham_engine::GoalTargetKind::Currency => {
                                ui.horizontal(|ui| {
                                    if target.kind == maham_engine::GoalTargetKind::Currency {
                                        ui.label(
                                            RichText::new(self.prefs.formats().currency.symbol())
                                                .font(fonts::medium(11.0))
                                                .color(tokens.text_faint),
                                        );
                                    }
                                    ui.label(
                                        RichText::new("Goal")
                                            .font(fonts::regular(10.0))
                                            .color(tokens.text_faint),
                                    );
                                    ui.add(
                                        TextEdit::singleline(&mut target.target)
                                            .font(fonts::regular(12.0))
                                            .desired_width(64.0)
                                            .margin(Margin::symmetric(6, 5))
                                            .id_salt(("goal-target-value", index)),
                                    )
                                    .accessible_name("Target value");
                                    ui.label(
                                        RichText::new("Current")
                                            .font(fonts::regular(10.0))
                                            .color(tokens.text_faint),
                                    );
                                    ui.add(
                                        TextEdit::singleline(&mut target.current)
                                            .font(fonts::regular(12.0))
                                            .desired_width(64.0)
                                            .margin(Margin::symmetric(6, 5))
                                            .id_salt(("goal-target-current", index)),
                                    )
                                    .accessible_name("Current value");
                                });
                            }
                            maham_engine::GoalTargetKind::Boolean => {
                                let mut done = matches!(
                                    target.current.trim().to_ascii_lowercase().as_str(),
                                    "1" | "true" | "done" | "yes"
                                );
                                if ui.checkbox(&mut done, "Completed").changed() {
                                    target.current = if done { "1" } else { "0" }.to_owned();
                                }
                            }
                            maham_engine::GoalTargetKind::Tasks => {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Track")
                                            .font(fonts::regular(10.0))
                                            .color(tokens.text_faint),
                                    );
                                    let selected_list = target
                                        .linked_list
                                        .as_deref()
                                        .map(maham_engine::list_name)
                                        .unwrap_or("All tasks");
                                    let list_button = widgets::button(
                                        ui,
                                        tokens,
                                        selected_list,
                                        ButtonStyle::Secondary,
                                        false,
                                    );
                                    egui::Popup::menu(&list_button).show(|ui| {
                                        widgets::menu_ui(ui, tokens);
                                        if widgets::menu_item_selected(
                                            ui,
                                            tokens,
                                            Icon::List,
                                            "All tasks",
                                            tokens.text,
                                            target.linked_list.is_none(),
                                        )
                                        .clicked()
                                        {
                                            target.linked_list = None;
                                            ui.close();
                                        }
                                        for (key, _) in &lists {
                                            if widgets::menu_item_selected(
                                                ui,
                                                tokens,
                                                Icon::List,
                                                maham_engine::list_name(key),
                                                tokens.text,
                                                target.linked_list.as_deref() == Some(key.as_str()),
                                            )
                                            .clicked()
                                            {
                                                target.linked_list = Some(key.clone());
                                                ui.close();
                                            }
                                        }
                                    });
                                    let matching: Vec<&Task> = tasks
                                        .iter()
                                        .filter(|task| !task.archived)
                                        .filter(|task| {
                                            target.linked_list.as_deref().is_none_or(|list| {
                                                task.list.as_deref() == Some(list)
                                            })
                                        })
                                        .collect();
                                    let done =
                                        matching.iter().filter(|task| task.is_done()).count();
                                    ui.label(
                                        RichText::new(format!(
                                            "{done} of {} complete",
                                            matching.len()
                                        ))
                                        .font(fonts::regular(10.5))
                                        .color(tokens.text_muted),
                                    );
                                });
                            }
                        }
                    });
                ui.add_space(4.0);
            }
            if let Some(error) = &editor.error {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(error)
                        .font(fonts::regular(11.0))
                        .color(tokens.danger),
                );
            }
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
                if widgets::button(
                    ui,
                    tokens,
                    if editor.id.is_some() {
                        "Save"
                    } else {
                        "Create goal"
                    },
                    ButtonStyle::Primary,
                    false,
                )
                .clicked()
                {
                    save = true;
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    close = true;
                }
            });
        });

        if add_target {
            editor.targets.push(GoalTargetDraft {
                target: "100".to_owned(),
                current: "0".to_owned(),
                ..Default::default()
            });
            self.goal_editor = Some(editor);
            return;
        }
        if let Some(index) = remove_target {
            if index < editor.targets.len() {
                editor.targets.remove(index);
            }
            self.goal_editor = Some(editor);
            return;
        }
        if close {
            self.goal_editor = None;
            return;
        }
        if save {
            let was_new = editor.id.is_none();
            match self.save_goal_editor(&mut editor) {
                Ok(()) => {
                    self.goal_editor = None;
                    self.toast.success(if was_new {
                        "Goal created"
                    } else {
                        "Goal updated"
                    });
                }
                Err(err) => {
                    editor.error = Some(err);
                    self.goal_editor = Some(editor);
                }
            }
        } else {
            self.goal_editor = Some(editor);
        }
    }

    fn save_goal_editor(&mut self, editor: &mut GoalEditor) -> Result<(), String> {
        let name = editor.name.trim().to_owned();
        if name.is_empty() {
            return Err("A goal needs a name".to_owned());
        }
        let due_date = if editor.due_text.trim().is_empty() {
            Some(None)
        } else {
            chrono::NaiveDate::parse_from_str(editor.due_text.trim(), "%Y-%m-%d")
                .map(|date| Some(Some(date)))
                .map_err(|_| "Use YYYY-MM-DD for the due date".to_owned())?
        };
        let start_date = if editor.start_text.trim().is_empty() {
            Some(None)
        } else {
            chrono::NaiveDate::parse_from_str(editor.start_text.trim(), "%Y-%m-%d")
                .map(|date| Some(Some(date)))
                .map_err(|_| "Use YYYY-MM-DD for the start date".to_owned())?
        };
        let folder =
            Some((!editor.folder.trim().is_empty()).then(|| editor.folder.trim().to_owned()));
        let goal_id = if let Some(id) = &editor.id {
            self.engine
                .execute(Command::UpdateGoal {
                    id: id.clone(),
                    patch: maham_engine::GoalPatch {
                        name: Some(name),
                        description: Some(editor.description.trim().to_owned()),
                        owner: Some(editor.owner.clone()),
                        folder,
                        parent: Some(editor.parent.clone()),
                        start_date,
                        due_date,
                        archived: None,
                    },
                })
                .map_err(|err| err.to_string())?;
            id.clone()
        } else {
            let outcome = self
                .engine
                .execute(Command::CreateGoal { name: name.clone() })
                .map_err(|err| err.to_string())?;
            let id = outcome
                .goal
                .ok_or_else(|| "Goal was not created".to_owned())?;
            editor.id = Some(id.clone());
            self.engine
                .execute(Command::UpdateGoal {
                    id: id.clone(),
                    patch: maham_engine::GoalPatch {
                        description: Some(editor.description.trim().to_owned()),
                        owner: Some(editor.owner.clone()),
                        folder,
                        parent: Some(editor.parent.clone()),
                        start_date,
                        due_date,
                        ..Default::default()
                    },
                })
                .map_err(|err| err.to_string())?;
            id
        };

        let existing = self.engine.goal(&goal_id).cloned();
        let mut targets = Vec::new();
        for draft in &editor.targets {
            let target_name = draft.name.trim();
            if target_name.is_empty() {
                continue;
            }
            let mut target = draft
                .id
                .as_ref()
                .and_then(|id| {
                    existing
                        .as_ref()
                        .and_then(|goal| goal.targets.iter().find(|target| &target.id == id))
                })
                .cloned()
                .unwrap_or_else(|| maham_engine::GoalTarget::new(target_name.to_owned(), 100.0));
            match draft.kind {
                maham_engine::GoalTargetKind::Tasks => {
                    target.target = target.target.max(1.0);
                }
                maham_engine::GoalTargetKind::Boolean => {
                    let done = matches!(
                        draft.current.trim().to_ascii_lowercase().as_str(),
                        "1" | "true" | "done" | "yes" | "complete" | "completed"
                    );
                    target.target = 1.0;
                    target.current = if done { 1.0 } else { 0.0 };
                }
                maham_engine::GoalTargetKind::Number | maham_engine::GoalTargetKind::Currency => {
                    let target_value = draft
                        .target
                        .trim()
                        .parse::<f64>()
                        .map_err(|_| format!("Target '{target_name}' needs a number"))?
                        .max(1.0);
                    let current = draft
                        .current
                        .trim()
                        .parse::<f64>()
                        .map_err(|_| format!("Current value for '{target_name}' needs a number"))?
                        .max(0.0);
                    target.target = target_value;
                    target.current = current;
                }
            }
            target.name = target_name.to_owned();
            target.kind = draft.kind;
            target.linked_list = draft.linked_list.clone();
            targets.push(target);
        }
        self.engine
            .execute(Command::SetGoalTargets {
                goal: goal_id,
                targets,
            })
            .map_err(|err| err.to_string())?;
        Ok(())
    }

    fn open_docs(&mut self) {
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = true;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SelectTask { key: None });
        if self.selected_doc.is_none() {
            if let Some(doc) = self.engine.docs().first() {
                let id = doc.id.clone();
                self.select_doc(&id);
            }
        }
    }

    fn select_doc(&mut self, id: &str) {
        self.save_doc();
        let Some(doc) = self.engine.doc(id).cloned() else {
            return;
        };
        self.reveal_doc_parents(&doc);
        self.selected_doc = Some(doc.id);
        self.doc_title = doc.title;
        self.doc_body = doc.body;
        self.doc_dirty = false;
        self.doc_preview = false;
        self.doc_selection = None;
        self.doc_last_edit = None;
        self.doc_body_focus = false;
    }

    /// Expands the collapsed ancestors of a Doc so selecting it makes the row
    /// visible in the tree.
    fn reveal_doc_parents(&mut self, doc: &maham_engine::Doc) {
        let mut ancestor = doc.parent.clone();
        let mut seen = HashSet::new();
        while let Some(id) = ancestor {
            if !seen.insert(id.clone()) {
                break;
            }
            self.collapsed_docs.remove(&id);
            ancestor = self
                .engine
                .doc(&id)
                .and_then(|parent| parent.parent.clone());
        }
    }

    /// Creates a Doc page, optionally nested under `parent`, and opens it with
    /// the title field focused so the placeholder can be replaced immediately.
    fn create_doc_page(&mut self, parent: Option<String>) {
        match self.engine.execute(Command::CreateDoc {
            title: "Untitled Doc".to_owned(),
            parent: parent.clone(),
        }) {
            Ok(outcome) => {
                let Some(id) = outcome.doc else {
                    return;
                };
                if let Some(parent) = parent.as_deref() {
                    self.collapsed_docs.remove(parent);
                }
                self.select_doc(&id);
                self.doc_title_focus = true;
            }
            Err(err) => self.toast.error(format!("Could not create Doc: {err}")),
        }
    }

    /// Root-to-leaf trail for the selected Doc, ignoring unknown or cyclic
    /// parents. The current title comes from the editor so the crumb follows
    /// unsaved typing.
    fn doc_trail(&self) -> Vec<(String, String)> {
        let Some(id) = self.selected_doc.as_deref() else {
            return Vec::new();
        };
        let mut trail = Vec::new();
        let mut current = id.to_owned();
        let mut seen = HashSet::new();
        while seen.insert(current.clone()) {
            let Some(doc) = self.engine.doc(&current) else {
                break;
            };
            trail.push((doc.id.clone(), doc.title.clone()));
            match doc
                .parent
                .clone()
                .filter(|parent| self.engine.doc(parent).is_some())
            {
                Some(parent) => current = parent,
                None => break,
            }
        }
        trail.reverse();
        if let Some((_, title)) = trail.last_mut() {
            let edited = self.doc_title.trim();
            *title = if edited.is_empty() {
                "Untitled Doc".to_owned()
            } else {
                edited.to_owned()
            };
        }
        trail
    }

    fn save_doc(&mut self) {
        if !self.doc_dirty {
            return;
        }
        let Some(id) = self.selected_doc.clone() else {
            return;
        };
        let title = self.doc_title.trim().to_owned();
        if title.is_empty() {
            self.toast.error("A Doc title cannot be empty");
            return;
        }
        let patch = maham_engine::DocPatch {
            title: Some(title),
            body: Some(self.doc_body.clone()),
            ..Default::default()
        };
        match self.engine.execute(Command::UpdateDoc { id, patch }) {
            Ok(_) => {
                self.doc_dirty = false;
                self.doc_last_edit = None;
            }
            Err(err) => self.toast.error(format!("Could not save Doc: {err}")),
        }
    }

    fn apply_doc_format(&mut self, ctx: &egui::Context, action: FormatAction) {
        let Some(id) = self.doc_body_id else {
            return;
        };
        let selection = self.doc_selection;
        let (body, (start, end)) = crate::docs_format::apply(&self.doc_body, selection, action);
        self.doc_body = body;
        self.doc_selection = Some((start, end));
        self.doc_dirty = true;
        self.doc_last_edit = Some(Instant::now());
        if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(start),
                    egui::text::CCursor::new(end),
                )));
            state.store(ctx, id);
        }
        self.doc_body_focus = true;
    }

    fn show_docs(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let mut doc_format_action: Option<FormatAction> = None;
        let docs: Vec<(String, String, bool, Option<String>)> = self
            .engine
            .docs()
            .iter()
            .map(|doc| {
                (
                    doc.id.clone(),
                    doc.title.clone(),
                    doc.favorite,
                    doc.parent.clone(),
                )
            })
            .collect();
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Docs")
                        .font(fonts::semibold(20.0))
                        .color(tokens.text),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(format!(
                        "{} page{}",
                        docs.len(),
                        if docs.len() == 1 { "" } else { "s" }
                    ))
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, tokens, "New Doc", ButtonStyle::Primary, false).clicked() {
                    self.create_doc_page(None);
                }
            });
        });
        ui.add_space(12.0);

        let width = ui.available_width();
        let tree_width = 250.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(tree_width, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(tree_width - 10.0);
                    Frame::NONE
                        .fill(tokens.panel_alt)
                        .stroke(Stroke::new(1.0, tokens.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(tree_width - 26.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.doc_search)
                                    .hint_text("Search Docs")
                                    .font(fonts::regular(12.0))
                                    .desired_width(f32::INFINITY)
                                    .id_salt("docs-search"),
                            )
                            .accessible_name("Search Docs");
                            ui.add_space(6.0);
                            egui::ScrollArea::vertical()
                                .id_salt("docs-tree")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let query = self.doc_search.trim().to_lowercase();
                                    let rows = {
                                        let no_collapsed = HashSet::new();
                                        let collapsed = if query.is_empty() {
                                            &self.collapsed_docs
                                        } else {
                                            &no_collapsed
                                        };
                                        doc_tree_rows(&docs, collapsed)
                                    };
                                    let mut chosen = None;
                                    let mut child_parent = None;
                                    for row in &rows {
                                        let DocTreeRow {
                                            id,
                                            title,
                                            favorite,
                                            depth,
                                            has_children,
                                        } = row;
                                        if !query.is_empty()
                                            && !title.to_lowercase().contains(&query)
                                        {
                                            continue;
                                        }
                                        let collapsed_here = self.collapsed_docs.contains(id);
                                        let selected =
                                            self.selected_doc.as_deref() == Some(id.as_str());
                                        let (rect, response) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), 28.0),
                                            Sense::click(),
                                        );
                                        response.widget_info(|| {
                                            egui::WidgetInfo::selected(
                                                egui::Role::Button,
                                                true,
                                                selected,
                                                title,
                                            )
                                        });
                                        if selected || response.hovered() {
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::same(5),
                                                if selected {
                                                    tokens.pill
                                                } else {
                                                    tokens.panel_hover
                                                },
                                            );
                                        }
                                        let indent = 8.0 + *depth as f32 * 14.0;
                                        let mut toggle = false;
                                        if *has_children {
                                            let caret_rect = Rect::from_center_size(
                                                egui::pos2(
                                                    rect.left() + indent + 7.0,
                                                    rect.center().y,
                                                ),
                                                egui::vec2(16.0, 16.0),
                                            );
                                            let caret = ui.interact(
                                                caret_rect,
                                                ui.make_persistent_id(("doc-caret", id)),
                                                Sense::click(),
                                            );
                                            let caret_label = if collapsed_here {
                                                format!("Expand {title}")
                                            } else {
                                                format!("Collapse {title}")
                                            };
                                            caret.widget_info(|| {
                                                egui::WidgetInfo::labeled(
                                                    egui::Role::Button,
                                                    true,
                                                    &caret_label,
                                                )
                                            });
                                            widgets::paint_icon(
                                                ui.painter(),
                                                Rect::from_center_size(
                                                    caret_rect.center(),
                                                    egui::vec2(12.0, 12.0),
                                                ),
                                                if collapsed_here {
                                                    Icon::ChevronRight
                                                } else {
                                                    Icon::ChevronDown
                                                },
                                                if response.hovered() || caret.hovered() {
                                                    tokens.text_muted
                                                } else {
                                                    tokens.text_faint
                                                },
                                                Color32::TRANSPARENT,
                                            );
                                            toggle = caret.on_hover_text(caret_label).clicked();
                                        }
                                        widgets::paint_icon(
                                            ui.painter(),
                                            Rect::from_center_size(
                                                egui::pos2(
                                                    rect.left() + indent + 22.0,
                                                    rect.center().y,
                                                ),
                                                egui::vec2(13.0, 13.0),
                                            ),
                                            Icon::Doc,
                                            tokens.text_muted,
                                            Color32::TRANSPARENT,
                                        );
                                        let text_left = rect.left() + indent + 32.0;
                                        let text_width = (rect.right() - text_left - 52.0).max(0.0);
                                        let galley = ui.painter().layout(
                                            title.clone(),
                                            if selected {
                                                fonts::medium(12.5)
                                            } else {
                                                fonts::regular(12.5)
                                            },
                                            tokens.text,
                                            text_width,
                                        );
                                        let text_rect = Rect::from_min_max(
                                            egui::pos2(text_left, rect.top()),
                                            egui::pos2(text_left + text_width, rect.bottom()),
                                        );
                                        ui.painter().with_clip_rect(text_rect).galley(
                                            egui::pos2(
                                                text_left,
                                                rect.center().y - galley.size().y / 2.0,
                                            ),
                                            galley,
                                            tokens.text,
                                        );
                                        let show_actions = selected || response.hovered();
                                        let plus_rect = Rect::from_center_size(
                                            egui::pos2(rect.right() - 32.0, rect.center().y),
                                            egui::vec2(18.0, 18.0),
                                        );
                                        let plus = ui.interact(
                                            plus_rect,
                                            ui.make_persistent_id(("doc-new-child", id)),
                                            Sense::click(),
                                        );
                                        let plus_label = format!("New child page of {title}");
                                        plus.widget_info(|| {
                                            egui::WidgetInfo::labeled(
                                                egui::Role::Button,
                                                true,
                                                &plus_label,
                                            )
                                        });
                                        if show_actions || plus.hovered() {
                                            widgets::paint_icon(
                                                ui.painter(),
                                                Rect::from_center_size(
                                                    plus_rect.center(),
                                                    egui::vec2(12.0, 12.0),
                                                ),
                                                Icon::Plus,
                                                if plus.hovered() {
                                                    tokens.text
                                                } else {
                                                    tokens.text_faint
                                                },
                                                Color32::TRANSPARENT,
                                            );
                                        }
                                        let plus_clicked =
                                            plus.on_hover_text("New child page").clicked();
                                        let star_rect = Rect::from_center_size(
                                            egui::pos2(rect.right() - 12.0, rect.center().y),
                                            egui::vec2(18.0, 18.0),
                                        );
                                        let star = ui.interact(
                                            star_rect,
                                            ui.make_persistent_id(("doc-favorite", id)),
                                            Sense::click(),
                                        );
                                        let label = if *favorite {
                                            "Remove doc from Favorites"
                                        } else {
                                            "Add doc to Favorites"
                                        };
                                        star.widget_info(|| {
                                            egui::WidgetInfo::labeled(
                                                egui::Role::Button,
                                                true,
                                                label,
                                            )
                                        });
                                        if *favorite || show_actions || star.hovered() {
                                            widgets::paint_icon(
                                                ui.painter(),
                                                Rect::from_center_size(
                                                    star_rect.center(),
                                                    egui::vec2(11.0, 11.0),
                                                ),
                                                Icon::Star,
                                                if *favorite || star.hovered() {
                                                    tokens.warning
                                                } else {
                                                    tokens.text_faint
                                                },
                                                Color32::TRANSPARENT,
                                            );
                                        }
                                        if star.on_hover_text(label).clicked() {
                                            if let Err(err) =
                                                self.engine.execute(Command::UpdateDoc {
                                                    id: id.clone(),
                                                    patch: maham_engine::DocPatch {
                                                        favorite: Some(!*favorite),
                                                        ..Default::default()
                                                    },
                                                })
                                            {
                                                self.toast.error(format!(
                                                    "Could not update doc favorite: {err}"
                                                ));
                                            }
                                            continue;
                                        }
                                        if toggle {
                                            if collapsed_here {
                                                self.collapsed_docs.remove(id);
                                            } else {
                                                self.collapsed_docs.insert(id.clone());
                                            }
                                            continue;
                                        }
                                        if plus_clicked {
                                            child_parent = Some(id.clone());
                                            continue;
                                        }
                                        let mut menu_child = false;
                                        response.context_menu(|ui| {
                                            widgets::menu_ui(ui, tokens);
                                            if widgets::menu_item(
                                                ui,
                                                tokens,
                                                Icon::Plus,
                                                "New child page",
                                                tokens.text_muted,
                                            )
                                            .clicked()
                                            {
                                                menu_child = true;
                                                ui.close();
                                            }
                                        });
                                        if menu_child {
                                            child_parent = Some(id.clone());
                                            continue;
                                        }
                                        if response.clicked() {
                                            chosen = Some(id.clone());
                                        }
                                    }
                                    if let Some(id) = chosen {
                                        self.select_doc(&id);
                                    }
                                    if let Some(parent) = child_parent {
                                        self.create_doc_page(Some(parent));
                                    }
                                });
                        });
                },
            );
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(
                egui::vec2(width - tree_width - 12.0, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    if self.selected_doc.is_none() {
                        Frame::NONE
                            .fill(tokens.card)
                            .stroke(Stroke::new(1.0, tokens.border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(28))
                            .show(ui, |ui| {
                                ui.set_min_height(280.0);
                                ui.vertical_centered(|ui| {
                                    ui.add_space(30.0);
                                    home_icon(ui, tokens, Icon::Doc, 38.0);
                                    ui.add_space(12.0);
                                    ui.label(
                                        RichText::new("Create your first Doc")
                                            .font(fonts::semibold(15.0))
                                            .color(tokens.text),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(
                                            "Docs are stored as Markdown in tasks/.maham-docs.",
                                        )
                                        .font(fonts::regular(11.5))
                                        .color(tokens.text_faint),
                                    );
                                });
                            });
                        return;
                    }

                    Frame::NONE
                        .fill(tokens.card)
                        .stroke(Stroke::new(1.0, tokens.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(18))
                        .show(ui, |ui| {
                            ui.set_width((width - tree_width - 12.0) - 38.0);
                            let trail = self.doc_trail();
                            if trail.len() > 1 {
                                let mut trail_target = None;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for (index, (id, title)) in trail.iter().enumerate() {
                                        if index > 0 {
                                            ui.label(
                                                RichText::new("/")
                                                    .font(fonts::regular(11.0))
                                                    .color(tokens.text_faint),
                                            );
                                        }
                                        if index + 1 == trail.len() {
                                            ui.label(
                                                RichText::new(title)
                                                    .font(fonts::medium(11.5))
                                                    .color(tokens.text_muted),
                                            );
                                        } else {
                                            let response = ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new(title)
                                                            .font(fonts::regular(11.5))
                                                            .color(tokens.text_faint),
                                                    )
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_cursor(CursorIcon::PointingHand);
                                            response.widget_info(|| {
                                                egui::WidgetInfo::labeled(
                                                    egui::Role::Link,
                                                    true,
                                                    format!("Open {title}"),
                                                )
                                            });
                                            if response.clicked() {
                                                trail_target = Some(id.clone());
                                            }
                                        }
                                    }
                                });
                                if let Some(id) = trail_target {
                                    self.select_doc(&id);
                                }
                                ui.add_space(2.0);
                            }
                            ui.horizontal(|ui| {
                                let title_response = ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.doc_title)
                                            .font(fonts::semibold(22.0))
                                            .text_color(tokens.text)
                                            .frame(Frame::NONE)
                                            .hint_text("Untitled Doc")
                                            .desired_width(ui.available_width() - 130.0)
                                            .id_salt("doc-title"),
                                    )
                                    .accessible_name("Doc title");
                                if self.doc_title_focus {
                                    title_response.request_focus();
                                    self.doc_title_focus = false;
                                }
                                if title_response.changed() {
                                    self.doc_dirty = true;
                                    self.doc_last_edit = Some(Instant::now());
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::button(
                                        ui,
                                        tokens,
                                        if self.doc_dirty { "Save" } else { "Saved" },
                                        if self.doc_dirty {
                                            ButtonStyle::Primary
                                        } else {
                                            ButtonStyle::Ghost
                                        },
                                        self.doc_dirty,
                                    )
                                    .clicked()
                                    {
                                        self.save_doc();
                                    }
                                    if widgets::button(
                                        ui,
                                        tokens,
                                        "Delete",
                                        ButtonStyle::Ghost,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        if let Some(id) = self.selected_doc.clone() {
                                            match self.engine.execute(Command::DeleteDoc { id }) {
                                                Ok(_) => {
                                                    self.selected_doc = None;
                                                    self.doc_title.clear();
                                                    self.doc_body.clear();
                                                    self.doc_dirty = false;
                                                    if let Some(doc) = self.engine.docs().first() {
                                                        let id = doc.id.clone();
                                                        self.select_doc(&id);
                                                    }
                                                }
                                                Err(err) => self
                                                    .toast
                                                    .error(format!("Could not delete Doc: {err}")),
                                            }
                                        }
                                    }
                                });
                            });
                            ui.add_space(8.0);
                            widgets::divider(ui, tokens);
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if self.doc_preview {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} words",
                                            self.doc_body.split_whitespace().count()
                                        ))
                                        .font(fonts::regular(10.5))
                                        .color(tokens.text_faint),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if widgets::button(
                                            ui,
                                            tokens,
                                            "Edit",
                                            ButtonStyle::Ghost,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            self.doc_preview = false;
                                        }
                                    });
                                } else {
                                    for (label, tooltip, action) in [
                                        ("B", "Bold", FormatAction::Bold),
                                        ("I", "Italic", FormatAction::Italic),
                                        ("U", "Underline", FormatAction::Underline),
                                        ("S", "Strikethrough", FormatAction::Strike),
                                        ("`", "Inline code", FormatAction::InlineCode),
                                        ("H1", "Heading 1", FormatAction::Heading(1)),
                                        ("H2", "Heading 2", FormatAction::Heading(2)),
                                        ("•", "Bulleted list", FormatAction::Bullet),
                                        ("1.", "Numbered list", FormatAction::Numbered),
                                        ("❝", "Quote", FormatAction::Quote),
                                        ("{}", "Code block", FormatAction::CodeBlock),
                                        ("☑", "Checklist", FormatAction::Checklist),
                                        ("—", "Divider", FormatAction::Divider),
                                        ("Link", "Link", FormatAction::Link),
                                    ] {
                                        if doc_tool(ui, tokens, label, tooltip).clicked() {
                                            doc_format_action = Some(action);
                                        }
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if widgets::button(
                                            ui,
                                            tokens,
                                            "Preview",
                                            ButtonStyle::Ghost,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            self.doc_preview = true;
                                        }
                                        ui.label(
                                            RichText::new(format!(
                                                "{} words",
                                                self.doc_body.split_whitespace().count()
                                            ))
                                            .font(fonts::regular(10.5))
                                            .color(tokens.text_faint),
                                        );
                                    });
                                }
                            });
                            if let Some(action) = doc_format_action {
                                self.apply_doc_format(ui.ctx(), action);
                            }
                            ui.add_space(6.0);
                            egui::ScrollArea::vertical()
                                .id_salt("doc-body-scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if self.doc_preview {
                                        crate::docs_format::render(ui, tokens, &self.doc_body);
                                    } else {
                                        let response = ui
                                            .add(
                                                egui::TextEdit::multiline(&mut self.doc_body)
                                                    .font(fonts::regular(13.0))
                                                    .text_color(tokens.text_muted)
                                                    .frame(Frame::NONE)
                                                    .desired_width(f32::INFINITY)
                                                    .desired_rows(24)
                                                    .hint_text("Write in Markdown…")
                                                    .id_salt("doc-body"),
                                            )
                                            .accessible_name("Doc body");
                                        if self.doc_body_focus {
                                            response.request_focus();
                                            self.doc_body_focus = false;
                                        }
                                        self.doc_body_id = Some(response.id);
                                        self.doc_selection =
                                            egui::TextEdit::load_state(ui.ctx(), response.id)
                                                .and_then(|state| state.cursor.char_range())
                                                .map(|range| {
                                                    (range.primary.index.0, range.secondary.index.0)
                                                });
                                        if response.changed() {
                                            self.doc_dirty = true;
                                            self.doc_last_edit = Some(Instant::now());
                                        }
                                    }
                                });
                        });
                },
            );
        });
        if self.doc_dirty
            && self
                .doc_last_edit
                .is_some_and(|edited| edited.elapsed() >= Duration::from_millis(700))
        {
            self.save_doc();
        }
        if self.doc_dirty {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
    }

    fn open_dashboard(&mut self) {
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = true;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self.engine.execute(Command::SetListFilter {
            list: ListFilter::Any,
        });
        let _ = self.engine.execute(Command::SelectTask { key: None });
    }

    fn show_dashboard(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let all_task_count = self.engine.tasks().len();
        let filters = self.dashboard_filters.clone();
        let tasks: Vec<Task> = self
            .engine
            .tasks()
            .iter()
            .filter(|task| filters.matches(task))
            .cloned()
            .collect();
        let today = self.engine.today();
        let cards: Vec<String> = self
            .prefs
            .dashboard_cards
            .iter()
            .filter(|card| DASHBOARD_CARD_DEFS.iter().any(|(id, _, _)| id == card))
            .cloned()
            .collect();

        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Dashboards")
                        .font(fonts::semibold(20.0))
                        .color(tokens.text),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(if filters.is_empty() {
                        format!(
                            "Workspace overview · {} live task{}",
                            tasks.len(),
                            if tasks.len() == 1 { "" } else { "s" }
                        )
                    } else {
                        format!(
                            "{} of {} tasks match the dashboard filters",
                            tasks.len(),
                            all_task_count
                        )
                    })
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, tokens, "Manage cards", ButtonStyle::Secondary, false)
                    .clicked()
                {
                    self.dashboard_cards_open = true;
                }
                let templates = widgets::button(ui, tokens, "Templates", ButtonStyle::Ghost, false);
                egui::Popup::menu(&templates).show(|ui| {
                    ui.set_min_width(200.0);
                    widgets::menu_ui(ui, tokens);
                    ui.label(
                        RichText::new("Dashboard templates")
                            .font(fonts::medium(10.5))
                            .color(tokens.text_faint),
                    );
                    ui.add_space(2.0);
                    for (name, cards) in DASHBOARD_TEMPLATES {
                        if widgets::menu_item(ui, tokens, Icon::Chart, name, tokens.text).clicked()
                        {
                            self.prefs.dashboard_cards =
                                cards.iter().map(|card| (*card).to_owned()).collect();
                            ui.close();
                        }
                    }
                });
                let export = widgets::button(ui, tokens, "Export", ButtonStyle::Ghost, false);
                egui::Popup::menu(&export).show(|ui| {
                    ui.set_min_width(180.0);
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item(ui, tokens, Icon::Doc, "Copy CSV", tokens.text)
                        .clicked()
                    {
                        let mut csv =
                            String::from("Key,Title,Status,Priority,Assignee,Due date,List\n");
                        for task in &tasks {
                            let assignee = task.assignees.join("; ");
                            let due = task
                                .due_date
                                .map(|date| date.format("%Y-%m-%d").to_string())
                                .unwrap_or_default();
                            let list = task
                                .list
                                .as_deref()
                                .map(maham_engine::list_name)
                                .unwrap_or("Inbox");
                            csv.push_str(&format!(
                                "{},{},{},{},{},{},{}\n",
                                csv_field(task.key().as_str()),
                                csv_field(&task.title),
                                csv_field(&task.status_name),
                                csv_field(task.priority.label()),
                                csv_field(&assignee),
                                csv_field(&due),
                                csv_field(list),
                            ));
                        }
                        ui.ctx().copy_text(csv);
                        self.toast.success(format!(
                            "Copied {} task{} as CSV",
                            tasks.len(),
                            if tasks.len() == 1 { "" } else { "s" }
                        ));
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::ExternalLink,
                        "Copy HTML snapshot",
                        tokens.text,
                    )
                    .clicked()
                    {
                        let mut html = String::from(
                            "<!doctype html><html><head><meta charset=\"utf-8\">\
                             <title>Maham dashboard</title></head>\
                             <body style=\"font-family:system-ui,sans-serif;background:#1e1e1e;color:#eee;padding:24px\">\
                             <h1 style=\"font-size:20px\">Maham dashboard</h1>\
                             <table style=\"border-collapse:collapse;width:100%;font-size:13px\">\
                             <thead><tr>\
                             <th style=\"text-align:left;padding:8px;border-bottom:1px solid #444\">Task</th>\
                             <th style=\"text-align:left;padding:8px;border-bottom:1px solid #444\">Status</th>\
                             <th style=\"text-align:left;padding:8px;border-bottom:1px solid #444\">Priority</th>\
                             <th style=\"text-align:left;padding:8px;border-bottom:1px solid #444\">Assignee</th>\
                             <th style=\"text-align:left;padding:8px;border-bottom:1px solid #444\">Due</th>\
                             <th style=\"text-align:left;padding:8px;border-bottom:1px solid #444\">List</th>\
                             </tr></thead><tbody>",
                        );
                        for task in &tasks {
                            let assignee = task.assignees.join(", ");
                            let due = task
                                .due_date
                                .map(|date| date.format("%Y-%m-%d").to_string())
                                .unwrap_or_default();
                            let list = task
                                .list
                                .as_deref()
                                .map(maham_engine::list_name)
                                .unwrap_or("Inbox");
                            html.push_str(&format!(
                                "<tr><td style=\"padding:8px;border-bottom:1px solid #333\">{}</td>\
                                 <td style=\"padding:8px;border-bottom:1px solid #333\">{}</td>\
                                 <td style=\"padding:8px;border-bottom:1px solid #333\">{}</td>\
                                 <td style=\"padding:8px;border-bottom:1px solid #333\">{}</td>\
                                 <td style=\"padding:8px;border-bottom:1px solid #333\">{}</td>\
                                 <td style=\"padding:8px;border-bottom:1px solid #333\">{}</td></tr>",
                                html_escape(&task.title),
                                html_escape(&task.status_name),
                                html_escape(task.priority.label()),
                                html_escape(&assignee),
                                html_escape(&due),
                                html_escape(list),
                            ));
                        }
                        html.push_str("</tbody></table></body></html>");
                        ui.ctx().copy_text(html);
                        self.toast.success(format!(
                            "Copied an HTML snapshot of {} task{}",
                            tasks.len(),
                            if tasks.len() == 1 { "" } else { "s" }
                        ));
                        ui.close();
                    }
                });
                ui.label(
                    RichText::new("● Live")
                        .font(fonts::medium(10.5))
                        .color(tokens.success),
                )
                .on_hover_text("Cards update automatically when tasks change");
            });
        });
        ui.add_space(8.0);
        let mut status_names: Vec<String> = self
            .engine
            .config()
            .all_statuses()
            .iter()
            .map(|status| status.name.clone())
            .collect();
        status_names.sort_by_key(|name| name.to_lowercase());
        status_names.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
        let people = self.engine.assignees();
        let lists = self.engine.list_summaries();
        ui.horizontal_wrapped(|ui| {
            let filter_button = toolbar_pill(
                ui,
                tokens,
                Icon::Sliders,
                "Filter",
                !self.dashboard_filters.is_empty(),
                false,
            );
            egui::Popup::menu(&filter_button).show(|ui| {
                ui.set_min_width(190.0);
                widgets::menu_ui(ui, tokens);
                ui.menu_button("Status", |ui| {
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Circle,
                        "Any status",
                        tokens.text_muted,
                        self.dashboard_filters.status.is_none(),
                    )
                    .clicked()
                    {
                        self.dashboard_filters.status = None;
                        ui.close();
                    }
                    for name in &status_names {
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Circle,
                            name,
                            tokens.text,
                            self.dashboard_filters.status.as_deref() == Some(name.as_str()),
                        )
                        .clicked()
                        {
                            self.dashboard_filters.status = Some(name.clone());
                            ui.close();
                        }
                    }
                });
                ui.menu_button("Priority", |ui| {
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Flag,
                        "Any priority",
                        tokens.text_muted,
                        self.dashboard_filters.priority.is_none(),
                    )
                    .clicked()
                    {
                        self.dashboard_filters.priority = None;
                        ui.close();
                    }
                    for priority in Priority::ALL {
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Flag,
                            priority.label(),
                            tokens.priority_color(priority),
                            self.dashboard_filters.priority == Some(priority),
                        )
                        .clicked()
                        {
                            self.dashboard_filters.priority = Some(priority);
                            ui.close();
                        }
                    }
                });
                ui.menu_button("Assignee", |ui| {
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Users,
                        "Anyone",
                        tokens.text_muted,
                        self.dashboard_filters.assignee.is_none(),
                    )
                    .clicked()
                    {
                        self.dashboard_filters.assignee = None;
                        ui.close();
                    }
                    for person in &people {
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Users,
                            person,
                            tokens.text,
                            self.dashboard_filters.assignee.as_deref() == Some(person.as_str()),
                        )
                        .clicked()
                        {
                            self.dashboard_filters.assignee = Some(person.clone());
                            ui.close();
                        }
                    }
                });
                ui.menu_button("List", |ui| {
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::List,
                        "Any list",
                        tokens.text_muted,
                        self.dashboard_filters.list.is_none(),
                    )
                    .clicked()
                    {
                        self.dashboard_filters.list = None;
                        ui.close();
                    }
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Inbox,
                        "Inbox",
                        tokens.text,
                        self.dashboard_filters.list == Some(ListFilter::Inbox),
                    )
                    .clicked()
                    {
                        self.dashboard_filters.list = Some(ListFilter::Inbox);
                        ui.close();
                    }
                    for (key, _) in &lists {
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::List,
                            list_name(key),
                            tokens.text,
                            self.dashboard_filters.list == Some(ListFilter::List(key.clone())),
                        )
                        .clicked()
                        {
                            self.dashboard_filters.list = Some(ListFilter::List(key.clone()));
                            ui.close();
                        }
                    }
                });
            });
            if let Some(status) = &self.dashboard_filters.status {
                if filter_token(ui, tokens, &format!("Status: {status}")).clicked() {
                    self.dashboard_filters.status = None;
                }
            }
            if let Some(priority) = self.dashboard_filters.priority {
                if filter_token(ui, tokens, &format!("Priority: {}", priority.label())).clicked() {
                    self.dashboard_filters.priority = None;
                }
            }
            if let Some(person) = &self.dashboard_filters.assignee {
                if filter_token(ui, tokens, &format!("Assignee: {person}")).clicked() {
                    self.dashboard_filters.assignee = None;
                }
            }
            if let Some(list) = &self.dashboard_filters.list {
                let label = match list {
                    ListFilter::Any => "All".to_owned(),
                    ListFilter::Inbox => "Inbox".to_owned(),
                    ListFilter::Space(space) => space.clone(),
                    ListFilter::Folder { folder, .. } => folder.clone(),
                    ListFilter::List(key) => list_name(key).to_owned(),
                };
                if filter_token(ui, tokens, &format!("List: {label}")).clicked() {
                    self.dashboard_filters.list = None;
                }
            }
            if !self.dashboard_filters.is_empty()
                && widgets::button(ui, tokens, "Clear", ButtonStyle::Ghost, false).clicked()
            {
                self.dashboard_filters = DashboardFilters::default();
            }
        });
        ui.add_space(14.0);

        let mut open_goals = false;
        let mut drill: Option<DashboardDrill> = None;
        egui::ScrollArea::vertical()
            .id_salt("dashboard-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if cards.is_empty() {
                    ui.add_space(42.0);
                    ui.vertical_centered(|ui| {
                        home_icon(ui, tokens, Icon::Chart, 36.0);
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("This dashboard is empty")
                                .font(fonts::semibold(14.0))
                                .color(tokens.text),
                        );
                        ui.add_space(4.0);
                        ui.label(
                    RichText::new(
                        "Add a summary, status, priority, workload, activity, or goals card.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
                );
                        ui.add_space(10.0);
                        if widgets::button(ui, tokens, "Add card", ButtonStyle::Primary, false)
                            .clicked()
                        {
                            self.dashboard_cards_open = true;
                        }
                    });
                } else {
                    let gap = 10.0;
                    let mut pending: Option<String> = None;
                    for card in &cards {
                        if card == "stats" {
                            if let Some(other) = pending.take() {
                                self.dashboard_card_by_id(
                                    ui,
                                    tokens,
                                    &other,
                                    &tasks,
                                    &mut open_goals,
                                    &mut drill,
                                );
                            }
                            let high = tasks
                                .iter()
                                .filter(|task| {
                                    !task.is_done()
                                        && matches!(
                                            task.priority,
                                            Priority::Urgent | Priority::High
                                        )
                                })
                                .count();
                            let total = tasks.len();
                            let open = tasks.iter().filter(|task| !task.is_done()).count();
                            let done = tasks.iter().filter(|task| task.is_done()).count();
                            let overdue = tasks
                                .iter()
                                .filter(|task| {
                                    !task.is_done()
                                        && task.due_date.is_some_and(|date| date < today)
                                })
                                .count();
                            let stat_gap = 10.0;
                            let stat_width =
                                ((ui.available_width() - stat_gap * 3.0) / 4.0).max(120.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = stat_gap;
                                for (label, value, color, kind) in [
                                    ("Total tasks", total, tokens.text, DashboardDrillKind::All),
                                    ("Open", open, tokens.accent, DashboardDrillKind::Open),
                                    (
                                        "Completed",
                                        done,
                                        tokens.success,
                                        DashboardDrillKind::Completed,
                                    ),
                                    (
                                        "Overdue",
                                        overdue,
                                        tokens.danger,
                                        DashboardDrillKind::Overdue,
                                    ),
                                ] {
                                    if dashboard_stat(ui, tokens, stat_width, label, value, color) {
                                        drill = Some(DashboardDrill {
                                            title: label.to_owned(),
                                            kind,
                                        });
                                    }
                                }
                            });
                            if high > 0 {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{high} high-priority tasks are still open"
                                    ))
                                    .font(fonts::regular(11.5))
                                    .color(tokens.text_faint),
                                );
                            }
                            ui.add_space(12.0);
                        } else if pending.is_none() {
                            pending = Some(card.clone());
                        } else {
                            let first = pending.take().unwrap_or_default();
                            let column_width = ((ui.available_width() - gap) / 2.0).max(240.0);
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                ui.allocate_ui_with_layout(
                                    egui::vec2(column_width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        self.dashboard_card_by_id(
                                            ui,
                                            tokens,
                                            &first,
                                            &tasks,
                                            &mut open_goals,
                                            &mut drill,
                                        );
                                    },
                                );
                                ui.allocate_ui_with_layout(
                                    egui::vec2(column_width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        self.dashboard_card_by_id(
                                            ui,
                                            tokens,
                                            card,
                                            &tasks,
                                            &mut open_goals,
                                            &mut drill,
                                        );
                                    },
                                );
                            });
                            ui.add_space(gap);
                        }
                    }
                    if let Some(card) = pending {
                        self.dashboard_card_by_id(
                            ui,
                            tokens,
                            &card,
                            &tasks,
                            &mut open_goals,
                            &mut drill,
                        );
                    }
                    ui.add_space(18.0);
                }
            });
        if let Some(drill) = drill {
            self.dashboard_drill = Some(drill);
        }
        if open_goals {
            self.open_goals();
        }

        if self.dashboard_cards_open {
            self.show_dashboard_cards(ui.ctx(), tokens);
        }
        self.show_dashboard_drill(ui.ctx(), tokens);
    }

    fn show_dashboard_drill(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        let Some(drill) = self.dashboard_drill.clone() else {
            return;
        };
        let today = self.engine.today();
        let week_start = self.prefs.week_start_day();
        let filters = self.dashboard_filters.clone();
        let mut tasks: Vec<Task> = self
            .engine
            .tasks()
            .iter()
            .filter(|task| {
                !task.archived
                    && filters.matches(task)
                    && drill.kind.matches(task, today, week_start)
            })
            .cloned()
            .collect();
        tasks.sort_by_key(|task| {
            (
                task.is_done(),
                std::cmp::Reverse(task.priority.rank()),
                task.due_date,
            )
        });

        let mut chosen: Option<String> = None;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("dashboard-drill"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .inner_margin(Margin::same(20))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                egui::Modal::default_area(egui::Id::unique("dashboard-drill"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ctx, |ui| {
            ui.set_width(620.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&drill.title)
                            .font(fonts::semibold(18.0))
                            .color(tokens.text),
                    );
                    ui.label(
                        RichText::new(if filters.is_empty() {
                            format!(
                                "{} task{}",
                                tasks.len(),
                                if tasks.len() == 1 { "" } else { "s" }
                            )
                        } else {
                            format!(
                                "{} task{} · dashboard filters applied",
                                tasks.len(),
                                if tasks.len() == 1 { "" } else { "s" }
                            )
                        })
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(10.0);
            widgets::divider(ui, tokens);
            ui.add_space(4.0);
            if tasks.is_empty() {
                ui.add_space(28.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No tasks match this card")
                            .font(fonts::regular(12.5))
                            .color(tokens.text_muted),
                    );
                });
                ui.add_space(28.0);
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("dashboard-drill-scroll")
                .max_height(420.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for task in &tasks {
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 50.0),
                            Sense::click(),
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                format!("Open {}", task.title),
                            )
                        });
                        if response.hovered() {
                            ui.painter().rect_filled(
                                rect.shrink2(egui::vec2(2.0, 1.0)),
                                CornerRadius::same(7),
                                tokens.panel_hover,
                            );
                        }
                        let color = crate::theme::parse_color(&task.status_color)
                            .unwrap_or(tokens.text_faint);
                        let status_center = egui::pos2(rect.left() + 16.0, rect.center().y);
                        if task.is_done() {
                            ui.painter().circle_filled(status_center, 6.0, color);
                            ui.painter().circle_filled(status_center, 2.5, tokens.card);
                        } else {
                            ui.painter()
                                .circle_stroke(status_center, 6.0, Stroke::new(1.5, color));
                        }
                        let text_left = rect.left() + 32.0;
                        let mut clip = ui.painter().clone();
                        clip.set_clip_rect(Rect::from_min_max(
                            egui::pos2(text_left, rect.top()),
                            egui::pos2(rect.right() - 150.0, rect.bottom()),
                        ));
                        clip.text(
                            egui::pos2(text_left, rect.top() + 9.0),
                            Align2::LEFT_TOP,
                            &task.title,
                            fonts::medium(12.5),
                            if task.is_done() {
                                tokens.text_muted
                            } else {
                                tokens.text
                            },
                        );
                        let list = task
                            .list
                            .as_deref()
                            .map(maham_engine::list_name)
                            .unwrap_or("Inbox");
                        clip.text(
                            egui::pos2(text_left, rect.top() + 27.0),
                            Align2::LEFT_TOP,
                            format!("{} · {}", list, task.status_name),
                            fonts::regular(10.5),
                            tokens.text_faint,
                        );
                        ui.painter().text(
                            egui::pos2(rect.right() - 96.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            task.priority.label(),
                            fonts::regular(10.5),
                            if task.priority == Priority::None {
                                tokens.text_faint
                            } else {
                                tokens.priority_color(task.priority)
                            },
                        );
                        let due = task
                            .due_date
                            .map(|date| date.format("%b %-d").to_string())
                            .unwrap_or_else(|| "No due date".to_owned());
                        ui.painter().text(
                            egui::pos2(rect.right() - 10.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            due,
                            fonts::regular(10.5),
                            if task.due_date.is_some_and(|date| date < today) && !task.is_done() {
                                tokens.danger
                            } else {
                                tokens.text_faint
                            },
                        );
                        ui.painter().hline(
                            rect.x_range(),
                            rect.bottom(),
                            Stroke::new(1.0, tokens.border),
                        );
                        if response.clicked() {
                            chosen = Some(task.key());
                        }
                    }
                });
            ui.add_space(8.0);
            ui.label(
                RichText::new("Choose a task to open it in the list view.")
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
        });

        if ctx.input(|input| input.key_pressed(Key::Escape)) {
            close = true;
        }
        if close {
            self.dashboard_drill = None;
        }
        if let Some(key) = chosen {
            self.dashboard_drill = None;
            self.enter_list(ListFilter::Any);
            let _ = self.engine.execute(Command::SelectTask {
                key: Some(key.clone()),
            });
            self.last_selected_task = Some(key);
        }
    }

    fn dashboard_card_by_id(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        card: &str,
        tasks: &[Task],
        open_goals: &mut bool,
        drill: &mut Option<DashboardDrill>,
    ) {
        match card {
            "status" => self.dashboard_status_card(ui, tokens, tasks, drill),
            "priority" => self.dashboard_priority_card(ui, tokens, tasks, drill),
            "workload" => self.dashboard_workload_card(ui, tokens, tasks, drill),
            "activity" => self.dashboard_activity_card(ui, tokens, tasks),
            "goals" => self.dashboard_goals_card(ui, tokens, open_goals),
            "tags" => self.dashboard_tags_card(ui, tokens, tasks, drill),
            "completed_week" => self.dashboard_completed_week_card(ui, tokens, tasks, drill),
            "status_workload" => self.dashboard_status_workload_card(ui, tokens, tasks, drill),
            "assignment" => self.dashboard_assignment_card(ui, tokens, tasks),
            "notes" => self.dashboard_notes_card(ui, tokens),
            "bookmark" => self.dashboard_bookmark_card(ui, tokens),
            _ => {}
        }
    }

    fn show_dashboard_cards(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        enum CardAction {
            Move(usize, isize),
            Remove(usize),
            Add(String),
            Close,
        }
        let enabled: Vec<String> = self
            .prefs
            .dashboard_cards
            .iter()
            .filter(|card| DASHBOARD_CARD_DEFS.iter().any(|(id, _, _)| id == card))
            .cloned()
            .collect();
        let disabled: Vec<(&str, &str, &str)> = DASHBOARD_CARD_DEFS
            .iter()
            .filter(|(id, _, _)| !enabled.iter().any(|card| card == id))
            .copied()
            .collect();
        let mut action = None;

        let modal = egui::Modal::new(egui::Id::unique("dashboard-cards"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .inner_margin(Margin::same(20))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                egui::Modal::default_area(egui::Id::unique("dashboard-cards"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ctx, |ui| {
            ui.set_width(440.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Manage dashboard cards")
                        .font(fonts::semibold(18.0))
                        .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        action = Some(CardAction::Close);
                    }
                });
            });
            ui.label(
                RichText::new("Choose which cards appear and their order.")
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
            );
            ui.add_space(SPACE_3);
            ui.label(
                RichText::new("Shown")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_faint),
            );
            ui.add_space(SPACE_1);
            for (index, id) in enabled.iter().enumerate() {
                let Some((_, title, description)) = DASHBOARD_CARD_DEFS
                    .iter()
                    .find(|(candidate, _, _)| candidate == id)
                else {
                    continue;
                };
                Frame::NONE
                    .fill(tokens.panel_alt)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            widgets::paint_icon(
                                ui.painter(),
                                Rect::from_center_size(
                                    ui.cursor().min + egui::vec2(7.0, 7.0),
                                    egui::vec2(13.0, 13.0),
                                ),
                                Icon::Chart,
                                tokens.text_muted,
                                Color32::TRANSPARENT,
                            );
                            ui.add_space(18.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(*title)
                                        .font(fonts::medium(12.0))
                                        .color(tokens.text),
                                );
                                ui.label(
                                    RichText::new(*description)
                                        .font(fonts::regular(10.0))
                                        .color(tokens.text_faint),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button_sized(
                                    ui,
                                    tokens,
                                    Icon::Close,
                                    &format!("Remove {title}"),
                                    false,
                                    24.0,
                                )
                                .clicked()
                                {
                                    action = Some(CardAction::Remove(index));
                                }
                                if widgets::icon_button_sized(
                                    ui,
                                    tokens,
                                    Icon::ChevronDown,
                                    &format!("Move {title} down"),
                                    false,
                                    24.0,
                                )
                                .clicked()
                                {
                                    action = Some(CardAction::Move(index, 1));
                                }
                                if widgets::icon_button_sized(
                                    ui,
                                    tokens,
                                    Icon::ChevronUp,
                                    &format!("Move {title} up"),
                                    false,
                                    24.0,
                                )
                                .clicked()
                                {
                                    action = Some(CardAction::Move(index, -1));
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
            if enabled.is_empty() {
                ui.label(
                    RichText::new("No cards yet.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
            }
            ui.add_space(SPACE_3);
            if !disabled.is_empty() {
                ui.label(
                    RichText::new("Available cards")
                        .font(fonts::medium(11.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(SPACE_1);
                for (id, title, description) in &disabled {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(*title)
                                    .font(fonts::medium(12.0))
                                    .color(tokens.text_muted),
                            );
                            ui.label(
                                RichText::new(*description)
                                    .font(fonts::regular(10.0))
                                    .color(tokens.text_faint),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(
                                ui,
                                tokens,
                                &format!("Add {title}"),
                                ButtonStyle::Ghost,
                                false,
                            )
                            .clicked()
                            {
                                action = Some(CardAction::Add((*id).to_owned()));
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
            }
        });

        match action {
            Some(CardAction::Move(index, offset)) => {
                let target = (index as isize + offset)
                    .clamp(0, self.prefs.dashboard_cards.len() as isize - 1)
                    as usize;
                if target != index && index < self.prefs.dashboard_cards.len() {
                    let card = self.prefs.dashboard_cards.remove(index);
                    self.prefs.dashboard_cards.insert(target, card);
                }
            }
            Some(CardAction::Remove(index)) => {
                if index < self.prefs.dashboard_cards.len() {
                    self.prefs.dashboard_cards.remove(index);
                }
            }
            Some(CardAction::Add(id)) => {
                if !self.prefs.dashboard_cards.contains(&id) {
                    self.prefs.dashboard_cards.push(id);
                }
            }
            Some(CardAction::Close) => self.dashboard_cards_open = false,
            None => {}
        }
        if ctx.input(|input| input.key_pressed(Key::Escape)) {
            self.dashboard_cards_open = false;
        }
    }

    fn show_view_picker(&mut self, ui: &mut Ui, tokens: &Tokens) {
        if !self.view_picker_open {
            return;
        }
        if ui.ctx().input(|input| input.key_pressed(Key::Escape)) {
            self.close_view_picker();
            return;
        }
        const BLOCK_WIDTH: f32 = 690.0;
        const SEARCH_HEIGHT: f32 = 40.0;
        const OPTIONS_HEIGHT: f32 = 34.0;
        let mut action: Option<ViewPickerAction> = None;
        let block_pad = ((ui.available_width() - BLOCK_WIDTH) / 2.0).max(0.0);
        let focus_search = self.view_picker_focus;
        self.view_picker_focus = false;

        egui::ScrollArea::vertical()
            .id_salt("view-picker-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(52.0);
                ui.horizontal(|ui| {
                    ui.add_space(block_pad);
                    ui.vertical(|ui| {
                        ui.set_width(BLOCK_WIDTH);
                        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

                        // ClickUp's picker header is a transparent capsule search
                        // field sitting on a slightly raised Private/Pin bar.
                        const HEADER_WIDTH: f32 = 668.0;
                        let (header_rect, _) = ui.allocate_exact_size(
                            egui::vec2(BLOCK_WIDTH, SEARCH_HEIGHT + OPTIONS_HEIGHT),
                            Sense::hover(),
                        );
                        let search_rect = Rect::from_min_size(
                            header_rect.min,
                            egui::vec2(HEADER_WIDTH, SEARCH_HEIGHT),
                        );
                        let bar_rect = Rect::from_min_size(
                            egui::pos2(header_rect.left(), header_rect.top() + SEARCH_HEIGHT),
                            egui::vec2(HEADER_WIDTH, OPTIONS_HEIGHT),
                        );
                        ui.painter().rect_filled(
                            bar_rect,
                            CornerRadius::same(RADIUS_LG),
                            tokens.panel_alt,
                        );

                        let mut search_ui = ui.new_child(
                            UiBuilder::new()
                                .max_rect(search_rect)
                                .layout(Layout::top_down(Align::Min)),
                        );
                        let search = widgets::search_input(
                            &mut search_ui,
                            tokens,
                            &mut self.view_picker_search,
                            widgets::SearchInput {
                                width: HEADER_WIDTH,
                                height: SEARCH_HEIGHT,
                                text_size: 13.0,
                                icon_size: 15.0,
                                placeholder: "Search or describe your view",
                                hint: None,
                                hint_tooltip: None,
                                id_salt: "view-picker-search",
                                focus_ring: false,
                                background: Some(Color32::TRANSPARENT),
                            },
                        );
                        if focus_search {
                            search.text.request_focus();
                        }

                        let options_rect = Rect::from_min_size(
                            egui::pos2(bar_rect.left() + 14.0, bar_rect.top()),
                            egui::vec2(HEADER_WIDTH - 28.0, OPTIONS_HEIGHT),
                        );
                        let mut templates_clicked = false;
                        ui.scope_builder(
                            UiBuilder::new()
                                .max_rect(options_rect)
                                .layout(Layout::left_to_right(Align::Center)),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 16.0;
                                widgets::checkbox(
                                    ui,
                                    tokens,
                                    "Private view",
                                    &mut self.view_picker_private,
                                );
                                widgets::checkbox(
                                    ui,
                                    tokens,
                                    "Pin view",
                                    &mut self.view_picker_pin,
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::button_icon(
                                        ui,
                                        tokens,
                                        Icon::Doc,
                                        "Templates",
                                        ButtonStyle::Ghost,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        templates_clicked = true;
                                    }
                                });
                            },
                        );
                        if templates_clicked {
                            self.toast.info("View templates aren't part of Maham yet");
                        }
                        // The reference draws a strong hairline capsule around
                        // the search row; paint it after the field so its fill
                        // cannot erase the outline.
                        let search_border = if tokens.dark {
                            Color32::from_rgb(105, 105, 105)
                        } else {
                            tokens.border_strong
                        };
                        ui.painter().rect_stroke(
                            search_rect,
                            CornerRadius::same(20),
                            Stroke::new(1.0, search_border),
                            StrokeKind::Inside,
                        );

                        let query = self.view_picker_search.trim().to_lowercase();
                        let matches =
                            |label: &str| query.is_empty() || label.to_lowercase().contains(&query);
                        // Row order mirrors ClickUp's picker so the eye lands on
                        // the same tiles at the same positions.
                        let task_items: [(&str, Icon, Color32, bool, Option<ViewKind>); 13] = [
                            ("List", Icon::List, MENU_BLUE, true, Some(ViewKind::List)),
                            (
                                "Gantt",
                                Icon::Chart,
                                MENU_PURPLE,
                                true,
                                Some(ViewKind::Gantt),
                            ),
                            (
                                "Calendar",
                                Icon::Calendar,
                                MENU_ORANGE,
                                true,
                                Some(ViewKind::Calendar),
                            ),
                            (
                                "Board",
                                Icon::Board,
                                MENU_PURPLE,
                                true,
                                Some(ViewKind::Board),
                            ),
                            ("Dashboard", Icon::Chart, MENU_BLUE, false, None),
                            ("Table", Icon::Grid, MENU_BLUE, true, Some(ViewKind::Table)),
                            (
                                "Timeline",
                                Icon::CalendarDays,
                                MENU_BLUE,
                                true,
                                Some(ViewKind::Timeline),
                            ),
                            (
                                "Activity",
                                Icon::Clock,
                                MENU_ORANGE,
                                true,
                                Some(ViewKind::Activity),
                            ),
                            (
                                "Workload",
                                Icon::Users,
                                MENU_BLUE,
                                true,
                                Some(ViewKind::Workload),
                            ),
                            ("Mind Map", Icon::Layers, MENU_PURPLE, false, None),
                            ("Team", Icon::Users, MENU_PURPLE, false, None),
                            ("Map", Icon::Planet, MENU_ORANGE, false, None),
                            ("Gallery", Icon::Grid, MENU_PURPLE, false, None),
                        ];
                        let file_items: [(&str, Icon, Color32, bool, Option<ViewKind>); 6] = [
                            ("Doc", Icon::Doc, MENU_BLUE, true, None),
                            ("Whiteboard", Icon::Square, MENU_ORANGE, true, None),
                            ("Sheet", Icon::Grid, MENU_BLUE, false, None),
                            ("Form", Icon::Doc, MENU_PURPLE, false, None),
                            ("Embed", Icon::Connector, MENU_BLUE, false, None),
                            ("Collection", Icon::Layers, MENU_ORANGE, false, None),
                        ];
                        let task_items: Vec<_> = task_items
                            .into_iter()
                            .filter(|(label, ..)| matches(label))
                            .collect();
                        let file_items: Vec<_> = file_items
                            .into_iter()
                            .filter(|(label, ..)| matches(label))
                            .collect();

                        ui.add_space(38.0);
                        if !task_items.is_empty() {
                            view_picker_section_header(ui, tokens, "Views for tasks");
                            ui.add_space(6.0);
                            view_picker_grid(ui, tokens, &task_items, &mut action);
                        }
                        if !file_items.is_empty() {
                            ui.add_space(28.0);
                            view_picker_section_header(ui, tokens, "Files");
                            ui.add_space(6.0);
                            view_picker_grid(ui, tokens, &file_items, &mut action);
                        }
                        if task_items.is_empty() && file_items.is_empty() {
                            view_picker_section_header(ui, tokens, "No views match your search");
                        }
                        ui.add_space(48.0);
                    });
                });
            });

        if let Some(action) = action {
            let pinned = self.view_picker_pin;
            let private = self.view_picker_private;
            self.close_view_picker();
            match action {
                ViewPickerAction::Add(kind) => self.add_view(kind, pinned, private),
                ViewPickerAction::Docs => self.open_docs(),
                ViewPickerAction::Whiteboards => self.open_whiteboards(),
            }
        }
    }

    fn close_view_picker(&mut self) {
        self.view_picker_open = false;
        self.view_picker_search.clear();
        self.view_picker_private = false;
        self.view_picker_pin = false;
    }

    fn dashboard_status_card(
        &self,
        ui: &mut Ui,
        tokens: &Tokens,
        tasks: &[Task],
        drill: &mut Option<DashboardDrill>,
    ) {
        dashboard_card(ui, tokens, "Tasks by status", |ui| {
            let statuses = self.engine.config().all_statuses();
            let counts: Vec<usize> = statuses
                .iter()
                .map(|status| tasks.iter().filter(|task| task.status == status.id).count())
                .collect();
            let max = counts.iter().copied().max().unwrap_or(1).max(1);
            for (status, count) in statuses.into_iter().zip(counts) {
                if dashboard_bar(
                    ui,
                    tokens,
                    &status.name,
                    count,
                    max,
                    tokens.status_def_color(&status),
                    "status",
                ) {
                    *drill = Some(DashboardDrill {
                        title: status.name.clone(),
                        kind: DashboardDrillKind::Status(status.id.clone()),
                    });
                }
            }
        });
    }

    fn dashboard_tags_card(
        &self,
        ui: &mut Ui,
        tokens: &Tokens,
        tasks: &[Task],
        drill: &mut Option<DashboardDrill>,
    ) {
        dashboard_card(ui, tokens, "Tasks by tag", |ui| {
            let tags = dashboard_tag_counts(tasks);
            if tags.is_empty() {
                dashboard_empty_state(ui, tokens, "No tags yet");
                return;
            }
            let max = tags
                .iter()
                .map(|(_, count)| *count)
                .max()
                .unwrap_or(1)
                .max(1);
            for (tag, count) in tags {
                let label = format!("#{tag}");
                if dashboard_bar(
                    ui,
                    tokens,
                    &label,
                    count,
                    max,
                    table::option_color(&tag),
                    "tag",
                ) {
                    *drill = Some(DashboardDrill {
                        title: label,
                        kind: DashboardDrillKind::Tag(tag),
                    });
                }
            }
        });
    }

    fn dashboard_completed_week_card(
        &self,
        ui: &mut Ui,
        tokens: &Tokens,
        tasks: &[Task],
        drill: &mut Option<DashboardDrill>,
    ) {
        let start = self
            .prefs
            .week_start_day()
            .start_of_week(self.engine.today());
        let completed = tasks
            .iter()
            .filter(|task| task_completed_in_week(task, start))
            .count();
        dashboard_card(ui, tokens, "Completed this week", |ui| {
            if tasks.is_empty() {
                dashboard_empty_state(ui, tokens, "No tasks match this dashboard");
                return;
            }
            let content = ui
                .scope(|ui| {
                    ui.label(
                        RichText::new(completed.to_string())
                            .font(fonts::semibold(28.0))
                            .color(tokens.success),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!("{} of {} tasks", completed, tasks.len()))
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                    );
                    if completed == 0 {
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("No tasks completed this week")
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                        );
                    }
                })
                .response;
            let response = ui
                .interact(
                    content.rect,
                    ui.make_persistent_id("dashboard-completed-week"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("View completed tasks");
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Completed this week")
            });
            if response.clicked() {
                *drill = Some(DashboardDrill {
                    title: "Completed this week".to_owned(),
                    kind: DashboardDrillKind::CompletedThisWeek,
                });
            }
        });
    }

    fn dashboard_status_workload_card(
        &self,
        ui: &mut Ui,
        tokens: &Tokens,
        tasks: &[Task],
        drill: &mut Option<DashboardDrill>,
    ) {
        dashboard_card(ui, tokens, "Workload by status", |ui| {
            if tasks.is_empty() {
                dashboard_empty_state(ui, tokens, "No tasks match this dashboard");
                return;
            }
            let statuses = self.engine.config().all_statuses();
            let counts: Vec<usize> = statuses
                .iter()
                .map(|status| tasks.iter().filter(|task| task.status == status.id).count())
                .collect();
            let max = counts.iter().copied().max().unwrap_or(1).max(1);
            for (status, count) in statuses.into_iter().zip(counts) {
                if dashboard_bar(
                    ui,
                    tokens,
                    &status.name,
                    count,
                    max,
                    tokens.status_def_color(&status),
                    "status-workload",
                ) {
                    *drill = Some(DashboardDrill {
                        title: status.name.clone(),
                        kind: DashboardDrillKind::Status(status.id.clone()),
                    });
                }
            }
        });
    }

    fn dashboard_assignment_card(&self, ui: &mut Ui, tokens: &Tokens, tasks: &[Task]) {
        dashboard_card(ui, tokens, "Assigned and unassigned", |ui| {
            if tasks.is_empty() {
                dashboard_empty_state(ui, tokens, "No tasks match this dashboard");
                return;
            }
            let total = tasks.len();
            let assigned = tasks
                .iter()
                .filter(|task| !task.assignees.is_empty())
                .count();
            let unassigned = total - assigned;
            let share = assigned as f32 / total as f32;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(assigned.to_string())
                            .font(fonts::semibold(26.0))
                            .color(tokens.accent),
                    );
                    ui.label(
                        RichText::new("Assigned")
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                    );
                });
                ui.add_space(30.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(unassigned.to_string())
                            .font(fonts::semibold(26.0))
                            .color(tokens.text),
                    );
                    ui.label(
                        RichText::new("Unassigned")
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                    );
                });
            });
            ui.add_space(10.0);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(3), tokens.panel_alt);
            if assigned > 0 {
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, egui::vec2(rect.width() * share, rect.height())),
                    CornerRadius::same(3),
                    tokens.accent,
                );
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "{:.0}% of {} tasks have an assignee",
                    share * 100.0,
                    total
                ))
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
            );
        });
    }

    fn dashboard_notes_card(&mut self, ui: &mut Ui, tokens: &Tokens) {
        dashboard_card(ui, tokens, "Notes", |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut self.prefs.dashboard_note)
                    .font(fonts::regular(12.0))
                    .text_color(tokens.text)
                    .hint_text("Capture a decision, an idea, or a reminder…")
                    .desired_width(f32::INFINITY)
                    .desired_rows(5)
                    .margin(Margin::symmetric(10, 8))
                    .id_salt("dashboard-note"),
            )
            .accessible_name("Dashboard note");
            ui.add_space(6.0);
            ui.label(
                RichText::new("Saved locally")
                    .font(fonts::regular(10.0))
                    .color(tokens.text_faint),
            );
        });
    }

    fn dashboard_bookmark_card(&mut self, ui: &mut Ui, tokens: &Tokens) {
        dashboard_card(ui, tokens, "Bookmark", |ui| {
            ui.label(
                RichText::new("Title")
                    .font(fonts::medium(10.5))
                    .color(tokens.text_muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.prefs.dashboard_bookmark.title)
                    .font(fonts::regular(12.0))
                    .text_color(tokens.text)
                    .hint_text("Bookmark title")
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 7))
                    .id_salt("dashboard-bookmark-title"),
            )
            .accessible_name("Bookmark title");
            ui.add_space(8.0);
            ui.label(
                RichText::new("Link")
                    .font(fonts::medium(10.5))
                    .color(tokens.text_muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.prefs.dashboard_bookmark.url)
                    .font(fonts::regular(12.0))
                    .text_color(tokens.text)
                    .hint_text("https://example.com")
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 7))
                    .id_salt("dashboard-bookmark-url"),
            )
            .accessible_name("Bookmark link");
            ui.add_space(8.0);

            let title = self.prefs.dashboard_bookmark.title.trim().to_owned();
            let url = self.prefs.dashboard_bookmark.url.trim().to_owned();
            let valid = bookmark_url_is_valid(&url);
            if url.is_empty() {
                dashboard_empty_state(
                    ui,
                    tokens,
                    if title.is_empty() {
                        "Add a title and link to pin a page here."
                    } else {
                        "Add a link to open this bookmark."
                    },
                );
            } else if !valid {
                ui.label(
                    RichText::new("Use a link that starts with http:// or https://")
                        .font(fonts::regular(10.5))
                        .color(tokens.danger),
                );
                ui.add_space(4.0);
            }
            let open = ui
                .add_enabled_ui(valid, |ui| {
                    widgets::button_icon(
                        ui,
                        tokens,
                        Icon::ExternalLink,
                        "Open",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .clicked()
                })
                .inner;
            if open {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        });
    }

    fn dashboard_priority_card(
        &self,
        ui: &mut Ui,
        tokens: &Tokens,
        tasks: &[Task],
        drill: &mut Option<DashboardDrill>,
    ) {
        dashboard_card(ui, tokens, "Tasks by priority", |ui| {
            let counts: Vec<usize> = Priority::ALL
                .iter()
                .map(|priority| {
                    tasks
                        .iter()
                        .filter(|task| task.priority == *priority)
                        .count()
                })
                .collect();
            let max = counts.iter().copied().max().unwrap_or(1).max(1);
            for (priority, count) in Priority::ALL.into_iter().zip(counts) {
                if dashboard_bar(
                    ui,
                    tokens,
                    priority.label(),
                    count,
                    max,
                    tokens.priority_color(priority),
                    "priority",
                ) {
                    *drill = Some(DashboardDrill {
                        title: priority.label().to_owned(),
                        kind: DashboardDrillKind::Priority(priority),
                    });
                }
            }
        });
    }

    fn dashboard_workload_card(
        &self,
        ui: &mut Ui,
        tokens: &Tokens,
        tasks: &[Task],
        drill: &mut Option<DashboardDrill>,
    ) {
        dashboard_card(ui, tokens, "Workload", |ui| {
            let names = self.engine.assignees();
            let mut rows: Vec<(String, usize)> = names
                .into_iter()
                .map(|name| {
                    let count = tasks
                        .iter()
                        .filter(|task| {
                            task.assignees
                                .iter()
                                .any(|assignee| assignee.eq_ignore_ascii_case(&name))
                        })
                        .count();
                    (name, count)
                })
                .collect();
            rows.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            let unassigned = tasks
                .iter()
                .filter(|task| task.assignees.is_empty())
                .count();
            if unassigned > 0 {
                rows.push(("Unassigned".to_owned(), unassigned));
            }
            if rows.is_empty() {
                ui.label(
                    RichText::new("No assignees yet")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
                return;
            }
            let max = rows
                .iter()
                .map(|(_, count)| *count)
                .max()
                .unwrap_or(1)
                .max(1);
            for (name, count) in rows.into_iter().take(6) {
                let is_unassigned = name == "Unassigned";
                if dashboard_bar(ui, tokens, &name, count, max, tokens.accent, "workload") {
                    *drill = Some(DashboardDrill {
                        title: name.clone(),
                        kind: if is_unassigned {
                            DashboardDrillKind::Unassigned
                        } else {
                            DashboardDrillKind::Assignee(name.clone())
                        },
                    });
                }
            }
        });
    }

    fn dashboard_goals_card(&self, ui: &mut Ui, tokens: &Tokens, open_goals: &mut bool) {
        dashboard_card(ui, tokens, "Goals", |ui| {
            let mut goals: Vec<&maham_engine::Goal> = self
                .engine
                .goals()
                .iter()
                .filter(|goal| !goal.archived)
                .collect();
            goals.sort_by_key(|goal| {
                (
                    std::cmp::Reverse((self.engine.goal_progress(goal) * 100.0) as i32),
                    goal.due_date,
                )
            });
            if goals.is_empty() {
                ui.label(
                    RichText::new("No goals yet. Create one from the Goals page.")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
            } else {
                for goal in goals.into_iter().take(5) {
                    let progress = self.engine.goal_progress(goal);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&goal.name)
                                .font(fonts::medium(12.0))
                                .color(tokens.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{:.0}%", progress * 100.0))
                                    .font(fonts::medium(10.5))
                                    .color(tokens.text_muted),
                            );
                        });
                    });
                    let (rect, _) = ui
                        .allocate_exact_size(egui::vec2(ui.available_width(), 5.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(3), tokens.panel_alt);
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            rect.min,
                            egui::vec2(rect.width() * progress, rect.height()),
                        ),
                        CornerRadius::same(3),
                        tokens.accent,
                    );
                    let mut meta_parts: Vec<String> = Vec::new();
                    if let Some(folder) = &goal.folder {
                        meta_parts.push(folder.clone());
                    }
                    if let Some(owner) = &goal.owner {
                        meta_parts.push(owner.clone());
                    }
                    if let Some(due) = goal.due_date {
                        meta_parts.push(format!("due {}", due.format("%b %-d")));
                    }
                    let meta = if meta_parts.is_empty() {
                        "No folder, owner, or due date".to_owned()
                    } else {
                        meta_parts.join(" · ")
                    };
                    ui.label(
                        RichText::new(meta)
                            .font(fonts::regular(10.0))
                            .color(tokens.text_faint),
                    );
                    ui.add_space(7.0);
                }
            }
            ui.add_space(2.0);
            if widgets::button(ui, tokens, "View all goals", ButtonStyle::Ghost, false).clicked() {
                *open_goals = true;
            }
        });
    }

    fn dashboard_activity_card(&self, ui: &mut Ui, tokens: &Tokens, tasks: &[Task]) {
        dashboard_card(ui, tokens, "Recent activity", |ui| {
            let mut entries: Vec<(&Task, &maham_engine::ActivityEntry)> = tasks
                .iter()
                .flat_map(|task| task.activity.iter().map(move |entry| (task, entry)))
                .collect();
            entries.sort_by_key(|(_, entry)| std::cmp::Reverse(entry.created_at));
            if entries.is_empty() {
                ui.label(
                    RichText::new("Task changes will appear here")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
                return;
            }
            for (task, entry) in entries.into_iter().take(6) {
                ui.horizontal(|ui| {
                    let (avatar, _) =
                        ui.allocate_exact_size(egui::vec2(20.0, 20.0), Sense::hover());
                    ui.painter()
                        .circle_filled(avatar.center(), 9.0, tokens.accent);
                    ui.painter().text(
                        avatar.center(),
                        Align2::CENTER_CENTER,
                        entry
                            .author
                            .chars()
                            .next()
                            .unwrap_or('Y')
                            .to_uppercase()
                            .to_string(),
                        fonts::medium(8.0),
                        Color32::WHITE,
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new(format!("{} {}", entry.author, entry.message))
                                .font(fonts::regular(11.5))
                                .color(tokens.text_muted),
                        );
                        ui.label(
                            RichText::new(&task.title)
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        );
                    });
                });
                ui.add_space(6.0);
            }
        });
    }

    fn check_reminders(&mut self, ctx: &egui::Context) {
        if self
            .last_reminder_check
            .is_some_and(|last| last.elapsed() < Duration::from_secs(15))
        {
            ctx.request_repaint_after(Duration::from_secs(30));
            return;
        }
        self.last_reminder_check = Some(Instant::now());
        ctx.request_repaint_after(Duration::from_secs(30));
        if !self.engine.has_workspace() {
            return;
        }
        let now = chrono::Local::now();
        let mut firings: Vec<ReminderFiring> = Vec::new();
        for task in self.engine.tasks() {
            if task.is_done() || task.archived {
                continue;
            }
            for reminder in &task.reminders {
                if reminder.fired {
                    continue;
                }
                if reminder
                    .fire_at(task.due_date)
                    .is_some_and(|fire| fire <= now)
                {
                    firings.push((
                        task.key(),
                        task.title.clone(),
                        task.due_date,
                        task.reminders.clone(),
                        reminder.id.clone(),
                    ));
                }
            }
        }
        for (key, title, due, mut reminders, reminder_id) in firings {
            for reminder in &mut reminders {
                if reminder.id == reminder_id {
                    reminder.fired = true;
                }
            }
            if let Err(err) = self.engine.execute(Command::UpdateTask {
                key,
                patch: TaskPatch {
                    reminders: Some(reminders),
                    ..Default::default()
                },
            }) {
                self.toast
                    .error(format!("Could not mark reminder as fired: {err}"));
            }
            let due_label = due
                .map(|due| format!(" is due {}", due.format("%b %-d")))
                .unwrap_or_default();
            self.toast.info(format!("Reminder · {title}{due_label}"));
        }
    }

    fn inbox_items(&self) -> Vec<InboxItem> {
        let person = self
            .engine
            .current_person()
            .map(|person| person.name.as_str());
        collect_inbox_items(self.engine.tasks(), person, &self.prefs)
    }

    fn unread_inbox_count(&self) -> usize {
        if !self.prefs.notify_inapp {
            return 0;
        }
        let since = self.prefs.last_inbox_seen;
        self.inbox_items()
            .iter()
            .filter(|item| item.entry.created_at.timestamp_millis() > since)
            .count()
    }

    /// Unread badge value. Quiet hours hide the badge without hiding items.
    fn inbox_badge_count(&self) -> usize {
        if self.prefs.quiet_hours_active_now() {
            0
        } else {
            self.unread_inbox_count()
        }
    }

    fn open_home(&mut self) {
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = true;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = false;
        self.goals_view = false;
        self.people_view = false;
        self.whiteboards_view = false;
        self.automations_view = false;
        self.comment_page = None;
        self.home_task_open = false;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self.engine.execute(Command::SetListFilter {
            list: ListFilter::Any,
        });
        let _ = self.engine.execute(Command::SelectTask { key: None });
    }

    fn open_calendar(&mut self) {
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = false;
        self.inbox_view = false;
        self.dashboard_view = false;
        self.docs_view = false;
        self.prefs.board_view = false;
        self.prefs.calendar_view = true;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SelectTask { key: None });
    }

    fn open_inbox(&mut self) {
        self.task_expanded = false;
        self.editor.set_expanded(false);
        self.home_view = false;
        self.inbox_view = true;
        self.inbox_task_open = false;
        self.prefs.board_view = false;
        self.prefs.calendar_view = false;
        self.prefs.workload_view = false;
        self.prefs.gantt_view = false;
        self.prefs.activity_view = false;
        self.prefs.timeline_view = false;
        self.column_manager.close();
        self.customize_view_open = false;
        self.group_panel_open = false;
        let _ = self.engine.execute(Command::SetFilter {
            filter: Filter::All,
        });
        let _ = self.engine.execute(Command::SetListFilter {
            list: ListFilter::Any,
        });
        let _ = self.engine.execute(Command::SelectTask { key: None });
    }

    fn show_inbox(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let items = self.inbox_items();
        let enabled = self.prefs.notify_inapp;
        let quiet = enabled && self.prefs.quiet_hours_active_now();
        let unread = self.unread_inbox_count();
        let marked = self.prefs.last_inbox_seen;
        let hidden_by_settings = !self.prefs.notify_assignments
            || !self.prefs.notify_comments
            || !self.prefs.notify_status_changes
            || !self.prefs.notify_due_soon
            || self.prefs.notify_only_mentions;
        let has_activity = self
            .engine
            .tasks()
            .iter()
            .any(|task| !task.activity.is_empty());

        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Inbox")
                        .font(fonts::semibold(20.0))
                        .color(tokens.text),
                );
                ui.add_space(2.0);
                let noun = if unread == 1 { "update" } else { "updates" };
                let summary = if !enabled {
                    "In-app notifications are off".to_owned()
                } else if unread == 0 {
                    if quiet {
                        format!("Quiet hours until {}", self.prefs.quiet_end)
                    } else {
                        "You're all caught up".to_owned()
                    }
                } else if quiet {
                    format!(
                        "{unread} {noun} during quiet hours · until {}",
                        self.prefs.quiet_end
                    )
                } else {
                    format!("{unread} unread {noun}")
                };
                ui.label(
                    RichText::new(summary)
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
            });
            if enabled {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, tokens, "Mark all read", ButtonStyle::Ghost, false)
                        .clicked()
                    {
                        self.prefs.last_inbox_seen = chrono::Utc::now().timestamp_millis();
                    }
                });
            }
        });
        ui.add_space(14.0);

        if !enabled {
            inbox_notifications_off(ui, tokens, &mut self.settings);
            return;
        }

        if quiet {
            Frame::NONE
                .fill(tokens.panel_alt)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(CornerRadius::same(RADIUS_SM))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (icon, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                        widgets::paint_icon(
                            ui.painter(),
                            icon,
                            Icon::Bell,
                            tokens.text_faint,
                            tokens.panel_alt,
                        );
                        ui.label(
                            RichText::new(format!(
                                "Quiet hours are on until {}. Updates are collected without unread emphasis.",
                                self.prefs.quiet_end
                            ))
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                        );
                    });
                });
            ui.add_space(10.0);
        }

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let counts = [
                items.len(),
                items
                    .iter()
                    .filter(|item| item.entry.kind == "assignees")
                    .count(),
                items
                    .iter()
                    .filter(|item| item.entry.kind == "comment")
                    .count(),
                items
                    .iter()
                    .filter(|item| item.entry.kind != "assignees" && item.entry.kind != "comment")
                    .count(),
            ];
            for (index, (filter, label)) in [
                (InboxFilter::All, "All"),
                (InboxFilter::Assigned, "Assigned"),
                (InboxFilter::Comments, "Comments"),
                (InboxFilter::Updates, "Updates"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = self.inbox_filter == filter;
                let text = format!("{label} {}", counts[index]);
                let galley = ui.painter().layout_no_wrap(
                    text,
                    fonts::medium(12.5),
                    if active {
                        tokens.text
                    } else {
                        tokens.text_muted
                    },
                );
                let (rect, response) = ui
                    .allocate_exact_size(egui::vec2(galley.size().x + 20.0, 30.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, active, label)
                });
                if response.hovered() {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(6), tokens.panel_hover);
                }
                ui.painter().galley(
                    egui::pos2(
                        rect.center().x - galley.size().x / 2.0,
                        rect.center().y - 8.0,
                    ),
                    galley,
                    tokens.text,
                );
                if active {
                    ui.painter().hline(
                        (rect.left() + 8.0)..=(rect.right() - 8.0),
                        rect.bottom() - 2.0,
                        Stroke::new(2.0, tokens.accent),
                    );
                }
                if response.clicked() {
                    self.inbox_filter = filter;
                }
            }
        });
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.cursor().top(),
            Stroke::new(1.0, tokens.border),
        );
        ui.add_space(2.0);

        let visible_total = items.len();
        let filtered: Vec<InboxItem> = items
            .into_iter()
            .filter(|item| match self.inbox_filter {
                InboxFilter::All => true,
                InboxFilter::Assigned => item.entry.kind == "assignees",
                InboxFilter::Comments => item.entry.kind == "comment",
                InboxFilter::Updates => {
                    item.entry.kind != "assignees" && item.entry.kind != "comment"
                }
            })
            .collect();

        egui::ScrollArea::vertical()
            .id_salt("inbox-feed")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if filtered.is_empty() {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(42.0, 42.0), Sense::hover());
                        widgets::paint_icon(
                            ui.painter(),
                            rect,
                            Icon::Inbox,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        ui.add_space(10.0);
                        if visible_total == 0 && has_activity && hidden_by_settings {
                            ui.label(
                                RichText::new("No updates match your notification settings")
                                    .font(fonts::regular(13.0))
                                    .color(tokens.text_muted),
                            );
                            ui.label(
                                RichText::new(
                                    "Turn event categories back on in Settings → Notifications.",
                                )
                                .font(fonts::regular(11.5))
                                .color(tokens.text_faint),
                            );
                            ui.add_space(10.0);
                            if widgets::button(
                                ui,
                                tokens,
                                "Open notification settings",
                                ButtonStyle::Secondary,
                                false,
                            )
                            .clicked()
                            {
                                self.settings.open();
                            }
                        } else if visible_total == 0 {
                            ui.label(
                                RichText::new("Nothing here yet")
                                    .font(fonts::regular(13.0))
                                    .color(tokens.text_muted),
                            );
                            ui.label(
                                RichText::new(
                                    "Task changes and comments will appear in your Inbox.",
                                )
                                .font(fonts::regular(11.5))
                                .color(tokens.text_faint),
                            );
                        } else {
                            ui.label(
                                RichText::new("Nothing in this tab yet")
                                    .font(fonts::regular(13.0))
                                    .color(tokens.text_muted),
                            );
                            ui.label(
                                RichText::new(
                                    "Other events are waiting under All, Assigned, or Updates.",
                                )
                                .font(fonts::regular(11.5))
                                .color(tokens.text_faint),
                            );
                        }
                    });
                    return;
                }
                let mut chosen: Option<String> = None;
                for item in filtered {
                    let unread = !quiet && item.entry.created_at.timestamp_millis() > marked;
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 58.0),
                        Sense::click(),
                    );
                    let accessible = if item.mentions_me {
                        format!(
                            "{} {} (mentions you)",
                            item.entry.author, item.entry.message
                        )
                    } else {
                        format!("{} {}", item.entry.author, item.entry.message)
                    };
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, accessible.clone())
                    });
                    if response.hovered() {
                        ui.painter().rect_filled(
                            rect.shrink2(egui::vec2(2.0, 1.0)),
                            CornerRadius::same(7),
                            tokens.panel_hover,
                        );
                    }
                    let avatar_center = egui::pos2(rect.left() + 22.0, rect.center().y - 4.0);
                    ui.painter()
                        .circle_filled(avatar_center, 12.0, tokens.accent);
                    ui.painter().text(
                        avatar_center,
                        Align2::CENTER_CENTER,
                        item.entry
                            .author
                            .chars()
                            .next()
                            .unwrap_or('Y')
                            .to_uppercase()
                            .to_string(),
                        fonts::medium(10.0),
                        Color32::WHITE,
                    );
                    if unread {
                        ui.painter().circle_filled(
                            egui::pos2(rect.left() + 40.0, rect.top() + 11.0),
                            3.0,
                            tokens.accent,
                        );
                    }
                    let text_left = rect.left() + 44.0;
                    ui.painter().text(
                        egui::pos2(text_left, rect.top() + 13.0),
                        Align2::LEFT_TOP,
                        format!("{} {}", item.entry.author, item.entry.message),
                        if unread {
                            fonts::medium(13.0)
                        } else {
                            fonts::regular(13.0)
                        },
                        tokens.text,
                    );
                    let task_label = format!("{} · {}", item.title, item.list);
                    let mut clip = ui.painter().clone();
                    clip.set_clip_rect(Rect::from_min_max(
                        egui::pos2(text_left, rect.top() + 30.0),
                        egui::pos2(rect.right() - 120.0, rect.bottom()),
                    ));
                    clip.text(
                        egui::pos2(text_left, rect.top() + 32.0),
                        Align2::LEFT_TOP,
                        task_label,
                        fonts::regular(11.5),
                        tokens.text_muted,
                    );
                    ui.painter().text(
                        egui::pos2(rect.right() - 10.0, rect.top() + 14.0),
                        Align2::RIGHT_TOP,
                        item.entry
                            .created_at
                            .with_timezone(&chrono::Local)
                            .format("%b %-d, %H:%M")
                            .to_string(),
                        fonts::regular(10.5),
                        tokens.text_faint,
                    );
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom(),
                        Stroke::new(1.0, tokens.border),
                    );
                    if response.clicked() {
                        chosen = Some(item.key);
                    }
                }
                if let Some(key) = chosen {
                    self.inbox_task_open = true;
                    let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
                }
            });
    }

    fn show_home(&mut self, ui: &mut Ui, tokens: &Tokens) {
        if !self.home_task_open && self.engine.selected_key().is_some() {
            let _ = self.engine.execute(Command::SelectTask { key: None });
        }
        let greeting = match chrono::Local::now().hour() {
            0..=11 => "Good morning",
            12..=17 => "Good afternoon",
            _ => "Good evening",
        };
        ui.add_space(0.0);
        let width = ui.available_width();
        let (header, _) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::hover());
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(header)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.label(
                    RichText::new("My Tasks")
                        .font(fonts::semibold(15.0))
                        .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Settings, "Home settings", false)
                        .clicked()
                    {
                        self.settings.toggle();
                    }
                    if widgets::button(ui, tokens, "Manage cards", ButtonStyle::Secondary, false)
                        .clicked()
                    {
                        self.home_cards_open = true;
                    }
                });
            },
        );
        ui.add_space(14.0);
        ui.label(
            RichText::new(format!("{greeting}, You"))
                .font(fonts::semibold(22.0))
                .color(tokens.text),
        );
        ui.add_space(18.0);

        let card_height = 330.0;
        let bottom_height = 430.0;
        let gap = 16.0;
        let card_width = (ui.available_width() - gap) / 2.0;

        let mut recent_tasks: Vec<&Task> = self.engine.tasks().iter().collect();
        recent_tasks.sort_by_key(|task| std::cmp::Reverse(task.created_at));
        recent_tasks.truncate(8);
        let recents: Vec<(String, String, Color32, String)> = recent_tasks
            .into_iter()
            .map(|task| {
                (
                    task.key(),
                    task.title.clone(),
                    tokens.task_status_color(task),
                    task.list
                        .as_deref()
                        .map(list_name)
                        .unwrap_or("Inbox")
                        .to_owned(),
                )
            })
            .collect();
        let me = self
            .engine
            .current_person()
            .map(|person| person.name.clone())
            .unwrap_or_else(|| "You".to_owned());
        let assigned: Vec<(String, String, Color32)> = self
            .engine
            .tasks()
            .iter()
            .filter(|task| {
                !task.is_done()
                    && task
                        .assignees
                        .iter()
                        .any(|person| person.eq_ignore_ascii_case(&me))
            })
            .map(|task| {
                (
                    task.key(),
                    task.title.clone(),
                    tokens.task_status_color(task),
                )
            })
            .collect();
        let docs: Vec<(String, String, String)> = self
            .engine
            .docs()
            .iter()
            .take(6)
            .map(|doc| {
                (
                    doc.id.clone(),
                    doc.title.clone(),
                    doc.updated_at
                        .with_timezone(&chrono::Local)
                        .format("%b %-d")
                        .to_string(),
                )
            })
            .collect();
        let goals: Vec<(String, f32)> = self
            .engine
            .goals()
            .iter()
            .filter(|goal| !goal.archived)
            .take(5)
            .map(|goal| (goal.name.clone(), self.engine.goal_progress(goal)))
            .collect();
        let mut time_rows: Vec<(String, String, u64)> = self
            .engine
            .tasks()
            .iter()
            .filter(|task| task.tracked_seconds() > 0)
            .map(|task| (task.key(), task.title.clone(), task.tracked_seconds()))
            .collect();
        time_rows.sort_by_key(|(_, _, seconds)| std::cmp::Reverse(*seconds));
        time_rows.truncate(6);
        let total_tracked: u64 = self.engine.tasks().iter().map(Task::tracked_seconds).sum();
        let mut chosen_task: Option<String> = None;
        let mut chosen_doc: Option<String> = None;
        let mut open_goals = false;
        let mut add_task = false;
        let cards: Vec<String> = self
            .prefs
            .home_cards
            .iter()
            .filter(|card| HOME_CARD_DEFS.iter().any(|(id, _, _)| id == card))
            .cloned()
            .collect();
        let cards = if cards.is_empty() {
            vec![
                "recents".to_owned(),
                "agenda".to_owned(),
                "my_work".to_owned(),
                "assigned".to_owned(),
            ]
        } else {
            cards
        };

        egui::ScrollArea::vertical()
            .id_salt("home-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for pair in cards.chunks(2) {
                    ui.horizontal_top(|ui| {
                        for (index, card) in pair.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(gap);
                            }
                            let height = match card.as_str() {
                                "my_work" | "assigned" | "docs" => bottom_height,
                                _ => card_height,
                            };
                            let title = HOME_CARD_DEFS
                                .iter()
                                .find(|(id, _, _)| id == card)
                                .map(|(_, title, _)| *title)
                                .unwrap_or("Card");
                            home_card(ui, tokens, card_width, height, title, |ui| {
                                match card.as_str() {
                                    "recents" => {
                                        if recents.is_empty() {
                                            home_empty_state(
                                                ui,
                                                tokens,
                                                Icon::Clock,
                                                "Recently viewed tasks will appear here.",
                                            );
                                        }
                                        for (index, (key, title, status, list)) in
                                            recents.iter().enumerate()
                                        {
                                            if home_task_row(ui, tokens, index, title, status, list)
                                            {
                                                chosen_task = Some(key.clone());
                                            }
                                        }
                                    }
                                    "agenda" => {
                                        ui.add_space(36.0);
                                        ui.vertical_centered(|ui| {
                                            home_icon(ui, tokens, Icon::Calendar, 42.0);
                                            ui.add_space(12.0);
                                            ui.label(
                                                RichText::new(
                                                    "Connect your calendar to view upcoming events\nand join your next call",
                                                )
                                                .font(fonts::regular(12.5))
                                                .color(tokens.text_muted),
                                            );
                                            ui.add_space(14.0);
                                            if home_provider_row(ui, tokens, "Google Calendar") {
                                                self.toast.info(
                                                    "Calendar integrations aren't part of Maham yet",
                                                );
                                            }
                                            ui.add_space(6.0);
                                            if home_provider_row(ui, tokens, "Microsoft Outlook") {
                                                self.toast.info(
                                                    "Calendar integrations aren't part of Maham yet",
                                                );
                                            }
                                        });
                                    }
                                    "my_work" => {
                                        if assigned.is_empty() {
                                            ui.add_space(64.0);
                                            ui.vertical_centered(|ui| {
                                                home_icon(ui, tokens, Icon::Layers, 40.0);
                                                ui.add_space(12.0);
                                                ui.label(
                                                    RichText::new(
                                                        "Tasks and Reminders assigned to you will show here.",
                                                    )
                                                    .font(fonts::regular(12.0))
                                                    .color(tokens.text_muted),
                                                );
                                                ui.add_space(12.0);
                                                if widgets::button(
                                                    ui,
                                                    tokens,
                                                    "+ Add task or reminder",
                                                    ButtonStyle::Secondary,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    add_task = true;
                                                }
                                            });
                                        } else {
                                            for (index, (key, title, status)) in
                                                assigned.iter().enumerate()
                                            {
                                                if home_task_row(ui, tokens, index, title, status, "")
                                                {
                                                    chosen_task = Some(key.clone());
                                                }
                                            }
                                        }
                                    }
                                    "assigned" => {
                                        if assigned.is_empty() {
                                            ui.add_space(64.0);
                                            ui.vertical_centered(|ui| {
                                                home_icon(ui, tokens, Icon::CheckCircle, 40.0);
                                                ui.add_space(12.0);
                                                ui.label(
                                                    RichText::new(
                                                        "Tasks assigned to you will appear here.",
                                                    )
                                                    .font(fonts::regular(12.0))
                                                    .color(tokens.text_muted),
                                                );
                                                ui.add_space(12.0);
                                                if widgets::button(
                                                    ui,
                                                    tokens,
                                                    "+ Create a task",
                                                    ButtonStyle::Secondary,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    add_task = true;
                                                }
                                            });
                                        } else {
                                            for (index, (key, title, status)) in
                                                assigned.iter().enumerate()
                                            {
                                                if home_task_row(ui, tokens, index, title, status, "")
                                                {
                                                    chosen_task = Some(key.clone());
                                                }
                                            }
                                        }
                                    }
                                    "docs" => {
                                        if docs.is_empty() {
                                            home_empty_state(
                                                ui,
                                                tokens,
                                                Icon::Doc,
                                                "Docs you update will appear here.",
                                            );
                                        }
                                        for (id, title, updated) in &docs {
                                            if home_icon_row(
                                                ui,
                                                tokens,
                                                title,
                                                updated,
                                                Icon::Doc,
                                                tokens.accent,
                                            ) {
                                                chosen_doc = Some(id.clone());
                                            }
                                        }
                                    }
                                    "goals" => {
                                        if goals.is_empty() {
                                            home_empty_state(
                                                ui,
                                                tokens,
                                                Icon::Trophy,
                                                "Create a goal to track progress here.",
                                            );
                                        }
                                        for (name, progress) in &goals {
                                            if home_goal_row(ui, tokens, name, *progress) {
                                                open_goals = true;
                                            }
                                        }
                                    }
                                    "time" => {
                                        if time_rows.is_empty() {
                                            home_empty_state(
                                                ui,
                                                tokens,
                                                Icon::Clock,
                                                "Tracked time will appear here.",
                                            );
                                        } else {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} tracked",
                                                    maham_engine::format_duration(total_tracked)
                                                ))
                                                .font(fonts::regular(11.0))
                                                .color(tokens.text_faint),
                                            );
                                            ui.add_space(4.0);
                                        }
                                        for (key, title, seconds) in &time_rows {
                                            if home_icon_row(
                                                ui,
                                                tokens,
                                                title,
                                                &maham_engine::format_duration(*seconds),
                                                Icon::Clock,
                                                tokens.info,
                                            ) {
                                                chosen_task = Some(key.clone());
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            });
                        }
                    });
                    ui.add_space(gap);
                }
                ui.add_space(16.0);
            });

        if self.home_cards_open {
            self.show_home_cards(ui.ctx(), tokens);
        }
        if let Some(id) = chosen_doc {
            self.open_docs();
            self.select_doc(&id);
        }
        if open_goals {
            self.open_goals();
        }
        if let Some(key) = chosen_task {
            self.home_task_open = true;
            let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
        }
        if add_task {
            self.open_new_task();
        }
    }

    fn show_home_cards(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        if !self.home_cards_open {
            return;
        }
        enum CardAction {
            Move(usize, isize),
            Remove(usize),
            Add(String),
            Close,
        }
        let mut action = None;
        let enabled: Vec<String> = self
            .prefs
            .home_cards
            .iter()
            .filter(|card| HOME_CARD_DEFS.iter().any(|(id, _, _)| id == card))
            .cloned()
            .collect();
        let disabled: Vec<(&str, &str, &str)> = HOME_CARD_DEFS
            .iter()
            .filter(|(id, _, _)| !enabled.iter().any(|card| card == id))
            .copied()
            .collect();
        let modal = egui::Modal::new(egui::Id::unique("home-cards"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .inner_margin(Margin::same(20))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                egui::Modal::default_area(egui::Id::unique("home-cards"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ctx, |ui| {
            ui.set_width(420.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Manage cards")
                        .font(fonts::semibold(18.0))
                        .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        action = Some(CardAction::Close);
                    }
                });
            });
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new("Choose which cards appear on Home and in what order.")
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
            );
            ui.add_space(SPACE_4);
            ui.label(
                RichText::new("Shown")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_faint),
            );
            ui.add_space(SPACE_1);
            for (index, id) in enabled.iter().enumerate() {
                let Some((_, title, description)) = HOME_CARD_DEFS
                    .iter()
                    .find(|(candidate, _, _)| candidate == id)
                else {
                    continue;
                };
                Frame::NONE
                    .fill(tokens.panel_alt)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            widgets::paint_icon(
                                ui.painter(),
                                Rect::from_min_size(ui.cursor().min, egui::vec2(14.0, 14.0)),
                                home_card_icon(id),
                                tokens.text_muted,
                                Color32::TRANSPARENT,
                            );
                            ui.add_space(22.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(*title)
                                        .font(fonts::medium(12.5))
                                        .color(tokens.text),
                                );
                                ui.label(
                                    RichText::new(*description)
                                        .font(fonts::regular(10.5))
                                        .color(tokens.text_faint),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_enabled_ui(enabled.len() > 1, |ui| {
                                    if widgets::icon_button_sized(
                                        ui,
                                        tokens,
                                        Icon::Close,
                                        &format!("Hide {title}"),
                                        false,
                                        24.0,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::Remove(index));
                                    }
                                });
                                ui.add_enabled_ui(index + 1 < enabled.len(), |ui| {
                                    if widgets::icon_button_sized(
                                        ui,
                                        tokens,
                                        Icon::ChevronDown,
                                        &format!("Move {title} down"),
                                        false,
                                        24.0,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::Move(index, 1));
                                    }
                                });
                                ui.add_enabled_ui(index > 0, |ui| {
                                    if widgets::icon_button_sized(
                                        ui,
                                        tokens,
                                        Icon::ChevronUp,
                                        &format!("Move {title} up"),
                                        false,
                                        24.0,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::Move(index, -1));
                                    }
                                });
                            });
                        });
                    });
                ui.add_space(SPACE_1);
            }
            if !disabled.is_empty() {
                ui.add_space(SPACE_3);
                ui.label(
                    RichText::new("Available cards")
                        .font(fonts::medium(11.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(SPACE_1);
                for (id, title, description) in disabled {
                    Frame::NONE
                        .fill(tokens.card)
                        .stroke(Stroke::new(1.0, tokens.border))
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                widgets::paint_icon(
                                    ui.painter(),
                                    Rect::from_min_size(ui.cursor().min, egui::vec2(14.0, 14.0)),
                                    home_card_icon(id),
                                    tokens.text_faint,
                                    Color32::TRANSPARENT,
                                );
                                ui.add_space(22.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(title)
                                            .font(fonts::medium(12.5))
                                            .color(tokens.text),
                                    );
                                    ui.label(
                                        RichText::new(description)
                                            .font(fonts::regular(10.5))
                                            .color(tokens.text_faint),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::icon_button_sized(
                                        ui,
                                        tokens,
                                        Icon::Plus,
                                        &format!("Add {title}"),
                                        false,
                                        24.0,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::Add(id.to_owned()));
                                    }
                                });
                            });
                        });
                    ui.add_space(SPACE_1);
                }
            }
            ui.add_space(SPACE_3);
            if widgets::button(ui, tokens, "Done", ButtonStyle::Primary, true).clicked() {
                action = Some(CardAction::Close);
            }
        });

        match action {
            Some(CardAction::Move(index, offset)) => {
                let target = (index as isize + offset)
                    .clamp(0, self.prefs.home_cards.len() as isize - 1)
                    as usize;
                if target != index && index < self.prefs.home_cards.len() {
                    let card = self.prefs.home_cards.remove(index);
                    self.prefs.home_cards.insert(target, card);
                }
            }
            Some(CardAction::Remove(index)) => {
                if self.prefs.home_cards.len() > 1 && index < self.prefs.home_cards.len() {
                    self.prefs.home_cards.remove(index);
                }
            }
            Some(CardAction::Add(id)) => {
                if !self.prefs.home_cards.contains(&id) {
                    self.prefs.home_cards.push(id);
                }
            }
            Some(CardAction::Close) => self.home_cards_open = false,
            None => {}
        }
        if ctx.input(|input| input.key_pressed(Key::Escape)) {
            self.home_cards_open = false;
        }
    }

    fn handle_list_keyboard(&mut self, ui: &mut Ui, visible: &[Task]) {
        if visible.is_empty()
            || self.home_view
            || self.prefs.board_view
            || self.prefs.calendar_view
            || self.prefs.workload_view
            || self.prefs.gantt_view
            || self.prefs.activity_view
            || self.prefs.timeline_view
            || self.column_manager.is_open()
            || egui::Popup::is_any_open(ui.ctx())
            || ui.ctx().egui_wants_keyboard_input()
        {
            return;
        }
        let shift = ui.input(|input| input.modifiers.shift);
        let next = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown))
            || ui.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::ArrowDown));
        let previous = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp))
            || ui.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::ArrowUp));
        if !next && !previous {
            return;
        }
        let keys: Vec<String> = visible.iter().map(|task| task.key()).collect();
        let current = self
            .engine
            .selected_key()
            .and_then(|key| keys.iter().position(|candidate| candidate == key));
        let target = if next {
            match current {
                Some(index) => (index + 1).min(keys.len() - 1),
                None => 0,
            }
        } else {
            match current {
                Some(index) => index.saturating_sub(1),
                None => keys.len() - 1,
            }
        };
        let key = keys[target].clone();
        if shift {
            let start = self
                .last_selected_task
                .as_ref()
                .and_then(|last| keys.iter().position(|candidate| candidate == last))
                .or(current)
                .unwrap_or(target);
            let (start, end) = if start <= target {
                (start, target)
            } else {
                (target, start)
            };
            for key in &keys[start..=end] {
                self.selected_tasks.insert(key.clone());
            }
        } else {
            self.selected_tasks.clear();
        }
        self.last_selected_task = Some(key.clone());
        let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
    }

    fn show_central(&mut self, ui: &mut Ui) {
        if self.view_picker_open
            && (self.prefs.active_view != self.view_picker_from
                || self.engine.list_filter() != &self.view_picker_scope
                || self.home_view
                || self.inbox_view
                || self.dashboard_view
                || self.docs_view
                || self.goals_view
                || self.people_view
                || self.whiteboards_view
                || self.automations_view
                || self.comment_page.is_some())
        {
            self.close_view_picker();
        }
        if !self.docs_view && self.doc_dirty {
            self.save_doc();
        }
        if self.task_expanded {
            if self.engine.selected_key().is_some() {
                self.show_expanded_task(ui);
                return;
            }
            self.task_expanded = false;
            self.editor.set_expanded(false);
        }
        if self.comment_page.is_some()
            && (self.home_view
                || self.inbox_view
                || self.dashboard_view
                || self.docs_view
                || self.engine.list_filter().is_active()
                || self.engine.filter() != Filter::All
                || self.prefs.board_view
                || self.prefs.calendar_view
                || self.prefs.workload_view
                || self.prefs.gantt_view
                || self.prefs.activity_view
                || self.prefs.timeline_view)
        {
            self.comment_page = None;
        }
        if self.docs_view
            && (self.engine.list_filter().is_active()
                || self.engine.filter() != Filter::All
                || self.prefs.board_view
                || self.prefs.calendar_view
                || self.prefs.workload_view
                || self.prefs.gantt_view
                || self.prefs.activity_view
                || self.prefs.timeline_view)
        {
            self.save_doc();
            self.docs_view = false;
        }
        if self.goals_view
            && (self.home_view
                || self.inbox_view
                || self.dashboard_view
                || self.docs_view
                || self.people_view
                || self.whiteboards_view
                || self.automations_view
                || self.comment_page.is_some()
                || self.engine.list_filter().is_active()
                || self.engine.filter() != Filter::All
                || self.prefs.board_view
                || self.prefs.calendar_view
                || self.prefs.workload_view
                || self.prefs.gantt_view
                || self.prefs.activity_view
                || self.prefs.timeline_view)
        {
            self.goals_view = false;
        }
        if self.people_view
            && (self.home_view
                || self.inbox_view
                || self.dashboard_view
                || self.docs_view
                || self.goals_view
                || self.whiteboards_view
                || self.automations_view
                || self.comment_page.is_some()
                || self.engine.list_filter().is_active()
                || self.engine.filter() != Filter::All
                || self.prefs.board_view
                || self.prefs.calendar_view
                || self.prefs.workload_view
                || self.prefs.gantt_view
                || self.prefs.activity_view
                || self.prefs.timeline_view)
        {
            self.people_view = false;
        }
        if self.whiteboards_view
            && (self.home_view
                || self.inbox_view
                || self.dashboard_view
                || self.docs_view
                || self.goals_view
                || self.people_view
                || self.automations_view
                || self.comment_page.is_some()
                || self.engine.list_filter().is_active()
                || self.engine.filter() != Filter::All
                || self.prefs.board_view
                || self.prefs.calendar_view
                || self.prefs.workload_view
                || self.prefs.gantt_view
                || self.prefs.activity_view
                || self.prefs.timeline_view)
        {
            self.whiteboards_view = false;
        }
        if self.automations_view
            && (self.home_view
                || self.inbox_view
                || self.dashboard_view
                || self.docs_view
                || self.goals_view
                || self.people_view
                || self.whiteboards_view
                || self.comment_page.is_some()
                || self.engine.list_filter().is_active()
                || self.engine.filter() != Filter::All
                || self.prefs.board_view
                || self.prefs.calendar_view
                || self.prefs.workload_view
                || self.prefs.gantt_view
                || self.prefs.activity_view
                || self.prefs.timeline_view)
        {
            self.automations_view = false;
        }
        if self.dashboard_view
            && (self.engine.list_filter().is_active()
                || self.engine.filter() != Filter::All
                || self.prefs.board_view
                || self.prefs.calendar_view
                || self.prefs.workload_view
                || self.prefs.gantt_view
                || self.prefs.activity_view
                || self.prefs.timeline_view)
        {
            self.dashboard_view = false;
            self.docs_view = false;
        }
        if self.inbox_view
            && (self.engine.list_filter().is_active()
                || self.engine.filter() != Filter::All
                || self.prefs.board_view
                || self.prefs.calendar_view
                || self.prefs.workload_view
                || self.prefs.gantt_view
                || self.prefs.activity_view
                || self.prefs.timeline_view)
        {
            self.inbox_view = false;
            self.dashboard_view = false;
            self.docs_view = false;
        }
        if self.home_view
            && (self.engine.list_filter().is_active() || self.engine.filter() != Filter::All)
        {
            self.home_view = false;
            self.inbox_view = false;
            self.dashboard_view = false;
            self.docs_view = false;
        }
        let tokens = self.tokens;
        if self.home_view
            || self.inbox_view
            || self.dashboard_view
            || self.docs_view
            || self.goals_view
            || self.people_view
            || self.whiteboards_view
            || self.automations_view
            || self.comment_page.is_some()
            || self.prefs.calendar_view
            || self.prefs.workload_view
            || self.prefs.gantt_view
            || self.prefs.activity_view
            || self.prefs.timeline_view
        {
            self.customize_view_open = false;
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin {
                left: CENTRAL_PAD_LEFT as i8,
                right: CENTRAL_PAD_RIGHT as i8,
                top: 0,
                bottom: 0,
            }))
            .show(ui, |ui| {
                if self.home_view {
                    self.show_home(ui, &tokens);
                    return;
                }
                if self.inbox_view {
                    self.show_inbox(ui, &tokens);
                    return;
                }
                if self.dashboard_view {
                    self.show_dashboard(ui, &tokens);
                    return;
                }
                if self.docs_view {
                    self.show_docs(ui, &tokens);
                    return;
                }
                if let Some(page) = self.comment_page {
                    self.show_comment_page(ui, &tokens, page);
                    return;
                }
                if self.goals_view {
                    self.show_goals(ui, &tokens);
                    return;
                }
                if self.whiteboards_view {
                    self.whiteboards_page
                        .show(ui, &tokens, &mut self.engine, &mut self.toast);
                    return;
                }
                if self.automations_view {
                    self.automations_page
                        .show(ui, &tokens, &mut self.engine, &mut self.toast);
                    return;
                }
                if self.people_view {
                    let tasks = self.engine.tasks().to_vec();
                    let action = self.people_page.show(
                        ui,
                        &tokens,
                        &mut self.engine,
                        &tasks,
                        &mut self.toast,
                    );
                    match action {
                        Some(PeoplePageAction::ViewTasks { person }) => {
                            self.open_person_tasks(&person, None);
                        }
                        Some(PeoplePageAction::OpenTask { person, key }) => {
                            self.open_person_tasks(&person, Some(key));
                        }
                        None => {}
                    }
                    return;
                }
                let include_subtasks = self.prefs.show_subtasks && !self.prefs.board_view;
                let visible: Vec<Task> = if include_subtasks {
                    self.engine
                        .visible_tasks_with_subtasks()
                        .into_iter()
                        .cloned()
                        .collect()
                } else {
                    self.engine.visible_tasks().into_iter().cloned().collect()
                };
                self.handle_list_keyboard(ui, &visible);
                let tabs_bottom = self.central_header(ui, &tokens, visible.len());
                self.last_tabs_bottom = tabs_bottom;

                if self.view_picker_open {
                    self.show_view_picker(ui, &tokens);
                    return;
                }

                if self.customize_view_open {
                    self.show_customize_view(ui, &tokens, tabs_bottom);
                }

                if self.prefs.calendar_view {
                    self.show_calendar(ui, &tokens, &visible);
                    self.show_bulk_bar(ui.ctx(), &tokens);
                    return;
                }
                if self.prefs.workload_view {
                    self.show_workload(ui, &tokens, &visible);
                    self.show_bulk_bar(ui.ctx(), &tokens);
                    return;
                }
                if self.prefs.gantt_view {
                    self.show_gantt(ui, &tokens, &visible);
                    self.show_bulk_bar(ui.ctx(), &tokens);
                    return;
                }
                if self.prefs.timeline_view {
                    self.show_timeline(ui, &tokens, &visible);
                    self.show_bulk_bar(ui.ctx(), &tokens);
                    return;
                }
                if self.prefs.activity_view {
                    self.show_activity(ui, &tokens, &visible);
                    self.show_bulk_bar(ui.ctx(), &tokens);
                    return;
                }

                if visible.is_empty() {
                    self.central_empty(ui, &tokens);
                    return;
                }

                let table_view = self
                    .engine
                    .config()
                    .views
                    .iter()
                    .find(|view| view.id == self.prefs.active_view)
                    .is_some_and(|view| view.kind == ViewKind::Table);
                let grouped = self.prefs.group_by != "none" && !table_view;

                if self.prefs.board_view {
                    self.show_board(ui, &tokens, &visible);
                } else {
                    self.show_list_view(ui, &tokens, &visible, grouped, table_view);
                }
                self.show_bulk_bar(ui.ctx(), &tokens);
            });
    }

    fn show_bulk_bar(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        if !self.selected_tasks.is_empty() {
            let existing: HashSet<String> =
                self.engine.tasks().iter().map(|task| task.key()).collect();
            self.selected_tasks.retain(|key| existing.contains(key));
        }
        if self.selected_tasks.is_empty() {
            return;
        }

        enum BulkAction {
            Status(String),
            Priority(Priority),
            Assign(String),
            Due(Option<chrono::NaiveDate>),
            Tag(String),
            Move(Option<String>),
            Copy,
            Duplicate,
            Archive,
            CustomField(String, Option<FieldValue>),
            ConvertToSubtask(String),
            Delete,
            Clear,
        }

        let count = self.selected_tasks.len();
        let keys: Vec<String> = self.selected_tasks.iter().cloned().collect();
        let mut action: Option<BulkAction> = None;
        let lists = self.engine.list_summaries();
        let fields = self.engine.fields().to_vec();
        let parent_candidates: Vec<(String, String)> = self
            .engine
            .tasks()
            .iter()
            .filter(|task| {
                !task.archived
                    && task.parent.is_none()
                    && !self.selected_tasks.contains(&task.key())
            })
            .map(|task| (task.key(), task.title.clone()))
            .collect();

        egui::Area::new(egui::Id::unique("bulk-action-bar"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -61.0))
            .show(ctx, |ui| {
                let bar_fill = if tokens.dark {
                    Color32::from_rgb(42, 42, 42)
                } else {
                    tokens.panel_alt
                };
                Frame::NONE
                    .fill(bar_fill)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(8, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let label = format!(
                                "{count} task{} selected",
                                if count == 1 { "" } else { "s" }
                            );
                            let galley = ui.painter().layout_no_wrap(
                                label.clone(),
                                fonts::regular(14.0),
                                Color32::WHITE,
                            );
                            let count_width = (galley.size().x + 50.0).max(138.0);
                            let (count_rect, count_response) = ui
                                .allocate_exact_size(egui::vec2(count_width, 32.0), Sense::click());
                            ui.painter().rect(
                                count_rect,
                                CornerRadius::same(8),
                                Color32::TRANSPARENT,
                                Stroke::new(
                                    1.0,
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 34),
                                ),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().galley(
                                egui::pos2(
                                    count_rect.left() + 11.0,
                                    count_rect.center().y - galley.size().y / 2.0,
                                ),
                                galley,
                                Color32::WHITE,
                            );
                            ui.painter().text(
                                egui::pos2(count_rect.right() - 11.0, count_rect.center().y),
                                Align2::RIGHT_CENTER,
                                "x",
                                fonts::regular(13.0),
                                tokens.text_muted,
                            );
                            count_response.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Button, true, "Deselect all")
                            });
                            if count_response.clicked() {
                                action = Some(BulkAction::Clear);
                            }
                            ui.add_space(8.0);
                            ui.painter().vline(
                                ui.cursor().left(),
                                (ui.cursor().top() + 8.0)..=(ui.cursor().top() + 24.0),
                                Stroke::new(1.0, tokens.border_strong),
                            );
                            ui.add_space(8.0);

                            let status = bulk_button(ui, tokens, Icon::Circle, "Status", true);
                            let statuses = self.scope_statuses();
                            egui::Popup::menu(&status).show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                for status in statuses {
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::Circle,
                                        &status.name,
                                        tokens.status_def_color(&status),
                                    )
                                    .clicked()
                                    {
                                        action = Some(BulkAction::Status(status.id.clone()));
                                        ui.close();
                                    }
                                }
                            });

                            let priority = bulk_button(ui, tokens, Icon::Flag, "Priority", true);
                            egui::Popup::menu(&priority).show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                for priority in Priority::ALL {
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::Flag,
                                        priority.label(),
                                        tokens.priority_color(priority),
                                    )
                                    .clicked()
                                    {
                                        action = Some(BulkAction::Priority(priority));
                                        ui.close();
                                    }
                                }
                            });

                            let assign = bulk_button(ui, tokens, Icon::Users, "Assignees", true);
                            egui::Popup::menu(&assign).show(|ui| {
                                ui.set_min_width(220.0);
                                widgets::menu_ui(ui, tokens);
                                for name in self.engine.assignees() {
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::Users,
                                        &name,
                                        tokens.text_muted,
                                    )
                                    .clicked()
                                    {
                                        action = Some(BulkAction::Assign(name));
                                        ui.close();
                                    }
                                }
                                widgets::menu_separator(ui, tokens);
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut self.bulk_assignee)
                                        .font(fonts::regular(12.0))
                                        .hint_text("Name")
                                        .desired_width(200.0)
                                        .id_salt("bulk-assignee"),
                                );
                                if response.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                                {
                                    let name = self.bulk_assignee.trim().to_owned();
                                    if !name.is_empty() {
                                        action = Some(BulkAction::Assign(name));
                                        ui.close();
                                    }
                                }
                            });

                            let dates = bulk_button(ui, tokens, Icon::Calendar, "Dates", true);
                            egui::Popup::menu(&dates).show(|ui| {
                                ui.set_min_width(220.0);
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut self.bulk_date)
                                        .font(fonts::regular(12.0))
                                        .hint_text("YYYY-MM-DD")
                                        .desired_width(200.0)
                                        .id_salt("bulk-date"),
                                );
                                if response.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                                {
                                    let due = chrono::NaiveDate::parse_from_str(
                                        self.bulk_date.trim(),
                                        "%Y-%m-%d",
                                    )
                                    .ok();
                                    action = Some(BulkAction::Due(due));
                                    ui.close();
                                }
                            });

                            let fields_button =
                                bulk_button(ui, tokens, Icon::Grid, "Custom Fields", true);
                            egui::Popup::menu(&fields_button).show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                if fields.is_empty() {
                                    ui.label(
                                        RichText::new("No custom fields")
                                            .font(fonts::regular(11.0))
                                            .color(tokens.text_faint),
                                    );
                                }
                                for field in &fields {
                                    let active = self.bulk_field.as_deref() == Some(&field.id);
                                    if widgets::menu_item_selected(
                                        ui,
                                        tokens,
                                        Icon::Grid,
                                        &field.name,
                                        tokens.text_muted,
                                        active,
                                    )
                                    .clicked()
                                    {
                                        self.bulk_field = Some(field.id.clone());
                                        self.bulk_field_value.clear();
                                    }
                                }
                                if let Some(field) = self
                                    .bulk_field
                                    .as_deref()
                                    .and_then(|id| fields.iter().find(|field| field.id == id))
                                {
                                    widgets::menu_separator(ui, tokens);
                                    ui.set_min_width(220.0);
                                    let hint = match field.kind {
                                        maham_engine::FieldKind::Checkbox => "true or false",
                                        maham_engine::FieldKind::Labels => {
                                            "Labels, comma separated"
                                        }
                                        kind if kind.is_numeric() => "Number",
                                        maham_engine::FieldKind::Date => "YYYY-MM-DD",
                                        _ => "Value",
                                    };
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.bulk_field_value)
                                            .font(fonts::regular(12.0))
                                            .hint_text(hint)
                                            .desired_width(200.0)
                                            .id_salt("bulk-field-value"),
                                    );
                                    if widgets::button(
                                        ui,
                                        tokens,
                                        "Apply",
                                        ButtonStyle::Primary,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        let raw = self.bulk_field_value.trim();
                                        let value = if raw.is_empty() {
                                            None
                                        } else {
                                            match field.kind {
                                                kind if kind.is_numeric() => {
                                                    raw.parse::<f64>().ok().map(FieldValue::Number)
                                                }
                                                maham_engine::FieldKind::Checkbox => {
                                                    Some(FieldValue::Bool(matches!(
                                                        raw.to_lowercase().as_str(),
                                                        "true" | "1" | "yes" | "y"
                                                    )))
                                                }
                                                maham_engine::FieldKind::Labels => {
                                                    let labels: Vec<String> = raw
                                                        .split(',')
                                                        .map(str::trim)
                                                        .filter(|value| !value.is_empty())
                                                        .map(str::to_owned)
                                                        .collect();
                                                    (!labels.is_empty())
                                                        .then_some(FieldValue::List(labels))
                                                }
                                                _ => Some(FieldValue::Text(raw.to_owned())),
                                            }
                                        };
                                        action =
                                            Some(BulkAction::CustomField(field.id.clone(), value));
                                        ui.close();
                                    }
                                }
                            });
                            let tags = bulk_button(ui, tokens, Icon::Tag, "Tags", true);
                            egui::Popup::menu(&tags).show(|ui| {
                                ui.set_min_width(220.0);
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut self.bulk_tag)
                                        .font(fonts::regular(12.0))
                                        .hint_text("Tag")
                                        .desired_width(200.0)
                                        .id_salt("bulk-tag"),
                                );
                                if response.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                                {
                                    let tag = self.bulk_tag.trim().to_owned();
                                    if !tag.is_empty() {
                                        action = Some(BulkAction::Tag(tag));
                                        ui.close();
                                    }
                                }
                            });

                            let move_button =
                                bulk_button(ui, tokens, Icon::Folder, "Move/Add", true);
                            egui::Popup::menu(&move_button).show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                for (list, _) in &lists {
                                    let label = list_name(list);
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::List,
                                        label,
                                        tokens.text_muted,
                                    )
                                    .clicked()
                                    {
                                        action = Some(BulkAction::Move(Some(list.clone())));
                                        ui.close();
                                    }
                                }
                                widgets::menu_separator(ui, tokens);
                                if widgets::menu_item(
                                    ui,
                                    tokens,
                                    Icon::Inbox,
                                    "Inbox",
                                    tokens.text_muted,
                                )
                                .clicked()
                                {
                                    action = Some(BulkAction::Move(None));
                                    ui.close();
                                }
                            });

                            let convert = bulk_button(
                                ui,
                                tokens,
                                Icon::ArrowRight,
                                "Convert to Subtask",
                                true,
                            );
                            egui::Popup::menu(&convert).show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                if parent_candidates.is_empty() {
                                    ui.label(
                                        RichText::new("No parent tasks")
                                            .font(fonts::regular(11.0))
                                            .color(tokens.text_faint),
                                    );
                                }
                                for (parent_key, title) in &parent_candidates {
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::ArrowRight,
                                        title,
                                        tokens.text_muted,
                                    )
                                    .clicked()
                                    {
                                        action =
                                            Some(BulkAction::ConvertToSubtask(parent_key.clone()));
                                        ui.close();
                                    }
                                }
                            });
                            ui.painter().vline(
                                ui.cursor().left() + 4.0,
                                (ui.cursor().top() + 8.0)..=(ui.cursor().top() + 24.0),
                                Stroke::new(1.0, tokens.border_strong),
                            );
                            ui.add_space(8.0);
                            let copy = bulk_button(ui, tokens, Icon::Doc, "Copy", true);
                            if copy.clicked() {
                                action = Some(BulkAction::Copy);
                            }
                            let duplicate = bulk_icon_button(
                                ui,
                                tokens,
                                Icon::Layers,
                                "Duplicate",
                                true,
                                false,
                            );
                            if duplicate.clicked() {
                                action = Some(BulkAction::Duplicate);
                            }
                            let archive =
                                bulk_icon_button(ui, tokens, Icon::Inbox, "Archive", true, false);
                            if archive.clicked() {
                                action = Some(BulkAction::Archive);
                            }
                            let delete =
                                bulk_icon_button(ui, tokens, Icon::Trash, "Delete", true, true);
                            if delete.clicked() {
                                action = Some(BulkAction::Delete);
                            }
                            let more = bulk_button(ui, tokens, Icon::Ellipsis, "More", true);
                            egui::Popup::menu(&more).show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                if widgets::menu_item(
                                    ui,
                                    tokens,
                                    Icon::Close,
                                    "Clear selection",
                                    tokens.text_muted,
                                )
                                .clicked()
                                {
                                    action = Some(BulkAction::Clear);
                                    ui.close();
                                }
                            });
                        });
                    });
            });

        match action {
            Some(BulkAction::Status(status)) => {
                for key in &keys {
                    let _ = self.engine.execute(Command::UpdateTask {
                        key: key.clone(),
                        patch: TaskPatch {
                            status: Some(status.clone()),
                            ..Default::default()
                        },
                    });
                }
                self.selected_tasks.clear();
            }
            Some(BulkAction::Priority(priority)) => {
                for key in &keys {
                    let _ = self.engine.execute(Command::UpdateTask {
                        key: key.clone(),
                        patch: TaskPatch {
                            priority: Some(priority),
                            ..Default::default()
                        },
                    });
                }
                self.selected_tasks.clear();
            }
            Some(BulkAction::Duplicate) => {
                for key in &keys {
                    let _ = self
                        .engine
                        .execute(Command::DuplicateTask { key: key.clone() });
                }
                self.selected_tasks.clear();
            }
            Some(BulkAction::Archive) => {
                for key in &keys {
                    let _ = self.engine.execute(Command::SetTaskArchived {
                        key: key.clone(),
                        archived: true,
                    });
                }
                self.selected_tasks.clear();
            }
            Some(BulkAction::Assign(name)) => {
                for key in &keys {
                    if let Some(task) = self.engine.task(key).cloned() {
                        if !task.assignees.iter().any(|person| person == &name) {
                            let mut assignees = task.assignees;
                            assignees.push(name.clone());
                            let _ = self.engine.execute(Command::UpdateTask {
                                key: key.clone(),
                                patch: TaskPatch {
                                    assignees: Some(assignees),
                                    ..Default::default()
                                },
                            });
                        }
                    }
                }
                self.bulk_assignee.clear();
                self.selected_tasks.clear();
            }
            Some(BulkAction::Due(due)) => {
                for key in &keys {
                    let _ = self.engine.execute(Command::UpdateTask {
                        key: key.clone(),
                        patch: TaskPatch {
                            due_date: Some(due),
                            ..Default::default()
                        },
                    });
                }
                self.bulk_date.clear();
                self.selected_tasks.clear();
            }
            Some(BulkAction::Tag(tag)) => {
                for key in &keys {
                    if let Some(task) = self.engine.task(key).cloned() {
                        if !task.tags.iter().any(|existing| existing == &tag) {
                            let mut tags = task.tags;
                            tags.push(tag.clone());
                            let _ = self.engine.execute(Command::UpdateTask {
                                key: key.clone(),
                                patch: TaskPatch {
                                    tags: Some(tags),
                                    ..Default::default()
                                },
                            });
                        }
                    }
                }
                self.bulk_tag.clear();
                self.selected_tasks.clear();
            }
            Some(BulkAction::Move(list)) => {
                for key in &keys {
                    let _ = self.engine.execute(Command::MoveTaskToList {
                        key: key.clone(),
                        list: list.clone(),
                    });
                }
                self.selected_tasks.clear();
            }
            Some(BulkAction::Copy) => {
                let text = keys
                    .iter()
                    .filter_map(|key| self.engine.task(key).map(|task| task.title.clone()))
                    .collect::<Vec<_>>()
                    .join("\n");
                ctx.copy_text(text);
                self.toast.info("Copied task titles");
            }
            Some(BulkAction::CustomField(field, value)) => {
                for key in &keys {
                    let _ = self.engine.execute(Command::SetTaskField {
                        key: key.clone(),
                        field: field.clone(),
                        value: value.clone(),
                    });
                }
                self.bulk_field_value.clear();
                self.selected_tasks.clear();
            }
            Some(BulkAction::ConvertToSubtask(parent)) => {
                for key in &keys {
                    let _ = self.engine.execute(Command::SetTaskParent {
                        key: key.clone(),
                        parent: Some(parent.clone()),
                    });
                }
                self.selected_tasks.clear();
            }
            Some(BulkAction::Delete) => {
                for key in &keys {
                    let _ = self
                        .engine
                        .execute(Command::DeleteTask { key: key.clone() });
                }
                self.selected_tasks.clear();
            }
            Some(BulkAction::Clear) => self.selected_tasks.clear(),
            None => {}
        }
    }

    fn build_list_groups<'a>(
        &self,
        visible: &'a [Task],
        tokens: &Tokens,
        today: NaiveDate,
    ) -> Vec<ListGroup<'a>> {
        let mut groups: Vec<ListGroup<'a>> = Vec::new();
        match self.prefs.group_by.as_str() {
            "status" => {
                for status in self.scope_statuses() {
                    let label = status.name.to_uppercase();
                    groups.push(ListGroup {
                        key: label.clone(),
                        label,
                        tasks: visible
                            .iter()
                            .filter(|task| task.status == status.id)
                            .collect(),
                        color: tokens.status_def_color(&status),
                        filled: true,
                        icon: None,
                        avatar: None,
                        status: Some(status.kind),
                        value: GroupValue::Status(status.id.clone()),
                    });
                }
            }
            "task_type" => {
                for group in task_type_groups(visible, &self.engine.config().task_types) {
                    let color = group
                        .definition
                        .and_then(|definition| theme::parse_color(&definition.color))
                        .unwrap_or(tokens.text_muted);
                    let icon = group.definition.map_or(Icon::List, |definition| {
                        widgets::task_type_icon(&definition.icon)
                    });
                    let value = group.definition.map_or(GroupValue::None, |definition| {
                        GroupValue::TaskType(definition.id.clone())
                    });
                    groups.push(ListGroup {
                        key: group.key,
                        label: group.label,
                        tasks: group.tasks,
                        color,
                        filled: false,
                        icon: Some(icon),
                        avatar: None,
                        status: None,
                        value,
                    });
                }
            }
            "assignee" => {
                // Keep groups for deactivated people so their existing tasks
                // stay visible when a board is grouped by assignee.
                let mut names = self.engine.all_assignees();
                names.sort_by_key(|name| name.to_lowercase());
                for name in names {
                    let tasks = visible
                        .iter()
                        .filter(|task| {
                            task.assignees
                                .iter()
                                .any(|assignee| assignee.eq_ignore_ascii_case(&name))
                        })
                        .collect();
                    groups.push(ListGroup {
                        key: name.clone(),
                        label: name.clone(),
                        tasks,
                        color: Color32::TRANSPARENT,
                        filled: false,
                        icon: None,
                        avatar: Some(name.clone()),
                        status: None,
                        value: GroupValue::Assignee(Some(name)),
                    });
                }
                let label = "Unassigned".to_owned();
                groups.push(ListGroup {
                    key: label.clone(),
                    label,
                    tasks: visible
                        .iter()
                        .filter(|task| task.assignees.is_empty())
                        .collect(),
                    color: Color32::TRANSPARENT,
                    filled: false,
                    icon: None,
                    avatar: None,
                    status: None,
                    value: GroupValue::Assignee(None),
                });
            }
            "priority" => {
                for priority in Priority::ALL {
                    let label = priority.label().to_owned();
                    groups.push(ListGroup {
                        key: label.clone(),
                        label,
                        tasks: visible
                            .iter()
                            .filter(|task| task.priority == priority)
                            .collect(),
                        color: tokens.priority_color(priority),
                        filled: false,
                        icon: Some(Icon::Flag),
                        avatar: None,
                        status: None,
                        value: GroupValue::Priority(priority),
                    });
                }
            }
            "due" => {
                let buckets = [
                    ("Overdue", Icon::Calendar, tokens.danger),
                    ("Today", Icon::Calendar, tokens.accent),
                    ("Tomorrow", Icon::Calendar, tokens.text_muted),
                    ("This week", Icon::Calendar, tokens.text_muted),
                    ("Next week", Icon::Calendar, tokens.text_muted),
                    ("Later", Icon::Calendar, tokens.text_muted),
                    ("No due date", Icon::Calendar, tokens.text_faint),
                ];
                for (index, (label, icon, color)) in buckets.into_iter().enumerate() {
                    let label = label.to_owned();
                    groups.push(ListGroup {
                        key: label.clone(),
                        label: label.clone(),
                        tasks: visible
                            .iter()
                            .filter(|task| due_bucket(task, today) == index)
                            .collect(),
                        color,
                        filled: false,
                        icon: Some(icon),
                        avatar: None,
                        status: None,
                        value: GroupValue::Due(label),
                    });
                }
            }
            "tags" => {
                let mut tags: Vec<String> = Vec::new();
                for task in visible {
                    for tag in &task.tags {
                        if !tags.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
                            tags.push(tag.clone());
                        }
                    }
                }
                tags.sort_by_key(|tag| tag.to_lowercase());
                for tag in tags {
                    let color = table::option_color(&tag);
                    groups.push(ListGroup {
                        key: tag.clone(),
                        label: tag.clone(),
                        tasks: visible
                            .iter()
                            .filter(|task| {
                                task.tags
                                    .iter()
                                    .any(|candidate| candidate.eq_ignore_ascii_case(&tag))
                            })
                            .collect(),
                        color,
                        filled: true,
                        icon: Some(Icon::Tag),
                        avatar: None,
                        status: None,
                        value: GroupValue::Tag(Some(tag)),
                    });
                }
                let label = "No tags".to_owned();
                groups.push(ListGroup {
                    key: label.clone(),
                    label,
                    tasks: visible.iter().filter(|task| task.tags.is_empty()).collect(),
                    color: Color32::TRANSPARENT,
                    filled: false,
                    icon: Some(Icon::Tag),
                    avatar: None,
                    status: None,
                    value: GroupValue::Tag(None),
                });
            }
            other => {
                let field = other
                    .strip_prefix("field:")
                    .and_then(|id| self.engine.config().field(id))
                    .cloned();
                if let Some(field) = field {
                    if field.kind.uses_options() {
                        for option in &field.options {
                            let color = table::field_option_color(&field, option);
                            groups.push(ListGroup {
                                key: option.clone(),
                                label: option.clone(),
                                tasks: visible
                                    .iter()
                                    .filter(|task| match field.kind {
                                        maham_engine::FieldKind::Labels => {
                                            task.field(&field.id).is_some_and(|value| match value {
                                                FieldValue::List(values) => {
                                                    values.iter().any(|candidate| {
                                                        candidate.eq_ignore_ascii_case(option)
                                                    })
                                                }
                                                FieldValue::Text(text) => {
                                                    text.split(',').any(|candidate| {
                                                        candidate
                                                            .trim()
                                                            .eq_ignore_ascii_case(option)
                                                    })
                                                }
                                                _ => false,
                                            })
                                        }
                                        _ => task
                                            .field(&field.id)
                                            .and_then(FieldValue::as_text)
                                            .is_some_and(|value| value == option),
                                    })
                                    .collect(),
                                color,
                                filled: true,
                                icon: Some(Icon::Layers),
                                avatar: None,
                                status: None,
                                value: GroupValue::Field(field.id.clone(), option.clone()),
                            });
                        }
                    } else {
                        let mut values: Vec<(String, Vec<&Task>)> = Vec::new();
                        for task in visible {
                            let label = field_value_label(task.field(&field.id));
                            if let Some((_, tasks)) =
                                values.iter_mut().find(|(value, _)| *value == label)
                            {
                                tasks.push(task);
                            } else {
                                values.push((label, vec![task]));
                            }
                        }
                        values.sort_by_key(|(label, _)| label.to_lowercase());
                        for (label, tasks) in values {
                            groups.push(ListGroup {
                                key: label.clone(),
                                label: label.clone(),
                                tasks,
                                color: Color32::TRANSPARENT,
                                filled: false,
                                icon: Some(Icon::Layers),
                                avatar: None,
                                status: None,
                                value: GroupValue::Field(field.id.clone(), label),
                            });
                        }
                    }
                }
            }
        }
        finish_groups(
            &mut groups,
            self.prefs.show_empty_groups,
            self.prefs.group_descending,
            |group| group.tasks.is_empty(),
        );
        groups
    }

    fn show_group_add_row(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        layout: &table::TableLayout,
        group: &ListGroup<'_>,
        row_height: f32,
    ) {
        if self
            .group_add
            .as_ref()
            .is_some_and(|state| state.group == group.key)
        {
            self.show_group_draft_row(ui, tokens, layout, &group.key, &group.value, row_height);
            return;
        }
        let width = layout.total_width.max(ui.available_width());
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, row_height), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("Add task to {}", group.label),
            )
        });
        let Some(title_slot) = layout.title_slot() else {
            return;
        };
        let plus_center = egui::pos2(rect.left() + title_slot.x + 32.0, rect.center().y);
        if response.hovered() {
            ui.painter().rect_filled(
                Rect::from_min_size(
                    egui::pos2(rect.left() + title_slot.x + 18.0, rect.top() + 3.0),
                    egui::vec2(140.0, rect.height() - 6.0),
                ),
                CornerRadius::same(4),
                tokens.panel_hover,
            );
        }
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(plus_center, egui::vec2(14.0, 14.0)),
            Icon::Plus,
            if response.hovered() {
                tokens.text
            } else {
                tokens.text_faint
            },
            Color32::TRANSPARENT,
        );
        ui.painter().text(
            egui::pos2(plus_center.x + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            "Add Task",
            fonts::regular(13.0),
            tokens.text_muted,
        );
        if response.clicked() {
            self.group_add = Some(GroupAddState {
                group: group.key.clone(),
                draft: String::new(),
                focus: true,
            });
            self.collapsed_groups.remove(&group.key);
        }
    }

    fn show_group_draft_row(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        layout: &table::TableLayout,
        group_key: &str,
        value: &GroupValue,
        row_height: f32,
    ) {
        let width = layout.total_width.max(ui.available_width());
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, row_height), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, tokens.panel_alt);
        ui.painter().hline(
            rect.x_range(),
            rect.top(),
            Stroke::new(1.0, tokens.border_strong),
        );
        let Some(title_slot) = layout.title_slot() else {
            return;
        };
        let status_center = egui::pos2(rect.left() + title_slot.x + 32.0, rect.center().y);
        match value {
            GroupValue::Status(status_id) => {
                let (kind, color) = self
                    .engine
                    .config()
                    .status(status_id)
                    .map(|def| (def.kind, tokens.status_def_color(def)))
                    .unwrap_or((Status::Todo, tokens.text_faint));
                table::paint_status_colored(ui.painter(), status_center, kind, color);
            }
            GroupValue::TaskType(type_id) => {
                let definition = self.engine.config().task_type(type_id);
                let icon = definition.map_or(Icon::List, |def| widgets::task_type_icon(&def.icon));
                let color = definition
                    .and_then(|def| theme::parse_color(&def.color))
                    .unwrap_or(tokens.text_muted);
                widgets::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(status_center, egui::vec2(14.0, 14.0)),
                    icon,
                    color,
                    Color32::TRANSPARENT,
                );
            }
            _ => {
                ui.painter()
                    .circle_stroke(status_center, 6.5, Stroke::new(1.5, tokens.text_faint));
            }
        }
        let editor_rect = Rect::from_min_max(
            egui::pos2(rect.left() + title_slot.x + 52.0, rect.center().y - 11.0),
            egui::pos2(
                rect.left() + title_slot.x + title_slot.width - 12.0,
                rect.center().y + 11.0,
            ),
        );
        let mut commit = false;
        let mut cancel = false;
        {
            let Some(state) = self.group_add.as_mut() else {
                return;
            };
            let mut editor = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(editor_rect)
                    .layout(Layout::left_to_right(Align::Min))
                    .id_salt(("group-add-editor", group_key)),
            );
            let response = editor
                .add(
                    egui::TextEdit::singleline(&mut state.draft)
                        .font(fonts::medium(14.0))
                        .text_color(tokens.text)
                        .frame(Frame::NONE)
                        .margin(Margin::symmetric(0, 4))
                        .desired_width(editor_rect.width())
                        .id_salt(("group-add-input", group_key)),
                )
                .accessible_name("New task name");
            if state.focus {
                response.request_focus();
                state.focus = false;
            }
            if response.has_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                commit = true;
            }
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                cancel = true;
            }
            if response.lost_focus() && !commit && !cancel {
                if state.draft.trim().is_empty() {
                    cancel = true;
                } else {
                    commit = true;
                }
            }
        }
        if commit {
            let title = self
                .group_add
                .as_ref()
                .map(|state| state.draft.trim().to_owned())
                .unwrap_or_default();
            if !title.is_empty() {
                self.create_task_in_group(title, value.clone());
                if let Some(state) = self.group_add.as_mut() {
                    state.draft.clear();
                    state.focus = true;
                }
            }
        } else if cancel {
            self.group_add = None;
        }
    }

    fn create_task_in_group(&mut self, title: String, value: GroupValue) -> bool {
        let previous = self.engine.selected_key().map(str::to_owned);
        let list = match &value {
            GroupValue::Status(status) => self.default_list_for_status(status),
            _ => self.default_list(),
        };
        let outcome = match self.engine.execute(Command::CreateTask { title, list }) {
            Ok(outcome) => outcome,
            Err(err) => {
                self.toast.error(format!("Could not add task: {err}"));
                return false;
            }
        };
        let Some(key) = outcome.created else {
            return false;
        };
        let today = self.engine.today();
        let order = self
            .engine
            .tasks()
            .iter()
            .filter_map(|task| task.order)
            .fold(0.0_f64, f64::max)
            .max(chrono::Utc::now().timestamp_millis() as f64)
            + 1.0;
        let mut patch = TaskPatch {
            order: Some(order),
            ..Default::default()
        };
        let mut patch_changed = true;
        let mut field_value: Option<(String, Option<FieldValue>)> = None;
        match value {
            GroupValue::Status(status) => {
                patch.status = Some(status);
                patch_changed = true;
            }
            GroupValue::TaskType(task_type) => {
                patch.task_type = Some(task_type);
                patch_changed = true;
            }
            GroupValue::Priority(priority) => {
                patch.priority = Some(priority);
                patch_changed = true;
            }
            GroupValue::Assignee(Some(name)) => {
                patch.assignees = Some(vec![name]);
                patch_changed = true;
            }
            GroupValue::Due(label) => {
                patch.due_date = Some(due_date_for_bucket(&label, today));
                patch_changed = true;
            }
            GroupValue::Tag(Some(tag)) => {
                patch.tags = Some(vec![tag]);
                patch_changed = true;
            }
            GroupValue::Field(id, label) => {
                let kind = self
                    .engine
                    .config()
                    .field(&id)
                    .map(|field| field.kind)
                    .unwrap_or(maham_engine::FieldKind::Text);
                let value = match kind {
                    kind if kind.is_numeric() => label.parse::<f64>().ok().map(FieldValue::Number),
                    maham_engine::FieldKind::Labels => {
                        if label == "Empty" || label.trim().is_empty() {
                            None
                        } else {
                            Some(FieldValue::List(vec![label]))
                        }
                    }
                    maham_engine::FieldKind::Checkbox => Some(FieldValue::Bool(label == "Checked")),
                    _ => {
                        if label == "Empty" || label.trim().is_empty() {
                            None
                        } else {
                            Some(FieldValue::Text(label))
                        }
                    }
                };
                field_value = Some((id, value));
            }
            GroupValue::Tag(None) | GroupValue::Assignee(None) | GroupValue::None => {}
        }
        if patch_changed {
            if let Err(err) = self.engine.execute(Command::UpdateTask {
                key: key.clone(),
                patch,
            }) {
                self.toast
                    .error(format!("Could not match the group: {err}"));
            }
        }
        if let Some((field, value)) = field_value {
            if let Err(err) = self.engine.execute(Command::SetTaskField {
                key: key.clone(),
                field,
                value,
            }) {
                self.toast
                    .error(format!("Could not match the group: {err}"));
            }
        }
        let _ = self.engine.execute(Command::SelectTask { key: previous });
        true
    }

    fn show_list_view(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        visible: &[Task],
        grouped: bool,
        row_numbers: bool,
    ) {
        let config = self.engine.config().clone();
        let table_width = ui.available_width() + CENTRAL_PAD_LEFT + CENTRAL_PAD_RIGHT;
        let layout = table::TableLayout::new(table_width, &config, row_numbers);
        let today = self.engine.today();
        let selected = self.engine.selected_key().map(str::to_owned);
        let people: Vec<(String, Color32)> = self
            .engine
            .people()
            .iter()
            .filter_map(|person| {
                crate::theme::parse_color(&person.color)
                    .map(|color| (person.name.to_lowercase(), color))
            })
            .collect();
        let mut header_response = None;
        let pane = ui.available_rect_before_wrap();
        let full = Rect::from_min_max(
            egui::pos2(pane.left() - CENTRAL_PAD_LEFT, pane.top()),
            egui::pos2(pane.right() + CENTRAL_PAD_RIGHT, pane.bottom()),
        );

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(full)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                egui::ScrollArea::both()
                    .id_salt("task-table-scroll")
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    )
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        header_response = Some(table::header(ui, tokens, &layout, &config));

                        let group_width = layout.total_width.max(ui.available_width());
                        if grouped {
                            let groups = self.build_list_groups(visible, tokens, today);
                            let all_keys: Vec<String> =
                                groups.iter().map(|group| group.key.clone()).collect();
                            let group_count = groups.len();
                            for (index, group) in groups.into_iter().enumerate() {
                                let group_key = group.key.clone();
                                let label = group.label.clone();
                                let group_tasks = group.tasks.clone();
                                let group_order: Vec<String> =
                                    group_tasks.iter().map(|task| task.key()).collect();
                                let group_keys: HashSet<String> =
                                    group_tasks.iter().map(|task| task.key()).collect();
                                let group_roots: Vec<&Task> = group_tasks
                                    .iter()
                                    .copied()
                                    .filter(|task| {
                                        task.parent
                                            .as_deref()
                                            .is_none_or(|parent| !group_keys.contains(parent))
                                    })
                                    .collect();
                                let nodes = task_tree_rows_for(
                                    &group_tasks,
                                    &group_roots,
                                    &self.collapsed_subtasks,
                                    self.prefs.show_subtasks,
                                );
                                let collapsed = self.collapsed_groups.contains(&group_key);
                                let all_selected = !nodes.is_empty()
                                    && nodes
                                        .iter()
                                        .all(|node| self.selected_tasks.contains(&node.task.key()));
                                let header = table::group_header(
                                    ui,
                                    tokens,
                                    &people,
                                    group_width,
                                    table::GroupHeader {
                                        key: &group_key,
                                        label: &label,
                                        count: nodes.len(),
                                        color: group.color,
                                        filled: group.filled,
                                        icon: group.icon,
                                        avatar: group.avatar.as_deref(),
                                        status: group.status,
                                        collapsed,
                                        all_selected,
                                    },
                                );
                                if let Some(more) = header.more {
                                    let menu_key = group_key.clone();
                                    let keys = all_keys.clone();
                                    egui::Popup::menu(&more).show(|ui| {
                                        widgets::menu_ui(ui, tokens);
                                        let collapse_label = if collapsed {
                                            "Expand group"
                                        } else {
                                            "Collapse group"
                                        };
                                        if widgets::menu_item(
                                            ui,
                                            tokens,
                                            if collapsed {
                                                Icon::ChevronDown
                                            } else {
                                                Icon::ChevronRight
                                            },
                                            collapse_label,
                                            tokens.text_muted,
                                        )
                                        .clicked()
                                        {
                                            if collapsed {
                                                self.collapsed_groups.remove(&menu_key);
                                            } else {
                                                self.collapsed_groups.insert(menu_key.clone());
                                            }
                                            ui.close();
                                        }
                                        if widgets::menu_item(
                                            ui,
                                            tokens,
                                            Icon::ChevronRight,
                                            "Collapse all groups",
                                            tokens.text_muted,
                                        )
                                        .clicked()
                                        {
                                            for key in &keys {
                                                self.collapsed_groups.insert(key.clone());
                                            }
                                            ui.close();
                                        }
                                        if widgets::menu_item(
                                            ui,
                                            tokens,
                                            Icon::ChevronDown,
                                            "Expand all groups",
                                            tokens.text_muted,
                                        )
                                        .clicked()
                                        {
                                            for key in &keys {
                                                self.collapsed_groups.remove(key);
                                            }
                                            ui.close();
                                        }
                                        widgets::menu_separator(ui, tokens);
                                        if widgets::menu_item(
                                            ui,
                                            tokens,
                                            Icon::CheckCircle,
                                            if all_selected {
                                                "Deselect all"
                                            } else {
                                                "Select all"
                                            },
                                            tokens.text_muted,
                                        )
                                        .clicked()
                                        {
                                            for node in &nodes {
                                                let key = node.task.key();
                                                if all_selected {
                                                    self.selected_tasks.remove(&key);
                                                } else {
                                                    self.selected_tasks.insert(key);
                                                }
                                            }
                                            ui.close();
                                        }
                                        if widgets::menu_item(
                                            ui,
                                            tokens,
                                            Icon::Plus,
                                            "Add task",
                                            tokens.text_muted,
                                        )
                                        .clicked()
                                        {
                                            self.collapsed_groups.remove(&group_key);
                                            self.group_add = Some(GroupAddState {
                                                group: group_key.clone(),
                                                draft: String::new(),
                                                focus: true,
                                            });
                                            ui.close();
                                        }
                                    });
                                }
                                if header.toggle {
                                    if collapsed {
                                        self.collapsed_groups.remove(&group_key);
                                    } else {
                                        self.collapsed_groups.insert(group_key.clone());
                                    }
                                }
                                if header.select_all {
                                    for node in &nodes {
                                        let key = node.task.key();
                                        if all_selected {
                                            self.selected_tasks.remove(&key);
                                        } else {
                                            self.selected_tasks.insert(key);
                                        }
                                    }
                                }
                                if header.add {
                                    self.collapsed_groups.remove(&group_key);
                                    self.group_add = Some(GroupAddState {
                                        group: group_key.clone(),
                                        draft: String::new(),
                                        focus: true,
                                    });
                                }
                                if !collapsed {
                                    for (position, node) in nodes.into_iter().enumerate() {
                                        let task = node.task;
                                        let key = task.key();
                                        let bulk_selected = self.selected_tasks.contains(&key);
                                        let row = table::row(
                                            ui,
                                            tokens,
                                            &layout,
                                            task,
                                            &people,
                                            today,
                                            self.prefs.formats(),
                                            selected.as_deref() == Some(key.as_str())
                                                || bulk_selected,
                                            bulk_selected,
                                            table::RowTree {
                                                depth: node.depth,
                                                children: node.children,
                                                collapsed: node.collapsed,
                                            },
                                            position + 1,
                                            self.row_height(),
                                        );
                                        self.apply_row_drop(
                                            &row,
                                            &group_order,
                                            &key,
                                            Some(&group.value),
                                        );
                                        self.handle_table_row(ui, task, row);
                                    }
                                    self.show_group_add_row(
                                        ui,
                                        tokens,
                                        &layout,
                                        &group,
                                        self.row_height(),
                                    );
                                }
                                if index + 1 < group_count {
                                    ui.add_space(48.0);
                                }
                            }
                        } else {
                            let tasks: Vec<&Task> = visible.iter().collect();
                            let order_keys: Vec<String> =
                                tasks.iter().map(|task| task.key()).collect();
                            let nodes = task_tree_rows(
                                &tasks,
                                &self.collapsed_subtasks,
                                self.prefs.show_subtasks,
                            );
                            for (position, node) in nodes.into_iter().enumerate() {
                                let task = node.task;
                                let key = task.key();
                                let bulk_selected = self.selected_tasks.contains(&key);
                                let row = table::row(
                                    ui,
                                    tokens,
                                    &layout,
                                    task,
                                    &people,
                                    today,
                                    self.prefs.formats(),
                                    selected.as_deref() == Some(key.as_str()) || bulk_selected,
                                    bulk_selected,
                                    table::RowTree {
                                        depth: node.depth,
                                        children: node.children,
                                        collapsed: node.collapsed,
                                    },
                                    position + 1,
                                    self.row_height(),
                                );
                                self.apply_row_drop(&row, &order_keys, &key, None);
                                self.handle_table_row(ui, task, row);
                            }
                        }

                        self.quick_add_row(ui, tokens, &layout, visible, !grouped);
                        ui.add_space(SPACE_5);
                    });
            },
        );

        if let Some(response) = header_response {
            self.handle_table_header(response);
        }
        self.show_status_menu(ui, tokens);
    }

    fn show_status_menu(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let Some(key) = self.status_menu_target.clone() else {
            return;
        };
        let Some(rect) = self.status_menu_rect else {
            self.status_menu_target = None;
            return;
        };
        let Some(task) = self.engine.task(&key).cloned() else {
            self.status_menu_target = None;
            self.status_menu_rect = None;
            return;
        };
        let current = task.status;
        let current_type = task.task_type.clone();
        let task_types = self.engine.config().task_types.clone();
        let anchor = ui.interact(
            rect,
            ui.scope_id().with(("status-menu-anchor", &key)),
            Sense::hover(),
        );
        let mut open = true;
        let mut chosen: Option<String> = None;
        let mut chosen_type: Option<String> = None;
        let mut manage = false;
        let mut close = ui.input(|input| input.key_pressed(Key::Escape));
        let query = self.status_menu_search.trim().to_lowercase();
        let sections: Vec<(String, String, Status, Color32, &'static str)> = self
            .engine
            .config()
            .statuses_for_list(task.list.as_deref())
            .iter()
            .filter_map(|status| {
                let section = match status.kind {
                    Status::Todo => "Not started",
                    Status::InProgress => "Active",
                    Status::Done => "Closed",
                };
                if query.is_empty()
                    || status.name.to_lowercase().contains(&query)
                    || section.to_lowercase().contains(&query)
                {
                    Some((
                        status.id.clone(),
                        status.name.to_uppercase(),
                        status.kind,
                        tokens.status_def_color(status),
                        section,
                    ))
                } else {
                    None
                }
            })
            .collect();

        let task_type = self.status_menu_tab == StatusMenuTab::TaskType;
        let list_height = if task_type {
            task_types.len().max(1) as f32 * 28.0 + 8.0
        } else if sections.is_empty() {
            28.0
        } else {
            sections.len() as f32 * 56.0 + (sections.len() - 1) as f32 * 17.0
        };
        let menu_height = 80.0 + list_height + 8.0 + 38.0;

        egui::Popup::from_response(&anchor)
            .open_bool(&mut open)
            .gap(8.0)
            .frame(Frame::NONE)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(12))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 4],
                        blur: 10,
                        spread: 0,
                        color: Color32::from_black_alpha(80),
                    })
                    .show(ui, |ui| {
                        ui.spacing_mut().interact_size.y = 0.0;
                        let (menu, _) =
                            ui.allocate_exact_size(egui::vec2(210.0, menu_height), Sense::hover());
                        let origin = menu.min;

                        // 199 x 32 segmented control, inset by 8 px.
                        let tabs = Rect::from_min_size(
                            origin + egui::vec2(8.0, 8.0),
                            egui::vec2(194.0, 28.0),
                        );
                        ui.painter().rect_filled(
                            tabs,
                            CornerRadius::same(7),
                            if tokens.dark {
                                Color32::from_white_alpha(18)
                            } else {
                                Color32::from_black_alpha(12)
                            },
                        );
                        let tab_width = 95.0;
                        let selected_x = match self.status_menu_tab {
                            StatusMenuTab::Status => tabs.left() + 2.0,
                            StatusMenuTab::TaskType => tabs.left() + 2.0 + tab_width,
                        };
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                egui::pos2(selected_x, tabs.top() + 2.0),
                                egui::vec2(tab_width, 24.0),
                            ),
                            CornerRadius::same(5),
                            tokens.bg,
                        );
                        for (index, (label, tab)) in [
                            ("Status", StatusMenuTab::Status),
                            ("Task Type", StatusMenuTab::TaskType),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let tab_rect = Rect::from_min_size(
                                egui::pos2(
                                    tabs.left() + 2.0 + index as f32 * tab_width,
                                    tabs.top() + 2.0,
                                ),
                                egui::vec2(tab_width, 24.0),
                            );
                            let response = ui.interact(
                                tab_rect,
                                ui.scope_id().with(("status-menu-tab", index)),
                                Sense::click(),
                            );
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    true,
                                    self.status_menu_tab == tab,
                                    label,
                                )
                            });
                            ui.painter().text(
                                tab_rect.center(),
                                Align2::CENTER_CENTER,
                                label,
                                fonts::medium(13.0),
                                if self.status_menu_tab == tab {
                                    tokens.text_muted
                                } else {
                                    tokens.text_faint
                                },
                            );
                            if response.clicked() {
                                self.status_menu_tab = tab;
                                self.status_menu_focus = false;
                            }
                        }

                        // 199 x 28 search field at y = 48.
                        let field = Rect::from_min_size(
                            origin + egui::vec2(8.0, 44.0),
                            egui::vec2(194.0, 28.0),
                        );
                        ui.painter().rect(
                            field,
                            CornerRadius::same(7),
                            tokens.panel_alt,
                            Stroke::new(1.0, tokens.border_strong),
                            StrokeKind::Inside,
                        );
                        let edit = Rect::from_min_max(
                            field.min + egui::vec2(7.0, 5.0),
                            field.max - egui::vec2(7.0, 5.0),
                        );
                        let response = ui
                            .put(
                                edit,
                                egui::TextEdit::singleline(&mut self.status_menu_search)
                                    .font(fonts::regular(14.0))
                                    .text_color(tokens.text)
                                    .hint_text("Search...")
                                    .frame(Frame::NONE)
                                    .margin(Margin::ZERO)
                                    .id_salt("status-menu-search"),
                            )
                            .accessible_name("Search statuses");
                        if self.status_menu_focus {
                            response.request_focus();
                            self.status_menu_focus = false;
                        }

                        if !task_type {
                            if sections.is_empty() {
                                ui.painter().text(
                                    origin + egui::vec2(16.0, 80.0 + 14.0),
                                    Align2::LEFT_CENTER,
                                    "No statuses found",
                                    fonts::regular(12.0),
                                    tokens.text_faint,
                                );
                            } else {
                                let mut y = 80.0;
                                for (index, (status_id, label, kind, color, section)) in
                                    sections.iter().enumerate()
                                {
                                    ui.painter().text(
                                        egui::pos2(origin.x + 16.0, origin.y + y + 14.0),
                                        Align2::LEFT_CENTER,
                                        *section,
                                        fonts::medium(12.0),
                                        tokens.text_faint,
                                    );
                                    let row = Rect::from_min_size(
                                        origin + egui::vec2(8.0, y + 28.0),
                                        egui::vec2(194.0, 28.0),
                                    );
                                    let response = ui.interact(
                                        row,
                                        ui.scope_id().with(("status-option", status_id)),
                                        Sense::click(),
                                    );
                                    response.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::Role::Button,
                                            true,
                                            *status_id == current,
                                            label,
                                        )
                                    });
                                    if *status_id == current || response.hovered() {
                                        ui.painter().rect_filled(
                                            row,
                                            CornerRadius::same(7),
                                            if tokens.dark {
                                                Color32::from_white_alpha(18)
                                            } else {
                                                Color32::from_black_alpha(12)
                                            },
                                        );
                                    }
                                    table::paint_status_colored(
                                        ui.painter(),
                                        egui::pos2(row.left() + 16.0, row.center().y),
                                        *kind,
                                        *color,
                                    );
                                    ui.painter().text(
                                        egui::pos2(row.left() + 32.0, row.center().y),
                                        Align2::LEFT_CENTER,
                                        label,
                                        fonts::medium(12.0),
                                        tokens.text,
                                    );
                                    if *status_id == current {
                                        widgets::paint_icon(
                                            ui.painter(),
                                            Rect::from_center_size(
                                                egui::pos2(row.right() - 20.0, row.center().y),
                                                egui::vec2(14.0, 14.0),
                                            ),
                                            Icon::Check,
                                            tokens.text,
                                            Color32::TRANSPARENT,
                                        );
                                    }
                                    if response.clicked() {
                                        chosen = Some(status_id.clone());
                                    }
                                    y += 56.0;
                                    if index + 1 < sections.len() {
                                        y += 17.0;
                                    }
                                }
                            }
                        } else {
                            if task_types.is_empty() {
                                ui.painter().text(
                                    egui::pos2(origin.x + 16.0, origin.y + 80.0 + 14.0),
                                    Align2::LEFT_CENTER,
                                    "Task types aren't configured",
                                    fonts::regular(12.0),
                                    tokens.text_faint,
                                );
                            }
                            for (index, task_type) in task_types.iter().enumerate() {
                                let row = Rect::from_min_size(
                                    origin + egui::vec2(8.0, 80.0 + index as f32 * 28.0),
                                    egui::vec2(194.0, 28.0),
                                );
                                let response = ui.interact(
                                    row,
                                    ui.scope_id().with(("task-type-option", &task_type.id)),
                                    Sense::click(),
                                );
                                let selected = task_type.id == current_type;
                                response.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::Role::Button,
                                        true,
                                        selected,
                                        &task_type.name,
                                    )
                                });
                                if selected || response.hovered() {
                                    ui.painter().rect_filled(
                                        row,
                                        CornerRadius::same(7),
                                        if tokens.dark {
                                            Color32::from_white_alpha(18)
                                        } else {
                                            Color32::from_black_alpha(12)
                                        },
                                    );
                                }
                                widgets::paint_icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        egui::pos2(row.left() + 16.0, row.center().y),
                                        egui::vec2(14.0, 14.0),
                                    ),
                                    widgets::task_type_icon(&task_type.icon),
                                    theme::parse_color(&task_type.color).unwrap_or(tokens.accent),
                                    tokens.panel_alt,
                                );
                                ui.painter().text(
                                    egui::pos2(row.left() + 32.0, row.center().y),
                                    Align2::LEFT_CENTER,
                                    &task_type.name,
                                    fonts::medium(12.0),
                                    tokens.text,
                                );
                                if selected {
                                    widgets::paint_icon(
                                        ui.painter(),
                                        Rect::from_center_size(
                                            egui::pos2(row.right() - 20.0, row.center().y),
                                            egui::vec2(14.0, 14.0),
                                        ),
                                        Icon::Check,
                                        tokens.text,
                                        Color32::TRANSPARENT,
                                    );
                                }
                                if response.clicked() {
                                    chosen_type = Some(task_type.id.clone());
                                }
                            }
                        }

                        let footer_top = origin.y + 80.0 + list_height + 4.0;
                        ui.painter().hline(
                            (origin.x + 8.0)..=(origin.x + 202.0),
                            footer_top,
                            Stroke::new(1.0, tokens.border),
                        );
                        let footer = Rect::from_min_size(
                            egui::pos2(origin.x + 8.0, footer_top + 4.0),
                            egui::vec2(194.0, 30.0),
                        );
                        let response = ui.interact(
                            footer,
                            ui.scope_id().with("status-menu-manage"),
                            Sense::click(),
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, "Manage statuses")
                        });
                        if response.hovered() {
                            ui.painter().rect_filled(
                                footer,
                                CornerRadius::same(7),
                                if tokens.dark {
                                    Color32::from_white_alpha(18)
                                } else {
                                    Color32::from_black_alpha(12)
                                },
                            );
                        }
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                egui::pos2(footer.left() + 16.0, footer.center().y),
                                egui::vec2(14.0, 14.0),
                            ),
                            Icon::Settings,
                            tokens.text_muted,
                            Color32::TRANSPARENT,
                        );
                        ui.painter().text(
                            egui::pos2(footer.left() + 32.0, footer.center().y),
                            Align2::LEFT_CENTER,
                            "Manage statuses",
                            fonts::regular(12.5),
                            tokens.text,
                        );
                        if response.clicked() {
                            manage = true;
                            close = true;
                        }
                    });
            });

        if let Some(status) = chosen {
            if let Err(err) = self.engine.execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some(status),
                    ..Default::default()
                },
            }) {
                self.toast.error(format!("Could not change status: {err}"));
            }
            close = true;
        }
        if let Some(task_type) = chosen_type {
            if let Err(err) = self.engine.execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    task_type: Some(task_type),
                    ..Default::default()
                },
            }) {
                self.toast
                    .error(format!("Could not change task type: {err}"));
            }
            close = true;
        }
        if manage {
            let space = task.list.as_deref().and_then(list_space).map(str::to_owned);
            self.status_manager.open_for(space);
        }
        if close || !open {
            self.status_menu_target = None;
            self.status_menu_rect = None;
        }
    }

    fn show_filter_panel(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let mut change: Option<FilterChange> = None;
        self.filter_menu_rect = None;
        self.filter_value_rect = None;
        ui.set_width(640.0);
        Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(12))
            .shadow(egui::epaint::Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: Color32::from_black_alpha(90),
            })
            .inner_margin(Margin::same(15))
            .show(ui, |ui| {
                ui.set_width(610.0);
                ui.set_min_height(196.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Filters")
                            .font(fonts::semibold(14.0))
                            .color(tokens.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (trigger, response) =
                            ui.allocate_exact_size(egui::vec2(112.0, 24.0), Sense::click());
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, "Saved filters")
                        });
                        if response.hovered() {
                            ui.painter().rect_filled(
                                trigger,
                                CornerRadius::same(5),
                                tokens.panel_hover,
                            );
                        }
                        ui.painter().text(
                            egui::pos2(trigger.left() + 6.0, trigger.center().y),
                            Align2::LEFT_CENTER,
                            "Saved filters",
                            fonts::regular(11.0),
                            tokens.text_faint,
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                egui::pos2(trigger.right() - 10.0, trigger.center().y),
                                egui::vec2(12.0, 12.0),
                            ),
                            Icon::ChevronDown,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        if response.clicked() {
                            self.filter_saved_open = !self.filter_saved_open;
                            self.filter_value_open = None;
                        }
                    });
                });
                if self.filter_saved_open {
                    ui.add_space(6.0);
                    Frame::NONE
                        .fill(tokens.panel_alt)
                        .stroke(Stroke::new(1.0, tokens.border_strong))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_width(260.0);
                            if widgets::menu_item(
                                ui,
                                tokens,
                                Icon::Plus,
                                "Save current filters",
                                tokens.text,
                            )
                            .clicked()
                            {
                                let name = format!(
                                    "Filter {}",
                                    self.engine.config().saved_filters.len() + 1
                                );
                                match self.engine.execute(Command::SaveFilter { name }) {
                                    Ok(_) => self.toast.success("Filter saved"),
                                    Err(err) => {
                                        self.toast.error(format!("Could not save filter: {err}"))
                                    }
                                }
                                self.filter_saved_open = false;
                            }
                            let saved = self.engine.config().saved_filters.clone();
                            if !saved.is_empty() {
                                widgets::menu_separator(ui, tokens);
                            }
                            for saved_filter in saved {
                                let editing = self
                                    .filter_saved_rename
                                    .as_ref()
                                    .is_some_and(|state| state.id == saved_filter.id);
                                if editing {
                                    let mut save = false;
                                    let field_width = ui.available_width();
                                    if let Some(state) = self.filter_saved_rename.as_mut() {
                                        let field = Frame::NONE
                                            .fill(tokens.card)
                                            .stroke(Stroke::new(1.0, tokens.accent))
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::symmetric(8, 4))
                                            .show(ui, |ui| {
                                                ui.set_width((field_width - 16.0).max(80.0));
                                                ui.add(
                                                    TextEdit::singleline(&mut state.name)
                                                        .font(fonts::regular(13.0))
                                                        .text_color(tokens.text)
                                                        .hint_text("Filter name")
                                                        .frame(Frame::NONE)
                                                        .margin(Margin::ZERO)
                                                        .desired_width(f32::INFINITY),
                                                )
                                                .accessible_name("Filter name")
                                            });
                                        if state.focus {
                                            field.inner.request_focus();
                                            state.focus = false;
                                        }
                                        if field.inner.lost_focus()
                                            && !state.name.trim().is_empty()
                                            && ui.input(|input| input.key_pressed(Key::Enter))
                                        {
                                            save = true;
                                        }
                                    }
                                    let mut cancel = ui.ctx().input_mut(|input| {
                                        input.consume_key(Modifiers::NONE, Key::Escape)
                                    });
                                    ui.horizontal(|ui| {
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let can_save =
                                                    self.filter_saved_rename.as_ref().is_some_and(
                                                        |state| !state.name.trim().is_empty(),
                                                    );
                                                ui.add_enabled_ui(can_save, |ui| {
                                                    if widgets::button(
                                                        ui,
                                                        tokens,
                                                        "Save",
                                                        ButtonStyle::Primary,
                                                        false,
                                                    )
                                                    .clicked()
                                                    {
                                                        save = true;
                                                    }
                                                });
                                                if widgets::button(
                                                    ui,
                                                    tokens,
                                                    "Cancel",
                                                    ButtonStyle::Ghost,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    cancel = true;
                                                }
                                            },
                                        );
                                    });
                                    if save {
                                        let rename =
                                            self.filter_saved_rename.as_ref().map(|state| {
                                                (state.id.clone(), state.name.trim().to_owned())
                                            });
                                        if let Some((id, name)) = rename {
                                            match self
                                                .engine
                                                .execute(Command::RenameSavedFilter { id, name })
                                            {
                                                Ok(_) => self.toast.success("Filter renamed"),
                                                Err(err) => self.toast.error(format!(
                                                    "Could not rename filter: {err}"
                                                )),
                                            }
                                        }
                                        self.filter_saved_rename = None;
                                    } else if cancel {
                                        self.filter_saved_rename = None;
                                    }
                                    continue;
                                }
                                ui.horizontal(|ui| {
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::Sliders,
                                        &saved_filter.name,
                                        tokens.text,
                                    )
                                    .clicked()
                                    {
                                        match self.engine.execute(Command::ApplySavedFilter {
                                            id: saved_filter.id.clone(),
                                        }) {
                                            Ok(_) => {
                                                self.filter_saved_open = false;
                                            }
                                            Err(err) => self
                                                .toast
                                                .error(format!("Could not apply filter: {err}")),
                                        }
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if widgets::icon_button(
                                            ui,
                                            tokens,
                                            Icon::Trash,
                                            "Delete saved filter",
                                            false,
                                        )
                                        .clicked()
                                        {
                                            if let Err(err) =
                                                self.engine.execute(Command::DeleteSavedFilter {
                                                    id: saved_filter.id.clone(),
                                                })
                                            {
                                                self.toast.error(format!(
                                                    "Could not delete filter: {err}"
                                                ));
                                            }
                                        }
                                        if widgets::icon_button(
                                            ui,
                                            tokens,
                                            Icon::Pencil,
                                            "Rename saved filter",
                                            false,
                                        )
                                        .clicked()
                                        {
                                            self.filter_saved_rename = Some(FilterRenameState {
                                                id: saved_filter.id.clone(),
                                                name: saved_filter.name.clone(),
                                                focus: true,
                                            });
                                        }
                                    });
                                });
                            }
                        });
                }
                ui.add_space(12.0);

                // ClickUp's "Select filter" is a dropdown; its search field
                // lives inside the floating field menu.
                let (field, field_response) =
                    ui.allocate_exact_size(egui::vec2(610.0, 32.0), Sense::click());
                field_response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Select filter")
                });
                let hovered = field_response.hovered();
                ui.painter().rect(
                    field,
                    CornerRadius::same(7),
                    if hovered {
                        tokens.panel_hover
                    } else {
                        tokens.panel_alt
                    },
                    Stroke::new(1.0, tokens.border_strong),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    egui::pos2(field.left() + 12.0, field.center().y),
                    Align2::LEFT_CENTER,
                    "Select filter",
                    fonts::regular(13.0),
                    tokens.text_faint,
                );
                widgets::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        egui::pos2(field.right() - 16.0, field.center().y),
                        egui::vec2(12.0, 12.0),
                    ),
                    Icon::ChevronDown,
                    tokens.text_muted,
                    Color32::TRANSPARENT,
                );
                if field_response.clicked() {
                    self.filter_add_open = !self.filter_add_open;
                    self.filter_focus = self.filter_add_open;
                    self.filter_search.clear();
                    self.filter_value_open = None;
                }
                if self.filter_add_open {
                    let menu_origin = egui::pos2(field.left(), field.bottom() + 6.0);
                    let menu_width = 220.0;
                    let mut menu_bottom = menu_origin.y;
                    egui::Area::new(egui::Id::unique("filter-field-menu"))
                        .order(egui::Order::Tooltip)
                        .fixed_pos(menu_origin)
                        .show(ui.ctx(), |ui| {
                            let frame = Frame::NONE
                                .fill(tokens.card)
                                .stroke(Stroke::new(1.0, tokens.border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(6))
                                .shadow(egui::epaint::Shadow {
                                    offset: [0, 10],
                                    blur: 30,
                                    spread: 0,
                                    color: tokens.shadow,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(menu_width - 12.0);
                                    let search = widgets::search_input(
                                        ui,
                                        tokens,
                                        &mut self.filter_search,
                                        widgets::SearchInput {
                                            width: menu_width - 12.0,
                                            height: 30.0,
                                            text_size: 13.0,
                                            icon_size: 14.0,
                                            placeholder: "Search...",
                                            hint: None,
                                            hint_tooltip: None,
                                            id_salt: "filter-menu-search",
                                            focus_ring: true,
                                            background: None,
                                        },
                                    );
                                    if self.filter_focus {
                                        search.text.request_focus();
                                        self.filter_focus = false;
                                    }
                                    ui.add_space(4.0);
                                    let query = self.filter_search.trim().to_lowercase();
                                    let status_free = !matches!(
                                        self.engine.filter(),
                                        Filter::Todo | Filter::InProgress | Filter::Done
                                    );
                                    let mut fields: Vec<(bool, Icon, &str, FilterChange)> = vec![
                                        (
                                            status_free,
                                            Icon::Circle,
                                            "Status",
                                            FilterChange::Status(Filter::Todo),
                                        ),
                                        (
                                            self.engine.priority_filter().is_none(),
                                            Icon::Flag,
                                            "Priority",
                                            FilterChange::Priority(Some(Priority::Normal)),
                                        ),
                                        (
                                            self.engine.due_filter().is_none(),
                                            Icon::Calendar,
                                            "Due date",
                                            FilterChange::Due(Some(DueFilter::Today)),
                                        ),
                                    ];
                                    if let Some(default_type) =
                                        self.engine.config().task_types.first()
                                    {
                                        fields.push((
                                            self.engine.task_type_filter().is_none(),
                                            widgets::task_type_icon(&default_type.icon),
                                            "Task type",
                                            FilterChange::TaskType(Some(default_type.id.clone())),
                                        ));
                                    }
                                    if let Some(person) = self.engine.assignees().first() {
                                        fields.push((
                                            self.engine.assignee_filter().is_none(),
                                            Icon::Users,
                                            "Assignee",
                                            FilterChange::Assignee(Some(person.clone())),
                                        ));
                                    }
                                    if let Some(tag) = self.engine.tags().first() {
                                        fields.push((
                                            self.engine.tag_filter().is_none(),
                                            Icon::Tag,
                                            "Tag",
                                            FilterChange::Tag(Some(tag.clone())),
                                        ));
                                    }
                                    let mut any = false;
                                    for (available, icon, label, next) in fields {
                                        if !available
                                            || (!query.is_empty()
                                                && !label.to_lowercase().contains(&query))
                                        {
                                            continue;
                                        }
                                        any = true;
                                        if filter_field_item(ui, tokens, icon, label) {
                                            change = Some(next);
                                            self.filter_add_open = false;
                                        }
                                    }
                                    if !any {
                                        ui.horizontal(|ui| {
                                            ui.add_space(8.0);
                                            ui.label(
                                                RichText::new("No filters available")
                                                    .font(fonts::regular(11.0))
                                                    .color(tokens.text_faint),
                                            );
                                        });
                                    }
                                });
                            menu_bottom = frame.response.rect.bottom();
                        });
                    self.filter_menu_rect = Some(Rect::from_min_max(
                        menu_origin,
                        egui::pos2(menu_origin.x + menu_width, menu_bottom + 2.0),
                    ));
                }
                ui.add_space(10.0);

                let mut any = false;
                let filter = self.engine.filter();
                let statuses = self.scope_statuses();
                let specific_status = self.engine.status_filter().map(str::to_owned);
                if matches!(
                    filter,
                    Filter::Today | Filter::Todo | Filter::InProgress | Filter::Done
                ) || specific_status.is_some()
                {
                    any = true;
                    let base_labels = ["Any", "To do", "In progress", "Done", "Today"];
                    let mut labels: Vec<&str> = base_labels.to_vec();
                    let mut status_ids: Vec<Option<String>> = vec![None; base_labels.len()];
                    for status in &statuses {
                        if base_labels
                            .iter()
                            .any(|label| label.eq_ignore_ascii_case(&status.name))
                        {
                            continue;
                        }
                        labels.push(status.name.as_str());
                        status_ids.push(Some(status.id.clone()));
                    }
                    let selected = if let Some(id) = &specific_status {
                        status_ids
                            .iter()
                            .position(|candidate| candidate.as_deref() == Some(id.as_str()))
                    } else {
                        match filter {
                            Filter::Todo => Some(1),
                            Filter::InProgress => Some(2),
                            Filter::Done => Some(3),
                            Filter::Today => Some(4),
                            _ => Some(0),
                        }
                    };
                    let current_label = specific_status
                        .as_ref()
                        .and_then(|id| statuses.iter().find(|status| &status.id == id))
                        .map(|status| status.name.as_str())
                        .unwrap_or_else(|| filter.label());
                    if let Some(action) = self.filter_row(
                        ui,
                        Icon::Circle,
                        "Status",
                        current_label,
                        &labels,
                        selected,
                    ) {
                        change = Some(match action {
                            FilterRowAction::Select(index) => {
                                match status_ids.get(index).cloned().flatten() {
                                    Some(id) => FilterChange::StatusId(Some(id)),
                                    None => FilterChange::Status(match index {
                                        1 => Filter::Todo,
                                        2 => Filter::InProgress,
                                        3 => Filter::Done,
                                        4 => Filter::Today,
                                        _ => Filter::All,
                                    }),
                                }
                            }
                            FilterRowAction::Remove => FilterChange::StatusId(None),
                        });
                    }
                }
                if let Some(priority) = self.engine.priority_filter() {
                    any = true;
                    let labels = ["Any", "Urgent", "High", "Normal", "Low", "No priority"];
                    let selected = Some(match priority {
                        Priority::Urgent => 1,
                        Priority::High => 2,
                        Priority::Normal => 3,
                        Priority::Low => 4,
                        Priority::None => 5,
                    });
                    if let Some(action) = self.filter_row(
                        ui,
                        Icon::Flag,
                        "Priority",
                        priority.label(),
                        &labels,
                        selected,
                    ) {
                        change = Some(match action {
                            FilterRowAction::Select(index) => FilterChange::Priority(match index {
                                1 => Some(Priority::Urgent),
                                2 => Some(Priority::High),
                                3 => Some(Priority::Normal),
                                4 => Some(Priority::Low),
                                5 => Some(Priority::None),
                                _ => None,
                            }),
                            FilterRowAction::Remove => FilterChange::Priority(None),
                        });
                    }
                }
                if let Some(due) = self.engine.due_filter() {
                    any = true;
                    let labels = ["Any date", "Today", "Overdue", "This week", "No date"];
                    let selected = Some(match due {
                        DueFilter::Today => 1,
                        DueFilter::Overdue => 2,
                        DueFilter::ThisWeek => 3,
                        DueFilter::NoDate => 4,
                    });
                    if let Some(action) = self.filter_row(
                        ui,
                        Icon::Calendar,
                        "Due date",
                        due.label(),
                        &labels,
                        selected,
                    ) {
                        change = Some(match action {
                            FilterRowAction::Select(index) => FilterChange::Due(match index {
                                1 => Some(DueFilter::Today),
                                2 => Some(DueFilter::Overdue),
                                3 => Some(DueFilter::ThisWeek),
                                4 => Some(DueFilter::NoDate),
                                _ => None,
                            }),
                            FilterRowAction::Remove => FilterChange::Due(None),
                        });
                    }
                }
                if let Some(person) = self.engine.assignee_filter().map(str::to_owned) {
                    any = true;
                    let mut labels = vec!["Anyone".to_owned()];
                    labels.extend(self.engine.assignees());
                    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    let selected = labels.iter().position(|name| name == &person);
                    if let Some(action) =
                        self.filter_row(ui, Icon::Users, "Assignee", &person, &label_refs, selected)
                    {
                        change = Some(match action {
                            FilterRowAction::Select(0) => FilterChange::Assignee(None),
                            FilterRowAction::Select(index) => {
                                FilterChange::Assignee(labels.get(index).cloned())
                            }
                            FilterRowAction::Remove => FilterChange::Assignee(None),
                        });
                    }
                }
                if let Some(tag) = self.engine.tag_filter().map(str::to_owned) {
                    any = true;
                    let mut labels = vec!["Any tag".to_owned()];
                    labels.extend(self.engine.tags());
                    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    let selected = labels.iter().position(|name| name == &tag);
                    if let Some(action) =
                        self.filter_row(ui, Icon::Tag, "Tag", &tag, &label_refs, selected)
                    {
                        change = Some(match action {
                            FilterRowAction::Select(0) => FilterChange::Tag(None),
                            FilterRowAction::Select(index) => {
                                FilterChange::Tag(labels.get(index).cloned())
                            }
                            FilterRowAction::Remove => FilterChange::Tag(None),
                        });
                    }
                }
                if let Some(current) = self.engine.task_type_filter().map(str::to_owned) {
                    any = true;
                    let types = self.engine.config().task_types.clone();
                    let mut labels = vec!["Any type".to_owned()];
                    labels.extend(types.iter().map(|task_type| task_type.name.clone()));
                    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    let selected = types
                        .iter()
                        .position(|task_type| task_type.id == current)
                        .map(|index| index + 1);
                    let current_name = types
                        .iter()
                        .find(|task_type| task_type.id == current)
                        .map(|task_type| task_type.name.as_str())
                        .unwrap_or(current.as_str());
                    let icon = types
                        .iter()
                        .find(|task_type| task_type.id == current)
                        .map_or(Icon::List, |task_type| {
                            widgets::task_type_icon(&task_type.icon)
                        });
                    if let Some(action) =
                        self.filter_row(ui, icon, "Task type", current_name, &label_refs, selected)
                    {
                        change = Some(match action {
                            FilterRowAction::Select(0) => FilterChange::TaskType(None),
                            FilterRowAction::Select(index) => FilterChange::TaskType(
                                index
                                    .checked_sub(1)
                                    .and_then(|index| types.get(index))
                                    .map(|task_type| task_type.id.clone()),
                            ),
                            FilterRowAction::Remove => FilterChange::TaskType(None),
                        });
                    }
                }

                if !any {
                    ui.label(
                        RichText::new("No filters applied")
                            .font(fonts::regular(11.5))
                            .color(tokens.text_faint),
                    );
                } else {
                    ui.add_space(8.0);
                    if widgets::button(ui, tokens, "Clear all", ButtonStyle::Ghost, false).clicked()
                    {
                        change = Some(FilterChange::ClearAll);
                    }
                }
            });

        if let Some(change) = change {
            self.filter_value_open = None;
            self.apply_filter_change(change);
        }
    }

    /// One filter condition as a compact line: field icon and name, a value
    /// button that opens the option menu, and a remove control.
    ///
    /// The menu is one stable [`egui::Area`] per field so it keeps its identity
    /// while rows appear and disappear, and its screen rect is recorded so
    /// clicks inside it never close the Filters panel.
    fn filter_row(
        &mut self,
        ui: &mut Ui,
        icon: Icon,
        label: &str,
        value: &str,
        options: &[&str],
        selected: Option<usize>,
    ) -> Option<FilterRowAction> {
        let tokens = self.tokens;
        let mut action = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (row, _) = ui.allocate_exact_size(egui::vec2(610.0, 34.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                Rect::from_center_size(
                    egui::pos2(row.left() + 8.0, row.center().y),
                    egui::vec2(14.0, 14.0),
                ),
                icon,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.painter().text(
                egui::pos2(row.left() + 26.0, row.center().y),
                Align2::LEFT_CENTER,
                label,
                fonts::medium(12.0),
                tokens.text_muted,
            );

            let value_rect = Rect::from_min_size(
                egui::pos2(row.left() + 112.0, row.center().y - 12.0),
                egui::vec2(240.0, 24.0),
            );
            let value_response = ui.interact(
                value_rect,
                ui.scope_id().with(("filter-value", label)),
                Sense::click(),
            );
            value_response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::ComboBox,
                    true,
                    format!("{label} value: {value}"),
                )
            });
            if value_response.clicked() {
                self.filter_value_open = if self.filter_value_open.as_deref() == Some(label) {
                    None
                } else {
                    Some(label.to_owned())
                };
            }
            let open = self.filter_value_open.as_deref() == Some(label);
            let fill = if open {
                tokens.accent_soft
            } else if value_response.hovered() {
                tokens.panel_hover
            } else {
                tokens.panel_alt
            };
            ui.painter().rect(
                value_rect,
                CornerRadius::same(6),
                fill,
                Stroke::new(
                    1.0,
                    if open {
                        tokens.accent
                    } else {
                        tokens.border_strong
                    },
                ),
                StrokeKind::Inside,
            );
            let value_clip = Rect::from_min_max(
                egui::pos2(value_rect.left() + 10.0, value_rect.top() + 2.0),
                egui::pos2(value_rect.right() - 28.0, value_rect.bottom() - 2.0),
            );
            ui.painter().with_clip_rect(value_clip).text(
                egui::pos2(value_rect.left() + 10.0, value_rect.center().y),
                Align2::LEFT_CENTER,
                value,
                fonts::regular(12.0),
                tokens.text,
            );
            widgets::paint_icon(
                ui.painter(),
                Rect::from_center_size(
                    egui::pos2(value_rect.right() - 14.0, value_rect.center().y),
                    egui::vec2(12.0, 12.0),
                ),
                Icon::ChevronDown,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );

            if open {
                let menu_width = 232.0;
                let menu_height = (options.len() as f32 * 30.0 + 12.0).min(332.0);
                let screen = ui.ctx().content_rect();
                let mut origin = egui::pos2(value_rect.left(), value_rect.bottom() + 4.0);
                if origin.y + menu_height > screen.bottom() - 8.0 {
                    origin.y = (value_rect.top() - menu_height - 4.0).max(screen.top() + 8.0);
                }
                origin.x = origin
                    .x
                    .min(screen.right() - menu_width - 8.0)
                    .max(screen.left() + 8.0);
                let area = egui::Area::new(egui::Id::unique(("filter-value-menu", label)))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(origin)
                    .show(ui.ctx(), |ui| {
                        Frame::NONE
                            .fill(tokens.card)
                            .stroke(Stroke::new(1.0, tokens.border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(6))
                            .shadow(egui::epaint::Shadow {
                                offset: [0, 10],
                                blur: 30,
                                spread: 0,
                                color: tokens.shadow,
                            })
                            .show(ui, |ui| {
                                widgets::menu_ui(ui, &tokens);
                                egui::ScrollArea::vertical()
                                    .max_height(320.0)
                                    .show(ui, |ui| {
                                        for (index, option) in options.iter().enumerate() {
                                            if widgets::menu_item_selected(
                                                ui,
                                                &tokens,
                                                icon,
                                                option,
                                                tokens.text_muted,
                                                selected == Some(index),
                                            )
                                            .clicked()
                                            {
                                                action = Some(FilterRowAction::Select(index));
                                                self.filter_value_open = None;
                                            }
                                        }
                                    });
                            });
                    });
                self.filter_value_rect = Some(area.response.rect);
                if ui.input(|input| input.pointer.any_click()) {
                    if let Some(pointer) = ui.ctx().pointer_latest_pos() {
                        if !value_rect.contains(pointer) && !area.response.rect.contains(pointer) {
                            self.filter_value_open = None;
                            self.filter_value_rect = None;
                        }
                    }
                }
            }

            let remove_rect = Rect::from_center_size(
                egui::pos2(row.right() - 14.0, row.center().y),
                egui::vec2(24.0, 24.0),
            );
            let remove = ui.interact(
                remove_rect,
                ui.scope_id().with(("filter-remove", label)),
                Sense::click(),
            );
            remove.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!("Remove {label} filter"),
                )
            });
            if remove.hovered() {
                ui.painter()
                    .rect_filled(remove_rect, CornerRadius::same(4), tokens.panel_hover);
            }
            widgets::paint_icon(
                ui.painter(),
                Rect::from_center_size(remove_rect.center(), egui::vec2(11.0, 11.0)),
                Icon::Close,
                if remove.hovered() {
                    tokens.text
                } else {
                    tokens.text_faint
                },
                Color32::TRANSPARENT,
            );
            if remove.clicked() {
                action = Some(FilterRowAction::Remove);
                if self.filter_value_open.as_deref() == Some(label) {
                    self.filter_value_open = None;
                }
            }
        });
        action
    }

    fn run_filter_command(&mut self, command: Command) {
        if let Err(err) = self.engine.execute(command) {
            self.toast.error(format!("Could not apply filter: {err}"));
        }
    }

    fn apply_filter_change(&mut self, change: FilterChange) {
        match change {
            FilterChange::Status(filter) => self.run_filter_command(Command::SetFilter { filter }),
            FilterChange::StatusId(status) => {
                self.run_filter_command(Command::SetFilter {
                    filter: Filter::All,
                });
                self.run_filter_command(Command::SetStatusFilter { status });
            }
            FilterChange::Priority(priority) => {
                self.run_filter_command(Command::SetPriorityFilter { priority })
            }
            FilterChange::Due(due) => self.run_filter_command(Command::SetDueFilter { due }),
            FilterChange::Assignee(assignee) => {
                self.run_filter_command(Command::SetAssigneeFilter { assignee })
            }
            FilterChange::Tag(tag) => self.run_filter_command(Command::SetTagFilter { tag }),
            FilterChange::TaskType(task_type) => {
                self.run_filter_command(Command::SetTaskTypeFilter { task_type })
            }
            FilterChange::ClearAll => {
                self.run_filter_command(Command::SetFilter {
                    filter: Filter::All,
                });
                self.run_filter_command(Command::SetStatusFilter { status: None });
                self.run_filter_command(Command::SetPriorityFilter { priority: None });
                self.run_filter_command(Command::SetAssigneeFilter { assignee: None });
                self.run_filter_command(Command::SetTagFilter { tag: None });
                self.run_filter_command(Command::SetDueFilter { due: None });
                self.run_filter_command(Command::SetTaskTypeFilter { task_type: None });
            }
        }
    }

    fn handle_table_header(&mut self, response: table::HeaderResponse) {
        if let Some((column, descending)) = response.sort {
            if let Err(err) = self.engine.execute(Command::SetSort {
                column: Some(column),
                descending,
            }) {
                self.toast.error(format!("Could not sort: {err}"));
            }
        }
        if let Some(group) = response.group {
            self.prefs.group_by = group;
            self.collapsed_groups.clear();
        }
        if let Some(id) = response.hide_column {
            let mut config = self.engine.config().clone();
            if let Some(column) = config.columns.iter_mut().find(|column| column.id == id) {
                column.visible = false;
                self.apply_columns(config.columns);
            }
        }
        if let Some((id, offset)) = response.move_column {
            let mut config = self.engine.config().clone();
            config.move_column(&id, offset);
            self.apply_columns(config.columns);
        }
        if let Some(id) = response.edit_field {
            self.column_manager.edit_field(self.engine.config(), &id);
        }
        if let Some(id) = response.delete_field {
            self.column_manager.confirm_delete(&id);
        }
        if let Some((id, width)) = response.resize {
            if id == COL_TITLE {
                if let Err(err) = self
                    .engine
                    .execute(Command::SetTitleWidth { width: Some(width) })
                {
                    self.toast
                        .error(format!("Could not resize the Name column: {err}"));
                }
            } else {
                let mut config = self.engine.config().clone();
                config.set_column_width(&id, width);
                self.apply_columns(config.columns);
            }
        }
        if response.open_columns {
            self.column_manager.toggle();
            self.customize_view_open = false;
        }
    }

    fn apply_columns(&mut self, columns: Vec<ColumnConfig>) {
        if let Err(err) = self.engine.execute(Command::SetColumns { columns }) {
            self.toast.error(format!("Could not update columns: {err}"));
        }
    }

    fn apply_row_drop(
        &mut self,
        row: &table::RowResponse,
        order: &[String],
        target: &str,
        group: Option<&GroupValue>,
    ) {
        let Some(dragged) = row.dropped_key.as_ref() else {
            return;
        };
        if dragged == target {
            return;
        }
        let in_group = order.contains(dragged);
        // A drop onto another Task type group reassigns the type. Other group
        // fields stay reorder-only, and the deleted-type fallback has no valid
        // id to apply.
        let next_type = match group {
            Some(GroupValue::TaskType(id)) if !in_group => Some(id.clone()),
            _ => None,
        };
        if !in_group && next_type.is_none() {
            return;
        }
        if let Some(task_type) = next_type {
            if let Err(err) = self.engine.execute(Command::UpdateTask {
                key: dragged.clone(),
                patch: TaskPatch {
                    task_type: Some(task_type),
                    ..Default::default()
                },
            }) {
                self.toast.error(format!("Could not move task: {err}"));
                return;
            }
        }
        let mut keys = order.to_vec();
        keys.retain(|key| key != dragged);
        let target_index = keys
            .iter()
            .position(|key| key == target)
            .unwrap_or(keys.len());
        let insert = if row.drop_before {
            target_index
        } else {
            target_index + 1
        };
        keys.insert(insert.min(keys.len()), dragged.clone());
        if let Err(err) = self.engine.execute(Command::SetTaskOrder { keys }) {
            self.toast.error(format!("Could not reorder task: {err}"));
        }
    }

    fn handle_table_row(&mut self, ui: &mut Ui, task: &Task, response: table::RowResponse) {
        let ctx = ui.ctx().clone();
        let key = task.key();
        let shift_select = ctx.input(|input| input.modifiers.shift);
        let command_select = ctx.input(|input| input.modifiers.command);
        if let Some((field, value)) = response.toggle_field {
            if let Err(err) = self.engine.execute(Command::SetTaskField {
                key: task.key(),
                field,
                value: Some(FieldValue::Bool(value)),
            }) {
                self.toast.error(format!("Could not update field: {err}"));
            }
        }
        if response.toggle {
            let _ = self
                .engine
                .execute(Command::ToggleStatus { key: task.key() });
        }
        if let Some(status) = response.status_menu {
            self.status_menu_target = Some(key.clone());
            self.status_menu_rect = Some(status.rect);
            self.status_menu_search.clear();
            self.status_menu_tab = StatusMenuTab::Status;
            self.status_menu_focus = true;
        }
        if let Some(task_type) = response.task_type_menu {
            self.status_menu_target = Some(key.clone());
            self.status_menu_rect = Some(task_type.rect);
            self.status_menu_search.clear();
            self.status_menu_tab = StatusMenuTab::TaskType;
            self.status_menu_focus = true;
        }
        if response.select_toggle {
            if !self.selected_tasks.insert(key.clone()) {
                self.selected_tasks.remove(&key);
            }
            self.last_selected_task = Some(key.clone());
        }
        if response.toggle_children && !self.collapsed_subtasks.insert(key.clone()) {
            self.collapsed_subtasks.remove(&key);
        }
        if let Some(title) = response.rename {
            let title = title.trim().to_owned();
            if title.is_empty() {
                self.toast.error("A task name cannot be empty");
            } else if title != task.title {
                if let Err(err) = self.engine.execute(Command::UpdateTask {
                    key: key.clone(),
                    patch: TaskPatch {
                        title: Some(title),
                        ..Default::default()
                    },
                }) {
                    self.toast.error(format!("Could not rename task: {err}"));
                }
            }
        }
        if let Some(request) = response.edit {
            self.cell_editor = CellEditorState::open(&self.engine, &request);
        }
        if response.select {
            if shift_select {
                if let Some(last) = self.last_selected_task.clone() {
                    let order: Vec<String> = self
                        .engine
                        .visible_tasks()
                        .into_iter()
                        .map(|task| task.key())
                        .collect();
                    if let (Some(start), Some(end)) = (
                        order.iter().position(|candidate| candidate == &last),
                        order.iter().position(|candidate| candidate == &key),
                    ) {
                        let (start, end) = if start <= end {
                            (start, end)
                        } else {
                            (end, start)
                        };
                        for key in &order[start..=end] {
                            self.selected_tasks.insert(key.clone());
                        }
                    }
                } else {
                    self.selected_tasks.insert(key.clone());
                }
                self.last_selected_task = Some(key.clone());
            } else if command_select {
                if !self.selected_tasks.insert(key.clone()) {
                    self.selected_tasks.remove(&key);
                }
                self.last_selected_task = Some(key.clone());
            } else {
                self.selected_tasks.clear();
                self.last_selected_task = None;
                let _ = self.engine.execute(Command::SelectTask {
                    key: Some(task.key()),
                });
            }
        }
        if response.open_comments {
            self.editor.open_comments();
        }

        if let Some(more) = response.more {
            let tokens = self.tokens;
            let done = task.is_done();
            let key = task.key();
            egui::Popup::menu(&more).show(|ui| {
                widgets::menu_ui(ui, &tokens);
                let (toggle, icon, tint) = if done {
                    ("Mark as not done", Icon::Circle, tokens.text_muted)
                } else {
                    ("Mark as done", Icon::CheckCircle, tokens.success)
                };
                if widgets::menu_item(ui, &tokens, icon, toggle, tint).clicked() {
                    let _ = self
                        .engine
                        .execute(Command::ToggleStatus { key: key.clone() });
                    ui.close();
                }
                if widgets::menu_item(ui, &tokens, Icon::Panel, "Open details", tokens.text_muted)
                    .clicked()
                {
                    let _ = self.engine.execute(Command::SelectTask {
                        key: Some(key.clone()),
                    });
                    ui.close();
                }
                widgets::menu_separator(ui, &tokens);
                if widgets::menu_item(ui, &tokens, Icon::Trash, "Delete task", tokens.danger)
                    .clicked()
                {
                    let _ = self
                        .engine
                        .execute(Command::DeleteTask { key: key.clone() });
                    ui.close();
                }
            });
        }

        if let Some(quick) = response.quick_subtask {
            self.quick_subtask_target = Some(key.clone());
            self.quick_subtask_rect = Some(quick.rect);
            self.quick_subtask_draft.clear();
        }
        if self.quick_subtask_target.as_deref() == Some(key.as_str()) {
            if let Some(rect) = self.quick_subtask_rect {
                let anchor = ui.interact(
                    rect,
                    ui.scope_id().with(("quick-subtask-anchor", &key)),
                    Sense::hover(),
                );
                let mut open = true;
                let mut submit = false;
                let mut cancel = false;
                egui::Popup::from_response(&anchor)
                    .open_bool(&mut open)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        ui.set_min_width(220.0);
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.quick_subtask_draft)
                                .font(fonts::regular(12.5))
                                .hint_text("Subtask name")
                                .desired_width(200.0)
                                .id_salt("quick-subtask-input"),
                        );
                        response.request_focus();
                        if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                            submit = true;
                        }
                        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                            cancel = true;
                        }
                    });
                if submit {
                    let title = self.quick_subtask_draft.trim().to_owned();
                    if !title.is_empty() {
                        let _ = self.engine.execute(Command::CreateSubtask {
                            parent: key.clone(),
                            title,
                        });
                        self.collapsed_subtasks.remove(&key);
                        cancel = true;
                    }
                }
                if cancel || !open {
                    self.quick_subtask_draft.clear();
                    self.quick_subtask_target = None;
                    self.quick_subtask_rect = None;
                }
            }
        }

        if let Some(row_response) = response.response {
            let tokens = self.tokens;
            let done = task.is_done();
            let key = task.key();
            row_response.context_menu(|ui| {
                widgets::menu_ui(ui, &tokens);
                let (toggle, icon, tint) = if done {
                    ("Mark as not done", Icon::Circle, tokens.text_muted)
                } else {
                    ("Mark as done", Icon::CheckCircle, tokens.success)
                };
                if widgets::menu_item(ui, &tokens, icon, toggle, tint).clicked() {
                    let _ = self
                        .engine
                        .execute(Command::ToggleStatus { key: key.clone() });
                    ui.close();
                }
                if widgets::menu_item(ui, &tokens, Icon::Panel, "Open details", tokens.text_muted)
                    .clicked()
                {
                    let _ = self.engine.execute(Command::SelectTask {
                        key: Some(key.clone()),
                    });
                    ui.close();
                }
            });
        }
    }

    fn quick_add_row(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        layout: &table::TableLayout,
        visible: &[Task],
        show_add: bool,
    ) {
        if show_add
            && self
                .group_add
                .as_ref()
                .is_some_and(|state| state.group.is_empty())
        {
            self.show_group_draft_row(ui, tokens, layout, "", &GroupValue::None, self.row_height());
        }

        let config = self.engine.config().clone();
        let any_calculation = config
            .visible_columns()
            .any(|column| column.calculation.is_some());
        if !show_add && !any_calculation {
            return;
        }

        let width = layout.total_width.max(ui.available_width());
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(width, table::ROW_HEIGHT), Sense::hover());
        let painter = ui.painter().clone();
        let mut calc_change: Option<(String, Option<String>)> = None;

        if show_add {
            if let Some(title_slot) = layout.title_slot() {
                let plus_center = egui::pos2(rect.left() + title_slot.x + 32.0, rect.center().y);
                let add_rect = Rect::from_min_size(
                    egui::pos2(rect.left() + title_slot.x + 18.0, rect.top()),
                    egui::vec2(116.0, table::ROW_HEIGHT),
                );
                let add = ui.interact(
                    add_rect,
                    ui.scope_id().with("quick-add-task"),
                    Sense::click(),
                );
                add.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Add Task"));
                if add.hovered() {
                    painter.rect_filled(
                        Rect::from_min_size(
                            egui::pos2(add_rect.left(), rect.top() + 3.0),
                            egui::vec2(116.0, rect.height() - 6.0),
                        ),
                        CornerRadius::same(4),
                        tokens.panel_hover,
                    );
                }
                widgets::paint_icon(
                    &painter,
                    Rect::from_center_size(plus_center, egui::vec2(14.0, 14.0)),
                    Icon::Plus,
                    if add.hovered() {
                        tokens.text
                    } else {
                        tokens.text_muted
                    },
                    Color32::TRANSPARENT,
                );
                painter.text(
                    egui::pos2(plus_center.x + 8.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    "Add Task",
                    fonts::regular(13.0),
                    tokens.text,
                );
                let chevron_rect = Rect::from_center_size(
                    egui::pos2(plus_center.x + 69.0, rect.center().y),
                    egui::vec2(18.0, 18.0),
                );
                let chevron = ui.interact(
                    chevron_rect,
                    ui.scope_id().with("quick-add-options"),
                    Sense::click(),
                );
                chevron.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Add Task options")
                });
                if chevron.hovered() {
                    painter.rect_filled(chevron_rect, CornerRadius::same(4), tokens.panel_hover);
                }
                widgets::paint_icon(
                    &painter,
                    chevron_rect.shrink(5.0),
                    Icon::ChevronDown,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                egui::Popup::menu(&chevron).show(|ui| {
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item(ui, tokens, Icon::Plus, "New task", tokens.text_muted)
                        .clicked()
                    {
                        self.group_add = Some(GroupAddState {
                            group: String::new(),
                            draft: String::new(),
                            focus: true,
                        });
                        ui.close();
                    }
                    if widgets::menu_item(ui, tokens, Icon::Layers, "New list", tokens.text_muted)
                        .clicked()
                    {
                        self.open_new_list(None);
                        ui.close();
                    }
                });
                if add.clicked() {
                    self.group_add = Some(GroupAddState {
                        group: String::new(),
                        draft: String::new(),
                        focus: true,
                    });
                }
            }
        }

        for slot in &layout.slots {
            if slot.id == COL_TITLE {
                continue;
            }
            let cell = Rect::from_min_size(
                egui::pos2(rect.left() + slot.x, rect.top()),
                egui::vec2(slot.width, table::ROW_HEIGHT),
            );
            let response = ui.interact(
                cell,
                ui.scope_id().with(("table-calc", &slot.id)),
                Sense::click(),
            );
            let calculation = config
                .column(&slot.id)
                .and_then(|column| column.calculation.clone());
            let label = match &calculation {
                Some(calculation) => format!(
                    "{}: {}",
                    calculation_label(calculation),
                    self.calculation_value(&slot.id, calculation, visible)
                ),
                None => "Calculate".to_owned(),
            };
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!(
                        "{label} · {}",
                        table::column_title(&slot.id, slot.field.as_ref())
                    ),
                )
            });
            if response.hovered() {
                painter.rect_filled(
                    cell.shrink2(egui::vec2(2.0, 4.0)),
                    CornerRadius::same(4),
                    tokens.panel_hover,
                );
            }
            painter.text(
                egui::pos2(cell.left() + 12.0, cell.center().y),
                Align2::LEFT_CENTER,
                label,
                fonts::regular(11.5),
                if calculation.is_some() {
                    tokens.text_muted
                } else {
                    tokens.text_faint
                },
            );
            egui::Popup::menu(&response).show(|ui| {
                widgets::menu_ui(ui, tokens);
                for (value, title) in [
                    (None, "None"),
                    (Some("count"), "Count"),
                    (Some("filled"), "Filled"),
                    (Some("empty"), "Empty"),
                    (Some("sum"), "Sum"),
                    (Some("average"), "Average"),
                    (Some("min"), "Min"),
                    (Some("max"), "Max"),
                ] {
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Sliders,
                        title,
                        tokens.text_muted,
                        calculation.as_deref() == value,
                    )
                    .clicked()
                    {
                        calc_change = Some((slot.id.clone(), value.map(str::to_owned)));
                        ui.close();
                    }
                }
            });
        }

        if let Some((id, calculation)) = calc_change {
            let mut config = config;
            if let Some(column) = config.columns.iter_mut().find(|column| column.id == id) {
                column.calculation = calculation;
            }
            self.apply_columns(config.columns);
        }
    }

    fn calculation_value(&self, column: &str, calculation: &str, tasks: &[Task]) -> String {
        match calculation {
            "count" => return tasks.len().to_string(),
            "filled" => {
                return tasks
                    .iter()
                    .filter(|task| !column_value_empty(task, column))
                    .count()
                    .to_string();
            }
            "empty" => {
                return tasks
                    .iter()
                    .filter(|task| column_value_empty(task, column))
                    .count()
                    .to_string();
            }
            _ => {}
        }
        let values: Vec<f64> = tasks
            .iter()
            .filter_map(|task| column_number(task, column))
            .collect();
        if values.is_empty() {
            return "—".to_owned();
        }
        let value = match calculation {
            "average" => values.iter().sum::<f64>() / values.len() as f64,
            "min" => values.iter().copied().fold(f64::INFINITY, f64::min),
            "max" => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            _ => values.iter().sum(),
        };
        if column == "time_estimate" || column == "tracked_time" {
            maham_engine::format_duration(value.max(0.0).round() as u64)
        } else if value.fract() == 0.0 {
            format!("{value:.0}")
        } else {
            format!("{value:.2}")
        }
    }
    fn handle_task_response(&mut self, task: &Task, response: widgets::TaskRowResponse) {
        if response.toggle {
            let _ = self
                .engine
                .execute(Command::ToggleStatus { key: task.key() });
        }
        if response.select {
            let _ = self.engine.execute(Command::SelectTask {
                key: Some(task.key()),
            });
        }

        let tokens = self.tokens;
        let done = task.is_done();
        response.response.context_menu(|ui| {
            widgets::menu_ui(ui, &tokens);
            let (toggle, icon, tint) = if done {
                ("Mark as not done", Icon::Circle, tokens.text_muted)
            } else {
                ("Mark as done", Icon::CheckCircle, tokens.success)
            };
            if widgets::menu_item(ui, &tokens, icon, toggle, tint).clicked() {
                let _ = self
                    .engine
                    .execute(Command::ToggleStatus { key: task.key() });
                ui.close();
            }
            if widgets::menu_item(ui, &tokens, Icon::Panel, "Open details", tokens.text_muted)
                .clicked()
            {
                let _ = self.engine.execute(Command::SelectTask {
                    key: Some(task.key()),
                });
                ui.close();
            }
        });
    }

    /// Opens the inline add-card field for a column, or closes it when the same
    /// column is requested again.
    fn activate_board_add(&mut self, status: &str) {
        if self
            .board_add
            .as_ref()
            .is_some_and(|state| state.status == status)
        {
            self.board_add = None;
            return;
        }
        self.board_add = Some(BoardAddState {
            status: status.to_owned(),
            draft: String::new(),
            focus: true,
        });
    }

    fn show_board_add_row(&mut self, ui: &mut Ui, tokens: &Tokens, status: &str, highlight: bool) {
        if self
            .board_add
            .as_ref()
            .is_some_and(|state| state.status == status)
        {
            self.show_board_draft_row(ui, tokens, status);
            return;
        }
        if widgets::board_add_card(ui, tokens, highlight).clicked() {
            self.activate_board_add(status);
        }
    }

    /// Inline title field that replaces the board footer row while a card is
    /// being drafted. Enter creates and keeps the field open for the next card;
    /// Escape closes it.
    fn show_board_draft_row(&mut self, ui: &mut Ui, tokens: &Tokens, status: &str) {
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_SM),
            tokens.panel_alt,
            Stroke::new(1.0, tokens.border_strong),
            StrokeKind::Inside,
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(
                egui::pos2(rect.left() + 12.0, rect.center().y),
                egui::vec2(12.0, 12.0),
            ),
            Icon::Plus,
            tokens.text_faint,
            Color32::TRANSPARENT,
        );
        let editor_rect = Rect::from_min_max(
            egui::pos2(rect.left() + 24.0, rect.center().y - 10.0),
            egui::pos2(rect.right() - 8.0, rect.center().y + 10.0),
        );
        let mut commit = false;
        let mut cancel = false;
        {
            let Some(state) = self.board_add.as_mut() else {
                return;
            };
            let mut editor = ui.new_child(
                UiBuilder::new()
                    .max_rect(editor_rect)
                    .layout(Layout::left_to_right(Align::Center))
                    .id_salt(("board-add-editor", status)),
            );
            let response = editor
                .add(
                    TextEdit::singleline(&mut state.draft)
                        .font(fonts::medium(13.0))
                        .text_color(tokens.text)
                        .frame(Frame::NONE)
                        .margin(Margin::symmetric(0, 2))
                        .hint_text("Task name")
                        .desired_width(editor_rect.width())
                        .id_salt(("board-add-input", status)),
                )
                .accessible_name("New task name");
            if state.focus {
                response.request_focus();
                state.focus = false;
            }
            // A single-line field surrenders focus on Enter before this code
            // runs, so the event also arrives through `lost_focus`.
            let enter = ui.input(|input| input.key_pressed(Key::Enter));
            if enter && (response.has_focus() || response.lost_focus()) {
                commit = true;
            }
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                cancel = true;
            }
        }
        if commit {
            let title = self
                .board_add
                .as_ref()
                .map(|state| state.draft.trim().to_owned())
                .unwrap_or_default();
            if title.is_empty() {
                if let Some(state) = self.board_add.as_mut() {
                    state.focus = true;
                }
                return;
            }
            let created = self.create_task_in_group(title, GroupValue::Status(status.to_owned()));
            if let Some(state) = self.board_add.as_mut() {
                if created {
                    state.draft.clear();
                }
                state.focus = true;
            }
        } else if cancel {
            self.board_add = None;
        }
    }

    fn show_board(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        enum BoardDrop {
            Status { key: String, status: String },
            Reorder { key: String, order: f64 },
        }

        let selected = self.engine.selected_key().map(str::to_owned);
        let height = ui.available_height();
        let column_width = 288.0_f32.min((ui.available_width() - 24.0).max(150.0));
        let dragging_key =
            egui::DragAndDrop::payload::<widgets::BoardDrag>(ui.ctx()).map(|drag| drag.key.clone());
        let dragging_status = dragging_key
            .as_deref()
            .and_then(|key| self.engine.task(key).map(|task| task.status.clone()));
        // An explicit sort owns the order, so within-column drops are disabled
        // and the board says why instead of writing an order the sort ignores.
        let sort_hint = self.engine.sort().map(|sort| {
            let field = maham_engine::field_id_from_column(&sort.column)
                .and_then(|id| self.engine.config().field(id));
            format!(
                "Sorted by {} · clear the sort to reorder cards",
                table::column_title(&sort.column, field)
            )
        });
        let sorted = sort_hint.is_some();
        let mut pending_drop: Option<BoardDrop> = None;
        let statuses = self.scope_statuses();
        let wip_limits = self.prefs.wip_limits.clone();
        let card_size = widgets::BoardCardSize::from_key(&self.prefs.board_card_size);

        egui::ScrollArea::horizontal()
            .id_salt("board-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_height(height);
                let mut column_height = height;
                if let Some(hint) = &sort_hint {
                    let mut clear_sort = false;
                    let hint_row = ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (icon_rect, _) =
                            ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                        widgets::paint_icon(
                            ui.painter(),
                            icon_rect,
                            Icon::SortAsc,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        ui.label(
                            RichText::new(hint)
                                .font(fonts::regular(11.5))
                                .color(tokens.text_muted),
                        );
                        clear_sort =
                            widgets::button(ui, tokens, "Clear sort", ButtonStyle::Ghost, false)
                                .clicked();
                    });
                    if clear_sort {
                        if let Err(err) = self.engine.execute(Command::SetSort {
                            column: None,
                            descending: false,
                        }) {
                            self.toast.error(format!("Could not clear the sort: {err}"));
                        }
                    }
                    ui.add_space(SPACE_2);
                    column_height = (height - hint_row.response.rect.height() - SPACE_2).max(160.0);
                }
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_3;
                    for status in statuses {
                        ui.allocate_ui_with_layout(
                            egui::vec2(column_width, column_height),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(column_width);
                                let limit = wip_limits.get(&status.id).copied();
                                let column_count = visible
                                    .iter()
                                    .filter(|task| task.status == status.id)
                                    .count();
                                let over_limit = limit.is_some_and(|value| column_count > value);
                                let near_limit = limit.is_some_and(|value| {
                                    value > 0 && column_count <= value && column_count + 1 >= value
                                });
                                let column_rect = Rect::from_min_size(
                                    ui.cursor().min,
                                    egui::vec2(column_width, column_height),
                                );
                                let accepts_drop = dragging_status
                                    .as_deref()
                                    .is_some_and(|dragging| dragging != status.id);
                                let drop_target = accepts_drop
                                    && ui.ctx().rect_contains_pointer(ui.layer_id(), column_rect);
                                let source_column =
                                    dragging_status.as_deref() == Some(status.id.as_str());
                                let over_source = source_column
                                    && ui.ctx().rect_contains_pointer(ui.layer_id(), column_rect);
                                let reorder_target = over_source && !sorted;

                                if drop_target
                                    && ui.ctx().input(|input| input.pointer.primary_released())
                                {
                                    if let Some(drag) =
                                        egui::DragAndDrop::take_payload::<widgets::BoardDrag>(
                                            ui.ctx(),
                                        )
                                    {
                                        pending_drop = Some(BoardDrop::Status {
                                            key: drag.key.clone(),
                                            status: status.id.clone(),
                                        });
                                    }
                                }

                                Frame::NONE
                                    .fill(if drop_target {
                                        tokens.accent_soft
                                    } else if over_limit {
                                        tokens.danger_soft
                                    } else if near_limit {
                                        tokens.warning_soft
                                    } else {
                                        tokens.panel
                                    })
                                    .stroke(Stroke::new(
                                        if drop_target { 1.5 } else { 1.0 },
                                        if drop_target {
                                            tokens.accent
                                        } else if over_limit {
                                            tokens.danger
                                        } else if near_limit {
                                            tokens.warning
                                        } else {
                                            tokens.border
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(RADIUS_LG))
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.set_min_height((column_height - 16.0).max(120.0));
                                        let tasks: Vec<&Task> = visible
                                            .iter()
                                            .filter(|task| task.status == status.id)
                                            .collect();

                                        ui.horizontal(|ui| {
                                            let (dot, _) = ui.allocate_exact_size(
                                                egui::vec2(8.0, 8.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                dot.center(),
                                                3.0,
                                                tokens.status_def_color(&status),
                                            );
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(status.name.to_uppercase())
                                                    .font(fonts::medium(11.0))
                                                    .color(tokens.text_muted),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    let count_label = match limit {
                                                        Some(limit) => {
                                                            format!("{column_count}/{limit}")
                                                        }
                                                        None => column_count.to_string(),
                                                    };
                                                    ui.label(
                                                        RichText::new(count_label)
                                                            .font(fonts::medium(11.0))
                                                            .color(if over_limit {
                                                                tokens.danger
                                                            } else if near_limit {
                                                                tokens.warning
                                                            } else {
                                                                tokens.text_faint
                                                            }),
                                                    );
                                                    if widgets::icon_button_sized(
                                                        ui,
                                                        tokens,
                                                        Icon::Plus,
                                                        "Add task",
                                                        false,
                                                        20.0,
                                                    )
                                                    .clicked()
                                                    {
                                                        self.activate_board_add(&status.id);
                                                    }
                                                    let wip = widgets::icon_button_sized(
                                                        ui,
                                                        tokens,
                                                        Icon::Sliders,
                                                        &format!("WIP limit for {}", status.name),
                                                        false,
                                                        20.0,
                                                    );
                                                    egui::Popup::menu(&wip).show(|ui| {
                                                        ui.set_min_width(190.0);
                                                        widgets::menu_ui(ui, tokens);
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "WIP limit · {}",
                                                                status.name
                                                            ))
                                                            .font(fonts::medium(11.0))
                                                            .color(tokens.text_muted),
                                                        );
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                RichText::new("Max tasks")
                                                                    .font(fonts::regular(11.0))
                                                                    .color(tokens.text_faint),
                                                            );
                                                            let mut value = limit.unwrap_or(5);
                                                            if ui
                                                                .add(
                                                                    egui::DragValue::new(
                                                                        &mut value,
                                                                    )
                                                                    .speed(1.0)
                                                                    .range(1..=999),
                                                                )
                                                                .changed()
                                                            {
                                                                self.prefs.wip_limits.insert(
                                                                    status.id.clone(),
                                                                    value,
                                                                );
                                                            }
                                                        });
                                                        if self
                                                            .prefs
                                                            .wip_limits
                                                            .contains_key(&status.id)
                                                            && widgets::menu_item(
                                                                ui,
                                                                tokens,
                                                                Icon::Close,
                                                                "Remove limit",
                                                                tokens.text_muted,
                                                            )
                                                            .clicked()
                                                        {
                                                            self.prefs
                                                                .wip_limits
                                                                .remove(&status.id);
                                                            ui.close();
                                                        }
                                                        ui.add_space(2.0);
                                                        for preset in [1usize, 2, 3, 5, 10] {
                                                            let label = if preset == 1 {
                                                                "1 task".to_owned()
                                                            } else {
                                                                format!("{preset} tasks")
                                                            };
                                                            if widgets::menu_item_selected(
                                                                ui,
                                                                tokens,
                                                                Icon::Sliders,
                                                                &label,
                                                                tokens.text,
                                                                limit == Some(preset),
                                                            )
                                                            .clicked()
                                                            {
                                                                self.prefs.wip_limits.insert(
                                                                    status.id.clone(),
                                                                    preset,
                                                                );
                                                                ui.close();
                                                            }
                                                        }
                                                    });
                                                },
                                            );
                                        });
                                        ui.add_space(SPACE_2);
                                        let line = ui.available_rect_before_wrap();
                                        ui.painter().hline(
                                            line.x_range(),
                                            line.top(),
                                            Stroke::new(1.0, tokens.border),
                                        );
                                        ui.add_space(SPACE_2);

                                        let drafting = self
                                            .board_add
                                            .as_ref()
                                            .is_some_and(|state| state.status == status.id);
                                        let empty_icon = if status.kind.is_done() {
                                            Icon::CheckCircle
                                        } else {
                                            Icon::Circle
                                        };
                                        egui::ScrollArea::vertical()
                                            .id_salt(("board-column", &status.id))
                                            .auto_shrink([false, false])
                                            .max_height((ui.available_height() - 38.0).max(80.0))
                                            .show(ui, |ui| {
                                                ui.spacing_mut().item_spacing.y = SPACE_2;
                                                if tasks.is_empty()
                                                    && !drafting
                                                    && board_empty(
                                                        ui,
                                                        tokens,
                                                        drop_target,
                                                        empty_icon,
                                                    )
                                                {
                                                    self.activate_board_add(&status.id);
                                                }
                                                let mut cards: Vec<(&Task, Rect)> =
                                                    Vec::with_capacity(tasks.len());
                                                for task in tasks {
                                                    let type_def = self
                                                        .engine
                                                        .config()
                                                        .task_type(&task.task_type);
                                                    let task_type = widgets::BoardCardType {
                                                        icon: widgets::task_type_icon(
                                                            type_def.map_or("list", |task_type| {
                                                                task_type.icon.as_str()
                                                            }),
                                                        ),
                                                        name: type_def
                                                            .map_or("Task", |task_type| {
                                                                task_type.name.as_str()
                                                            }),
                                                        color: type_def
                                                            .and_then(|task_type| {
                                                                crate::theme::parse_color(
                                                                    &task_type.color,
                                                                )
                                                            })
                                                            .unwrap_or(tokens.text_muted),
                                                    };
                                                    let response = widgets::board_card(
                                                        ui,
                                                        tokens,
                                                        task,
                                                        task_type,
                                                        card_size,
                                                        self.prefs.formats(),
                                                        selected.as_deref()
                                                            == Some(task.key().as_str()),
                                                    );
                                                    cards.push((task, response.response.rect));
                                                    self.handle_task_response(task, response);
                                                }
                                                if reorder_target {
                                                    if let (Some(key), Some(pointer)) = (
                                                        dragging_key.as_deref(),
                                                        ui.ctx().pointer_interact_pos(),
                                                    ) {
                                                        let index = board_insertion_index(
                                                            &cards, key, pointer.y,
                                                        );
                                                        paint_board_insertion_line(
                                                            ui, tokens, &cards, key, index,
                                                        );
                                                        if ui.ctx().input(|input| {
                                                            input.pointer.primary_released()
                                                        }) {
                                                            let order = board_insertion_order(
                                                                &cards, key, index,
                                                            )
                                                            .unwrap_or_else(|| {
                                                                board_append_order(&cards, key)
                                                            });
                                                            pending_drop =
                                                                Some(BoardDrop::Reorder {
                                                                    key: key.to_owned(),
                                                                    order,
                                                                });
                                                            egui::DragAndDrop::take_payload::<
                                                                widgets::BoardDrag,
                                                            >(
                                                                ui.ctx()
                                                            );
                                                        }
                                                    }
                                                }
                                                ui.add_space(SPACE_2);
                                            });
                                        ui.add_space(SPACE_2);
                                        self.show_board_add_row(
                                            ui,
                                            tokens,
                                            &status.id,
                                            drop_target,
                                        );
                                    });
                            },
                        );
                    }
                });
            });

        if let Some(drop) = pending_drop {
            let result = match drop {
                BoardDrop::Status { key, status } => {
                    let patch = TaskPatch {
                        status: Some(status),
                        ..Default::default()
                    };
                    self.engine
                        .execute(Command::UpdateTask { key, patch })
                        .map_err(|err| format!("Could not move task: {err}"))
                }
                BoardDrop::Reorder { key, order } => {
                    let patch = TaskPatch {
                        order: Some(order),
                        ..Default::default()
                    };
                    self.engine
                        .execute(Command::UpdateTask { key, patch })
                        .map_err(|err| format!("Could not reorder task: {err}"))
                }
            };
            if let Err(message) = result {
                self.toast.error(message);
            }
        }
    }

    fn active_view_id(&self) -> Option<String> {
        let views = &self.engine.config().views;
        if let Some(active) = views
            .iter()
            .find(|view| view.id == self.prefs.active_view && view.kind == ViewKind::Table)
        {
            return Some(active.id.clone());
        }
        let kind = if self.prefs.timeline_view {
            ViewKind::Timeline
        } else if self.prefs.activity_view {
            ViewKind::Activity
        } else if self.prefs.gantt_view {
            ViewKind::Gantt
        } else if self.prefs.workload_view {
            ViewKind::Workload
        } else if self.prefs.calendar_view {
            ViewKind::Calendar
        } else if self.prefs.board_view {
            ViewKind::Board
        } else {
            ViewKind::List
        };
        views
            .iter()
            .find(|view| view.id == self.prefs.active_view && view.kind == kind)
            .or_else(|| views.iter().find(|view| view.kind == kind))
            .or_else(|| views.first())
            .map(|view| view.id.clone())
    }

    fn current_view_settings(&self) -> ViewSettings {
        ViewSettings {
            group_by: self.prefs.group_by.clone(),
            group_descending: self.prefs.group_descending,
            show_empty_groups: self.prefs.show_empty_groups,
            row_height: self.prefs.row_height.clone(),
            board_card_size: self.prefs.board_card_size.clone(),
            show_subtasks: self.prefs.show_subtasks,
            show_closed: self.engine.show_closed(),
            filter: filter_key(self.engine.filter()).to_owned(),
            status_filter: self.engine.status_filter().map(str::to_owned),
            priority_filter: self.engine.priority_filter(),
            due_filter: self.engine.due_filter().map(due_filter_key),
            assignee_filter: self.engine.assignee_filter().map(str::to_owned),
            tag_filter: self.engine.tag_filter().map(str::to_owned),
            task_type_filter: self.engine.task_type_filter().map(str::to_owned),
            sort: self.engine.sort().cloned(),
            columns: self.engine.config().columns.clone(),
            wip_limits: self.prefs.wip_limits.clone(),
        }
    }

    fn apply_view_settings(&mut self, settings: &ViewSettings) {
        self.prefs.group_by = settings.group_by.clone();
        self.prefs.group_descending = settings.group_descending;
        self.prefs.show_empty_groups = settings.show_empty_groups;
        self.prefs.row_height = settings.row_height.clone();
        self.prefs.board_card_size = settings.board_card_size.clone();
        self.prefs.show_subtasks = settings.show_subtasks;
        self.prefs.wip_limits = settings.wip_limits.clone();
        let _ = self.engine.execute(Command::SetFilter {
            filter: filter_from_key(&settings.filter),
        });
        let _ = self.engine.execute(Command::SetStatusFilter {
            status: settings.status_filter.clone(),
        });
        let _ = self.engine.execute(Command::SetPriorityFilter {
            priority: settings.priority_filter,
        });
        let _ = self.engine.execute(Command::SetDueFilter {
            due: settings.due_filter.as_deref().and_then(due_filter_from_key),
        });
        let _ = self.engine.execute(Command::SetAssigneeFilter {
            assignee: settings.assignee_filter.clone(),
        });
        let _ = self.engine.execute(Command::SetTagFilter {
            tag: settings.tag_filter.clone(),
        });
        let _ = self.engine.execute(Command::SetTaskTypeFilter {
            task_type: settings.task_type_filter.clone(),
        });
        let _ = self.engine.execute(Command::SetShowClosed {
            show: settings.show_closed,
        });
        if self.engine.sort() != settings.sort.as_ref() {
            let _ = self.engine.execute(Command::SetSort {
                column: settings.sort.as_ref().map(|sort| sort.column.clone()),
                descending: settings
                    .sort
                    .as_ref()
                    .map(|sort| sort.descending)
                    .unwrap_or(false),
            });
        }
        if !settings.columns.is_empty() && self.engine.config().columns != settings.columns {
            let _ = self.engine.execute(Command::SetColumns {
                columns: settings.columns.clone(),
            });
        }
    }

    fn workspace_identity(&self) -> String {
        self.engine
            .workspace()
            .map(|workspace| {
                workspace
                    .root
                    .as_ref()
                    .map(|root| root.display().to_string())
                    .unwrap_or_else(|| workspace.label.clone())
            })
            .unwrap_or_default()
    }

    fn sync_view_state(&mut self) {
        let workspace = self.workspace_identity();
        if workspace != self.last_view_workspace {
            self.last_view_workspace = workspace;
            self.last_view_id = None;
        }
        let Some(id) = self.active_view_id() else {
            return;
        };
        if self.last_view_id.as_deref() != Some(id.as_str()) {
            if let Some(settings) = self
                .engine
                .config()
                .views
                .iter()
                .find(|view| view.id == id)
                .map(|view| view.settings.clone())
            {
                self.apply_view_settings(&settings);
            }
            self.last_view_id = Some(id.clone());
        }
        let settings = self.current_view_settings();
        let changed = self
            .engine
            .config()
            .views
            .iter()
            .find(|view| view.id == id)
            .is_some_and(|view| view.settings != settings);
        if changed {
            let _ = self
                .engine
                .execute(Command::SaveViewSettings { id, settings });
        }
    }

    fn add_view(&mut self, kind: ViewKind, pinned: bool, private: bool) {
        match self.engine.execute(Command::AddView {
            kind,
            pinned,
            private,
        }) {
            Ok(outcome) => {
                if let Some(id) = outcome.view {
                    self.prefs.active_view = id;
                    self.prefs.board_view = kind == ViewKind::Board;
                    self.prefs.calendar_view = kind == ViewKind::Calendar;
                    self.prefs.workload_view = kind == ViewKind::Workload;
                    self.prefs.gantt_view = kind == ViewKind::Gantt;
                    self.prefs.activity_view = kind == ViewKind::Activity;
                    self.prefs.timeline_view = kind == ViewKind::Timeline;
                    if kind != ViewKind::List {
                        self.column_manager.close();
                    }
                }
            }
            Err(err) => self.toast.error(format!("Could not add view: {err}")),
        }
    }

    /// ClickUp's "Create a Space" details dialog: title, description, icon and
    /// name, optional description, and the Use Templates / Continue footer.
    /// Privacy, permissions, and owners are intentionally omitted.
    fn show_space_create(&mut self, ctx: &egui::Context) {
        let tokens = self.tokens;
        let focus_name = self.tree_edit_focus;
        self.tree_edit_focus = false;
        let Some(state) = self.tree_edit.as_mut() else {
            return;
        };
        let mut save = false;
        let mut close = false;
        let mut templates = false;

        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            close = true;
        }

        let frame = Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::ZERO)
            .shadow(egui::epaint::Shadow {
                offset: [0, 18],
                blur: 48,
                spread: 0,
                color: tokens.shadow,
            });
        let modal = egui::Modal::new(egui::Id::unique("space-create"))
            .backdrop_color(tokens.overlay)
            .frame(frame)
            .area(
                egui::Modal::default_area(egui::Id::unique("space-create"))
                    .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO),
            );
        let response = modal.show(ctx, |ui| {
            ui.set_width(580.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(24.0);

            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.label(
                    RichText::new("Create a Space")
                        .font(fonts::semibold(16.0))
                        .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(16.0);
                    if widgets::icon_button(ui, &tokens, Icon::Close, "Close", false).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(532.0, 44.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(532.0);
                        ui.label(
                            RichText::new(
                                "A Space represents teams, departments, or groups, each with its own Lists, workflows, and settings.",
                            )
                            .font(fonts::regular(14.0))
                            .color(tokens.text_muted),
                        );
                    },
                );
            });
            ui.add_space(20.0);

            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Icon & name")
                            .font(fonts::medium(14.0))
                            .color(tokens.text_muted),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let (tile, _) =
                            ui.allocate_exact_size(egui::vec2(34.0, 34.0), Sense::hover());
                        ui.painter().rect_filled(
                            tile,
                            CornerRadius::same(10),
                            list_color(state.name.trim()),
                        );
                        let letter = state
                            .name
                            .trim()
                            .chars()
                            .find(|ch| ch.is_alphanumeric())
                            .map(|ch| ch.to_uppercase().to_string())
                            .unwrap_or_else(|| "S".to_owned());
                        ui.painter().text(
                            tile.center(),
                            Align2::CENTER_CENTER,
                            letter,
                            fonts::semibold(15.0),
                            Color32::WHITE,
                        );
                        space_editor_input(
                            ui,
                            &tokens,
                            &mut state.name,
                            SpaceInput {
                                hint: "e.g. Marketing, Engineering, HR",
                                id: "space-editor-name",
                                label: "Space name",
                                width: 486.0,
                                char_limit: 100,
                                focus: focus_name,
                            },
                        );
                    });
                });
            });

            ui.add_space(32.0);
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(
                            RichText::new("Description")
                                .font(fonts::medium(14.0))
                                .color(tokens.text_muted),
                        );
                        ui.label(
                            RichText::new("(optional)")
                                .font(fonts::regular(12.0))
                                .color(tokens.text_faint),
                        );
                    });
                    ui.add_space(8.0);
                    space_editor_input(
                        ui,
                        &tokens,
                        &mut state.description,
                        SpaceInput {
                            hint: "",
                            id: "space-editor-description",
                            label: "Description",
                            width: 532.0,
                            char_limit: 350,
                            focus: false,
                        },
                    );
                });
            });
            if ui.input(|input| input.key_pressed(Key::Enter)) {
                save = true;
            }

            ui.add_space(13.0);
            let (footer, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 64.0),
                Sense::hover(),
            );
            ui.painter().rect_filled(
                footer,
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 12,
                    se: 12,
                },
                tokens.bg,
            );
            ui.painter().hline(
                footer.x_range(),
                footer.top(),
                Stroke::new(1.0, tokens.border_strong),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(footer)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.add_space(16.0);
                    let template_button = ui.add(
                        egui::Button::new(
                            RichText::new("Use Templates")
                                .font(fonts::medium(14.0))
                                .color(tokens.text_muted),
                        )
                        .frame(false),
                    );
                    if template_button.clicked() {
                        templates = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(16.0);
                        let enabled = !state.name.trim().is_empty();
                        ui.add_enabled_ui(enabled, |ui| {
                            if widgets::button(
                                ui,
                                &tokens,
                                "Continue",
                                ButtonStyle::Primary,
                                false,
                            )
                            .clicked()
                            {
                                save = true;
                            }
                        });
                    });
                },
            );
        });
        if response.backdrop_response.clicked() {
            close = true;
        }

        if save {
            let name = state.name.trim().to_owned();
            match self.engine.execute(Command::CreateSpace { name }) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.info(notice);
                    }
                    self.tree_edit = None;
                }
                Err(err) => self.toast.error(format!("Could not create space: {err}")),
            }
        } else if close {
            self.tree_edit = None;
        } else if templates {
            self.toast.info("Templates aren't part of Maham yet");
        }
    }

    fn show_tree_edit(&mut self, ctx: &egui::Context) {
        let creating_space = self
            .tree_edit
            .as_ref()
            .is_some_and(|state| state.kind == TreeKind::Space && state.from.is_none());
        if creating_space {
            self.show_space_create(ctx);
            return;
        }
        let tokens = self.tokens;
        let Some(state) = &mut self.tree_edit else {
            return;
        };
        let is_folder = state.kind == TreeKind::Folder;
        let renaming = state.from.is_some();
        let noun = if is_folder { "Folder" } else { "Space" };
        let mut save = false;
        let mut close = false;

        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            close = true;
        }

        let frame = Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::ZERO)
            .shadow(egui::epaint::Shadow {
                offset: [0, 18],
                blur: 48,
                spread: 0,
                color: tokens.shadow,
            });
        let modal = egui::Modal::new(egui::Id::unique("tree-editor"))
            .backdrop_color(tokens.overlay)
            .frame(frame)
            .area(
                egui::Modal::default_area(egui::Id::unique("tree-editor"))
                    .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO),
            );
        let response = modal.show(ctx, |ui| {
            ui.set_width(602.0);
            ui.spacing_mut().item_spacing.y = 0.0;

            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.label(
                    RichText::new(if renaming {
                        format!("Rename {noun}")
                    } else {
                        format!("Create a {noun}")
                    })
                    .font(fonts::semibold(18.0))
                    .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(14.0);
                    if widgets::icon_button(ui, &tokens, Icon::Close, "Close", false).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.label(
                    RichText::new(if is_folder {
                        if renaming {
                            "Rename this folder. Its lists and tasks stay in place."
                        } else {
                            "A Folder groups Lists inside a Space. Use it for a project, client, or workstream."
                        }
                    } else if renaming {
                        "Rename this space and all of its folders, lists, and tasks."
                    } else {
                        "A Space represents teams, departments, or groups, each with its own Lists, workflows, and settings."
                    })
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
                );
            });
            ui.add_space(18.0);

            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Icon & name")
                            .font(fonts::medium(12.0))
                            .color(tokens.text_muted),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let (tile, _) =
                            ui.allocate_exact_size(egui::vec2(36.0, 36.0), Sense::hover());
                        ui.painter()
                            .rect_filled(tile, CornerRadius::same(6), tokens.accent_soft);
                        if is_folder {
                            widgets::paint_icon(
                                ui.painter(),
                                Rect::from_center_size(tile.center(), egui::vec2(17.0, 17.0)),
                                Icon::Folder,
                                tokens.accent,
                                Color32::TRANSPARENT,
                            );
                        } else {
                            let letter = state
                                .name
                                .chars()
                                .find(|ch| ch.is_alphanumeric())
                                .unwrap_or('S')
                                .to_uppercase()
                                .to_string();
                            ui.painter().text(
                                tile.center(),
                                Align2::CENTER_CENTER,
                                letter,
                                fonts::semibold(15.0),
                                tokens.accent,
                            );
                        }
                        let field = Frame::NONE
                            .fill(tokens.panel_alt)
                            .stroke(Stroke::new(1.0, tokens.border))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(468.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.name)
                                        .font(fonts::regular(13.0))
                                        .text_color(tokens.text)
                                        .hint_text(if is_folder {
                                            "e.g. Website, Q4 launch, Client work"
                                        } else {
                                            "e.g. Marketing, Engineering, HR"
                                        })
                                        .frame(Frame::NONE)
                                        .margin(Margin::ZERO)
                                        .desired_width(f32::INFINITY)
                                        .id_salt("tree-editor-name"),
                                )
                                .accessible_name(if is_folder {
                                    "Folder name"
                                } else {
                                    "Space name"
                                })
                            });
                        if self.tree_edit_focus {
                            field.inner.request_focus();
                            self.tree_edit_focus = false;
                        }
                        if field.inner.has_focus()
                            && ui.input(|input| input.key_pressed(Key::Enter))
                            && !state.name.trim().is_empty()
                        {
                            save = true;
                        }
                    });
                });
            });
            ui.add_space(28.0);

            // Footer bar, like ClickUp's modal action row.
            let (footer, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 60.0), Sense::hover());
            ui.painter()
                .hline(footer.x_range(), footer.top(), Stroke::new(1.0, tokens.border));
            ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    if widgets::button(ui, &tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(20.0);
                        let label = if renaming {
                            "Save"
                        } else if is_folder {
                            "Create Folder"
                        } else {
                            "Create Space"
                        };
                        if widgets::button(ui, &tokens, label, ButtonStyle::Primary, false).clicked()
                            && !state.name.trim().is_empty()
                        {
                            save = true;
                        }
                    });
                });
            });
        });
        if response.backdrop_response.clicked() {
            close = true;
        }

        if save {
            let kind = state.kind;
            let from = state.from.clone();
            let parent_space = state.parent_space.clone();
            let name = state.name.trim().to_owned();
            let result = match (kind, from) {
                (TreeKind::Space, Some(from)) => {
                    self.engine.execute(Command::RenameSpace { from, to: name })
                }
                (TreeKind::Space, None) => self.engine.execute(Command::CreateSpace { name }),
                (TreeKind::Folder, Some(from)) => self
                    .engine
                    .execute(Command::RenameFolder { from, to: name }),
                (TreeKind::Folder, None) => self.engine.execute(Command::CreateFolder {
                    space: parent_space.unwrap_or_default(),
                    name,
                }),
            };
            match result {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.info(notice);
                    }
                    self.tree_edit = None;
                }
                Err(err) => self.toast.error(format!("Could not save {noun}: {err}")),
            }
        } else if close {
            self.tree_edit = None;
        }
    }

    fn show_view_rename(&mut self, ctx: &egui::Context) {
        let tokens = self.tokens;
        let Some(state) = &mut self.rename_view else {
            return;
        };
        let mut save = false;
        let mut close = false;

        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            close = true;
        }

        let frame = Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::ZERO)
            .shadow(egui::epaint::Shadow {
                offset: [0, 18],
                blur: 48,
                spread: 0,
                color: tokens.shadow,
            });
        let modal = egui::Modal::new(egui::Id::unique("view-rename"))
            .backdrop_color(tokens.overlay)
            .frame(frame)
            .area(
                egui::Modal::default_area(egui::Id::unique("view-rename"))
                    .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO),
            );
        let response = modal.show(ctx, |ui| {
            ui.set_width(480.0);
            ui.spacing_mut().item_spacing.y = 0.0;

            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.label(
                    RichText::new("Rename View")
                        .font(fonts::semibold(18.0))
                        .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(14.0);
                    if widgets::icon_button(ui, &tokens, Icon::Close, "Close", false).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.label(
                    RichText::new("Give this view a name that describes what it shows.")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
            });
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                let field = Frame::NONE
                    .fill(tokens.panel_alt)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut state.name)
                                .font(fonts::regular(13.0))
                                .text_color(tokens.text)
                                .hint_text("View name")
                                .frame(Frame::NONE)
                                .margin(Margin::ZERO)
                                .desired_width(f32::INFINITY)
                                .id_salt("view-rename-name"),
                        )
                        .accessible_name("View name")
                    });
                if self.rename_view_focus {
                    field.inner.request_focus();
                    self.rename_view_focus = false;
                }
                if field.inner.has_focus()
                    && ui.input(|input| input.key_pressed(Key::Enter))
                    && !state.name.trim().is_empty()
                {
                    save = true;
                }
            });
            ui.add_space(26.0);

            let (footer, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 60.0), Sense::hover());
            ui.painter().hline(
                footer.x_range(),
                footer.top(),
                Stroke::new(1.0, tokens.border),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    if widgets::button(ui, &tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(20.0);
                        if widgets::button(ui, &tokens, "Save", ButtonStyle::Primary, false)
                            .clicked()
                            && !state.name.trim().is_empty()
                        {
                            save = true;
                        }
                    });
                });
            });
        });
        if response.backdrop_response.clicked() {
            close = true;
        }

        if save {
            let id = state.id.clone();
            let name = state.name.trim().to_owned();
            match self.engine.execute(Command::RenameView { id, name }) {
                Ok(_) => self.rename_view = None,
                Err(err) => self.toast.error(format!("Could not rename view: {err}")),
            }
        } else if close {
            self.rename_view = None;
        }
    }

    fn sync_view_mode(&mut self) {
        let views = &self.engine.config().views;
        let has_board = views.iter().any(|view| view.kind == ViewKind::Board);
        let has_list = views.iter().any(|view| view.kind == ViewKind::List);
        let has_workload = views.iter().any(|view| view.kind == ViewKind::Workload);
        let has_gantt = views.iter().any(|view| view.kind == ViewKind::Gantt);
        let has_activity = views.iter().any(|view| view.kind == ViewKind::Activity);
        let has_timeline = views.iter().any(|view| view.kind == ViewKind::Timeline);
        if self.prefs.timeline_view && !has_timeline {
            self.prefs.timeline_view = false;
        }
        if self.prefs.activity_view && !has_activity {
            self.prefs.activity_view = false;
        }
        if self.prefs.gantt_view && !has_gantt {
            self.prefs.gantt_view = false;
        }
        if self.prefs.workload_view && !has_workload {
            self.prefs.workload_view = false;
        }
        if self.prefs.board_view && !has_board {
            self.prefs.board_view = false;
        } else if !self.prefs.board_view && !has_list && has_board {
            self.prefs.board_view = true;
        }
    }

    fn central_header(&mut self, ui: &mut Ui, tokens: &Tokens, _visible: usize) -> f32 {
        self.sync_view_mode();
        ui.spacing_mut().item_spacing.y = 0.0;
        let list_label = match self.engine.list_filter() {
            ListFilter::Any => "All tasks".to_owned(),
            ListFilter::Inbox => "Inbox".to_owned(),
            ListFilter::Space(space) => space.clone(),
            ListFilter::Folder { folder, .. } => folder.clone(),
            ListFilter::List(name) => list_name(name).to_owned(),
        };
        let favorite_key = match self.engine.list_filter() {
            ListFilter::List(key) => Some(key.clone()),
            _ => None,
        };
        let favorite = favorite_key
            .as_ref()
            .is_some_and(|key| self.engine.is_favorite_list(key));
        let (list_icon, list_color) = match self.engine.list_filter() {
            ListFilter::Any => (Icon::Grid, tokens.accent),
            ListFilter::Inbox => (Icon::Inbox, tokens.text_faint),
            ListFilter::Space(_) => (Icon::Folder, tokens.accent),
            ListFilter::Folder { .. } => (Icon::Folder, tokens.accent),
            ListFilter::List(name) => (Icon::List, list_color(name)),
        };
        let workspace_color = self.workspace_color();
        let scene_space = match self.engine.list_filter() {
            ListFilter::Space(space) => Some(space.clone()),
            ListFilter::Folder { space, .. } => Some(space.clone()),
            ListFilter::List(name) => list_space(name).map(str::to_owned),
            _ => None,
        };
        let scene_folder = match self.engine.list_filter() {
            ListFilter::List(name) => list_folder(name).map(str::to_owned),
            _ => None,
        };

        ui.add_space(4.0);
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, 37.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                let (workspace_icon, _) =
                    ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
                ui.painter().rect_filled(
                    workspace_icon,
                    CornerRadius::same(4),
                    workspace_color.unwrap_or(tokens.accent),
                );
                ui.painter().text(
                    workspace_icon.center(),
                    Align2::CENTER_CENTER,
                    self.workspace_label()
                        .chars()
                        .find(|ch| ch.is_alphanumeric())
                        .unwrap_or('M')
                        .to_uppercase()
                        .to_string(),
                    fonts::semibold(9.0),
                    if workspace_color.is_some() {
                        Color32::WHITE
                    } else {
                        tokens.on_accent
                    },
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new(self.workspace_label())
                        .font(fonts::regular(13.0))
                        .color(tokens.text_muted),
                );
                ui.label(
                    RichText::new("/")
                        .font(fonts::regular(13.0))
                        .color(tokens.text_faint),
                );
                if let Some(space) = &scene_space {
                    ui.label(
                        RichText::new(space)
                            .font(fonts::regular(13.0))
                            .color(tokens.text_muted),
                    );
                    ui.label(
                        RichText::new("/")
                            .font(fonts::regular(13.0))
                            .color(tokens.text_faint),
                    );
                }
                if let Some(folder) = &scene_folder {
                    ui.label(
                        RichText::new(folder)
                            .font(fonts::regular(13.0))
                            .color(tokens.text_muted),
                    );
                    ui.label(
                        RichText::new("/")
                            .font(fonts::regular(13.0))
                            .color(tokens.text_faint),
                    );
                }

                let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
                widgets::paint_icon(
                    ui.painter(),
                    icon_rect,
                    list_icon,
                    list_color,
                    Color32::TRANSPARENT,
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new(&list_label)
                        .font(fonts::semibold(15.0))
                        .color(tokens.text),
                );
                let (star_rect, star) =
                    ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::click());
                ui.painter().text(
                    star_rect.center(),
                    Align2::CENTER_CENTER,
                    if favorite { "★" } else { "☆" },
                    fonts::regular(15.0),
                    if star.hovered() || favorite {
                        tokens.warning
                    } else {
                        tokens.text_faint
                    },
                );
                let favorite_label = if favorite {
                    "Remove from Favorites"
                } else {
                    "Add to Favorites"
                };
                star.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, favorite_label)
                });
                if star.on_hover_text(favorite_label).clicked() {
                    if let Some(key) = favorite_key.clone() {
                        if let Err(err) = self
                            .engine
                            .execute(Command::ToggleFavoriteList { list: key })
                        {
                            self.toast
                                .error(format!("Could not update favorites: {err}"));
                        }
                    } else {
                        self.toast.info("Open a List to add it to Favorites");
                    }
                }
                let (chevron, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                widgets::paint_icon(
                    ui.painter(),
                    chevron,
                    Icon::ChevronDown,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );

                let remaining = ui.available_width();
                if remaining > 64.0 {
                    ui.add_space(remaining - 64.0);
                }
                let (more_rect, more_response) =
                    ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::click());
                if more_response.hovered() {
                    ui.painter()
                        .rect_filled(more_rect, CornerRadius::same(5), tokens.panel_alt);
                }
                for offset in [-4.5_f32, 0.0, 4.5] {
                    ui.painter().circle_filled(
                        egui::pos2(more_rect.center().x + offset, more_rect.center().y),
                        1.3,
                        tokens.text_muted,
                    );
                }
                egui::Popup::menu(&more_response).show(|ui| {
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Sliders,
                        "Customize columns",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        self.column_manager.toggle();
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Close,
                        "Clear filters",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        let _ = self.engine.execute(Command::SetFilter {
                            filter: Filter::All,
                        });
                        let _ = self.engine.execute(Command::SetTagFilter { tag: None });
                        let _ = self
                            .engine
                            .execute(Command::SetTaskTypeFilter { task_type: None });
                        let _ = self.engine.execute(Command::SetListFilter {
                            list: ListFilter::Any,
                        });
                        let _ = self.engine.execute(Command::SetQuery {
                            query: String::new(),
                        });
                        self.search_draft.clear();
                        ui.close();
                    }
                    widgets::menu_separator(ui, tokens);
                    let mut columns: Vec<(String, String)> = Vec::new();
                    for column in self.engine.config().visible_columns() {
                        let field = maham_engine::field_id_from_column(&column.id)
                            .and_then(|id| self.engine.config().field(id));
                        columns.push((column.id.clone(), table::column_title(&column.id, field)));
                    }
                    for (id, label) in columns {
                        let active = self.engine.sort().is_some_and(|sort| sort.column == id);
                        let icon = if active {
                            Icon::SortDesc
                        } else {
                            Icon::SortAsc
                        };
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            icon,
                            &format!("Sort by {label}"),
                            if active {
                                tokens.accent
                            } else {
                                tokens.text_muted
                            },
                            active,
                        )
                        .clicked()
                        {
                            let descending = self
                                .engine
                                .sort()
                                .is_some_and(|sort| sort.column == id && !sort.descending);
                            let _ = self.engine.execute(Command::SetSort {
                                column: Some(id),
                                descending,
                            });
                            ui.close();
                        }
                    }
                });
                if widgets::icon_button(ui, tokens, Icon::Plus, "Add task", false).clicked() {
                    self.open_new_task();
                }
            },
        );

        ui.add_space(1.0);
        let width = ui.available_width();
        let tabs = ui.allocate_ui_with_layout(
            egui::vec2(width, 33.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                let views = self.engine.config().views.clone();
                let active_id = self.active_view_id();
                let mut rename_request: Option<(String, String)> = None;
                let mut delete_request: Option<String> = None;
                for view in &views {
                    let (icon, color) = match view.kind {
                        ViewKind::Board => (Icon::Board, Some(Color32::from_rgb(74, 158, 255))),
                        ViewKind::Calendar => {
                            (Icon::CalendarDays, Some(Color32::from_rgb(255, 158, 73)))
                        }
                        ViewKind::Workload => (Icon::Users, Some(Color32::from_rgb(76, 209, 160))),
                        ViewKind::Gantt => (Icon::Chart, Some(Color32::from_rgb(255, 133, 137))),
                        ViewKind::Timeline => {
                            (Icon::CalendarDays, Some(Color32::from_rgb(74, 158, 255)))
                        }
                        ViewKind::Activity => (Icon::Clock, Some(Color32::from_rgb(249, 217, 0))),
                        ViewKind::Table => (Icon::Grid, Some(Color32::from_rgb(74, 158, 255))),
                        ViewKind::List => (Icon::List, None),
                    };
                    let active = active_id.as_deref() == Some(view.id.as_str());
                    let response =
                        view_tab(ui, tokens, icon, color, &view.name, active, view.private);
                    if response.clicked() {
                        if self.view_picker_open {
                            self.close_view_picker();
                        }
                        match view.kind {
                            ViewKind::Board => {
                                self.prefs.board_view = true;
                                self.prefs.calendar_view = false;
                                self.prefs.workload_view = false;
                                self.prefs.gantt_view = false;
                                self.prefs.activity_view = false;
                                self.prefs.timeline_view = false;
                                self.prefs.active_view = view.id.clone();
                                self.home_view = false;
                                self.inbox_view = false;
                                self.dashboard_view = false;
                                self.docs_view = false;
                                self.column_manager.close();
                            }
                            ViewKind::List | ViewKind::Table => {
                                self.prefs.board_view = false;
                                self.prefs.calendar_view = false;
                                self.prefs.workload_view = false;
                                self.prefs.gantt_view = false;
                                self.prefs.activity_view = false;
                                self.prefs.timeline_view = false;
                                self.prefs.active_view = view.id.clone();
                                self.home_view = false;
                                self.inbox_view = false;
                                self.dashboard_view = false;
                                self.docs_view = false;
                            }
                            ViewKind::Calendar => {
                                self.prefs.board_view = false;
                                self.prefs.calendar_view = true;
                                self.prefs.workload_view = false;
                                self.prefs.gantt_view = false;
                                self.prefs.activity_view = false;
                                self.prefs.timeline_view = false;
                                self.prefs.active_view = view.id.clone();
                                self.home_view = false;
                                self.inbox_view = false;
                                self.dashboard_view = false;
                                self.docs_view = false;
                                self.column_manager.close();
                            }
                            ViewKind::Workload => {
                                self.prefs.board_view = false;
                                self.prefs.calendar_view = false;
                                self.prefs.workload_view = true;
                                self.prefs.gantt_view = false;
                                self.prefs.activity_view = false;
                                self.prefs.timeline_view = false;
                                self.prefs.active_view = view.id.clone();
                                self.home_view = false;
                                self.inbox_view = false;
                                self.dashboard_view = false;
                                self.docs_view = false;
                                self.column_manager.close();
                            }
                            ViewKind::Gantt => {
                                self.prefs.board_view = false;
                                self.prefs.calendar_view = false;
                                self.prefs.workload_view = false;
                                self.prefs.gantt_view = true;
                                self.prefs.activity_view = false;
                                self.prefs.timeline_view = false;
                                self.prefs.active_view = view.id.clone();
                                self.home_view = false;
                                self.inbox_view = false;
                                self.dashboard_view = false;
                                self.docs_view = false;
                                self.column_manager.close();
                            }
                            ViewKind::Activity => {
                                self.prefs.board_view = false;
                                self.prefs.calendar_view = false;
                                self.prefs.workload_view = false;
                                self.prefs.gantt_view = false;
                                self.prefs.timeline_view = false;
                                self.prefs.activity_view = true;
                                self.prefs.active_view = view.id.clone();
                                self.home_view = false;
                                self.inbox_view = false;
                                self.dashboard_view = false;
                                self.docs_view = false;
                                self.column_manager.close();
                            }
                            ViewKind::Timeline => {
                                self.prefs.board_view = false;
                                self.prefs.calendar_view = false;
                                self.prefs.workload_view = false;
                                self.prefs.gantt_view = false;
                                self.prefs.timeline_view = true;
                                self.prefs.activity_view = false;
                                self.prefs.active_view = view.id.clone();
                                self.home_view = false;
                                self.inbox_view = false;
                                self.dashboard_view = false;
                                self.docs_view = false;
                                self.column_manager.close();
                            }
                        }
                    }
                    let can_delete = views.len() > 1;
                    egui::Popup::context_menu(&response).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        if widgets::menu_item(ui, tokens, Icon::Pencil, "Rename", tokens.text_muted)
                            .clicked()
                        {
                            rename_request = Some((view.id.clone(), view.name.clone()));
                            ui.close();
                        }
                        let mut delete_clicked = false;
                        ui.add_enabled_ui(can_delete, |ui| {
                            delete_clicked = widgets::menu_item(
                                ui,
                                tokens,
                                Icon::Trash,
                                "Delete",
                                if can_delete {
                                    tokens.danger
                                } else {
                                    tokens.text_faint
                                },
                            )
                            .clicked();
                        });
                        if delete_clicked {
                            delete_request = Some(view.id.clone());
                            ui.close();
                        }
                    });
                }
                tab_divider(ui, tokens);
                let add_view = add_view_tab(ui, tokens);
                if add_view.clicked() {
                    if self.view_picker_open {
                        self.close_view_picker();
                    } else {
                        self.view_picker_open = true;
                        self.view_picker_focus = true;
                        self.view_picker_from = self.prefs.active_view.clone();
                        self.view_picker_scope = self.engine.list_filter().clone();
                    }
                }
                if let Some((id, name)) = rename_request {
                    self.rename_view = Some(RenameViewState { id, name });
                    self.rename_view_focus = true;
                }
                if let Some(id) = delete_request {
                    match self.engine.execute(Command::DeleteView { id: id.clone() }) {
                        Ok(_) => {
                            if self.prefs.active_view == id {
                                self.prefs.active_view.clear();
                            }
                        }
                        Err(err) => self.toast.error(format!("Could not delete view: {err}")),
                    }
                }
            },
        );
        let pane = ui.max_rect();
        let tabs_bottom = tabs.response.rect.bottom();
        ui.painter().hline(
            (pane.left() - CENTRAL_PAD_LEFT)..=(pane.right() + CENTRAL_PAD_RIGHT),
            tabs.response.rect.bottom(),
            Stroke::new(1.0, tokens.border),
        );
        // ClickUp's view picker is a page: the tab strip stays, while the
        // toolbar and table give way to the picker sheet below it.
        if self.view_picker_open {
            return tabs_bottom;
        }
        ui.add_space(8.0);
        if self.prefs.calendar_view {
            self.show_calendar_toolbar(ui, tokens);
        } else if self.prefs.workload_view {
            self.show_workload_toolbar(ui, tokens);
        } else if self.prefs.gantt_view {
            self.show_gantt_toolbar(ui, tokens);
        } else if self.prefs.timeline_view {
            self.show_timeline_toolbar(ui, tokens);
        } else if self.prefs.activity_view {
            self.show_activity_toolbar(ui, tokens);
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let group_name = self.group_label();
                let group_button = toolbar_pill(
                    ui,
                    tokens,
                    Icon::Layers,
                    &format!("Group: {group_name}"),
                    self.prefs.group_by != "none",
                    false,
                );
                if group_button.clicked() {
                    self.group_panel_open = !self.group_panel_open;
                    self.group_panel_anchor = Some(group_button.rect);
                    self.group_field_menu = false;
                }
                self.show_group_builder(ui, tokens);
                if toolbar_pill(
                    ui,
                    tokens,
                    Icon::Layers,
                    "Subtasks",
                    self.prefs.show_subtasks,
                    false,
                )
                .clicked()
                {
                    self.prefs.show_subtasks = !self.prefs.show_subtasks;
                }
                let me = self
                    .engine
                    .active_current_person()
                    .map(|person| person.name.clone());
                let me_active = me.as_deref().is_some_and(|name| {
                    self.engine
                        .assignee_filter()
                        .is_some_and(|filter| filter.eq_ignore_ascii_case(name))
                });
                if toolbar_pill(ui, tokens, Icon::Users, "Me Mode", me_active, false).clicked() {
                    let next = if me_active { None } else { me.clone() };
                    let _ = self
                        .engine
                        .execute(Command::SetAssigneeFilter { assignee: next });
                }

                if let Some(tag) = self.engine.tag_filter().map(str::to_owned) {
                    if filter_token(ui, tokens, &format!("#{tag}")).clicked() {
                        let _ = self.engine.execute(Command::SetTagFilter { tag: None });
                    }
                }
                if let Some(person) = self.engine.assignee_filter().map(str::to_owned) {
                    if filter_token(ui, tokens, &format!("@{person}")).clicked() {
                        let _ = self
                            .engine
                            .execute(Command::SetAssigneeFilter { assignee: None });
                    }
                }
                if let Some(name) = self.status_filter_name() {
                    if filter_token(ui, tokens, &format!("Status: {name}")).clicked() {
                        let _ = self
                            .engine
                            .execute(Command::SetStatusFilter { status: None });
                    }
                } else if self.engine.filter() != Filter::All {
                    let label = format!("Status: {}", self.engine.filter().label());
                    if filter_token(ui, tokens, &label).clicked() {
                        let _ = self.engine.execute(Command::SetFilter {
                            filter: Filter::All,
                        });
                    }
                }
                if let Some(priority) = self.engine.priority_filter() {
                    if filter_token(ui, tokens, &format!("Priority: {}", priority.label()))
                        .clicked()
                    {
                        let _ = self
                            .engine
                            .execute(Command::SetPriorityFilter { priority: None });
                    }
                }
                if let Some(due) = self.engine.due_filter() {
                    if filter_token(ui, tokens, &format!("Due: {}", due.label())).clicked() {
                        let _ = self.engine.execute(Command::SetDueFilter { due: None });
                    }
                }
                if let Some(task_type) = self.engine.task_type_filter().map(str::to_owned) {
                    let name = self
                        .engine
                        .config()
                        .task_type(&task_type)
                        .map(|def| def.name.clone())
                        .unwrap_or_else(|| task_type.clone());
                    if filter_token(ui, tokens, &format!("Type: {name}")).clicked() {
                        let _ = self
                            .engine
                            .execute(Command::SetTaskTypeFilter { task_type: None });
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (add_task, add_task_options) = add_task_split(ui, tokens);
                    if add_task.clicked() {
                        self.open_new_task();
                    }
                    egui::Popup::menu(&add_task_options).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        if widgets::menu_item(ui, tokens, Icon::Plus, "New task", tokens.text_muted)
                            .clicked()
                        {
                            self.open_new_task();
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::Layers,
                            "New list",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            self.open_new_list(None);
                            ui.close();
                        }
                    });

                    let customize =
                        toolbar_pill(ui, tokens, Icon::Sliders, "Customize", false, false);
                    if customize.clicked() {
                        self.customize_view_open = !self.customize_view_open;
                        if self.customize_view_open {
                            self.column_manager.close();
                        }
                    }

                    let assignee_active = self.engine.assignee_filter().is_some();
                    let assignee_button =
                        toolbar_pill(ui, tokens, Icon::Users, "Assignee", assignee_active, false);
                    egui::Popup::menu(&assignee_button).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        let anyone = self.engine.assignee_filter().is_none();
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Users,
                            "Anyone",
                            tokens.text_muted,
                            anyone,
                        )
                        .clicked()
                        {
                            let _ = self
                                .engine
                                .execute(Command::SetAssigneeFilter { assignee: None });
                            ui.close();
                        }
                        widgets::menu_separator(ui, tokens);
                        let names = self.engine.assignees();
                        if names.is_empty() {
                            ui.label(
                                RichText::new("No assignees yet")
                                    .font(fonts::regular(11.0))
                                    .color(tokens.text_faint),
                            );
                        }
                        for person in names {
                            let active = self
                                .engine
                                .assignee_filter()
                                .is_some_and(|current| current.eq_ignore_ascii_case(&person));
                            if widgets::menu_item_selected(
                                ui,
                                tokens,
                                Icon::Users,
                                &person,
                                tokens.text_muted,
                                active,
                            )
                            .clicked()
                            {
                                let _ = self.engine.execute(Command::SetAssigneeFilter {
                                    assignee: Some(person.clone()),
                                });
                                ui.close();
                            }
                        }
                    });

                    let show_closed = self.engine.show_closed();
                    if toolbar_pill(ui, tokens, Icon::CheckCircle, "Closed", show_closed, false)
                        .clicked()
                    {
                        let _ = self
                            .engine
                            .execute(Command::SetShowClosed { show: !show_closed });
                    }
                    let filter_active = self.engine.filter() != Filter::All
                        || self.engine.status_filter().is_some()
                        || self.engine.priority_filter().is_some()
                        || self.engine.due_filter().is_some()
                        || self.engine.assignee_filter().is_some()
                        || self.engine.tag_filter().is_some()
                        || self.engine.task_type_filter().is_some();
                    let filter_button =
                        toolbar_pill(ui, tokens, Icon::Sliders, "Filter", filter_active, false);
                    if filter_button.clicked() {
                        self.filter_panel_open = !self.filter_panel_open;
                        if !self.filter_panel_open {
                            self.filter_saved_rename = None;
                        }
                        self.filter_anchor = Some(filter_button.rect);
                        self.filter_search.clear();
                        self.filter_focus = self.filter_panel_open;
                        self.filter_add_open = false;
                    }
                    if toolbar_pill(ui, tokens, Icon::Grid, "Columns", false, false).clicked() {
                        self.column_manager.toggle();
                        self.customize_view_open = false;
                    }
                });
            });
        }
        self.show_filter_overlay(ui, tokens);
        tabs_bottom
    }

    fn row_height(&self) -> f32 {
        match self.prefs.row_height.as_str() {
            "compact" => 32.0,
            "tall" => 44.0,
            _ => 36.0,
        }
    }

    fn group_label(&self) -> String {
        match self.prefs.group_by.as_str() {
            "status" => "Status".to_owned(),
            "task_type" => "Task type".to_owned(),
            "assignee" => "Assignee".to_owned(),
            "priority" => "Priority".to_owned(),
            "due" => "Due date".to_owned(),
            "tags" => "Tags".to_owned(),
            "none" => "None".to_owned(),
            other => other
                .strip_prefix("field:")
                .and_then(|id| self.engine.config().field(id))
                .map(|field| field.name.clone())
                .unwrap_or_else(|| "Status".to_owned()),
        }
    }

    fn show_group_builder(&mut self, ui: &mut Ui, tokens: &Tokens) {
        if !self.group_panel_open {
            return;
        }
        let Some(anchor) = self.group_panel_anchor else {
            self.group_panel_open = false;
            return;
        };
        let ctx = ui.ctx().clone();
        let pos = egui::pos2(anchor.left(), anchor.bottom() + 8.0);
        let area = egui::Area::new(egui::Id::unique("group-builder-panel"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                ui.set_width(374.0);
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(10))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 40,
                        spread: 0,
                        color: tokens.shadow,
                    })
                    .show(ui, |ui| {
                        ui.set_width(354.0);
                        ui.horizontal(|ui| {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Group by")
                                    .font(fonts::regular(12.0))
                                    .color(tokens.text_muted),
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let field = select_control(
                                ui,
                                tokens,
                                &self.group_label(),
                                "Group by field",
                                196.0,
                            );
                            if field.clicked() {
                                self.group_field_menu = !self.group_field_menu;
                            }
                            let direction = if self.prefs.group_descending {
                                "Descending"
                            } else {
                                "Ascending"
                            };
                            let direction_button =
                                select_control(ui, tokens, direction, "Group order", 108.0);
                            if direction_button.clicked() {
                                self.prefs.group_descending = !self.prefs.group_descending;
                            }
                            direction_button.on_hover_text("Change the order of groups");
                            let (trash_rect, trash) =
                                ui.allocate_exact_size(egui::vec2(24.0, 28.0), Sense::click());
                            trash.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    "Remove grouping",
                                )
                            });
                            if trash.hovered() {
                                ui.painter().rect_filled(
                                    trash_rect,
                                    CornerRadius::same(6),
                                    tokens.panel_hover,
                                );
                            }
                            widgets::paint_icon(
                                ui.painter(),
                                Rect::from_center_size(trash_rect.center(), egui::vec2(14.0, 14.0)),
                                Icon::Trash,
                                if trash.hovered() {
                                    tokens.text
                                } else {
                                    tokens.text_muted
                                },
                                Color32::TRANSPARENT,
                            );
                            if trash.clicked() {
                                self.prefs.group_by = "none".to_owned();
                                self.group_panel_open = false;
                                self.group_field_menu = false;
                            }
                        });

                        if self.group_field_menu {
                            ui.add_space(8.0);
                            let custom_fields = self.engine.config().fields.clone();
                            let mut options: Vec<(String, String, Icon)> = vec![
                                ("status".to_owned(), "Status".to_owned(), Icon::Circle),
                                ("task_type".to_owned(), "Task type".to_owned(), Icon::List),
                                ("assignee".to_owned(), "Assignee".to_owned(), Icon::Users),
                                ("priority".to_owned(), "Priority".to_owned(), Icon::Flag),
                                ("tags".to_owned(), "Tags".to_owned(), Icon::Tag),
                                ("due".to_owned(), "Due date".to_owned(), Icon::Calendar),
                            ];
                            for field in custom_fields {
                                options.push((
                                    format!("field:{}", field.id),
                                    field.name,
                                    Icon::Layers,
                                ));
                            }
                            options.push(("none".to_owned(), "None".to_owned(), Icon::Close));
                            Frame::NONE
                                .fill(tokens.panel_alt)
                                .stroke(Stroke::new(1.0, tokens.border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(4))
                                .show(ui, |ui| {
                                    ui.set_width(188.0);
                                    for (value, label, icon) in options {
                                        let selected = self.prefs.group_by == value;
                                        let (rect, row) = ui.allocate_exact_size(
                                            egui::vec2(188.0, 28.0),
                                            Sense::click(),
                                        );
                                        row.widget_info(|| {
                                            egui::WidgetInfo::selected(
                                                egui::Role::Button,
                                                true,
                                                selected,
                                                format!("Group by {label}"),
                                            )
                                        });
                                        if row.hovered() {
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::same(6),
                                                tokens.panel_hover,
                                            );
                                        }
                                        widgets::paint_icon(
                                            ui.painter(),
                                            Rect::from_center_size(
                                                egui::pos2(rect.left() + 14.0, rect.center().y),
                                                egui::vec2(14.0, 14.0),
                                            ),
                                            icon,
                                            if selected {
                                                tokens.text
                                            } else {
                                                tokens.text_muted
                                            },
                                            Color32::TRANSPARENT,
                                        );
                                        ui.painter().text(
                                            egui::pos2(rect.left() + 28.0, rect.center().y),
                                            Align2::LEFT_CENTER,
                                            &label,
                                            fonts::regular(12.0),
                                            tokens.text,
                                        );
                                        if selected {
                                            widgets::paint_icon(
                                                ui.painter(),
                                                Rect::from_center_size(
                                                    egui::pos2(
                                                        rect.right() - 14.0,
                                                        rect.center().y,
                                                    ),
                                                    egui::vec2(12.0, 12.0),
                                                ),
                                                Icon::Check,
                                                tokens.text_muted,
                                                Color32::TRANSPARENT,
                                            );
                                        }
                                        if row.clicked() {
                                            self.prefs.group_by = value;
                                            self.group_field_menu = false;
                                            self.collapsed_groups.clear();
                                        }
                                    }
                                });
                        }
                    });
            });

        let clicked = ui.input(|input| input.pointer.any_click());
        let escape = ui.input(|input| input.key_pressed(Key::Escape));
        if escape {
            self.group_panel_open = false;
            return;
        }
        if clicked {
            if let Some(pointer) = ui.ctx().pointer_latest_pos() {
                if !area.response.rect.contains(pointer) && !anchor.contains(pointer) {
                    self.group_panel_open = false;
                }
            }
        }
    }

    fn show_customize_view(&mut self, ui: &mut Ui, tokens: &Tokens, top: f32) {
        if !self.customize_view_open {
            return;
        }
        let screen = ui.ctx().content_rect();
        let width = 320.0;
        let height = (screen.bottom() - top).max(160.0);
        let pos = egui::pos2(screen.right() - width, top);
        let ctx = ui.ctx().clone();
        egui::Area::new(egui::Id::unique("customize-view-panel"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                ui.set_width(width);
                ui.set_height(height);
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(width - 32.0);
                        ui.set_height(height - 24.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Customize view")
                                    .font(fonts::semibold(14.0))
                                    .color(tokens.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button(
                                    ui,
                                    tokens,
                                    Icon::Close,
                                    "Close customize",
                                    false,
                                )
                                .clicked()
                                {
                                    self.customize_view_open = false;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        let (view_rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 30.0),
                            Sense::hover(),
                        );
                        ui.painter().rect(
                            view_rect,
                            CornerRadius::same(6),
                            tokens.panel_alt,
                            Stroke::new(1.0, tokens.border),
                            egui::StrokeKind::Inside,
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                egui::pos2(view_rect.left() + 14.0, view_rect.center().y),
                                egui::vec2(14.0, 14.0),
                            ),
                            if self.prefs.board_view {
                                Icon::Board
                            } else {
                                Icon::List
                            },
                            tokens.text_muted,
                            Color32::TRANSPARENT,
                        );
                        ui.painter().text(
                            egui::pos2(view_rect.left() + 26.0, view_rect.center().y),
                            Align2::LEFT_CENTER,
                            if self.prefs.board_view {
                                "Board"
                            } else {
                                "List"
                            },
                            fonts::regular(13.0),
                            tokens.text,
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                egui::pos2(view_rect.right() - 12.0, view_rect.center().y),
                                egui::vec2(12.0, 12.0),
                            ),
                            Icon::ChevronDown,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        ui.add_space(10.0);

                        let mut empty_groups = self.prefs.show_empty_groups;
                        if customize_toggle_row(
                            ui,
                            tokens,
                            "Show empty statuses",
                            &mut empty_groups,
                        ) {
                            self.prefs.show_empty_groups = empty_groups;
                        }
                        let mut locations = self
                            .engine
                            .config()
                            .column("list")
                            .is_some_and(|column| column.visible);
                        if customize_toggle_row(ui, tokens, "Show task locations", &mut locations) {
                            let mut config = self.engine.config().clone();
                            if let Some(column) =
                                config.columns.iter_mut().find(|column| column.id == "list")
                            {
                                column.visible = locations;
                            }
                            self.apply_columns(config.columns);
                        }
                        let mut closed = self.engine.show_closed();
                        if customize_toggle_row(ui, tokens, "Show closed tasks", &mut closed) {
                            let _ = self.engine.execute(Command::SetShowClosed { show: closed });
                        }

                        ui.add_space(4.0);
                        let row_height = self.prefs.row_height.clone();
                        if let Some(value) = customize_segmented_row(
                            ui,
                            tokens,
                            "Row height",
                            &[
                                ("compact", "Compact"),
                                ("medium", "Medium"),
                                ("tall", "Tall"),
                            ],
                            &row_height,
                        ) {
                            self.prefs.row_height = value;
                        }

                        if self.prefs.board_view {
                            ui.add_space(10.0);
                            let card_size = self.prefs.board_card_size.clone();
                            if let Some(value) = customize_segmented_row(
                                ui,
                                tokens,
                                "Board card size",
                                &[
                                    ("compact", "Small"),
                                    ("medium", "Medium"),
                                    ("large", "Large"),
                                ],
                                &card_size,
                            ) {
                                self.prefs.board_card_size = value;
                            }
                        }

                        ui.add_space(12.0);
                        widgets::menu_separator(ui, tokens);
                        ui.add_space(4.0);

                        let shown = self.engine.config().visible_columns().count();
                        if customize_link_row(
                            ui,
                            tokens,
                            Icon::Sliders,
                            "Fields",
                            &format!("{shown} shown"),
                        )
                        .clicked()
                        {
                            self.column_manager.toggle();
                            self.customize_view_open = false;
                        }
                        let filters = self.engine.filter() != Filter::All
                            || self.engine.status_filter().is_some()
                            || self.engine.priority_filter().is_some()
                            || self.engine.due_filter().is_some()
                            || self.engine.assignee_filter().is_some()
                            || self.engine.tag_filter().is_some()
                            || self.engine.task_type_filter().is_some();
                        if customize_link_row(
                            ui,
                            tokens,
                            Icon::Sliders,
                            "Filter",
                            if filters { "Active" } else { "None" },
                        )
                        .clicked()
                        {
                            self.filter_panel_open = true;
                            self.filter_anchor = Some(egui::Rect::from_center_size(
                                egui::pos2(screen.right() - width, top + 240.0),
                                egui::vec2(1.0, 1.0),
                            ));
                            self.filter_search.clear();
                            self.filter_focus = true;
                            self.filter_add_open = false;
                        }
                        let group_label = self.group_label();
                        if customize_link_row(ui, tokens, Icon::Layers, "Group", &group_label)
                            .clicked()
                        {
                            self.group_panel_open = true;
                            self.group_panel_anchor = Some(egui::Rect::from_center_size(
                                egui::pos2(screen.right() - width, top + 280.0),
                                egui::vec2(1.0, 1.0),
                            ));
                            self.group_field_menu = false;
                        }
                        if customize_link_row(
                            ui,
                            tokens,
                            Icon::Layers,
                            "Subtasks",
                            if self.prefs.show_subtasks {
                                "Expanded"
                            } else {
                                "Collapsed"
                            },
                        )
                        .clicked()
                        {
                            self.prefs.show_subtasks = !self.prefs.show_subtasks;
                        }
                    });
            });
        let escape = ui.input(|input| input.key_pressed(Key::Escape));
        if escape {
            self.customize_view_open = false;
        }
    }

    fn show_filter_overlay(&mut self, ui: &mut Ui, tokens: &Tokens) {
        if !self.filter_panel_open {
            self.filter_value_open = None;
            self.filter_value_rect = None;
            return;
        }
        let Some(anchor) = self.filter_anchor else {
            self.filter_panel_open = false;
            self.filter_saved_rename = None;
            self.filter_value_open = None;
            self.filter_value_rect = None;
            return;
        };
        let screen = ui.ctx().content_rect();
        let mut pos = egui::pos2(anchor.right() - 640.0, anchor.bottom() + 8.0);
        pos.x = pos.x.min(screen.right() - 648.0).max(screen.left() + 8.0);
        pos.y = pos.y.max(screen.top() + 8.0);
        let area = egui::Area::new(egui::Id::unique("filter-panel"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| self.show_filter_panel(ui, tokens));
        let menu_rect = self.filter_menu_rect;
        let value_rect = self.filter_value_rect;
        let clicked = ui.input(|input| input.pointer.any_click());
        let escape = ui.input(|input| input.key_pressed(Key::Escape));
        if escape {
            self.filter_panel_open = false;
            self.filter_saved_rename = None;
            self.filter_value_open = None;
            self.filter_value_rect = None;
            return;
        }
        if clicked {
            if let Some(pointer) = ui.ctx().pointer_latest_pos() {
                if !area.response.rect.contains(pointer)
                    && !anchor.contains(pointer)
                    && !menu_rect.is_some_and(|rect| rect.contains(pointer))
                    && !value_rect.is_some_and(|rect| rect.contains(pointer))
                {
                    self.filter_panel_open = false;
                    self.filter_saved_rename = None;
                    self.filter_value_open = None;
                    self.filter_value_rect = None;
                }
            }
        }
    }

    fn set_calendar_mode(&mut self, mode: CalendarMode) {
        if self.calendar_mode == mode {
            return;
        }
        if mode == CalendarMode::Month {
            self.calendar_month = month_start(self.calendar_anchor);
        } else if self.calendar_mode == CalendarMode::Month {
            self.calendar_anchor = date_in_month_like(self.calendar_anchor, self.calendar_month);
        }
        self.calendar_mode = mode;
    }

    fn show_calendar_toolbar(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, 37.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if toolbar_pill(ui, tokens, Icon::CalendarDays, "Today", false, false).clicked() {
                    let today = chrono::Local::now().date_naive();
                    self.calendar_month = month_start(today);
                    self.calendar_anchor = today;
                }
                let mode_button = toolbar_pill(
                    ui,
                    tokens,
                    Icon::Calendar,
                    self.calendar_mode.label(),
                    false,
                    false,
                );
                egui::Popup::menu(&mode_button).show(|ui| {
                    widgets::menu_ui(ui, tokens);
                    for mode in CalendarMode::ALL {
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Calendar,
                            mode.label(),
                            tokens.text,
                            self.calendar_mode == mode,
                        )
                        .clicked()
                        {
                            self.set_calendar_mode(mode);
                            ui.close();
                        }
                    }
                });
                let (previous_tip, next_tip) = match self.calendar_mode {
                    CalendarMode::Day => ("Previous day", "Next day"),
                    CalendarMode::Week => ("Previous week", "Next week"),
                    CalendarMode::Month => ("Previous month", "Next month"),
                    CalendarMode::Year => ("Previous year", "Next year"),
                    CalendarMode::Agenda => ("Previous 30 days", "Next 30 days"),
                };
                if widgets::icon_button(ui, tokens, Icon::ArrowLeft, previous_tip, false).clicked()
                {
                    match self.calendar_mode {
                        CalendarMode::Day => {
                            self.calendar_anchor -= chrono::Duration::days(1);
                            self.calendar_month = month_start(self.calendar_anchor);
                        }
                        CalendarMode::Week => {
                            self.calendar_anchor -= chrono::Duration::days(7);
                            self.calendar_month = month_start(self.calendar_anchor);
                        }
                        CalendarMode::Month => {
                            self.calendar_month = shift_month(self.calendar_month, -1);
                            self.calendar_anchor =
                                date_in_month_like(self.calendar_anchor, self.calendar_month);
                        }
                        CalendarMode::Year => {
                            self.calendar_anchor = shift_year(self.calendar_anchor, -1);
                            self.calendar_month = month_start(self.calendar_anchor);
                        }
                        CalendarMode::Agenda => {
                            self.calendar_anchor -= chrono::Duration::days(AGENDA_DAYS);
                        }
                    }
                }
                if widgets::icon_button(ui, tokens, Icon::ArrowRight, next_tip, false).clicked() {
                    match self.calendar_mode {
                        CalendarMode::Day => {
                            self.calendar_anchor += chrono::Duration::days(1);
                            self.calendar_month = month_start(self.calendar_anchor);
                        }
                        CalendarMode::Week => {
                            self.calendar_anchor += chrono::Duration::days(7);
                            self.calendar_month = month_start(self.calendar_anchor);
                        }
                        CalendarMode::Month => {
                            self.calendar_month = shift_month(self.calendar_month, 1);
                            self.calendar_anchor =
                                date_in_month_like(self.calendar_anchor, self.calendar_month);
                        }
                        CalendarMode::Year => {
                            self.calendar_anchor = shift_year(self.calendar_anchor, 1);
                            self.calendar_month = month_start(self.calendar_anchor);
                        }
                        CalendarMode::Agenda => {
                            self.calendar_anchor += chrono::Duration::days(AGENDA_DAYS);
                        }
                    }
                }
                ui.label(
                    RichText::new(match self.calendar_mode {
                        CalendarMode::Day => calendar_day_label(self.calendar_anchor),
                        CalendarMode::Week => {
                            calendar_week_label(self.calendar_anchor, self.prefs.week_start_day())
                        }
                        CalendarMode::Month => format!(
                            "{} {}",
                            month_name(self.calendar_month.month()),
                            self.calendar_month.year()
                        ),
                        CalendarMode::Year => self.calendar_anchor.year().to_string(),
                        CalendarMode::Agenda => calendar_agenda_label(self.calendar_anchor),
                    })
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let customize =
                        toolbar_pill(ui, tokens, Icon::Sliders, "Customize", false, false);
                    egui::Popup::menu(&customize).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        ui.checkbox(&mut self.calendar_show_weekends, "Show weekends");
                        ui.label(
                            RichText::new("Color tasks by: Status")
                                .font(fonts::regular(12.0))
                                .color(tokens.text_muted),
                        );
                    });
                    let show_closed = self.engine.show_closed();
                    if toolbar_pill(ui, tokens, Icon::CheckCircle, "Closed", show_closed, false)
                        .clicked()
                    {
                        let _ = self
                            .engine
                            .execute(Command::SetShowClosed { show: !show_closed });
                    }
                    let filter_active = self.engine.filter() != Filter::All
                        || self.engine.status_filter().is_some()
                        || self.engine.priority_filter().is_some()
                        || self.engine.due_filter().is_some()
                        || self.engine.assignee_filter().is_some()
                        || self.engine.tag_filter().is_some()
                        || self.engine.task_type_filter().is_some();
                    let filter_button =
                        toolbar_pill(ui, tokens, Icon::Sliders, "Filter", filter_active, false);
                    if filter_button.clicked() {
                        self.filter_panel_open = !self.filter_panel_open;
                        if !self.filter_panel_open {
                            self.filter_saved_rename = None;
                        }
                        self.filter_anchor = Some(filter_button.rect);
                        self.filter_search.clear();
                        self.filter_focus = self.filter_panel_open;
                        self.filter_add_open = false;
                    }
                });
            },
        );
    }

    fn show_calendar_week(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        let today = chrono::Local::now().date_naive();
        let start = self
            .prefs
            .week_start_day()
            .start_of_week(self.calendar_anchor);
        let days: Vec<NaiveDate> = (0..7)
            .map(|offset| start + chrono::Duration::days(offset))
            .filter(|date| {
                self.calendar_show_weekends
                    || !matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun)
            })
            .collect();
        let width = ui.available_width();
        let height = ui.available_height().max(200.0);
        let header_h = 44.0;
        let cols = days.len();
        let col_w = width / cols as f32;
        let (grid, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
        let painter = ui.painter().clone();
        let mut chosen: Option<String> = None;
        let mut pending_drop: Option<(String, NaiveDate)> = None;
        let dragging = egui::DragAndDrop::payload::<widgets::BoardDrag>(ui.ctx()).is_some();

        for (index, date) in days.iter().copied().enumerate() {
            let cell = Rect::from_min_size(
                egui::pos2(grid.left() + col_w * index as f32, grid.top()),
                egui::vec2(col_w, height),
            );
            painter.vline(cell.left(), cell.y_range(), Stroke::new(1.0, tokens.border));
            if date == today {
                painter.rect_filled(
                    Rect::from_min_size(cell.min, egui::vec2(col_w, header_h)),
                    CornerRadius::ZERO,
                    tokens.accent_soft,
                );
            }
            painter.text(
                egui::pos2(cell.center().x, cell.top() + 13.0),
                Align2::CENTER_CENTER,
                weekday_name(date.weekday()),
                fonts::medium(11.5),
                if date == today {
                    tokens.accent
                } else {
                    tokens.text_muted
                },
            );
            painter.text(
                egui::pos2(cell.center().x, cell.top() + 30.0),
                Align2::CENTER_CENTER,
                date.format("%-d").to_string(),
                fonts::semibold(14.0),
                tokens.text,
            );
            painter.hline(
                cell.x_range(),
                cell.top() + header_h,
                Stroke::new(1.0, tokens.border),
            );
            let drop_target = dragging && ui.ctx().rect_contains_pointer(ui.layer_id(), cell);
            if drop_target {
                painter.rect_filled(
                    cell.shrink2(egui::vec2(1.0, 1.0)),
                    CornerRadius::ZERO,
                    tokens.accent_soft,
                );
                if ui.ctx().input(|input| input.pointer.primary_released()) {
                    if let Some(drag) =
                        egui::DragAndDrop::take_payload::<widgets::BoardDrag>(ui.ctx())
                    {
                        pending_drop = Some((drag.key.clone(), date));
                    }
                }
            }
            let mut chip_y = cell.top() + header_h + 8.0;
            let max_chips = (((cell.bottom() - chip_y - 8.0) / 24.0).floor().max(0.0)) as usize;
            let mut shown = 0usize;
            let mut overflow = 0usize;
            let day_tasks: Vec<&Task> = visible
                .iter()
                .filter(|task| calendar_task_on(task, date))
                .collect();
            for task in day_tasks {
                let projected = task.due_date != Some(date);
                if shown >= max_chips {
                    overflow += 1;
                    continue;
                }
                let chip = Rect::from_min_size(
                    egui::pos2(cell.left() + 6.0, chip_y),
                    egui::vec2(cell.width() - 12.0, 22.0),
                );
                let response = ui.interact(
                    chip,
                    ui.scope_id().with(("calendar-week-task", task.key(), date)),
                    Sense::click_and_drag(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, &task.title)
                });
                painter.rect_filled(
                    chip,
                    CornerRadius::same(4),
                    if response.hovered() {
                        tokens.panel_hover
                    } else {
                        tokens.panel_alt
                    },
                );
                if task.milestone {
                    widgets::diamond(
                        &painter,
                        egui::pos2(chip.left() + 8.0, chip.center().y),
                        4.0,
                        tokens.warning,
                    );
                } else {
                    painter.circle_filled(
                        egui::pos2(chip.left() + 8.0, chip.center().y),
                        3.5,
                        tokens.task_status_color(task),
                    );
                }
                let mut clip = painter.clone();
                clip.set_clip_rect(Rect::from_min_max(
                    egui::pos2(chip.left() + 15.0, chip.top()),
                    egui::pos2(
                        chip.right() - if projected { 22.0 } else { 6.0 },
                        chip.bottom(),
                    ),
                ));
                clip.text(
                    egui::pos2(chip.left() + 15.0, chip.center().y),
                    Align2::LEFT_CENTER,
                    &task.title,
                    fonts::regular(11.0),
                    if projected {
                        tokens.text_muted
                    } else {
                        tokens.text
                    },
                );
                if projected {
                    widgets::paint_icon(
                        &painter,
                        Rect::from_center_size(
                            egui::pos2(chip.right() - 9.0, chip.center().y),
                            egui::vec2(9.0, 9.0),
                        ),
                        Icon::Repeat,
                        tokens.text_faint,
                        Color32::TRANSPARENT,
                    );
                }
                let task_key = task.key();
                if response.clicked() {
                    chosen = Some(task_key.clone());
                }
                if response.drag_started() {
                    egui::DragAndDrop::set_payload(ui.ctx(), widgets::BoardDrag { key: task_key });
                }
                chip_y += 24.0;
                shown += 1;
            }
            if overflow > 0 {
                painter.text(
                    egui::pos2(cell.left() + 8.0, chip_y + 2.0),
                    Align2::LEFT_TOP,
                    format!("+{overflow} more"),
                    fonts::regular(10.0),
                    tokens.text_faint,
                );
            }
        }
        if let Some(key) = chosen {
            let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
        }
        if let Some((key, date)) = pending_drop {
            if let Err(err) = self.engine.execute(Command::UpdateTask {
                key,
                patch: TaskPatch {
                    due_date: Some(Some(date)),
                    ..Default::default()
                },
            }) {
                self.toast
                    .error(format!("Could not reschedule task: {err}"));
            }
        }
    }

    fn show_calendar_day(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        let date = self.calendar_anchor;
        let tasks: Vec<&Task> = visible
            .iter()
            .filter(|task| calendar_task_on(task, date))
            .collect();
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(calendar_day_label(date))
                    .font(fonts::semibold(15.0))
                    .color(tokens.text),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "{} task{}",
                    tasks.len(),
                    if tasks.len() == 1 { "" } else { "s" }
                ))
                .font(fonts::regular(12.0))
                .color(tokens.text_faint),
            );
        });
        ui.add_space(8.0);
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("calendar-day")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if tasks.is_empty() {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                ui.cursor().min + egui::vec2(0.0, 16.0),
                                egui::vec2(32.0, 32.0),
                            ),
                            Icon::Calendar,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        ui.add_space(40.0);
                        ui.label(
                            RichText::new("No tasks due on this day")
                                .font(fonts::regular(12.0))
                                .color(tokens.text_muted),
                        );
                    });
                    return;
                }
                let mut chosen: Option<String> = None;
                for task in tasks {
                    let projected = task.due_date != Some(date);
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 40.0),
                        Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, &task.title)
                    });
                    if response.hovered() {
                        ui.painter().rect_filled(
                            rect.shrink2(egui::vec2(2.0, 1.0)),
                            CornerRadius::same(6),
                            tokens.panel_hover,
                        );
                    }
                    if task.milestone {
                        widgets::diamond(
                            ui.painter(),
                            egui::pos2(rect.left() + 16.0, rect.center().y),
                            5.5,
                            tokens.warning,
                        );
                    } else {
                        ui.painter().circle_filled(
                            egui::pos2(rect.left() + 16.0, rect.center().y),
                            5.0,
                            tokens.task_status_color(task),
                        );
                    }
                    ui.painter().text(
                        egui::pos2(rect.left() + 30.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        &task.title,
                        fonts::regular(13.0),
                        if projected {
                            tokens.text_muted
                        } else {
                            tokens.text
                        },
                    );
                    if projected {
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                egui::pos2(rect.right() - 196.0, rect.center().y),
                                egui::vec2(11.0, 11.0),
                            ),
                            Icon::Repeat,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                    }
                    ui.painter().text(
                        egui::pos2(rect.right() - 12.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        format!(
                            "{} · {}",
                            task.priority.label(),
                            task.list
                                .as_deref()
                                .map(maham_engine::list_name)
                                .unwrap_or("Inbox")
                        ),
                        fonts::regular(11.0),
                        tokens.text_muted,
                    );
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom(),
                        Stroke::new(1.0, tokens.border),
                    );
                    if response.clicked() {
                        chosen = Some(task.key());
                    }
                }
                if let Some(key) = chosen {
                    let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
                }
            });
    }

    fn show_calendar_year(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        let year = self.calendar_anchor.year();
        let today = chrono::Local::now().date_naive();
        let mut chosen: Option<NaiveDate> = None;
        egui::ScrollArea::vertical()
            .id_salt("calendar-year")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width();
                let gap = 14.0;
                let min_month_width = 188.0;
                let columns =
                    (((width + gap) / (min_month_width + gap)).floor() as usize).clamp(1, 4);
                let month_width = (width - gap * columns.saturating_sub(1) as f32) / columns as f32;
                let card_height = 182.0;
                let rows = 12usize.div_ceil(columns);
                let total_height =
                    rows as f32 * card_height + rows.saturating_sub(1) as f32 * gap + 4.0;
                let (grid, _) =
                    ui.allocate_exact_size(egui::vec2(width, total_height), Sense::hover());
                let painter = ui.painter().clone();

                for month_index in 0..12u32 {
                    let column = month_index as usize % columns;
                    let row = month_index as usize / columns;
                    let card = Rect::from_min_size(
                        egui::pos2(
                            grid.left() + column as f32 * (month_width + gap),
                            grid.top() + row as f32 * (card_height + gap),
                        ),
                        egui::vec2(month_width, card_height),
                    );
                    painter.rect_filled(card, CornerRadius::same(RADIUS_LG), tokens.card);
                    painter.rect_stroke(
                        card,
                        CornerRadius::same(RADIUS_LG),
                        Stroke::new(1.0, tokens.border),
                        StrokeKind::Inside,
                    );
                    let inner = card.shrink2(egui::vec2(8.0, 6.0));
                    let title_height = 22.0;
                    let weekday_height = 15.0;
                    let cell_height = (inner.height() - title_height - weekday_height) / 6.0;
                    let cell_width = inner.width() / 7.0;

                    painter.text(
                        egui::pos2(inner.left(), inner.top()),
                        Align2::LEFT_TOP,
                        month_name(month_index + 1),
                        fonts::semibold(12.5),
                        tokens.text,
                    );
                    for (index, label) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
                        painter.text(
                            egui::pos2(
                                inner.left() + cell_width * (index as f32 + 0.5),
                                inner.top() + title_height + weekday_height * 0.5,
                            ),
                            Align2::CENTER_CENTER,
                            *label,
                            fonts::regular(8.5),
                            tokens.text_faint,
                        );
                    }

                    let first = NaiveDate::from_ymd_opt(year, month_index + 1, 1)
                        .unwrap_or(self.calendar_anchor);
                    let offset = first.weekday().num_days_from_sunday() as i64;
                    let days = (shift_month(first, 1) - first).num_days();
                    for day in 1..=days {
                        let index = offset + day - 1;
                        let day_row = index / 7;
                        if day_row >= 6 {
                            continue;
                        }
                        let date = first + chrono::Duration::days(day - 1);
                        let cell = Rect::from_min_size(
                            egui::pos2(
                                inner.left() + cell_width * (index % 7) as f32,
                                inner.top()
                                    + title_height
                                    + weekday_height
                                    + cell_height * day_row as f32,
                            ),
                            egui::vec2(cell_width, cell_height),
                        );
                        let response = ui.interact(
                            cell,
                            ui.scope_id().with(("calendar-year-day", date)),
                            Sense::click(),
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                calendar_day_label(date),
                            )
                        });
                        if response.hovered() {
                            painter.rect_filled(
                                cell.shrink(1.0),
                                CornerRadius::same(3),
                                tokens.panel_hover,
                            );
                        }
                        let is_today = date == today;
                        if is_today {
                            painter.rect_stroke(
                                cell.shrink(1.5),
                                CornerRadius::same(3),
                                Stroke::new(1.2, tokens.accent),
                                StrokeKind::Inside,
                            );
                        }
                        painter.text(
                            egui::pos2(cell.center().x, cell.top() + 8.0),
                            Align2::CENTER_CENTER,
                            day.to_string(),
                            if is_today {
                                fonts::semibold(9.5)
                            } else {
                                fonts::regular(9.5)
                            },
                            if is_today {
                                tokens.accent
                            } else if date.weekday() == chrono::Weekday::Sat
                                || date.weekday() == chrono::Weekday::Sun
                            {
                                tokens.text_faint
                            } else {
                                tokens.text_muted
                            },
                        );

                        let day_tasks: Vec<&Task> = visible
                            .iter()
                            .filter(|task| calendar_task_on(task, date))
                            .take(3)
                            .collect();
                        let dots_width = day_tasks.len().saturating_sub(1) as f32 * 5.0;
                        let start_x = cell.center().x - dots_width * 0.5;
                        for (dot_index, task) in day_tasks.iter().enumerate() {
                            painter.circle_filled(
                                egui::pos2(start_x + dot_index as f32 * 5.0, cell.bottom() - 4.0),
                                2.0,
                                tokens.task_status_color(task),
                            );
                        }

                        if response.clicked() {
                            chosen = Some(date);
                        }
                    }
                }
                ui.add_space(6.0);
            });

        if let Some(date) = chosen {
            self.calendar_anchor = date;
            self.calendar_month = month_start(date);
            self.calendar_mode = CalendarMode::Day;
        }
    }

    fn show_calendar_agenda(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        let start = self.calendar_anchor;
        let today = chrono::Local::now().date_naive();
        let mut groups: Vec<(NaiveDate, Vec<&Task>)> = Vec::new();
        for offset in 0..AGENDA_DAYS {
            let date = start + chrono::Duration::days(offset);
            let tasks: Vec<&Task> = visible
                .iter()
                .filter(|task| calendar_task_on(task, date))
                .collect();
            if !tasks.is_empty() {
                groups.push((date, tasks));
            }
        }

        let mut chosen: Option<String> = None;
        egui::ScrollArea::vertical()
            .id_salt("calendar-agenda")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if groups.is_empty() {
                    home_empty_state(ui, tokens, Icon::Calendar, "No tasks in this 30-day window");
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Tasks with due dates appear here as they come up.")
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                        );
                    });
                    return;
                }

                for (date, tasks) in groups {
                    ui.add_space(10.0);
                    let (header, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 26.0),
                        Sense::hover(),
                    );
                    ui.painter().text(
                        egui::pos2(header.left() + 4.0, header.center().y),
                        Align2::LEFT_CENTER,
                        calendar_day_label(date),
                        fonts::medium(11.0),
                        if date == today {
                            tokens.accent
                        } else {
                            tokens.text_muted
                        },
                    );
                    ui.painter().text(
                        egui::pos2(header.right() - 4.0, header.center().y),
                        Align2::RIGHT_CENTER,
                        format!(
                            "{} task{}",
                            tasks.len(),
                            if tasks.len() == 1 { "" } else { "s" }
                        ),
                        fonts::regular(10.0),
                        tokens.text_faint,
                    );

                    for task in tasks {
                        let projected = task.due_date != Some(date);
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 46.0),
                            Sense::click(),
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, &task.title)
                        });
                        if response.hovered() {
                            ui.painter().rect_filled(
                                rect.shrink2(egui::vec2(2.0, 1.0)),
                                CornerRadius::same(6),
                                tokens.panel_hover,
                            );
                        }
                        let status_center = egui::pos2(rect.left() + 16.0, rect.center().y);
                        if task.milestone {
                            widgets::diamond(ui.painter(), status_center, 5.5, tokens.warning);
                        } else {
                            let color = tokens.task_status_color(task);
                            if task.is_done() {
                                ui.painter().circle_filled(status_center, 6.0, color);
                                ui.painter().circle_filled(status_center, 2.5, tokens.card);
                            } else {
                                ui.painter().circle_stroke(
                                    status_center,
                                    6.0,
                                    Stroke::new(1.5, color),
                                );
                            }
                        }

                        let mut clip = ui.painter().clone();
                        clip.set_clip_rect(Rect::from_min_max(
                            egui::pos2(rect.left() + 30.0, rect.top()),
                            egui::pos2(rect.right() - 196.0, rect.bottom()),
                        ));
                        clip.text(
                            egui::pos2(rect.left() + 30.0, rect.top() + 9.0),
                            Align2::LEFT_TOP,
                            &task.title,
                            fonts::medium(12.5),
                            if task.is_done() {
                                tokens.text_muted
                            } else {
                                tokens.text
                            },
                        );
                        let list = task
                            .list
                            .as_deref()
                            .map(maham_engine::list_name)
                            .unwrap_or("Inbox");
                        clip.text(
                            egui::pos2(rect.left() + 30.0, rect.top() + 27.0),
                            Align2::LEFT_TOP,
                            format!(
                                "{list} · {}{}",
                                task.status_name,
                                if projected { " · Repeats" } else { "" }
                            ),
                            fonts::regular(10.5),
                            tokens.text_faint,
                        );

                        ui.painter().text(
                            egui::pos2(rect.right() - 116.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            task.priority.label(),
                            fonts::regular(10.5),
                            if task.priority == Priority::None {
                                tokens.text_faint
                            } else {
                                tokens.priority_color(task.priority)
                            },
                        );
                        ui.painter().text(
                            egui::pos2(rect.right() - 10.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            format!("Due {}", date.format("%b %-d")),
                            fonts::regular(10.5),
                            if date < today && !task.is_done() {
                                tokens.danger
                            } else {
                                tokens.text_faint
                            },
                        );
                        ui.painter().hline(
                            rect.x_range(),
                            rect.bottom(),
                            Stroke::new(1.0, tokens.border),
                        );
                        if response.clicked() {
                            chosen = Some(task.key());
                        }
                    }
                }
                ui.add_space(12.0);
            });

        if let Some(key) = chosen {
            let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
        }
    }

    fn show_workload_toolbar(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, 37.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if toolbar_pill(ui, tokens, Icon::CalendarDays, "Today", false, false).clicked() {
                    self.calendar_anchor = chrono::Local::now().date_naive();
                }
                if widgets::icon_button(ui, tokens, Icon::ChevronLeft, "Previous week", false)
                    .clicked()
                {
                    self.calendar_anchor -= chrono::Duration::days(7);
                }
                if widgets::icon_button(ui, tokens, Icon::ChevronRight, "Next week", false)
                    .clicked()
                {
                    self.calendar_anchor += chrono::Duration::days(7);
                }
                ui.label(
                    RichText::new(calendar_week_label(
                        self.calendar_anchor,
                        self.prefs.week_start_day(),
                    ))
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Tasks due per day")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                });
            },
        );
    }

    fn show_workload(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        let start = self
            .prefs
            .week_start_day()
            .start_of_week(self.calendar_anchor);
        let days: Vec<NaiveDate> = (0..7)
            .map(|offset| start + chrono::Duration::days(offset))
            .collect();
        let today = chrono::Local::now().date_naive();
        // Deactivated people get no workload row. Their existing tasks stay
        // visible in list, table, and board views under the stored name.
        let mut rows: Vec<(String, Vec<usize>, u64)> = self
            .engine
            .assignees()
            .into_iter()
            .map(|name| (name, vec![0usize; 7], 0u64))
            .collect();
        rows.push(("Unassigned".to_owned(), vec![0usize; 7], 0u64));

        for task in visible {
            let Some(due) = task.due_date else {
                continue;
            };
            let Some(offset) = days.iter().position(|date| *date == due) else {
                continue;
            };
            let estimate = task.time_estimate.unwrap_or(0);
            if task.assignees.is_empty() {
                if let Some(row) = rows.last_mut() {
                    row.1[offset] += 1;
                    row.2 += estimate;
                }
                continue;
            }
            for assignee in &task.assignees {
                if let Some(row) = rows
                    .iter_mut()
                    .find(|(name, _, _)| name.eq_ignore_ascii_case(assignee))
                {
                    row.1[offset] += 1;
                    row.2 += estimate;
                }
            }
        }

        let width = ui.available_width().max(720.0);
        let header_h = 34.0;
        let row_h = 44.0;
        let name_w = 210.0;
        let total_w = 120.0;
        let day_w = ((width - name_w - total_w) / 7.0).max(56.0);
        let height = header_h + row_h * rows.len() as f32 + 4.0;
        let (grid, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
        let painter = ui.painter().clone();

        painter.rect_filled(
            Rect::from_min_size(grid.min, egui::vec2(width, header_h)),
            CornerRadius::ZERO,
            tokens.panel_alt,
        );
        painter.text(
            egui::pos2(grid.left() + 12.0, grid.top() + header_h * 0.5),
            Align2::LEFT_CENTER,
            "Assignee",
            fonts::medium(11.0),
            tokens.text_muted,
        );
        for (index, date) in days.iter().enumerate() {
            let left = grid.left() + name_w + day_w * index as f32;
            let center = egui::pos2(left + day_w * 0.5, grid.top() + header_h * 0.5);
            painter.text(
                center,
                Align2::CENTER_CENTER,
                format!("{} {}", weekday_name(date.weekday()), date.day()),
                fonts::medium(10.5),
                if *date == today {
                    tokens.accent
                } else {
                    tokens.text_muted
                },
            );
        }
        painter.text(
            egui::pos2(grid.right() - 12.0, grid.top() + header_h * 0.5),
            Align2::RIGHT_CENTER,
            "Total",
            fonts::medium(11.0),
            tokens.text_muted,
        );

        for (row_index, (name, counts, estimate)) in rows.iter().enumerate() {
            let top = grid.top() + header_h + row_h * row_index as f32;
            let row_rect =
                Rect::from_min_size(egui::pos2(grid.left(), top), egui::vec2(width, row_h));
            painter.hline(
                row_rect.x_range(),
                row_rect.bottom(),
                Stroke::new(1.0, tokens.border),
            );
            let avatar_center = egui::pos2(row_rect.left() + 22.0, row_rect.center().y);
            let unassigned = name == "Unassigned";
            painter.circle_filled(
                avatar_center,
                11.0,
                if unassigned {
                    tokens.panel_alt
                } else {
                    tokens.accent
                },
            );
            if unassigned {
                widgets::paint_icon(
                    &painter,
                    Rect::from_center_size(avatar_center, egui::vec2(11.0, 11.0)),
                    Icon::Users,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
            } else {
                painter.text(
                    avatar_center,
                    Align2::CENTER_CENTER,
                    person_initials(name),
                    fonts::semibold(8.0),
                    Color32::WHITE,
                );
            }
            painter.text(
                egui::pos2(row_rect.left() + 40.0, row_rect.center().y),
                Align2::LEFT_CENTER,
                name,
                fonts::medium(12.0),
                tokens.text,
            );
            for (day_index, count) in counts.iter().enumerate() {
                let left = grid.left() + name_w + day_w * day_index as f32;
                let cell = Rect::from_min_size(egui::pos2(left, top), egui::vec2(day_w, row_h));
                if *count > 0 {
                    painter.rect_filled(
                        cell.shrink2(egui::vec2(5.0, 6.0)),
                        CornerRadius::same(5),
                        if *count >= 5 {
                            tokens.danger_soft
                        } else {
                            tokens.accent_soft
                        },
                    );
                    painter.text(
                        cell.center(),
                        Align2::CENTER_CENTER,
                        count.to_string(),
                        fonts::semibold(11.5),
                        if *count >= 5 {
                            tokens.danger
                        } else {
                            tokens.accent
                        },
                    );
                }
            }
            let total = counts.iter().sum::<usize>();
            let total_label = if *estimate > 0 {
                format!(
                    "{} task{} · {}",
                    total,
                    if total == 1 { "" } else { "s" },
                    maham_engine::format_duration(*estimate)
                )
            } else {
                format!("{} task{}", total, if total == 1 { "" } else { "s" })
            };
            painter.text(
                egui::pos2(row_rect.right() - 12.0, row_rect.center().y),
                Align2::RIGHT_CENTER,
                total_label,
                fonts::regular(10.5),
                tokens.text_muted,
            );
        }
    }

    fn show_gantt_toolbar(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, 37.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if toolbar_pill(ui, tokens, Icon::CalendarDays, "Today", false, false).clicked() {
                    self.calendar_month = chrono::Local::now().date_naive();
                }
                if widgets::icon_button(ui, tokens, Icon::ChevronLeft, "Previous month", false)
                    .clicked()
                {
                    self.calendar_month = shift_month(self.calendar_month, -1);
                }
                if widgets::icon_button(ui, tokens, Icon::ChevronRight, "Next month", false)
                    .clicked()
                {
                    self.calendar_month = shift_month(self.calendar_month, 1);
                }
                ui.label(
                    RichText::new(format!(
                        "{} {}",
                        month_name(self.calendar_month.month()),
                        self.calendar_month.year()
                    ))
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Bars use start and due dates")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                });
            },
        );
    }

    fn show_timeline_toolbar(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, 37.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if toolbar_pill(ui, tokens, Icon::CalendarDays, "Today", false, false).clicked() {
                    self.calendar_anchor = chrono::Local::now().date_naive();
                }
                if widgets::icon_button(ui, tokens, Icon::ChevronLeft, "Previous 14 days", false)
                    .clicked()
                {
                    self.calendar_anchor -= chrono::Duration::days(14);
                }
                if widgets::icon_button(ui, tokens, Icon::ChevronRight, "Next 14 days", false)
                    .clicked()
                {
                    self.calendar_anchor += chrono::Duration::days(14);
                }
                let start = self
                    .prefs
                    .week_start_day()
                    .start_of_week(self.calendar_anchor);
                let end = start + chrono::Duration::days(13);
                ui.label(
                    RichText::new(format!(
                        "{} – {}",
                        start.format("%b %-d"),
                        end.format("%b %-d, %Y")
                    ))
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("14-day timeline")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                });
            },
        );
    }

    fn show_gantt(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        egui::ScrollArea::vertical()
            .id_salt("gantt-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                use chrono::Datelike;
                let anchor = self.calendar_month;
                let first =
                    NaiveDate::from_ymd_opt(anchor.year(), anchor.month(), 1).unwrap_or(anchor);
                let next_month = shift_month(first, 1);
                let days = (next_month - first).num_days();
                self.paint_timeline_grid(ui, tokens, visible, first, days);
            });
    }

    fn show_timeline(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        egui::ScrollArea::vertical()
            .id_salt("timeline-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let first = self
                    .prefs
                    .week_start_day()
                    .start_of_week(self.calendar_anchor);
                self.paint_timeline_grid(ui, tokens, visible, first, 14);
            });
    }

    fn paint_timeline_grid(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        visible: &[Task],
        first: NaiveDate,
        days: i64,
    ) {
        let last = first + chrono::Duration::days(days.max(1) - 1);
        let today = chrono::Local::now().date_naive();
        let mut rows: Vec<&Task> = visible
            .iter()
            .filter(|task| task.start_date.is_some() || task.due_date.is_some())
            .collect();
        rows.sort_by_key(|task| {
            (
                task.start_date.or(task.due_date),
                task.due_date,
                task.title.to_lowercase(),
            )
        });

        let width = ui.available_width().max(720.0);
        let name_w = 240.0;
        let header_h = 32.0;
        let row_h = 34.0;
        let day_w = ((width - name_w) / days as f32).max(8.0);
        let height = header_h + rows.len() as f32 * row_h + 4.0;
        let (grid, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
        let painter = ui.painter().clone();

        painter.rect_filled(
            Rect::from_min_size(grid.min, egui::vec2(width, header_h)),
            CornerRadius::ZERO,
            tokens.panel_alt,
        );
        painter.text(
            egui::pos2(grid.left() + 12.0, grid.top() + header_h * 0.5),
            Align2::LEFT_CENTER,
            "Task",
            fonts::medium(11.0),
            tokens.text_muted,
        );
        for day in 0..days {
            let date = first + chrono::Duration::days(day);
            let left = grid.left() + name_w + day_w * day as f32;
            let is_today = date == today;
            if date.weekday() == chrono::Weekday::Mon {
                painter.vline(left, grid.y_range(), Stroke::new(1.0, tokens.border));
            }
            painter.text(
                egui::pos2(left + day_w * 0.5, grid.top() + header_h * 0.5),
                Align2::CENTER_CENTER,
                date.day().to_string(),
                fonts::regular(9.5),
                if is_today {
                    tokens.accent
                } else if date.weekday() == chrono::Weekday::Sat
                    || date.weekday() == chrono::Weekday::Sun
                {
                    tokens.text_faint
                } else {
                    tokens.text_muted
                },
            );
        }
        painter.vline(
            grid.left() + name_w,
            grid.y_range(),
            Stroke::new(1.0, tokens.border),
        );
        painter.hline(
            grid.x_range(),
            grid.top() + header_h,
            Stroke::new(1.0, tokens.border),
        );

        let mut chosen: Option<String> = None;
        let mut reschedule: Option<(String, TaskPatch)> = None;
        let mut bar_rects: HashMap<String, Rect> = HashMap::new();
        for (row_index, task) in rows.iter().enumerate() {
            let top = grid.top() + header_h + row_h * row_index as f32;
            let row_rect =
                Rect::from_min_size(egui::pos2(grid.left(), top), egui::vec2(width, row_h));
            let response = ui.interact(
                row_rect,
                ui.scope_id().with(("gantt-row", task.key())),
                Sense::click(),
            );
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &task.title));
            if response.hovered() {
                painter.rect_filled(row_rect, CornerRadius::ZERO, tokens.panel_hover);
            }
            painter.hline(
                row_rect.x_range(),
                row_rect.bottom(),
                Stroke::new(1.0, tokens.border),
            );
            let mut clip = painter.clone();
            clip.set_clip_rect(Rect::from_min_max(
                egui::pos2(row_rect.left() + 12.0, row_rect.top()),
                egui::pos2(row_rect.left() + name_w - 12.0, row_rect.bottom()),
            ));
            clip.text(
                egui::pos2(row_rect.left() + 12.0, row_rect.center().y),
                Align2::LEFT_CENTER,
                &task.title,
                fonts::regular(11.5),
                if task.is_done() {
                    tokens.text_muted
                } else {
                    tokens.text
                },
            );
            let start = task.start_date.or(task.due_date).unwrap_or(first);
            let end = task.due_date.unwrap_or(start);
            let (start, end) = if start <= end {
                (start, end)
            } else {
                (end, start)
            };
            if end >= first && start <= last {
                let visible_start = start.max(first);
                let visible_end = end.min(last);
                let offset = (visible_start - first).num_days() as f32;
                let span = (visible_end - visible_start).num_days() as f32 + 1.0;
                let bar_top = row_rect.top() + 9.0;
                let base_bar = Rect::from_min_size(
                    egui::pos2(grid.left() + name_w + day_w * offset + 2.0, bar_top),
                    egui::vec2((day_w * span - 4.0).max(4.0), row_h - 18.0),
                );
                let bar_response = ui.interact(
                    base_bar,
                    ui.scope_id().with(("gantt-bar", task.key())),
                    Sense::click_and_drag(),
                );
                bar_response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("{} bar", task.title),
                    )
                });
                let key = task.key();
                // A drag that starts within a few pixels of an edge resizes that
                // edge; anywhere else moves the whole bar. Milestones only move.
                if bar_response.drag_started() {
                    self.gantt_drag = None;
                    self.gantt_resize = None;
                    if !task.milestone {
                        // Check where the press began, not where the pointer is
                        // once it has moved far enough for egui to call it a drag.
                        let pointer = ui
                            .ctx()
                            .input(|input| input.pointer.press_origin())
                            .or_else(|| bar_response.interact_pointer_pos())
                            .unwrap_or(base_bar.center());
                        if let Some(edge) = gantt_edge_at(
                            base_bar,
                            pointer.x,
                            GANTT_EDGE_ZONE,
                            start >= first,
                            end <= last,
                        ) {
                            self.gantt_resize = Some(GanttResizeDrag {
                                key: key.clone(),
                                edge,
                                moved: 0.0,
                            });
                        }
                    }
                }
                if bar_response.dragged() {
                    let delta = bar_response.drag_delta().x;
                    if let Some(resize) = self
                        .gantt_resize
                        .as_mut()
                        .filter(|resize| resize.key == key)
                    {
                        resize.moved += delta;
                    } else {
                        match &mut self.gantt_drag {
                            Some((drag_key, moved)) if drag_key == &key => *moved += delta,
                            _ => self.gantt_drag = Some((key.clone(), delta)),
                        }
                    }
                }
                let active_resize = self
                    .gantt_resize
                    .as_ref()
                    .filter(|resize| resize.key == key)
                    .map(|resize| (resize.edge, resize.moved));
                let shift_days = if active_resize.is_some() {
                    0
                } else {
                    self.gantt_drag
                        .as_ref()
                        .filter(|(drag_key, _)| drag_key == &key)
                        .map(|(_, moved)| (moved / day_w).round() as i64)
                        .unwrap_or(0)
                };
                let (preview_start, preview_end) = if let Some((edge, moved)) = active_resize {
                    gantt_resize_preview(task, edge, (moved / day_w).round() as i64, start, end)
                } else {
                    let shift = chrono::Duration::days(shift_days);
                    (start + shift, end + shift)
                };
                let mut hovered_edge = None;
                if preview_end >= first && preview_start <= last {
                    let draw_start = preview_start.max(first);
                    let draw_end = preview_end.min(last);
                    let offset = (draw_start - first).num_days() as f32;
                    let span = (draw_end - draw_start).num_days() as f32 + 1.0;
                    let bar = Rect::from_min_size(
                        egui::pos2(grid.left() + name_w + day_w * offset + 2.0, bar_top),
                        egui::vec2((day_w * span - 4.0).max(4.0), row_h - 18.0),
                    );
                    bar_rects.insert(key.clone(), bar);
                    if task.milestone {
                        widgets::diamond(&painter, bar.center(), 5.5, tokens.warning);
                        let mut label_clip = painter.clone();
                        label_clip.set_clip_rect(Rect::from_min_max(
                            egui::pos2(bar.right() + 6.0, row_rect.top()),
                            egui::pos2(grid.right() - 8.0, row_rect.bottom()),
                        ));
                        label_clip.text(
                            egui::pos2(bar.right() + 6.0, bar.center().y),
                            Align2::LEFT_CENTER,
                            &task.title,
                            fonts::regular(10.0),
                            tokens.text_muted,
                        );
                    } else {
                        painter.rect_filled(
                            bar,
                            CornerRadius::same(4),
                            tokens.task_status_color(task),
                        );
                        let mut bar_clip = painter.clone();
                        bar_clip.set_clip_rect(bar.shrink2(egui::vec2(5.0, 0.0)));
                        bar_clip.text(
                            egui::pos2(bar.left() + 6.0, bar.center().y),
                            Align2::LEFT_CENTER,
                            &task.title,
                            fonts::medium(9.5),
                            Color32::WHITE,
                        );
                    }
                    if !task.milestone && bar_response.hovered() && !bar_response.dragged() {
                        hovered_edge =
                            ui.ctx()
                                .input(|input| input.pointer.hover_pos())
                                .and_then(|pos| {
                                    gantt_edge_at(
                                        bar,
                                        pos.x,
                                        GANTT_EDGE_ZONE,
                                        start >= first,
                                        end <= last,
                                    )
                                });
                    }
                    if let Some(edge) = active_resize
                        .map(|(edge, _)| edge)
                        .filter(|_| bar_response.dragged())
                        .or(hovered_edge)
                        .filter(|_| !task.milestone)
                    {
                        let strip = match edge {
                            GanttEdge::Start => Rect::from_min_max(
                                egui::pos2(bar.left() + 1.0, bar.top() + 2.0),
                                egui::pos2(bar.left() + 3.0, bar.bottom() - 2.0),
                            ),
                            GanttEdge::End => Rect::from_min_max(
                                egui::pos2(bar.right() - 3.0, bar.top() + 2.0),
                                egui::pos2(bar.right() - 1.0, bar.bottom() - 2.0),
                            ),
                        };
                        painter.rect_filled(
                            strip,
                            CornerRadius::same(1),
                            Color32::from_white_alpha(110),
                        );
                    }
                    if task.start_date.is_some() || preview_start < preview_end {
                        painter.text(
                            egui::pos2(bar.left(), bar.top() - 1.0),
                            Align2::LEFT_BOTTOM,
                            preview_start.format("%b %-d").to_string(),
                            fonts::regular(8.0),
                            tokens.text_faint,
                        );
                    }
                }
                if bar_response.drag_stopped() {
                    if self
                        .gantt_resize
                        .as_ref()
                        .is_some_and(|resize| resize.key == key)
                    {
                        if let Some(resize) = self.gantt_resize.take() {
                            let days = (resize.moved / day_w).round() as i64;
                            let patch = gantt_resize_patch(task, resize.edge, days, start, end);
                            if !patch.is_empty() {
                                reschedule = Some((key.clone(), patch));
                            }
                        }
                    } else if let Some((key, moved)) = self.gantt_drag.take() {
                        let days = (moved / day_w).round() as i64;
                        if days != 0 {
                            let shift = |date: NaiveDate| date + chrono::Duration::days(days);
                            reschedule = Some((
                                key,
                                TaskPatch {
                                    start_date: task.start_date.map(|date| Some(shift(date))),
                                    due_date: task.due_date.map(|date| Some(shift(date))),
                                    ..Default::default()
                                },
                            ));
                        }
                    }
                }
                let cursor = if active_resize.is_some() || hovered_edge.is_some() {
                    egui::CursorIcon::ResizeHorizontal
                } else if bar_response.dragged() {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                };
                if bar_response.hovered() || bar_response.dragged() {
                    ui.ctx().set_cursor_icon(cursor);
                }
                if bar_response.clicked() {
                    chosen = Some(key);
                }
            }
            if response.clicked() {
                chosen = Some(task.key());
            }
        }
        if let Some((key, patch)) = reschedule {
            if let Err(err) = self.engine.execute(Command::UpdateTask { key, patch }) {
                self.toast.error(format!("Could not move the task: {err}"));
            }
        }
        for task in &rows {
            for blocker in &task.waiting_on {
                let (Some(from), Some(to)) = (bar_rects.get(blocker), bar_rects.get(&task.key()))
                else {
                    continue;
                };
                let from = from.right_center();
                let to = to.left_center();
                let mid_x = (from.x + to.x) * 0.5;
                let stroke = Stroke::new(1.0, tokens.text_faint.gamma_multiply(0.8));
                for (a, b) in [
                    (from, egui::pos2(mid_x, from.y)),
                    (egui::pos2(mid_x, from.y), egui::pos2(mid_x, to.y)),
                    (egui::pos2(mid_x, to.y), to),
                ] {
                    painter.line_segment([a, b], stroke);
                }
                let direction = if to.x >= from.x { 1.0 } else { -1.0 };
                painter.line_segment([to, to + egui::vec2(-4.0 * direction, -3.0)], stroke);
                painter.line_segment([to, to + egui::vec2(-4.0 * direction, 3.0)], stroke);
            }
        }
        if today >= first && today <= last {
            let left =
                grid.left() + name_w + day_w * (today - first).num_days() as f32 + day_w * 0.5;
            painter.vline(left, grid.y_range(), Stroke::new(1.5, tokens.accent));
        }
        if rows.is_empty() {
            painter.text(
                egui::pos2(grid.center().x, grid.top() + header_h + 40.0),
                Align2::CENTER_CENTER,
                "No dated tasks in this month",
                fonts::regular(12.0),
                tokens.text_faint,
            );
        }
        if let Some(key) = chosen {
            let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
        }
    }

    fn show_activity_toolbar(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let total = self
            .engine
            .visible_tasks()
            .iter()
            .map(|task| task.activity.len())
            .sum::<usize>();
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, 37.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new("Activity")
                        .font(fonts::semibold(13.0))
                        .color(tokens.text),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "{total} change{} in this view",
                        if total == 1 { "" } else { "s" }
                    ))
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
                );
            },
        );
    }

    fn show_activity(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        let mut entries: Vec<(&Task, &maham_engine::ActivityEntry)> = visible
            .iter()
            .flat_map(|task| task.activity.iter().map(move |entry| (task, entry)))
            .collect();
        entries.sort_by_key(|(_, entry)| std::cmp::Reverse(entry.created_at));
        if entries.is_empty() {
            ui.add_space(48.0);
            ui.vertical_centered(|ui| {
                home_icon(ui, tokens, Icon::Chart, 34.0);
                ui.add_space(10.0);
                ui.label(
                    RichText::new("No activity in this view")
                        .font(fonts::medium(13.0))
                        .color(tokens.text_muted),
                );
                ui.label(
                    RichText::new("Task changes will appear here as they happen.")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            });
            return;
        }

        let mut chosen: Option<String> = None;
        let mut last_date: Option<NaiveDate> = None;
        egui::ScrollArea::vertical()
            .id_salt("activity-view-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (task, entry) in entries {
                    let local = entry.created_at.with_timezone(&chrono::Local);
                    let date = local.date_naive();
                    if last_date != Some(date) {
                        last_date = Some(date);
                        let today = chrono::Local::now().date_naive();
                        let label = if date == today {
                            "Today".to_owned()
                        } else if date == today - chrono::Duration::days(1) {
                            "Yesterday".to_owned()
                        } else {
                            date.format("%b %-d, %Y").to_string()
                        };
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(label)
                                .font(fonts::medium(11.0))
                                .color(tokens.text_faint),
                        );
                        ui.add_space(2.0);
                    }
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 48.0),
                        Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("{} {}", entry.author, entry.message),
                        )
                    });
                    if response.hovered() {
                        ui.painter().rect_filled(
                            rect.shrink2(egui::vec2(2.0, 1.0)),
                            CornerRadius::same(7),
                            tokens.panel_hover,
                        );
                    }
                    let avatar = egui::pos2(rect.left() + 18.0, rect.center().y);
                    ui.painter().circle_filled(avatar, 11.0, tokens.accent);
                    ui.painter().text(
                        avatar,
                        Align2::CENTER_CENTER,
                        person_initials(&entry.author),
                        fonts::semibold(8.5),
                        Color32::WHITE,
                    );
                    ui.painter().text(
                        egui::pos2(rect.left() + 38.0, rect.top() + 10.0),
                        Align2::LEFT_TOP,
                        format!("{} {}", entry.author, entry.message),
                        fonts::regular(11.5),
                        tokens.text_muted,
                    );
                    ui.painter().text(
                        egui::pos2(rect.left() + 38.0, rect.top() + 27.0),
                        Align2::LEFT_TOP,
                        &task.title,
                        fonts::regular(10.5),
                        tokens.text_faint,
                    );
                    ui.painter().text(
                        egui::pos2(rect.right() - 10.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        local.format("%H:%M").to_string(),
                        fonts::regular(10.0),
                        tokens.text_faint,
                    );
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom(),
                        Stroke::new(1.0, tokens.border),
                    );
                    if response.clicked() {
                        chosen = Some(task.key());
                    }
                }
                ui.add_space(12.0);
            });
        if let Some(key) = chosen {
            let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
        }
    }

    fn show_calendar(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        match self.calendar_mode {
            CalendarMode::Day => {
                self.show_calendar_day(ui, tokens, visible);
                return;
            }
            CalendarMode::Week => {
                self.show_calendar_week(ui, tokens, visible);
                return;
            }
            CalendarMode::Year => {
                self.show_calendar_year(ui, tokens, visible);
                return;
            }
            CalendarMode::Agenda => {
                self.show_calendar_agenda(ui, tokens, visible);
                return;
            }
            CalendarMode::Month => {}
        }
        let month = self.calendar_month;
        let today = chrono::Local::now().date_naive();
        let show_weekends = self.calendar_show_weekends;
        let cols = if show_weekends { 7 } else { 5 };
        let first = NaiveDate::from_ymd_opt(month.year(), month.month(), 1).unwrap_or(month);
        let offset = if show_weekends {
            first.weekday().num_days_from_sunday() as i64
        } else {
            first.weekday().num_days_from_monday() as i64
        };
        let next_month = shift_month(first, 1);
        let days = (next_month - chrono::Duration::days(1)).day() as i64;
        let cells = offset + days;
        let weeks = ((cells + cols as i64 - 1) / cols as i64).max(1) as usize;
        let width = ui.available_width();
        let header_h = 32.0;
        let grid_h = (ui.available_height() - header_h).max(200.0);
        let row_h = grid_h / weeks as f32;
        let (grid, _) =
            ui.allocate_exact_size(egui::vec2(width, header_h + grid_h), Sense::hover());
        let painter = ui.painter().clone();
        let col_w = width / cols as f32;
        let start = first - chrono::Duration::days(offset);

        for col in 0..cols {
            let label = if show_weekends {
                [
                    "Sunday",
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                ][col]
            } else {
                ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"][col]
            };
            painter.text(
                egui::pos2(
                    grid.left() + col as f32 * col_w + 8.0,
                    grid.top() + header_h * 0.5,
                ),
                Align2::LEFT_CENTER,
                label,
                fonts::medium(12.0),
                tokens.text_muted,
            );
        }
        painter.hline(
            grid.x_range(),
            grid.top() + header_h,
            Stroke::new(1.0, tokens.border),
        );
        let mut chosen: Option<String> = None;
        let mut pending_drop: Option<(String, NaiveDate)> = None;
        let dragging = egui::DragAndDrop::payload::<widgets::BoardDrag>(ui.ctx()).is_some();
        for index in 0..(weeks * cols) {
            let col = index % cols;
            let row = index / cols;
            let cell = Rect::from_min_size(
                egui::pos2(
                    grid.left() + col as f32 * col_w,
                    grid.top() + header_h + row as f32 * row_h,
                ),
                egui::vec2(col_w, row_h),
            );
            painter.vline(cell.left(), cell.y_range(), Stroke::new(1.0, tokens.border));
            painter.hline(
                cell.x_range(),
                cell.bottom(),
                Stroke::new(1.0, tokens.border),
            );
            let date = start + chrono::Duration::days(index as i64);
            let in_month = date.month() == month.month();
            let is_today = date == today;
            let drop_target = dragging && ui.ctx().rect_contains_pointer(ui.layer_id(), cell);
            if drop_target {
                painter.rect_filled(
                    cell.shrink2(egui::vec2(1.0, 1.0)),
                    CornerRadius::ZERO,
                    tokens.accent_soft,
                );
                if ui.ctx().input(|input| input.pointer.primary_released()) {
                    if let Some(drag) =
                        egui::DragAndDrop::take_payload::<widgets::BoardDrag>(ui.ctx())
                    {
                        pending_drop = Some((drag.key.clone(), date));
                    }
                }
            }
            let number_pos = egui::pos2(cell.right() - 16.0, cell.top() + 14.0);
            if is_today {
                painter.circle_filled(number_pos, 10.0, tokens.accent);
            }
            painter.text(
                number_pos,
                Align2::CENTER_CENTER,
                date.day().to_string(),
                fonts::regular(11.0),
                if is_today {
                    tokens.on_accent
                } else if in_month {
                    tokens.text_muted
                } else {
                    tokens.text_faint
                },
            );
            let mut chip_y = cell.top() + 28.0;
            let max_chips = (((cell.bottom() - chip_y - 6.0) / 20.0).floor().max(0.0)) as usize;
            let mut shown = 0usize;
            let mut overflow = 0usize;
            let day_tasks: Vec<&Task> = visible
                .iter()
                .filter(|task| calendar_task_on(task, date))
                .collect();
            for task in day_tasks {
                let projected = task.due_date != Some(date);
                if shown >= max_chips {
                    overflow += 1;
                    continue;
                }
                let chip = Rect::from_min_size(
                    egui::pos2(cell.left() + 6.0, chip_y),
                    egui::vec2(cell.width() - 12.0, 18.0),
                );
                let response = ui.interact(
                    chip,
                    ui.scope_id().with(("calendar-task", task.key(), date)),
                    Sense::click_and_drag(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, &task.title)
                });
                painter.rect_filled(
                    chip,
                    CornerRadius::same(4),
                    if response.hovered() {
                        tokens.panel_hover
                    } else {
                        tokens.panel_alt
                    },
                );
                if task.milestone {
                    widgets::diamond(
                        &painter,
                        egui::pos2(chip.left() + 8.0, chip.center().y),
                        4.0,
                        tokens.warning,
                    );
                } else {
                    painter.circle_filled(
                        egui::pos2(chip.left() + 8.0, chip.center().y),
                        3.5,
                        tokens.task_status_color(task),
                    );
                }
                let mut clip = painter.clone();
                clip.set_clip_rect(Rect::from_min_max(
                    egui::pos2(chip.left() + 14.0, chip.top()),
                    egui::pos2(
                        chip.right() - if projected { 20.0 } else { 6.0 },
                        chip.bottom(),
                    ),
                ));
                clip.text(
                    egui::pos2(chip.left() + 14.0, chip.center().y),
                    Align2::LEFT_CENTER,
                    &task.title,
                    fonts::regular(10.5),
                    if projected {
                        tokens.text_muted
                    } else {
                        tokens.text
                    },
                );
                if projected {
                    widgets::paint_icon(
                        &painter,
                        Rect::from_center_size(
                            egui::pos2(chip.right() - 8.0, chip.center().y),
                            egui::vec2(8.0, 8.0),
                        ),
                        Icon::Repeat,
                        tokens.text_faint,
                        Color32::TRANSPARENT,
                    );
                }
                if response.clicked() {
                    chosen = Some(task.key());
                }
                if response.drag_started() {
                    egui::DragAndDrop::set_payload(
                        ui.ctx(),
                        widgets::BoardDrag { key: task.key() },
                    );
                }
                chip_y += 20.0;
                shown += 1;
            }
            if overflow > 0 {
                painter.text(
                    egui::pos2(cell.left() + 8.0, chip_y + 4.0),
                    Align2::LEFT_TOP,
                    format!("+{overflow} more"),
                    fonts::regular(9.5),
                    tokens.text_faint,
                );
            }
        }
        if let Some(key) = chosen {
            let _ = self.engine.execute(Command::SelectTask { key: Some(key) });
        }
        if let Some((key, date)) = pending_drop {
            if let Err(err) = self.engine.execute(Command::UpdateTask {
                key,
                patch: TaskPatch {
                    due_date: Some(Some(date)),
                    ..Default::default()
                },
            }) {
                self.toast
                    .error(format!("Could not reschedule task: {err}"));
            }
        }
    }

    fn status_filter_name(&self) -> Option<String> {
        self.engine
            .status_filter()
            .and_then(|id| {
                self.engine
                    .config()
                    .all_statuses()
                    .into_iter()
                    .find(|status| status.id == id)
            })
            .map(|status| status.name)
    }

    fn header_copy(&self, visible: usize) -> (String, String) {
        let counts = self.engine.scoped_counts();
        let tag = self.engine.tag_filter();
        let query = self.engine.query().trim();
        let title = match tag {
            Some(tag) => format!("#{tag}"),
            None => {
                if let Some(name) = self.status_filter_name() {
                    name
                } else {
                    let filter = self.engine.filter();
                    match (self.engine.list_filter(), filter) {
                        (ListFilter::Any, Filter::All) => "All tasks".to_owned(),
                        (ListFilter::Any, filter) => filter.label().to_owned(),
                        (ListFilter::Inbox, Filter::All) => "Inbox".to_owned(),
                        (ListFilter::Space(space), Filter::All) => space.clone(),
                        (ListFilter::Folder { folder, .. }, Filter::All) => folder.clone(),
                        (ListFilter::List(name), Filter::All) => list_name(name).to_owned(),
                        (scope, filter) => format!("{} · {}", scope.label(), filter.label()),
                    }
                }
            }
        };
        let noun = if visible == 1 { "task" } else { "tasks" };
        let subtitle = if !query.is_empty() {
            format!("{visible} {noun} matching “{query}”")
        } else if tag.is_some() {
            format!("{visible} {noun} · {} open", counts.open())
        } else if let Some(name) = self.status_filter_name() {
            format!("{visible} {noun} in {name}")
        } else {
            match self.engine.filter() {
                Filter::All => format!(
                    "{visible} {noun} · {} open · {} completed",
                    counts.open(),
                    counts.done
                ),
                Filter::Today => format!(
                    "{visible} due or overdue · {} high priority",
                    high_priority_count(&self.engine)
                ),
                Filter::Todo => format!("{visible} to do · {} in progress", counts.in_progress),
                Filter::InProgress => format!("{visible} {noun} in progress"),
                Filter::Done => format!("{visible} completed {noun}"),
            }
        };
        (title, subtitle)
    }

    fn central_empty(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let has_tasks = !self.engine.tasks().is_empty();
        let clearable = self.engine.filter() != Filter::All
            || self.engine.status_filter().is_some()
            || !self.engine.query().trim().is_empty()
            || self.engine.tag_filter().is_some()
            || self.engine.task_type_filter().is_some();
        let no_match = has_tasks && clearable;
        ui.add_space((ui.available_height() * 0.16).clamp(20.0, 120.0));
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(52.0, 52.0), Sense::hover());
            ui.painter().rect(
                rect,
                CornerRadius::same(RADIUS_LG),
                tokens.panel_alt,
                Stroke::new(1.0, tokens.border),
                egui::StrokeKind::Inside,
            );
            widgets::paint_icon(
                ui.painter(),
                rect.shrink(14.0),
                if no_match { Icon::Search } else { Icon::Check },
                tokens.text_faint,
                tokens.panel_alt,
            );
            ui.add_space(SPACE_4);
            ui.label(
                RichText::new(if no_match {
                    "No tasks match"
                } else {
                    "No tasks yet"
                })
                .font(fonts::semibold(16.0))
                .color(tokens.text),
            );
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new(if no_match {
                    "Try a different filter or clear your search."
                } else {
                    "Create a task and Maham will write its Markdown file inside tasks/."
                })
                .font(fonts::regular(12.5))
                .color(tokens.text_muted),
            );
            ui.add_space(SPACE_4);
            ui.horizontal(|ui| {
                if no_match
                    && widgets::button(ui, tokens, "Clear filters", ButtonStyle::Secondary, false)
                        .clicked()
                {
                    let _ = self.engine.execute(Command::SetFilter {
                        filter: Filter::All,
                    });
                    let _ = self.engine.execute(Command::SetTagFilter { tag: None });
                    let _ = self
                        .engine
                        .execute(Command::SetTaskTypeFilter { task_type: None });
                    let _ = self
                        .engine
                        .execute(Command::SetPriorityFilter { priority: None });
                    let _ = self.engine.execute(Command::SetDueFilter { due: None });
                    let _ = self.engine.execute(Command::SetListFilter {
                        list: ListFilter::Any,
                    });
                    let _ = self.engine.execute(Command::SetQuery {
                        query: String::new(),
                    });
                    self.search_draft.clear();
                }
                if widgets::button_icon(
                    ui,
                    tokens,
                    Icon::Plus,
                    "New task",
                    ButtonStyle::Primary,
                    false,
                )
                .clicked()
                {
                    self.open_new_task();
                }
            });
        });
    }

    fn show_expanded_task(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let available = ui.available_size();
        let width = available.x.min(980.0);
        let left = ((available.x - width) * 0.5).max(0.0);
        Frame::NONE
            .fill(tokens.bg)
            .inner_margin(Margin::symmetric(0, 12))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(left);
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, ui.available_height()),
                        Layout::top_down(Align::Min),
                        |ui| {
                            self.editor.show(
                                ui,
                                &tokens,
                                &mut self.engine,
                                &mut self.toast,
                                self.prefs.formats(),
                                self.prefs.week_start_day(),
                            );
                        },
                    );
                });
            });
        self.handle_editor_attach_request();
        self.handle_editor_open_window();
        if self.editor.take_expand_request() {
            self.task_expanded = false;
            self.editor.set_expanded(false);
        }
    }

    fn handle_editor_open_window(&mut self) {
        if !self.editor.take_open_window_request() {
            return;
        }
        let Some(key) = self.engine.selected_key().map(str::to_owned) else {
            return;
        };
        let workspace = self
            .engine
            .workspace()
            .and_then(|workspace| workspace.root.clone());
        if !self.platform.open_task_window(workspace.as_deref(), &key) {
            self.toast
                .info("Opening tasks in a separate window is unavailable here");
        }
    }

    fn handle_editor_attach_request(&mut self) {
        if !self.editor.take_attach_request() {
            return;
        }
        let paths = self.platform.pick_files();
        if let Some(key) = self.engine.selected_key().map(str::to_owned) {
            for path in paths {
                if let Err(err) = self.engine.execute(Command::AttachFile {
                    key: key.clone(),
                    path,
                }) {
                    self.toast.error(format!("Could not attach file: {err}"));
                }
            }
        }
    }

    fn show_inspector(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let inspector_width = (ui.available_width() * 0.5).clamp(360.0, INSPECTOR_WIDTH);
        Panel::right("inspector")
            .resizable(true)
            .show_separator_line(false)
            .default_size(inspector_width)
            .min_size(360.0)
            .max_size(INSPECTOR_WIDTH)
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin {
                left: 0,
                right: 12,
                top: 0,
                bottom: 0,
            }))
            .show(ui, |ui| {
                let panel = ui.max_rect();
                ui.painter().hline(
                    panel.x_range(),
                    panel.top(),
                    Stroke::new(1.0, tokens.border),
                );
                ui.painter().vline(
                    panel.left() + 0.5,
                    panel.top()..=panel.bottom(),
                    Stroke::new(1.0, tokens.border),
                );
                ui.painter().vline(
                    panel.right() + 6.0,
                    panel.top()..=(panel.bottom() - 7.0),
                    Stroke::new(1.0, tokens.border),
                );
                self.editor.show(
                    ui,
                    &tokens,
                    &mut self.engine,
                    &mut self.toast,
                    self.prefs.formats(),
                    self.prefs.week_start_day(),
                );
                self.handle_editor_attach_request();
                self.handle_editor_open_window();
                if self.editor.take_expand_request() {
                    self.task_expanded = true;
                    self.editor.set_expanded(true);
                }
                ui.painter().hline(
                    panel.x_range(),
                    panel.bottom() - 7.0,
                    Stroke::new(1.0, tokens.border),
                );
            });
    }

    fn show_welcome(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let open_key = if cfg!(target_os = "macos") {
            "\u{2318} O"
        } else {
            "Ctrl O"
        };
        CentralPanel::default()
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin::same(24)))
            .show(ui, |ui| {

                ui.add_space((ui.available_height() * 0.12).clamp(24.0, 96.0));
                let content_width = 760.0_f32.min(ui.available_width());
                let left = ((ui.available_width() - content_width) * 0.5).max(0.0);
                let card_gap = 12.0;
                let card_width = ((content_width - card_gap * 2.0) / 3.0).max(170.0);

                ui.horizontal(|ui| {
                    ui.add_space(left);
                    ui.allocate_ui_with_layout(
                        egui::vec2(content_width, ui.available_height()),
                        Layout::top_down(Align::Center),
                        |ui| {
                            widgets::brand_mark(ui, &tokens, 56.0);
                            ui.add_space(SPACE_6);
                            ui.label(
                                RichText::new("Tasks that stay yours.")
                                    .font(fonts::semibold(30.0))
                                    .color(tokens.text),
                            );
                            ui.add_space(SPACE_2);
                            ui.label(
                                RichText::new(
                                    "A local-first Markdown task manager. Every task is a plain file on your disk — no account, no lock-in.",
                                )
                                .font(fonts::regular(13.5))
                                .color(tokens.text_muted),
                            );
                            ui.add_space(SPACE_5);

                            if self.platform.supports_folder_picking() {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(180.0, CONTROL_HEIGHT),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        if widgets::button(
                                            ui,
                                            &tokens,
                                            "Open a folder…",
                                            ButtonStyle::Primary,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            self.open_workspace_dialog();
                                        }
                                    },
                                );
                                ui.add_space(SPACE_2);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(160.0, 20.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        widgets::keycap(ui, &tokens, open_key);
                                        ui.label(
                                            RichText::new("to open a folder")
                                                .font(fonts::regular(11.0))
                                                .color(tokens.text_faint),
                                        );
                                    },
                                );
                            }
                            ui.add_space(SPACE_3);
                            ui.label(
                                RichText::new(
                                    "Maham creates a tasks/ folder inside the folder you choose and never touches anything else.",
                                )
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                            );

                            ui.add_space(SPACE_6);
                            ui.allocate_ui_with_layout(
                                egui::vec2(card_width * 3.0 + card_gap * 2.0, 132.0),
                                Layout::left_to_right(Align::Min),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = card_gap;
                                    welcome_card(
                                        ui,
                                        &tokens,
                                        card_width,
                                        "Plain Markdown",
                                        "YAML frontmatter plus a normal body. Readable in Obsidian or VS Code.",
                                    );
                                    welcome_card(
                                        ui,
                                        &tokens,
                                        card_width,
                                        "Git-friendly",
                                        "One file per task means clean diffs. Sync from the toolbar when you want.",
                                    );
                                    welcome_card(
                                        ui,
                                        &tokens,
                                        card_width,
                                        "Keyboard first",
                                        "Ctrl/Cmd + K opens commands. Ctrl/Cmd + N creates a task instantly.",
                                    );
                                },
                            );
                        },
                    );
                });
            });
    }

    fn show_modals(&mut self, ctx: &egui::Context) {
        if self.list_editor.is_open() {
            if let Some(action) = self.list_editor.show(ctx, &self.tokens) {
                self.run_list_action(action);
            }
            return;
        }

        if self.new_task.is_open() {
            let lists = self.engine.lists().to_vec();
            if let Some(outcome) =
                self.new_task
                    .show(ctx, &self.tokens, &lists, self.engine.config())
            {
                match outcome {
                    NewTaskOutcome::Create(draft) => self.create_task(draft),
                    NewTaskOutcome::FromTemplate { template, list } => {
                        match self.engine.execute(Command::CreateTaskFromTemplate {
                            template,
                            list,
                            title: None,
                        }) {
                            Ok(_) => self.toast.success("Task created from template"),
                            Err(err) => self.toast.error(format!("Could not create task: {err}")),
                        }
                    }
                }
            }
            return;
        }

        let can_pick_folder = self.platform.supports_folder_picking();
        if let Some(action) = self.palette.show(
            ctx,
            &self.tokens,
            &self.engine,
            can_pick_folder,
            &self.prefs.shortcuts,
        ) {
            self.handle_palette_action(ctx, action);
        }
    }

    fn show_settings(&mut self, ui: &mut Ui) {
        let action = self.settings.show(
            ui,
            &self.tokens,
            &self.engine,
            &mut self.prefs,
            SettingsCapabilities {
                can_pick_folder: self.platform.supports_folder_picking(),
                can_export: self.platform.supports_file_export(),
                can_save_text: self.platform.supports_text_save(),
            },
        );
        if let Some(action) = action {
            self.handle_settings_action(action);
        }
    }

    fn handle_settings_action(&mut self, action: SettingsAction) {
        match action {
            SettingsAction::Close => self.settings.close(),
            SettingsAction::OpenWorkspace => self.open_workspace_dialog(),
            SettingsAction::Refresh => self.refresh(),
            SettingsAction::SyncGit => self.sync_git(),
            SettingsAction::ResetDefaults => {
                self.prefs = Preferences::default();
                self.settings.reset_profile_drafts();
                self.toast.info("Settings reset to defaults");
            }
            SettingsAction::DeleteTaskTemplate(id) => {
                match self.engine.execute(Command::DeleteTaskTemplate { id }) {
                    Ok(_) => self.toast.success("Template deleted"),
                    Err(err) => self
                        .toast
                        .error(format!("Could not delete template: {err}")),
                }
            }
            SettingsAction::OpenTaskTypeManager => self.task_type_manager.open(),
            SettingsAction::OpenTagManager => self.tag_manager.open(),
            SettingsAction::RestoreTask(trash_id) => {
                match self.engine.execute(Command::RestoreTask { trash_id }) {
                    Ok(outcome) => {
                        // The restored task is selected by the engine; open the
                        // inspector as well so Home and Inbox show it.
                        self.settings.close();
                        self.home_task_open = true;
                        self.inbox_task_open = true;
                        if let Some(notice) = outcome.notice {
                            self.toast.success(notice);
                        }
                    }
                    Err(err) => self.toast.error(format!("Could not restore task: {err}")),
                }
            }
            SettingsAction::PurgeTask(trash_id) => {
                match self.engine.execute(Command::PurgeTask { trash_id }) {
                    Ok(outcome) => {
                        if let Some(notice) = outcome.notice {
                            self.toast.success(notice);
                        }
                    }
                    Err(err) => self
                        .toast
                        .error(format!("Could not permanently delete task: {err}")),
                }
            }
            SettingsAction::EmptyTrash => match self.engine.execute(Command::EmptyTrash) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.success(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not empty trash: {err}")),
            },
            SettingsAction::CreateBackup => match self.engine.execute(Command::CreateBackup) {
                Ok(outcome) => {
                    self.settings.refresh_backups(&self.engine);
                    if let Some(notice) = outcome.notice {
                        self.toast.success(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not create backup: {err}")),
            },
            SettingsAction::RevealBackup(path) => {
                if !self.platform.reveal_in_file_manager(&path) {
                    self.toast
                        .info("Revealing folders is only available in the desktop app");
                }
            }
            SettingsAction::ExportTasks(format) => {
                if !self.platform.supports_file_export() {
                    self.toast
                        .info("Exporting to a file is only available in the desktop app");
                    return;
                }
                let Some(destination) = self.platform.pick_export_folder() else {
                    return;
                };
                match self.engine.execute(Command::ExportTasks {
                    destination,
                    format,
                }) {
                    Ok(outcome) => {
                        if let Some(notice) = outcome.notice {
                            self.toast.success(notice);
                        }
                    }
                    Err(err) => self.toast.error(format!("Could not export tasks: {err}")),
                }
            }
            SettingsAction::UpdatePerson {
                id,
                name,
                email,
                title,
                color,
            } => match self.engine.execute(Command::UpdatePerson {
                id,
                name,
                email,
                title,
                color,
            }) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.success(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not save profile: {err}")),
            },
            SettingsAction::WorkspaceProfileSaved => {
                self.toast.success("Workspace profile saved");
            }
            SettingsAction::OpenUserGuide => self.open_external_link(USER_GUIDE_URL),
            SettingsAction::OpenReleaseNotes => self.open_external_link(RELEASE_NOTES_URL),
            SettingsAction::OpenWhatsNew => self.whats_new.open(),
            SettingsAction::SaveDiagnostics(text) => {
                match self.platform.save_text_file("maham-bug-report.txt", &text) {
                    Some(path) => self
                        .toast
                        .success(format!("Bug report saved to {}", path.display())),
                    None => self
                        .toast
                        .info("Saving a bug report is only available in the desktop app"),
                }
            }
        }
    }

    /// Opens a documentation or release page through the host shell. The
    /// browser build has no browser hand-off hook, so it explains the
    /// limitation instead of navigating away from the workspace.
    fn open_external_link(&mut self, url: &str) {
        if !self.platform.open_external_url(url) {
            self.toast
                .info("Opening links is only available in the desktop app");
        }
    }

    fn handle_column_manager_action(&mut self, action: ColumnManagerAction) {
        match action {
            ColumnManagerAction::Close => {}
            ColumnManagerAction::SetColumns(columns) => self.apply_columns(columns),
            ColumnManagerAction::AddField { field } => {
                match self.engine.execute(Command::AddField { field }) {
                    Ok(outcome) => {
                        if let Some(notice) = outcome.notice {
                            self.toast.info(notice);
                        }
                    }
                    Err(err) => self.toast.error(format!("Could not add field: {err}")),
                }
            }
            ColumnManagerAction::UpdateField { id, field } => {
                match self.engine.execute(Command::UpdateField { id, field }) {
                    Ok(_) => self.toast.info("Column updated"),
                    Err(err) => self.toast.error(format!("Could not update field: {err}")),
                }
            }
            ColumnManagerAction::DeleteField(id) => {
                self.cell_editor = None;
                match self.engine.execute(Command::DeleteField { id }) {
                    Ok(outcome) => {
                        if let Some(notice) = outcome.notice {
                            self.toast.info(notice);
                        }
                    }
                    Err(err) => self.toast.error(format!("Could not delete field: {err}")),
                }
            }
        }
    }

    fn handle_cell_editor_action(&mut self, action: CellEditorAction) {
        self.cell_editor = None;
        match action {
            CellEditorAction::Close => {}
            CellEditorAction::UpdateTask { key, patch } => {
                if let Err(err) = self.engine.execute(Command::UpdateTask { key, patch }) {
                    self.toast.error(format!("Could not update task: {err}"));
                }
            }
            CellEditorAction::MoveToList { key, list } => {
                match self.engine.execute(Command::MoveTaskToList { key, list }) {
                    Ok(outcome) => {
                        if let Some(notice) = outcome.notice {
                            self.toast.info(notice);
                        }
                    }
                    Err(err) => self.toast.error(format!("Could not move task: {err}")),
                }
            }
            CellEditorAction::SetField { key, field, value } => {
                if let Err(err) = self
                    .engine
                    .execute(Command::SetTaskField { key, field, value })
                {
                    self.toast.error(format!("Could not update field: {err}"));
                }
            }
        }
    }

    fn refresh(&mut self) {
        match self.engine.execute(Command::Refresh) {
            Ok(outcome) => {
                if let Some(error) = self.engine.config_error() {
                    self.toast
                        .error(format!("Could not read tasks/.maham.yaml: {error}"));
                } else if let Some(notice) = outcome.notice {
                    self.toast.info(notice);
                }
            }
            Err(err) => self.toast.error(format!("Could not refresh: {err}")),
        }
    }

    /// Keeps egui styling, the engine theme, and the persisted preferences in
    /// step with whichever one changed.
    fn sync_preferences(&mut self, ctx: &egui::Context) {
        if self.engine.theme() != self.prefs.theme {
            let _ = self.engine.execute(Command::SetTheme {
                theme: self.prefs.theme,
            });
        }

        let applied = (self.prefs.theme, self.prefs.accent, self.prefs.scale);
        if self.applied != Some(applied) {
            theme::apply(ctx, self.prefs.theme, self.prefs.accent);
            ctx.set_zoom_factor(self.prefs.scale);
            self.applied = Some(applied);
        }
        self.tokens = Tokens::for_theme(self.prefs.theme, self.prefs.accent);

        if self.prefs != self.saved_prefs {
            if let Some(json) = self.prefs.to_json() {
                self.platform.save_preferences(&json);
                self.saved_prefs = self.prefs.clone();
            }
        }
    }

    fn schedule_repaint(&self, ctx: &egui::Context) {
        let mut interval = 1.0_f32;
        if self.editor.is_dirty() {
            interval = 0.2;
        }
        if self.engine.git_status().is_syncing() {
            interval = interval.min(0.25);
        }
        if self.toast.is_active() {
            interval = interval.min(0.25);
        }
        if self.engine.running_timer().is_some() {
            interval = interval.min(0.5);
        }
        ctx.request_repaint_after(Duration::from_secs_f32(interval));
    }
}

/// Where a dragged card would land among the other cards in its column.
///
/// The dragged card is skipped so the pointer never targets itself.
fn board_insertion_index(cards: &[(&Task, Rect)], dragged: &str, pointer_y: f32) -> usize {
    let mut index = 0;
    for (task, rect) in cards {
        if task.key() == dragged {
            continue;
        }
        if pointer_y < rect.center().y {
            return index;
        }
        index += 1;
    }
    index
}

/// Manual order that places a card at `index` in its column.
///
/// Neighbouring orders are midpoints, with the start and end extending the
/// nearest order by one. Cards without a manual order keep their default sort,
/// so the search skips them when it looks for bounds.
fn board_insertion_order(cards: &[(&Task, Rect)], dragged: &str, index: usize) -> Option<f64> {
    let orders: Vec<Option<f64>> = cards
        .iter()
        .filter(|(task, _)| task.key() != dragged)
        .map(|(task, _)| task.order)
        .collect();
    let index = index.min(orders.len());
    let before = orders[..index].iter().rev().find_map(|order| *order);
    let after = orders[index..].iter().find_map(|order| *order);
    match (before, after) {
        (Some(before), Some(after)) => Some((before + after) / 2.0),
        (Some(before), None) => Some(before + 1.0),
        (None, Some(after)) => Some(after - 1.0),
        (None, None) => None,
    }
}

/// Falls back to the end of the column when no neighbour has an order yet.
fn board_append_order(cards: &[(&Task, Rect)], dragged: &str) -> f64 {
    cards
        .iter()
        .filter(|(task, _)| task.key() != dragged)
        .filter_map(|(task, _)| task.order)
        .fold(0.0_f64, f64::max)
        + 1.0
}

/// Draws the 2 px accent line between the cards at the insertion point.
fn paint_board_insertion_line(
    ui: &Ui,
    tokens: &Tokens,
    cards: &[(&Task, Rect)],
    dragged: &str,
    index: usize,
) {
    let others: Vec<Rect> = cards
        .iter()
        .filter(|(task, _)| task.key() != dragged)
        .map(|(_, rect)| *rect)
        .collect();
    let Some(first) = others.first() else {
        return;
    };
    let Some(y) = board_insertion_line_y(&others, index) else {
        return;
    };
    ui.painter().hline(
        first.left()..=first.right(),
        y,
        Stroke::new(2.0, tokens.accent),
    );
}

/// Y position of the insertion line, always anchored in a real gap.
///
/// The dragged card still occupies its slot in the layout, so aiming at the
/// midpoint between two neighbouring cards could draw through it. Anchoring to
/// the top of the next card keeps the line in the gap where the card will land.
fn board_insertion_line_y(others: &[Rect], index: usize) -> Option<f32> {
    let first = others.first()?;
    let index = index.min(others.len());
    if index == 0 {
        Some(first.top() - SPACE_2 / 2.0)
    } else if index == others.len() {
        Some(others[index - 1].bottom() + SPACE_2 / 2.0)
    } else {
        Some(others[index].top() - SPACE_2 / 2.0)
    }
}

impl eframe::App for MahamApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(not(target_arch = "wasm32"))]
        self.handle_window_edges(&ctx);
        self.engine.poll();
        self.check_reminders(&ctx);
        self.handle_git_transition();
        self.sync_preferences(&ctx);

        if self.search_draft != self.engine.query() {
            self.search_draft = self.engine.query().to_owned();
        }

        self.handle_shortcuts(&ctx);
        let dropped_files: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped_files.is_empty() {
            if let Some(key) = self.engine.selected_key().map(str::to_owned) {
                for path in dropped_files {
                    if let Err(err) = self.engine.execute(Command::AttachFile {
                        key: key.clone(),
                        path,
                    }) {
                        self.toast
                            .error(format!("Could not attach dropped file: {err}"));
                    }
                }
            }
        }
        self.editor.sync(&mut self.engine, &mut self.toast);

        self.show_chrome(ui);
        if !self.home_view
            && !self.inbox_view
            && !self.dashboard_view
            && !self.docs_view
            && !self.goals_view
            && !self.people_view
            && !self.whiteboards_view
            && !self.automations_view
            && self.comment_page.is_none()
        {
            self.show_recent_strip(ui);
        }
        if self.settings.is_open() {
            self.show_settings(ui);
        } else if self.engine.has_workspace() {
            if self.task_expanded {
                if self.engine.selected_key().is_none() {
                    self.task_expanded = false;
                    self.editor.set_expanded(false);
                } else {
                    self.show_central(ui);
                }
            } else {
                self.show_nav_rail(ui);
                if !self.sidebar_collapsed {
                    self.show_sidebar(ui);
                }
                if self.engine.selected_key().is_some()
                    && (!self.home_view || self.home_task_open)
                    && (!self.inbox_view || self.inbox_task_open)
                    && !self.task_expanded
                {
                    self.show_inspector(ui);
                }
                self.show_central(ui);
            }
        } else {
            self.show_welcome(ui);
        }

        self.show_modals(&ctx);
        self.whats_new.show(&ctx, &self.tokens, &mut self.prefs);
        // Settings and the release notes window can change preferences after
        // the frame-start sync; persist those changes before the app closes.
        self.sync_preferences(&ctx);
        self.status_manager
            .show(&ctx, &self.tokens, &mut self.engine);
        self.task_type_manager
            .show(&ctx, &self.tokens, &mut self.engine);
        self.tag_manager.show(&ctx, &self.tokens, &mut self.engine);
        let tokens = self.tokens;
        self.show_search_overlay(&ctx, &tokens);
        self.show_view_rename(&ctx);
        self.show_tree_edit(&ctx);
        if let Some(action) = self.column_manager.show(
            &ctx,
            &self.tokens,
            self.engine.config(),
            self.last_tabs_bottom,
        ) {
            self.handle_column_manager_action(action);
        }
        let cell_action = if let Some(editor) = self.cell_editor.as_mut() {
            editor.show(&ctx, &self.tokens, &self.engine)
        } else {
            None
        };
        if let Some(action) = cell_action {
            self.handle_cell_editor_action(action);
        }
        self.editor
            .maybe_autosave(&mut self.engine, &mut self.toast);
        self.sync_view_state();
        paint_status_bar(&ctx, &self.tokens);
        self.toast.show(&ctx, &self.tokens);
        #[cfg(debug_assertions)]
        if self.debug_inspector {
            egui::Window::new("Debug inspector")
                .open(&mut self.debug_inspector)
                .resizable(true)
                .default_size([440.0, 540.0])
                .show(&ctx, |ui| ctx.inspection_ui(ui));
        }
        self.schedule_repaint(&ctx);
    }
}

fn view_picker_grid(
    ui: &mut Ui,
    tokens: &Tokens,
    items: &[(&str, Icon, Color32, bool, Option<ViewKind>)],
    action: &mut Option<ViewPickerAction>,
) {
    for row in items.chunks(3) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (label, icon, color, enabled, kind) in row {
                let response = view_picker_item(ui, tokens, *icon, *color, label, *enabled);
                if *enabled && response.clicked() {
                    *action = match *label {
                        "Doc" => Some(ViewPickerAction::Docs),
                        "Whiteboard" => Some(ViewPickerAction::Whiteboards),
                        _ => kind.map(ViewPickerAction::Add),
                    };
                }
            }
        });
        ui.add_space(2.0);
    }
}

fn view_picker_section_header(ui: &mut Ui, tokens: &Tokens, label: &str) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(
            RichText::new(label)
                .font(fonts::medium(11.0))
                .color(tokens.text_faint),
        );
    });
}

/// One tile in the view picker: a tinted glyph and a 13 px label with a
/// full-row hover highlight. Unsupported view kinds stay visible but faint,
/// the way ClickUp greys out views the plan does not include.
fn view_picker_item(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tint: Color32,
    label: &str,
    enabled: bool,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(230.0, 30.0), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let hovered = enabled && ui.rect_contains_pointer(rect);
    if hovered {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(4.0, 1.0)),
            CornerRadius::same(RADIUS_MD),
            tokens.panel_hover,
        );
    }
    let icon_tint = if enabled {
        tint
    } else {
        tint.gamma_multiply(0.35)
    };
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 20.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        ),
        icon,
        icon_tint,
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(13.0),
        if enabled {
            tokens.text
        } else {
            tokens.text_faint
        },
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response.on_hover_text("Not available yet")
    }
}

fn csv_field(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Which bar edge the pointer is over, if it is within `zone` of one and that
/// edge is not clipped by the visible date range.
fn gantt_edge_at(
    bar: Rect,
    pointer_x: f32,
    zone: f32,
    left_available: bool,
    right_available: bool,
) -> Option<GanttEdge> {
    let left = (pointer_x - bar.left()).abs();
    let right = (pointer_x - bar.right()).abs();
    if left > zone && right > zone {
        return None;
    }
    if left <= right {
        left_available.then_some(GanttEdge::Start)
    } else {
        right_available.then_some(GanttEdge::End)
    }
}

/// Dates to draw while an edge is dragged. The preview matches the patch saved
/// on release, including one-day bars for tasks with only one date.
fn gantt_resize_preview(
    task: &Task,
    edge: GanttEdge,
    moved_days: i64,
    start: NaiveDate,
    end: NaiveDate,
) -> (NaiveDate, NaiveDate) {
    let shift = chrono::Duration::days(moved_days);
    match edge {
        GanttEdge::Start => {
            if task.start_date.is_some() {
                if task.due_date.is_some() {
                    ((start + shift).min(end), end)
                } else {
                    (start + shift, start + shift)
                }
            } else if moved_days < 0 {
                (end + shift, end)
            } else {
                (start, end)
            }
        }
        GanttEdge::End => {
            if task.due_date.is_some() {
                if task.start_date.is_some() {
                    (start, (end + shift).max(start))
                } else {
                    (end + shift, end + shift)
                }
            } else if moved_days > 0 {
                (start, start + shift)
            } else {
                (start, end)
            }
        }
    }
}

/// The single task patch for an edge drag. A left drag only touches the start
/// date and a right drag only touches the due date.
fn gantt_resize_patch(
    task: &Task,
    edge: GanttEdge,
    moved_days: i64,
    start: NaiveDate,
    end: NaiveDate,
) -> TaskPatch {
    let mut patch = TaskPatch::default();
    if moved_days == 0 {
        return patch;
    }
    let shift = chrono::Duration::days(moved_days);
    match edge {
        GanttEdge::Start => {
            if task.start_date.is_some() {
                let new_start = if task.due_date.is_some() {
                    (start + shift).min(end)
                } else {
                    start + shift
                };
                if Some(new_start) != task.start_date {
                    patch.start_date = Some(Some(new_start));
                }
            } else if moved_days < 0 {
                patch.start_date = Some(Some(end + shift));
            }
        }
        GanttEdge::End => {
            if task.due_date.is_some() {
                let new_end = if task.start_date.is_some() {
                    (end + shift).max(start)
                } else {
                    end + shift
                };
                if Some(new_end) != task.due_date {
                    patch.due_date = Some(Some(new_end));
                }
            } else if moved_days > 0 {
                patch.due_date = Some(Some(start + shift));
            }
        }
    }
    patch
}

/// The last status change recorded on a task, used as its close date.
///
/// Task files do not store a dedicated completion timestamp; the activity feed
/// records status changes, so the newest status entry is the closest signal.
fn task_closed_date(task: &Task) -> Option<NaiveDate> {
    task.activity
        .iter()
        .filter(|entry| entry.kind == "status")
        .max_by_key(|entry| entry.created_at)
        .map(|entry| entry.created_at.date_naive())
}

/// Whether a closed task counts toward the week beginning on `start`.
///
/// A task qualifies when its due date, creation date, or inferred close date
/// falls inside the week.
fn task_completed_in_week(task: &Task, start: NaiveDate) -> bool {
    if !task.is_done() {
        return false;
    }
    let end = start + chrono::Duration::days(6);
    let in_week = |date: NaiveDate| date >= start && date <= end;
    task.due_date.is_some_and(in_week)
        || in_week(task.created_at.date_naive())
        || task_closed_date(task).is_some_and(in_week)
}

/// Whether a task has a real or projected occurrence on `date`. Unfinished
/// recurring tasks project future due dates so Calendar can preview them before
/// the next occurrence is written.
fn calendar_task_on(task: &Task, date: NaiveDate) -> bool {
    if task.due_date == Some(date) {
        return true;
    }
    let Some(rule) = &task.recurrence else {
        return false;
    };
    let Some(due) = task.due_date else {
        return false;
    };
    if task.is_done() || date <= due {
        return false;
    }
    let mut next = due;
    for _ in 0..1_000 {
        let advanced = rule.next_due(next);
        if advanced <= next {
            return false;
        }
        next = advanced;
        if next == date {
            return true;
        }
        if next > date {
            return false;
        }
    }
    false
}

fn weekday_name(weekday: chrono::Weekday) -> &'static str {
    use chrono::Weekday;
    match weekday {
        Weekday::Mon => "Mon",
        Weekday::Tue => "Tue",
        Weekday::Wed => "Wed",
        Weekday::Thu => "Thu",
        Weekday::Fri => "Fri",
        Weekday::Sat => "Sat",
        Weekday::Sun => "Sun",
    }
}

fn calendar_week_label(anchor: NaiveDate, week_start: WeekStart) -> String {
    let start = week_start.start_of_week(anchor);
    calendar_range_label(start, start + chrono::Duration::days(6))
}

fn calendar_agenda_label(anchor: NaiveDate) -> String {
    calendar_range_label(anchor, anchor + chrono::Duration::days(AGENDA_DAYS - 1))
}

fn calendar_range_label(start: NaiveDate, end: NaiveDate) -> String {
    if start.month() == end.month() {
        format!(
            "{} {} – {}, {}",
            month_short(start.month()),
            start.day(),
            end.day(),
            start.year()
        )
    } else if start.year() == end.year() {
        format!(
            "{} {} – {} {}, {}",
            month_short(start.month()),
            start.day(),
            month_short(end.month()),
            end.day(),
            start.year()
        )
    } else {
        format!(
            "{} {} {} – {} {} {}",
            month_short(start.month()),
            start.day(),
            start.year(),
            month_short(end.month()),
            end.day(),
            end.year()
        )
    }
}

fn month_start(date: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(date.year(), date.month(), 1).unwrap_or(date)
}

/// The same day-of-month in `month`, clamped to that month's last day.
fn date_in_month_like(date: NaiveDate, month: NaiveDate) -> NaiveDate {
    let first = month_start(month);
    let last_day = (shift_month(first, 1) - chrono::Duration::days(1)).day();
    NaiveDate::from_ymd_opt(first.year(), first.month(), date.day().min(last_day)).unwrap_or(first)
}

fn shift_year(date: NaiveDate, delta: i32) -> NaiveDate {
    let year = date.year() + delta;
    let month = NaiveDate::from_ymd_opt(year, date.month(), 1).unwrap_or(date);
    date_in_month_like(date, month)
}

fn calendar_day_label(date: NaiveDate) -> String {
    format!(
        "{}, {} {}, {}",
        date.format("%A"),
        month_name(date.month()),
        date.day(),
        date.year()
    )
}

fn month_short(month: u32) -> &'static str {
    [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ][(month.saturating_sub(1) as usize).min(11)]
}

fn shift_month(date: NaiveDate, delta: i32) -> NaiveDate {
    let mut year = date.year();
    let mut month = date.month() as i32 + delta;
    while month < 1 {
        month += 12;
        year -= 1;
    }
    while month > 12 {
        month -= 12;
        year += 1;
    }
    NaiveDate::from_ymd_opt(year, month as u32, 1).unwrap_or(date)
}

fn month_name(month: u32) -> &'static str {
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][(month.saturating_sub(1) as usize).min(11)]
}

fn dashboard_empty_state(ui: &mut Ui, tokens: &Tokens, message: &str) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(message)
            .font(fonts::regular(12.0))
            .color(tokens.text_faint),
    );
}

/// Bookmark links must be absolute web URLs before the card opens them.
fn bookmark_url_is_valid(url: &str) -> bool {
    let url = url.trim();
    (url.starts_with("http://") && url.len() > "http://".len())
        || (url.starts_with("https://") && url.len() > "https://".len())
}

/// Tag usage for the dashboard, ordered by count then case-insensitive name.
fn dashboard_tag_counts(tasks: &[Task]) -> Vec<(String, usize)> {
    let mut tags: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for task in tasks {
        for raw in &task.tags {
            let tag = raw.trim().trim_start_matches('#').trim();
            if tag.is_empty() {
                continue;
            }
            let entry = tags
                .entry(tag.to_lowercase())
                .or_insert_with(|| (tag.to_owned(), 0));
            entry.1 += 1;
        }
    }
    let mut tags: Vec<(String, usize)> = tags.into_values().collect();
    tags.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    tags
}

fn dashboard_card(ui: &mut Ui, tokens: &Tokens, title: &str, add: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    Frame::NONE
        .fill(tokens.card)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(width - 28.0);
            ui.label(
                RichText::new(title)
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
            ui.add_space(10.0);
            add(ui);
        });
}

fn dashboard_stat(
    ui: &mut Ui,
    tokens: &Tokens,
    width: f32,
    label: &str,
    value: usize,
    color: Color32,
) -> bool {
    let inner = Frame::NONE
        .fill(tokens.card)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(width - 28.0);
            ui.set_min_height(58.0);
            ui.label(
                RichText::new(value.to_string())
                    .font(fonts::semibold(24.0))
                    .color(color),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(label)
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
            );
        });
    let response = ui.interact(
        inner.response.rect,
        ui.make_persistent_id(("dashboard-stat", label)),
        Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = response.on_hover_text(format!("View {label}"));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("View {label}"))
    });
    response.clicked()
}

fn dashboard_bar(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    count: usize,
    max: usize,
    color: Color32,
    salt: &str,
) -> bool {
    let inner = ui
        .scope(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(label)
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(count.to_string())
                            .font(fonts::medium(11.0))
                            .color(tokens.text_faint),
                    );
                });
            });
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(3), tokens.panel_alt);
            let ratio = (count as f32 / max as f32).clamp(0.0, 1.0);
            if ratio > 0.0 {
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, egui::vec2(rect.width() * ratio, rect.height())),
                    CornerRadius::same(3),
                    color,
                );
            }
            ui.add_space(8.0);
        })
        .response;
    let response = ui.interact(
        inner.rect,
        ui.make_persistent_id(("dashboard-bar", salt, label)),
        Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = response.on_hover_text(format!("View {count} tasks"));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("View {label}"))
    });
    response.clicked()
}

/// One visible row of the Docs hub tree.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DocTreeRow {
    id: String,
    title: String,
    favorite: bool,
    depth: usize,
    has_children: bool,
}

/// Flattens Docs into root-first tree order. Unknown parents and cycles fall
/// back to roots so every page stays reachable, and pages under a collapsed
/// parent are omitted from `out` while still counting as visited.
fn doc_tree_rows(
    docs: &[(String, String, bool, Option<String>)],
    collapsed: &HashSet<String>,
) -> Vec<DocTreeRow> {
    fn walk(
        docs: &[(String, String, bool, Option<String>)],
        parent: &str,
        depth: usize,
        collapsed: &HashSet<String>,
        visible: bool,
        visited: &mut HashSet<String>,
        out: &mut Vec<DocTreeRow>,
    ) {
        let mut children: Vec<&(String, String, bool, Option<String>)> = docs
            .iter()
            .filter(|(id, _, _, doc_parent)| {
                !visited.contains(id) && doc_parent.as_deref() == Some(parent)
            })
            .collect();
        children.sort_by_key(|(_, title, _, _)| title.to_lowercase());
        for (id, title, favorite, _) in children {
            if !visited.insert(id.clone()) {
                continue;
            }
            let has_children = docs
                .iter()
                .any(|(_, _, _, doc_parent)| doc_parent.as_deref() == Some(id.as_str()));
            if visible {
                out.push(DocTreeRow {
                    id: id.clone(),
                    title: title.clone(),
                    favorite: *favorite,
                    depth,
                    has_children,
                });
            }
            walk(
                docs,
                id,
                depth + 1,
                collapsed,
                visible && !collapsed.contains(id),
                visited,
                out,
            );
        }
    }

    let known: HashSet<&str> = docs.iter().map(|(id, _, _, _)| id.as_str()).collect();
    let mut roots: Vec<&(String, String, bool, Option<String>)> = docs
        .iter()
        .filter(|(id, _, _, parent)| {
            parent
                .as_deref()
                .is_none_or(|parent| parent == id || !known.contains(parent))
        })
        .collect();
    roots.sort_by_key(|(_, title, _, _)| title.to_lowercase());

    let mut out = Vec::new();
    let mut visited = HashSet::new();
    let walk_root = |root: &(String, String, bool, Option<String>),
                     visited: &mut HashSet<String>,
                     out: &mut Vec<DocTreeRow>| {
        let (id, title, favorite, _) = root;
        if !visited.insert(id.clone()) {
            return;
        }
        let has_children = docs
            .iter()
            .any(|(_, _, _, doc_parent)| doc_parent.as_deref() == Some(id.as_str()));
        out.push(DocTreeRow {
            id: id.clone(),
            title: title.clone(),
            favorite: *favorite,
            depth: 0,
            has_children,
        });
        walk(
            docs,
            id,
            1,
            collapsed,
            !collapsed.contains(id),
            visited,
            out,
        );
    };
    for root in roots {
        walk_root(root, &mut visited, &mut out);
    }
    // A page can be unreachable when its parent chain forms a cycle without a
    // root. Show it at the top level instead of dropping it.
    let mut leftovers: Vec<&(String, String, bool, Option<String>)> = docs
        .iter()
        .filter(|(id, _, _, _)| !visited.contains(id))
        .collect();
    leftovers.sort_by_key(|(_, title, _, _)| title.to_lowercase());
    for root in leftovers {
        walk_root(root, &mut visited, &mut out);
    }
    out
}

fn home_card(
    ui: &mut Ui,
    tokens: &Tokens,
    width: f32,
    height: f32,
    title: &str,
    add: impl FnOnce(&mut Ui),
) {
    Frame::NONE
        .fill(if tokens.dark {
            Color32::from_rgb(21, 21, 21)
        } else {
            Color32::WHITE
        })
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(width - 32.0);
            ui.set_min_height(height - 32.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(title)
                        .font(fonts::semibold(14.0))
                        .color(tokens.text),
                );
                ui.add_space(10.0);
                add(ui);
            });
        });
}

fn home_icon(ui: &mut Ui, tokens: &Tokens, icon: Icon, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    widgets::paint_icon(
        ui.painter(),
        rect,
        icon,
        tokens.text_faint,
        Color32::TRANSPARENT,
    );
}

fn home_empty_state(ui: &mut Ui, tokens: &Tokens, icon: Icon, text: &str) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        home_icon(ui, tokens, icon, 36.0);
        ui.add_space(10.0);
        ui.label(
            RichText::new(text)
                .font(fonts::regular(12.0))
                .color(tokens.text_muted),
        );
    });
}

struct ListGroup<'a> {
    /// Stable identity for collapse and inline-add state. The label is display
    /// text and can repeat (for example a deleted type falls back to "Task").
    key: String,
    label: String,
    tasks: Vec<&'a Task>,
    color: Color32,
    filled: bool,
    icon: Option<Icon>,
    avatar: Option<String>,
    status: Option<Status>,
    value: GroupValue,
}

#[derive(Clone, Debug)]
enum GroupValue {
    None,
    Status(String),
    TaskType(String),
    Priority(Priority),
    Assignee(Option<String>),
    Due(String),
    Tag(Option<String>),
    Field(String, String),
}

struct TaskTypeGroup<'a, 'b> {
    key: String,
    label: String,
    definition: Option<&'b TaskTypeDef>,
    tasks: Vec<&'a Task>,
}

/// Splits the visible tasks into workspace task types in catalogue order. Tasks
/// whose type id is no longer in the catalogue share a muted fallback group.
fn task_type_groups<'a, 'b>(
    visible: &'a [Task],
    task_types: &'b [TaskTypeDef],
) -> Vec<TaskTypeGroup<'a, 'b>> {
    let mut groups: Vec<TaskTypeGroup<'a, 'b>> = task_types
        .iter()
        .map(|definition| TaskTypeGroup {
            key: format!("task_type:{}", definition.id.to_lowercase()),
            label: definition.name.clone(),
            definition: Some(definition),
            tasks: visible
                .iter()
                .filter(|task| task.task_type.eq_ignore_ascii_case(&definition.id))
                .collect(),
        })
        .collect();
    let unknown: Vec<&Task> = visible
        .iter()
        .filter(|task| {
            !task_types
                .iter()
                .any(|definition| definition.id.eq_ignore_ascii_case(&task.task_type))
        })
        .collect();
    if !unknown.is_empty() {
        groups.push(TaskTypeGroup {
            key: "task_type:__unknown".to_owned(),
            label: "Task".to_owned(),
            definition: None,
            tasks: unknown,
        });
    }
    groups
}

/// Applies the view's empty-group preference and descending order.
fn finish_groups<T>(
    groups: &mut Vec<T>,
    show_empty_groups: bool,
    descending: bool,
    is_empty: impl Fn(&T) -> bool,
) {
    if !show_empty_groups {
        groups.retain(|group| !is_empty(group));
    }
    if descending {
        groups.reverse();
    }
}

struct GroupAddState {
    group: String,
    draft: String,
    focus: bool,
}

struct BoardAddState {
    status: String,
    draft: String,
    focus: bool,
}

struct InboxItem {
    key: String,
    title: String,
    list: String,
    entry: maham_engine::ActivityEntry,
    /// Whether the comment behind this entry mentions the current person.
    mentions_me: bool,
}

/// Empty state shown when the master in-app notification switch is off.
fn inbox_notifications_off(ui: &mut Ui, tokens: &Tokens, settings: &mut SettingsPage) {
    ui.add_space(60.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(46.0, 46.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(12), tokens.panel_alt);
        widgets::paint_icon(
            ui.painter(),
            rect.shrink(12.0),
            Icon::Bell,
            tokens.text_faint,
            tokens.panel_alt,
        );
        ui.add_space(12.0);
        ui.label(
            RichText::new("In-app notifications are off")
                .font(fonts::regular(13.0))
                .color(tokens.text_muted),
        );
        ui.label(
            RichText::new("Turn them on to collect task changes and comments in the Inbox.")
                .font(fonts::regular(11.5))
                .color(tokens.text_faint),
        );
        ui.add_space(12.0);
        if widgets::button(
            ui,
            tokens,
            "Open notification settings",
            ButtonStyle::Secondary,
            false,
        )
        .clicked()
        {
            settings.open();
        }
    });
}

/// Builds the Inbox feed that the notification preferences currently allow.
fn collect_inbox_items(
    tasks: &[Task],
    person: Option<&str>,
    prefs: &Preferences,
) -> Vec<InboxItem> {
    if !prefs.notify_inapp {
        return Vec::new();
    }
    let mut items = Vec::new();
    for task in tasks {
        // Activity entries record root comments only. Pair the newest entries
        // with the newest root comments so deleted or hand-written comments do
        // not shift a mention onto the wrong row.
        let root_comments: Vec<_> = task
            .comments
            .iter()
            .filter(|comment| comment.parent.is_none())
            .collect();
        let comment_entries: Vec<usize> = task
            .activity
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.kind == "comment")
            .map(|(index, _)| index)
            .collect();
        let paired = comment_entries.len().min(root_comments.len());
        let mut mentions_by_activity = vec![false; task.activity.len()];
        for (entry_index, comment) in comment_entries[comment_entries.len() - paired..]
            .iter()
            .zip(&root_comments[root_comments.len() - paired..])
        {
            mentions_by_activity[*entry_index] =
                person.is_some_and(|person| mentions_person(&comment.body, person));
        }

        for (index, entry) in task.activity.iter().enumerate() {
            let mentions_me = mentions_by_activity[index];
            if prefs.inbox_event_visible(&entry.kind, mentions_me) {
                items.push(InboxItem {
                    key: task.key(),
                    title: task.title.clone(),
                    list: task
                        .list
                        .as_deref()
                        .map(maham_engine::list_name)
                        .unwrap_or("Inbox")
                        .to_owned(),
                    entry: entry.clone(),
                    mentions_me,
                });
            }
        }
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.entry.created_at));
    items
}

/// Case-insensitive `@` mention check for a person's full name or first name.
fn mentions_person(body: &str, person: &str) -> bool {
    let name = person.trim().to_lowercase();
    if name.is_empty() {
        return false;
    }
    let body = body.to_lowercase();
    let mut names = vec![name.clone()];
    if let Some(first) = name.split_whitespace().next() {
        if first != name && first.chars().count() >= 2 {
            names.push(first.to_owned());
        }
    }
    names.iter().any(|name| {
        let needle = format!("@{name}");
        body.match_indices(&needle).any(|(index, _)| {
            body[index + needle.len()..]
                .chars()
                .next()
                .is_none_or(|next| !next.is_alphanumeric() && next != '_')
        })
    })
}

fn due_date_for_bucket(label: &str, today: NaiveDate) -> Option<NaiveDate> {
    let week_end =
        today + chrono::Duration::days((6 - today.weekday().num_days_from_sunday()) as i64);
    match label {
        "Overdue" => Some(today - chrono::Duration::days(1)),
        "Today" => Some(today),
        "Tomorrow" => Some(today + chrono::Duration::days(1)),
        "This week" => Some(if week_end <= today {
            today + chrono::Duration::days(1)
        } else {
            week_end
        }),
        "Next week" => Some(week_end + chrono::Duration::days(3)),
        "Later" => Some(today + chrono::Duration::days(14)),
        _ => None,
    }
}

fn due_bucket(task: &Task, today: NaiveDate) -> usize {
    let Some(due) = task.due_date else {
        return 6;
    };
    if due < today {
        return 0;
    }
    if due == today {
        return 1;
    }
    if due == today + chrono::Duration::days(1) {
        return 2;
    }
    let week_end =
        today + chrono::Duration::days((6 - today.weekday().num_days_from_sunday()) as i64);
    if due <= week_end {
        return 3;
    }
    if due <= week_end + chrono::Duration::days(7) {
        return 4;
    }
    5
}

fn search_kind_label(kind: SearchKind, count: usize) -> &'static str {
    match (kind, count) {
        (SearchKind::Task, 1) => "Task",
        (SearchKind::Task, _) => "Tasks",
        (SearchKind::Doc, 1) => "Doc",
        (SearchKind::Doc, _) => "Docs",
        (SearchKind::List, 1) => "List",
        (SearchKind::List, _) => "Lists",
        (SearchKind::Space, 1) => "Space",
        (SearchKind::Space, _) => "Spaces",
        (SearchKind::Goal, 1) => "Goal",
        (SearchKind::Goal, _) => "Goals",
        (SearchKind::Whiteboard, 1) => "Whiteboard",
        (SearchKind::Whiteboard, _) => "Whiteboards",
    }
}

fn search_kind_color(kind: SearchKind, tokens: &Tokens) -> Color32 {
    match kind {
        SearchKind::Task => tokens.accent,
        SearchKind::Doc => tokens.info,
        SearchKind::List => Color32::from_rgb(168, 85, 247),
        SearchKind::Space => Color32::from_rgb(249, 115, 22),
        SearchKind::Goal => tokens.success,
        SearchKind::Whiteboard => Color32::from_rgb(20, 184, 166),
    }
}

fn search_kind_icon(kind: SearchKind) -> Icon {
    match kind {
        SearchKind::Task => Icon::Circle,
        SearchKind::Doc => Icon::Doc,
        SearchKind::List => Icon::List,
        SearchKind::Space => Icon::Folder,
        SearchKind::Goal => Icon::Trophy,
        SearchKind::Whiteboard => Icon::Board,
    }
}

fn person_initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|word| word.chars().next());
    let second = words.next().and_then(|word| word.chars().next());
    match (first, second) {
        (Some(first), Some(second)) => {
            format!("{}{}", first.to_uppercase(), second.to_uppercase())
        }
        (Some(first), None) => first.to_uppercase().to_string(),
        _ => "?".to_owned(),
    }
}

fn truncate_text(text: &str, limit: usize) -> String {
    let mut chars: Vec<char> = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        chars.push('…');
    }
    chars.iter().collect()
}

fn filter_key(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "all",
        Filter::Today => "today",
        Filter::Todo => "todo",
        Filter::InProgress => "in_progress",
        Filter::Done => "done",
    }
}

fn filter_from_key(key: &str) -> Filter {
    match key {
        "today" => Filter::Today,
        "todo" => Filter::Todo,
        "in_progress" => Filter::InProgress,
        "done" => Filter::Done,
        _ => Filter::All,
    }
}

fn due_filter_key(filter: DueFilter) -> String {
    match filter {
        DueFilter::Today => "today",
        DueFilter::Overdue => "overdue",
        DueFilter::ThisWeek => "this_week",
        DueFilter::NoDate => "no_date",
    }
    .to_owned()
}

fn due_filter_from_key(key: &str) -> Option<DueFilter> {
    match key {
        "today" => Some(DueFilter::Today),
        "overdue" => Some(DueFilter::Overdue),
        "this_week" => Some(DueFilter::ThisWeek),
        "no_date" => Some(DueFilter::NoDate),
        _ => None,
    }
}

fn calculation_label(calculation: &str) -> &'static str {
    match calculation {
        "count" => "Count",
        "filled" => "Filled",
        "empty" => "Empty",
        "sum" => "Sum",
        "average" => "Average",
        "min" => "Min",
        "max" => "Max",
        _ => "Calculate",
    }
}

fn column_value_empty(task: &Task, column: &str) -> bool {
    match column {
        "comments" => task.comments.is_empty(),
        "assignee" => task.assignees.is_empty(),
        "watchers" => task.watchers.is_empty(),
        "due_date" => task.due_date.is_none(),
        "tags" => task.tags.is_empty(),
        "time_estimate" => task.time_estimate.is_none(),
        "tracked_time" => task.tracked_seconds() == 0,
        "status" | "priority" | "list" | "created_at" => false,
        "task_type" => false,
        other => maham_engine::field_id_from_column(other).is_none_or(|id| {
            task.field(id).is_none_or(
                |value| matches!(value, FieldValue::Text(text) if text.trim().is_empty()),
            )
        }),
    }
}

fn column_number(task: &Task, column: &str) -> Option<f64> {
    match column {
        "comments" => Some(task.comments.len() as f64),
        "time_estimate" => task.time_estimate.map(|seconds| seconds as f64),
        "tracked_time" => Some(task.tracked_seconds() as f64),
        other => maham_engine::field_id_from_column(other)
            .and_then(|id| task.field(id))
            .and_then(FieldValue::as_number),
    }
}

fn field_value_label(value: Option<&FieldValue>) -> String {
    match value {
        Some(FieldValue::List(values)) if !values.is_empty() => values.join(", "),
        Some(FieldValue::Text(text)) if !text.trim().is_empty() => text.clone(),
        Some(FieldValue::Number(number)) => {
            if number.fract() == 0.0 {
                format!("{number:.0}")
            } else {
                number.to_string()
            }
        }
        Some(FieldValue::Bool(true)) => "Checked".to_owned(),
        Some(FieldValue::Bool(false)) => "Unchecked".to_owned(),
        _ => "Empty".to_owned(),
    }
}

fn home_card_icon(id: &str) -> Icon {
    match id {
        "recents" => Icon::Clock,
        "agenda" => Icon::Calendar,
        "my_work" => Icon::Layers,
        "assigned" => Icon::UserCheck,
        "docs" => Icon::Doc,
        "goals" => Icon::Trophy,
        "time" => Icon::Clock,
        _ => Icon::Layers,
    }
}

fn home_icon_row(
    ui: &mut Ui,
    tokens: &Tokens,
    title: &str,
    meta: &str,
    icon: Icon,
    color: Color32,
) -> bool {
    let width = ui.available_width();
    let (row, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if response.hovered() {
        ui.painter()
            .rect_filled(row, CornerRadius::same(5), tokens.panel_hover);
    }
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(row.left() + 10.0, row.center().y),
            egui::vec2(14.0, 14.0),
        ),
        icon,
        color,
        Color32::TRANSPARENT,
    );
    let title_pos = egui::pos2(row.left() + 24.0, row.center().y);
    let galley = ui
        .painter()
        .layout_no_wrap(title.to_owned(), fonts::regular(12.5), tokens.text);
    ui.painter().galley(
        egui::pos2(title_pos.x, row.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    if !meta.is_empty() {
        ui.painter().text(
            egui::pos2(row.right() - 4.0, row.center().y),
            Align2::RIGHT_CENTER,
            meta,
            fonts::regular(10.5),
            tokens.text_faint,
        );
    }
    response.clicked()
}

fn home_goal_row(ui: &mut Ui, tokens: &Tokens, name: &str, progress: f32) -> bool {
    let width = ui.available_width();
    let (row, response) = ui.allocate_exact_size(egui::vec2(width, 44.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if response.hovered() {
        ui.painter()
            .rect_filled(row, CornerRadius::same(5), tokens.panel_hover);
    }
    ui.painter().text(
        egui::pos2(row.left() + 4.0, row.top() + 10.0),
        Align2::LEFT_CENTER,
        name,
        fonts::regular(12.5),
        tokens.text,
    );
    ui.painter().text(
        egui::pos2(row.right() - 4.0, row.top() + 10.0),
        Align2::RIGHT_CENTER,
        format!("{}%", (progress * 100.0).round() as i32),
        fonts::medium(10.5),
        tokens.text_muted,
    );
    let bar = Rect::from_min_size(
        egui::pos2(row.left() + 4.0, row.bottom() - 12.0),
        egui::vec2((row.width() - 8.0).max(10.0), 5.0),
    );
    ui.painter()
        .rect_filled(bar, CornerRadius::same(2), tokens.panel_hover);
    ui.painter().rect_filled(
        Rect::from_min_size(
            bar.min,
            egui::vec2(bar.width() * progress.clamp(0.0, 1.0), 5.0),
        ),
        CornerRadius::same(2),
        tokens.accent,
    );
    response.clicked()
}

fn home_task_row(
    ui: &mut Ui,
    tokens: &Tokens,
    index: usize,
    title: &str,
    status: &Color32,
    list: &str,
) -> bool {
    let width = ui.available_width();
    let (row, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if response.hovered() {
        ui.painter()
            .rect_filled(row, CornerRadius::same(5), tokens.panel_hover);
    }
    ui.painter()
        .circle_filled(egui::pos2(row.left() + 12.0, row.center().y), 5.0, *status);
    let title_pos = egui::pos2(row.left() + 24.0, row.center().y);
    let galley = ui
        .painter()
        .layout_no_wrap(title.to_owned(), fonts::regular(12.5), tokens.text);
    let title_width = galley.size().x;
    ui.painter().galley(
        egui::pos2(title_pos.x, row.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    if !list.is_empty() {
        ui.painter().text(
            egui::pos2(title_pos.x + title_width + 6.0, row.center().y),
            Align2::LEFT_CENTER,
            format!("in {list}"),
            fonts::regular(10.5),
            tokens.text_faint,
        );
    }
    let _ = index;
    response.clicked()
}

fn home_provider_row(ui: &mut Ui, tokens: &Tokens, provider: &str) -> bool {
    let (row, response) = ui.allocate_exact_size(egui::vec2(280.0, 32.0), Sense::click());
    ui.painter().rect(
        row,
        CornerRadius::same(6),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        egui::pos2(row.left() + 10.0, row.center().y),
        Align2::LEFT_CENTER,
        provider,
        fonts::regular(12.0),
        tokens.text,
    );
    ui.painter().text(
        egui::pos2(row.right() - 10.0, row.center().y),
        Align2::RIGHT_CENTER,
        "Connect",
        fonts::regular(11.0),
        tokens.text_muted,
    );
    response.clicked()
}

fn filter_field_item(ui: &mut Ui, tokens: &Tokens, icon: Icon, label: &str) -> bool {
    let (row, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Add filter: {label}"))
    });
    if response.hovered() {
        ui.painter()
            .rect_filled(row, CornerRadius::same(5), tokens.panel_hover);
    }
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(row.left() + 12.0, row.center().y),
            egui::vec2(14.0, 14.0),
        ),
        icon,
        tokens.text_muted,
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        egui::pos2(row.left() + 30.0, row.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(12.0),
        tokens.text,
    );
    response.clicked()
}

struct TaskTreeRow<'a> {
    task: &'a Task,
    depth: usize,
    children: usize,
    collapsed: bool,
}

/// Flattens visible tasks into parent-then-children order. Tasks whose parent
/// is filtered out are promoted to roots so they never disappear.
fn task_tree_rows<'a>(
    tasks: &[&'a Task],
    collapsed: &HashSet<String>,
    enabled: bool,
) -> Vec<TaskTreeRow<'a>> {
    let keys: HashSet<String> = tasks.iter().map(|task| task.key()).collect();
    let roots: Vec<&'a Task> = tasks
        .iter()
        .copied()
        .filter(|task| {
            task.parent
                .as_deref()
                .is_none_or(|parent| !keys.contains(parent))
        })
        .collect();
    task_tree_rows_for(tasks, &roots, collapsed, enabled)
}

/// Flattens `roots` and their descendants. Children are looked up from the
/// full `tasks` slice so a grouped list can keep subtasks under their parent
/// even when a child has a different status than the parent.
fn task_tree_rows_for<'a>(
    tasks: &[&'a Task],
    roots: &[&'a Task],
    collapsed: &HashSet<String>,
    enabled: bool,
) -> Vec<TaskTreeRow<'a>> {
    if !enabled {
        return roots
            .iter()
            .map(|task| TaskTreeRow {
                task,
                depth: 0,
                children: 0,
                collapsed: false,
            })
            .collect();
    }

    let keys: HashSet<String> = tasks.iter().map(|task| task.key()).collect();
    let mut children: HashMap<String, Vec<&'a Task>> = HashMap::new();
    for task in tasks {
        if let Some(parent) = task.parent.as_deref() {
            if keys.contains(parent) {
                children.entry(parent.to_owned()).or_default().push(task);
            }
        }
    }

    fn walk<'a>(
        task: &'a Task,
        depth: usize,
        children: &HashMap<String, Vec<&'a Task>>,
        collapsed: &HashSet<String>,
        out: &mut Vec<TaskTreeRow<'a>>,
    ) {
        let kids = children.get(&task.key());
        let count = kids.map_or(0, Vec::len);
        let is_collapsed = collapsed.contains(&task.key());
        out.push(TaskTreeRow {
            task,
            depth,
            children: count,
            collapsed: is_collapsed,
        });
        if !is_collapsed {
            if let Some(kids) = kids {
                for child in kids {
                    walk(child, depth + 1, children, collapsed, out);
                }
            }
        }
    }

    let mut out = Vec::new();
    for task in roots {
        walk(task, 0, &children, collapsed, &mut out);
    }
    out
}

fn rail_item(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    active: bool,
    badge: Option<usize>,
) -> egui::Response {
    rail_item_sized(ui, tokens, icon, label, active, badge, 62.0)
}

fn rail_item_sized(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    active: bool,
    badge: Option<usize>,
    height: f32,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    let hovered = ui.rect_contains_pointer(rect);
    let icon_center = egui::pos2(rect.center().x, rect.top() + height * 0.4);
    let color = rail_color(label);
    if active {
        let mut glow = egui::Mesh::default();
        glow.colored_vertex(icon_center, Tokens::with_alpha(color, 48));
        let segments = 32;
        for index in 0..segments {
            let angle = index as f32 / segments as f32 * std::f32::consts::TAU;
            glow.colored_vertex(
                icon_center + egui::vec2(angle.cos(), angle.sin()) * 21.0,
                Color32::TRANSPARENT,
            );
        }
        for index in 1..=segments {
            let next = if index == segments { 1 } else { index + 1 };
            glow.add_triangle(0, index, next);
        }
        ui.painter().add(egui::Shape::mesh(glow));
    } else if hovered {
        ui.painter()
            .circle_filled(icon_center, 17.0, tokens.panel_alt);
    }
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(icon_center, egui::vec2(20.0, 20.0)),
        icon,
        if active {
            Color32::WHITE
        } else if hovered {
            tokens.text
        } else {
            tokens.text.gamma_multiply(0.88)
        },
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        egui::pos2(rect.center().x, rect.bottom() - 11.0),
        Align2::CENTER_CENTER,
        label,
        fonts::regular(10.0),
        if active {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    if let Some(count) = badge.filter(|count| *count > 0) {
        let badge_rect = Rect::from_min_size(
            egui::pos2(icon_center.x + 1.0, icon_center.y - 19.0),
            egui::vec2(24.0, 16.0),
        );
        ui.painter()
            .rect_filled(badge_rect, CornerRadius::same(8), tokens.badge);
        ui.painter().text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            if count > 99 {
                "99+".to_owned()
            } else {
                count.to_string()
            },
            fonts::semibold(9.5),
            Color32::WHITE,
        );
    }
    response.on_hover_text(label)
}

/// The six-pixel window footer ClickUp draws under every panel.
fn paint_status_bar(ctx: &egui::Context, tokens: &Tokens) {
    let rect = ctx.content_rect();
    let bar = Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 7.0), rect.max);
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::unique("window-status-bar"),
    ));
    painter.rect_filled(bar, CornerRadius::ZERO, tokens.bg);
    painter.hline(bar.x_range(), bar.top(), Stroke::new(1.0, tokens.border));
}

fn rail_color(label: &str) -> Color32 {
    match label {
        "Home" => Color32::from_rgb(228, 91, 255),
        "Spaces" => Color32::from_rgb(110, 155, 255),
        "Docs" => Color32::from_rgb(242, 201, 76),
        "Dashboard" => Color32::from_rgb(76, 209, 160),
        "Goals" => Color32::from_rgb(249, 217, 0),
        "Labs" => Color32::from_rgb(76, 209, 160),
        "Install" => Color32::from_rgb(110, 155, 255),
        _ => Color32::from_rgb(180, 180, 180),
    }
}

/// The "All Tasks · workspace" row ClickUp places at the top of the Spaces
/// tree. The workspace name is a quiet suffix on the same line.
fn sidebar_workspace_row(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    scope: &str,
    selected: bool,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(0.0);
        let width = (ui.available_width() - 17.0).max(80.0);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, SIDEBAR_ROW_HEIGHT), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                selected,
                format!("{label} - {scope}"),
            )
        });
        let hovered = ui.rect_contains_pointer(rect);
        if selected || hovered {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(6), sidebar_hover_fill(tokens));
        }
        let tile = Rect::from_center_size(
            egui::pos2(rect.left() + 31.0, rect.center().y),
            egui::vec2(20.0, 20.0),
        );
        ui.painter().rect(
            tile,
            CornerRadius::same(5),
            tokens.panel_alt,
            Stroke::new(1.0, tokens.border_strong),
            egui::StrokeKind::Inside,
        );
        widgets::paint_icon(
            ui.painter(),
            tile.shrink(3.0),
            Icon::Sparkles,
            if selected {
                tokens.text
            } else {
                tokens.text_muted
            },
            Color32::TRANSPARENT,
        );
        let label_galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            fonts::regular(14.0),
            if selected {
                tokens.text
            } else {
                tokens.text_muted
            },
        );
        let label_left = rect.left() + 51.0;
        ui.painter().galley(
            egui::pos2(label_left, rect.center().y - label_galley.size().y / 2.0),
            label_galley.clone(),
            tokens.text,
        );
        let suffix_galley = ui.painter().layout_no_wrap(
            format!(" - {scope}"),
            fonts::regular(13.0),
            tokens.text_faint,
        );
        ui.painter().with_clip_rect(rect).galley(
            egui::pos2(
                label_left + label_galley.size().x + 4.0,
                rect.center().y - suffix_galley.size().y / 2.0,
            ),
            suffix_galley,
            tokens.text_faint,
        );
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

struct SpaceInput<'a> {
    hint: &'a str,
    id: &'a str,
    label: &'a str,
    width: f32,
    char_limit: usize,
    focus: bool,
}

/// A 36 px ClickUp-style text field for the Create Space dialog.
fn space_editor_input(
    ui: &mut Ui,
    tokens: &Tokens,
    text: &mut String,
    config: SpaceInput<'_>,
) -> egui::Response {
    let id = ui.make_persistent_id(config.id);
    let focused = ui.memory(|memory| memory.has_focus(id));
    let frame = Frame::NONE
        .fill(tokens.card)
        .stroke(Stroke::new(
            1.0,
            if focused {
                tokens.accent
            } else {
                tokens.border_strong
            },
        ))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin {
            left: 10,
            right: 10,
            top: 9,
            bottom: 9,
        });
    let response = frame
        .show(ui, |ui| {
            ui.set_width(config.width - 20.0);
            ui.spacing_mut().interact_size.y = 18.0;
            ui.add(
                egui::TextEdit::singleline(text)
                    .font(fonts::regular(14.0))
                    .text_color(tokens.text)
                    .hint_text(
                        RichText::new(config.hint)
                            .font(fonts::regular(14.0))
                            .color(tokens.text_faint),
                    )
                    .frame(Frame::NONE)
                    .margin(Margin::ZERO)
                    .desired_width(f32::INFINITY)
                    .char_limit(config.char_limit)
                    .id(id),
            )
            .accessible_name(config.label)
        })
        .inner;
    if config.focus {
        response.request_focus();
    }
    response
}

fn sidebar_hover_fill(tokens: &Tokens) -> Color32 {
    if tokens.dark {
        Color32::from_white_alpha(18)
    } else {
        Color32::from_black_alpha(15)
    }
}

/// The workspace-level "All Tasks - workspace" row at the top of the Spaces
/// sidebar. ClickUp boxes the hierarchy glyph in a subtle bordered tile.
fn spaces_all_tasks_row(
    ui: &mut Ui,
    tokens: &Tokens,
    workspace: &str,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, SIDEBAR_ROW_HEIGHT), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            selected,
            format!("All Tasks · {workspace}"),
        )
    });
    let hovered = ui.rect_contains_pointer(rect);
    if selected || hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), sidebar_hover_fill(tokens));
    }
    let tile = Rect::from_center_size(
        egui::pos2(rect.left() + 31.0, rect.center().y),
        egui::vec2(20.0, 20.0),
    );
    ui.painter().rect(
        tile,
        CornerRadius::same(5),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border_strong),
        egui::StrokeKind::Inside,
    );
    widgets::paint_icon(
        ui.painter(),
        tile.shrink(3.0),
        Icon::Sparkles,
        if selected {
            tokens.text
        } else {
            tokens.text_muted
        },
        Color32::TRANSPARENT,
    );
    let text_left = rect.left() + 51.0;
    let title =
        ui.painter()
            .layout_no_wrap("All Tasks".to_owned(), fonts::regular(14.0), tokens.text);
    let suffix = ui.painter().layout_no_wrap(
        format!(" - {workspace}"),
        fonts::regular(13.0),
        tokens.text_faint,
    );
    let clip = Rect::from_min_max(
        egui::pos2(text_left, rect.top()),
        egui::pos2(rect.right() - 8.0, rect.bottom()),
    );
    ui.painter().with_clip_rect(clip).galley(
        egui::pos2(text_left, rect.center().y - title.size().y / 2.0),
        title.clone(),
        tokens.text,
    );
    ui.painter().with_clip_rect(clip).galley(
        egui::pos2(
            text_left + title.size().x + 3.0,
            rect.center().y - suffix.size().y / 2.0,
        ),
        suffix,
        tokens.text_faint,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TreeRowKind {
    Space,
    Folder,
}

struct SidebarSpaceRow {
    response: egui::Response,
    toggle: egui::Response,
    more: egui::Response,
    add: egui::Response,
}

/// A ClickUp-style space row: disclosure chevron, coloured folder glyph, and
/// hover-only add / overflow actions on the right.
fn sidebar_space_row(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    kind: TreeRowKind,
    selected: bool,
    collapsed: bool,
) -> SidebarSpaceRow {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, SIDEBAR_ROW_HEIGHT), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let hovered = ui.rect_contains_pointer(rect);
    if selected || hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), sidebar_hover_fill(tokens));
    }

    let toggle_rect = Rect::from_min_size(
        egui::pos2(rect.left(), rect.top()),
        egui::vec2(16.0, SIDEBAR_ROW_HEIGHT),
    );
    let toggle = ui.interact(
        toggle_rect,
        ui.scope_id().with(("sidebar-space-toggle", label)),
        Sense::click(),
    );
    toggle.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            if collapsed {
                format!("Expand {label}")
            } else {
                format!("Collapse {label}")
            },
        )
    });
    if collapsed || hovered {
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(toggle_rect.center(), egui::vec2(12.0, 12.0)),
            if collapsed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            },
            tokens.text_faint,
            Color32::TRANSPARENT,
        );
    }

    let icon_center = egui::pos2(
        rect.left()
            + if matches!(kind, TreeRowKind::Space) {
                16.0
            } else {
                14.0
            },
        rect.center().y,
    );
    let text_left = match kind {
        TreeRowKind::Space => {
            // ClickUp gives every Space a solid colour tile with its initial.
            let tile = Rect::from_center_size(icon_center, egui::vec2(20.0, 20.0));
            ui.painter()
                .rect_filled(tile, CornerRadius::same(4), list_color(label));
            ui.painter().text(
                tile.center(),
                Align2::CENTER_CENTER,
                label
                    .chars()
                    .find(|ch| ch.is_alphanumeric())
                    .map(|ch| ch.to_uppercase().to_string())
                    .unwrap_or_else(|| "S".to_owned()),
                fonts::semibold(11.0),
                Color32::WHITE,
            );
            rect.left() + 34.0
        }
        TreeRowKind::Folder => {
            // A quiet indent guide and folder glyph, like the ClickUp hierarchy.
            ui.painter().vline(
                rect.left() + 17.0,
                rect.top()..=rect.bottom(),
                Stroke::new(1.0, tokens.border),
            );
            widgets::paint_icon(
                ui.painter(),
                Rect::from_center_size(icon_center, egui::vec2(15.0, 15.0)),
                Icon::FolderSymlink,
                if selected {
                    tokens.text
                } else {
                    tokens.text_faint
                },
                Color32::TRANSPARENT,
            );
            rect.left() + 30.0
        }
    };
    let text_right = rect.right() - if hovered { 56.0 } else { 8.0 };
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        if selected {
            fonts::semibold(14.0)
        } else {
            fonts::regular(14.0)
        },
        if selected {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    ui.painter()
        .with_clip_rect(Rect::from_min_max(
            egui::pos2(text_left, rect.top()),
            egui::pos2(text_right, rect.bottom()),
        ))
        .galley(
            egui::pos2(text_left, rect.center().y - galley.size().y / 2.0),
            galley,
            tokens.text,
        );

    let action_size = 20.0;
    let more_rect = Rect::from_center_size(
        egui::pos2(rect.right() - 36.0, rect.center().y),
        egui::vec2(action_size, action_size),
    );
    let add_rect = Rect::from_center_size(
        egui::pos2(rect.right() - 14.0, rect.center().y),
        egui::vec2(action_size, action_size),
    );
    let more = ui.interact(
        more_rect,
        ui.scope_id().with(("sidebar-space-more", label)),
        Sense::click(),
    );
    more.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Actions for {label}"))
    });
    let add = ui.interact(
        add_rect,
        ui.scope_id().with(("sidebar-space-add", label)),
        Sense::click(),
    );
    add.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Add list to {label}"))
    });
    if hovered || selected {
        let action_color = tokens.text_muted;
        if more.hovered() {
            ui.painter()
                .rect_filled(more_rect, CornerRadius::same(4), tokens.panel_hover);
        }
        if add.hovered() {
            ui.painter()
                .rect_filled(add_rect, CornerRadius::same(4), tokens.panel_hover);
        }
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(more_rect.center(), egui::vec2(14.0, 14.0)),
            Icon::Ellipsis,
            if more.hovered() {
                tokens.text
            } else {
                action_color
            },
            Color32::TRANSPARENT,
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(add_rect.center(), egui::vec2(13.0, 13.0)),
            Icon::Plus,
            if add.hovered() {
                tokens.text
            } else {
                action_color
            },
            Color32::TRANSPARENT,
        );
    }

    SidebarSpaceRow {
        response: response.on_hover_cursor(egui::CursorIcon::PointingHand),
        toggle: toggle.on_hover_cursor(egui::CursorIcon::PointingHand),
        more: more.on_hover_cursor(egui::CursorIcon::PointingHand),
        add: add.on_hover_cursor(egui::CursorIcon::PointingHand),
    }
}

fn sidebar_indented_space_row(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    kind: TreeRowKind,
    selected: bool,
    collapsed: bool,
    indent: f32,
) -> SidebarSpaceRow {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(indent + 8.0);
        let width = (ui.available_width() - 17.0).max(80.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, SIDEBAR_ROW_HEIGHT),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(width);
                sidebar_space_row(ui, tokens, label, kind, selected, collapsed)
            },
        )
        .inner
    })
    .inner
}

/// A muted "＋ New Space"-style row used at the bottom of the space tree.
fn sidebar_add_row(ui: &mut Ui, tokens: &Tokens, label: &str, icon: Icon) -> bool {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, SIDEBAR_ROW_HEIGHT), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let hovered = ui.rect_contains_pointer(rect);
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), tokens.panel_hover);
    }
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 17.0, rect.center().y),
            egui::vec2(13.0, 13.0),
        ),
        icon,
        if hovered {
            tokens.text
        } else {
            tokens.text_faint
        },
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(14.0),
        if hovered {
            tokens.text
        } else {
            tokens.text_faint
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn space_menu(
    ui: &mut Ui,
    tokens: &Tokens,
    space: &str,
    create_list: &mut Option<String>,
    create_folder: &mut Option<String>,
    rename: &mut Option<String>,
    delete: &mut Option<String>,
) {
    if widgets::menu_item(ui, tokens, Icon::List, "New list", MENU_BLUE).clicked() {
        *create_list = Some(space.to_owned());
        ui.close();
    }
    if widgets::menu_item(ui, tokens, Icon::Folder, "New folder", MENU_BLUE).clicked() {
        *create_folder = Some(space.to_owned());
        ui.close();
    }
    widgets::menu_separator(ui, tokens);
    if widgets::menu_item(ui, tokens, Icon::Pencil, "Rename space", tokens.text_muted).clicked() {
        *rename = Some(space.to_owned());
        ui.close();
    }
    if widgets::menu_item(ui, tokens, Icon::Trash, "Delete space", tokens.danger).clicked() {
        *delete = Some(space.to_owned());
        ui.close();
    }
}

fn folder_menu(
    ui: &mut Ui,
    tokens: &Tokens,
    space: &str,
    folder: &str,
    create_list: &mut Option<(String, String)>,
    rename: &mut Option<String>,
    delete: &mut Option<String>,
) {
    if widgets::menu_item(ui, tokens, Icon::List, "New list", MENU_BLUE).clicked() {
        *create_list = Some((space.to_owned(), folder.to_owned()));
        ui.close();
    }
    widgets::menu_separator(ui, tokens);
    if widgets::menu_item(ui, tokens, Icon::Pencil, "Rename folder", tokens.text_muted).clicked() {
        *rename = Some(folder.to_owned());
        ui.close();
    }
    if widgets::menu_item(ui, tokens, Icon::Trash, "Delete folder", tokens.danger).clicked() {
        *delete = Some(folder.to_owned());
        ui.close();
    }
}

fn list_menu(
    ui: &mut Ui,
    tokens: &Tokens,
    key: &str,
    rename: &mut Option<String>,
    delete: &mut Option<String>,
) {
    if widgets::menu_item(ui, tokens, Icon::Pencil, "Rename list", tokens.text_muted).clicked() {
        *rename = Some(key.to_owned());
        ui.close();
    }
    if widgets::menu_item(ui, tokens, Icon::Trash, "Delete list", tokens.danger).clicked() {
        *delete = Some(key.to_owned());
        ui.close();
    }
}

fn sidebar_group_divider(ui: &mut Ui, tokens: &Tokens) {
    ui.add_space(8.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        (rect.left() + 8.0)..=(rect.right() - 8.0),
        rect.center().y,
        Stroke::new(1.0, tokens.border),
    );
    ui.add_space(8.0);
}

fn sidebar_section(ui: &mut Ui, tokens: &Tokens, label: &str, add: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::hover());
    let row = Rect::from_min_size(
        egui::pos2(rect.left() + 8.0, rect.top() + 4.0),
        egui::vec2((rect.width() - 26.0).max(80.0), 24.0),
    );
    ui.painter().text(
        egui::pos2(row.left() + 6.0, row.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::medium(12.0),
        tokens.text_muted,
    );
    let mut clicked = false;
    if add {
        let plus = Rect::from_center_size(
            egui::pos2(row.right() - 14.0, row.center().y),
            egui::vec2(20.0, 20.0),
        );
        let response = ui.interact(
            plus,
            ui.scope_id().with(("sidebar-add", label)),
            Sense::click(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                if label == "Spaces" {
                    "Add space".to_owned()
                } else {
                    format!("Add {label}")
                },
            )
        });
        ui.painter()
            .rect_filled(plus, CornerRadius::same(5), tokens.panel_hover);
        widgets::paint_icon(
            ui.painter(),
            plus.shrink(2.0),
            Icon::Plus,
            if response.hovered() {
                tokens.text
            } else {
                tokens.text_muted
            },
            Color32::TRANSPARENT,
        );
        clicked = response.clicked();
    }
    clicked
}

struct SidebarListRow {
    response: egui::Response,
    more: egui::Response,
    add: egui::Response,
}

/// Starts a sidebar list drag. The drop is handled by a space or folder row.
fn begin_list_drag(ui: &Ui, response: &egui::Response, key: &str) {
    if response.drag_started_by(egui::PointerButton::Primary) {
        egui::DragAndDrop::set_payload(
            ui.ctx(),
            widgets::ListDrag {
                key: key.to_owned(),
            },
        );
    }
}

/// Paints the drop highlight while a list is dragged over a space or folder row
/// and returns the dragged list key when the pointer is released there.
fn space_row_list_drop(ui: &Ui, tokens: &Tokens, response: &egui::Response) -> Option<String> {
    let payload = egui::DragAndDrop::payload::<widgets::ListDrag>(ui.ctx())?;
    if !response.contains_pointer() {
        return None;
    }
    ui.painter().rect_stroke(
        response.rect,
        CornerRadius::same(5),
        Stroke::new(1.0, tokens.accent),
        egui::StrokeKind::Inside,
    );
    if ui.ctx().input(|input| input.pointer.primary_released()) {
        let _ = payload;
        return egui::DragAndDrop::take_payload::<widgets::ListDrag>(ui.ctx())
            .map(|drag| drag.key.clone());
    }
    None
}

/// Paints the drop highlight while a task is dragged over a sidebar list and
/// returns the dragged task key when the pointer is released there. This is the
/// drag-a-task-onto-a-list interaction ClickUp supports.
fn list_row_task_drop(ui: &Ui, tokens: &Tokens, row: &SidebarListRow) -> Option<String> {
    let payload = egui::DragAndDrop::payload::<widgets::BoardDrag>(ui.ctx())?;
    if !row.response.contains_pointer() {
        return None;
    }
    ui.painter().rect_stroke(
        row.response.rect,
        CornerRadius::same(5),
        Stroke::new(1.0, tokens.accent),
        egui::StrokeKind::Inside,
    );
    if ui.ctx().input(|input| input.pointer.primary_released()) {
        let _ = payload;
        return egui::DragAndDrop::take_payload::<widgets::BoardDrag>(ui.ctx())
            .map(|drag| drag.key.clone());
    }
    None
}

fn sidebar_list_row(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    count: usize,
    selected: bool,
    color: Color32,
) -> SidebarListRow {
    sidebar_list_row_at(ui, tokens, label, count, selected, color, 20.0)
}

fn sidebar_list_row_at(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    count: usize,
    selected: bool,
    color: Color32,
    indent: f32,
) -> SidebarListRow {
    let width = (ui.available_width() - indent - 25.0).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(indent + 8.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, SIDEBAR_ROW_HEIGHT),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(width);
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(width, SIDEBAR_ROW_HEIGHT),
                    Sense::click_and_drag(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, selected, label)
                });
                let hovered = ui.rect_contains_pointer(rect);
                if selected || hovered {
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(6),
                        sidebar_hover_fill(tokens),
                    );
                }
                if indent >= 32.0 {
                    ui.painter().vline(
                        rect.left() - 2.0,
                        rect.top()..=rect.bottom(),
                        Stroke::new(1.0, tokens.border),
                    );
                }
                widgets::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        egui::pos2(rect.left() + 14.0, rect.center().y),
                        egui::vec2(16.0, 16.0),
                    ),
                    Icon::List,
                    color,
                    Color32::TRANSPARENT,
                );
                let text_right = rect.right() - 18.0;
                let galley = ui.painter().layout_no_wrap(
                    label.to_owned(),
                    fonts::regular(14.0),
                    if selected {
                        tokens.text
                    } else {
                        tokens.text_muted
                    },
                );
                ui.painter()
                    .with_clip_rect(Rect::from_min_max(
                        egui::pos2(rect.left() + 30.0, rect.top()),
                        egui::pos2(text_right, rect.bottom()),
                    ))
                    .galley(
                        egui::pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0),
                        galley,
                        tokens.text,
                    );
                if count > 0 {
                    ui.painter().text(
                        egui::pos2(rect.right() - 10.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        count.to_string(),
                        fonts::regular(12.0),
                        tokens.text,
                    );
                }

                let action_size = 20.0;
                let more_rect = Rect::from_center_size(
                    egui::pos2(rect.right() - 62.0, rect.center().y),
                    egui::vec2(action_size, action_size),
                );
                let add_rect = Rect::from_center_size(
                    egui::pos2(rect.right() - 38.0, rect.center().y),
                    egui::vec2(action_size, action_size),
                );
                let more = ui.interact(
                    more_rect,
                    ui.scope_id().with(("sidebar-list-more", label)),
                    Sense::click(),
                );
                more.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("List actions for {label}"),
                    )
                });
                let add = ui.interact(
                    add_rect,
                    ui.scope_id().with(("sidebar-list-add", label)),
                    Sense::click(),
                );
                add.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("Add task to {label}"),
                    )
                });
                if hovered || selected {
                    let action_color = tokens.text_muted;
                    if more.hovered() {
                        ui.painter().rect_filled(
                            more_rect,
                            CornerRadius::same(4),
                            tokens.panel_hover,
                        );
                    }
                    if add.hovered() {
                        ui.painter().rect_filled(
                            add_rect,
                            CornerRadius::same(4),
                            tokens.panel_hover,
                        );
                    }
                    widgets::paint_icon(
                        ui.painter(),
                        Rect::from_center_size(more_rect.center(), egui::vec2(14.0, 14.0)),
                        Icon::Ellipsis,
                        if more.hovered() {
                            tokens.text
                        } else {
                            action_color
                        },
                        Color32::TRANSPARENT,
                    );
                    widgets::paint_icon(
                        ui.painter(),
                        Rect::from_center_size(add_rect.center(), egui::vec2(13.0, 13.0)),
                        Icon::Plus,
                        if add.hovered() {
                            tokens.text
                        } else {
                            action_color
                        },
                        Color32::TRANSPARENT,
                    );
                }
                SidebarListRow {
                    response: response.on_hover_cursor(egui::CursorIcon::PointingHand),
                    more: more.on_hover_cursor(egui::CursorIcon::PointingHand),
                    add: add.on_hover_cursor(egui::CursorIcon::PointingHand),
                }
            },
        )
        .inner
    })
    .inner
}

fn sidebar_row_icon(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    count: usize,
    selected: bool,
    color: Option<Color32>,
) -> egui::Response {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(8.0);
        let width = (ui.available_width() - 17.0).max(80.0);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, SIDEBAR_ROW_HEIGHT), Sense::click());
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
        let hovered = ui.rect_contains_pointer(rect);
        if selected || hovered {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(6), sidebar_hover_fill(tokens));
        }
        let icon_center = egui::pos2(rect.left() + 16.0, rect.center().y);
        let emphasized = selected || matches!(label, "Inbox" | "Today & Overdue");
        let icon_color = match color {
            Some(fill) => fill,
            None if emphasized => tokens.text,
            None => tokens.text_faint,
        };
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(icon_center, egui::vec2(16.0, 16.0)),
            icon,
            icon_color,
            Color32::TRANSPARENT,
        );

        let text_left = rect.left() + 34.0;
        let text_right = rect.right() - if count > 0 { 36.0 } else { 8.0 };
        let text_color = if emphasized {
            tokens.text
        } else {
            tokens.text_muted
        };
        let galley =
            ui.painter()
                .layout_no_wrap(label.to_owned(), fonts::regular(14.0), text_color);
        ui.painter()
            .with_clip_rect(Rect::from_min_max(
                egui::pos2(text_left, rect.top()),
                egui::pos2(text_right, rect.bottom()),
            ))
            .galley(
                egui::pos2(text_left, rect.center().y - galley.size().y / 2.0),
                galley,
                text_color,
            );
        if count > 0 {
            if label == "Inbox" {
                let badge = Rect::from_min_size(
                    egui::pos2(rect.right() - 32.0, rect.center().y - 8.0),
                    egui::vec2(24.0, 16.0),
                );
                ui.painter()
                    .rect_filled(badge, CornerRadius::same(8), tokens.badge);
                ui.painter().text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    count.to_string(),
                    fonts::semibold(10.5),
                    Color32::WHITE,
                );
            } else {
                ui.painter().text(
                    egui::pos2(rect.right() - 8.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    count.to_string(),
                    fonts::regular(13.0),
                    tokens.text_faint,
                );
            }
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

fn list_color(name: &str) -> Color32 {
    let mut hash = 0u32;
    for byte in name.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
    }
    match hash % 6 {
        0 => Color32::from_rgb(123, 104, 238),
        1 => Color32::from_rgb(255, 158, 73),
        2 => Color32::from_rgb(27, 188, 156),
        3 => Color32::from_rgb(74, 158, 255),
        4 => Color32::from_rgb(233, 61, 130),
        _ => Color32::from_rgb(249, 217, 0),
    }
}

fn tab_divider(ui: &mut Ui, tokens: &Tokens) {
    let x = ui.cursor().left();
    let y = ui.max_rect().center().y;
    ui.painter()
        .vline(x, (y - 7.0)..=(y + 7.0), Stroke::new(1.0, tokens.border));
}

fn add_view_tab(ui: &mut Ui, tokens: &Tokens) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap("View".to_owned(), fonts::medium(12.5), tokens.text_muted);
    let width = galley.size().x + 44.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 33.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "+ View"));
    let hovered = ui.rect_contains_pointer(rect);
    if hovered {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(2.0, 6.0)),
            CornerRadius::same(RADIUS_SM),
            tokens.panel_alt,
        );
    }
    let plus = Rect::from_center_size(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        egui::vec2(13.0, 13.0),
    );
    widgets::paint_icon(
        ui.painter(),
        plus,
        Icon::Plus,
        if hovered {
            tokens.text
        } else {
            tokens.text_faint
        },
        Color32::TRANSPARENT,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if hovered {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn bulk_button(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::regular(14.0), tokens.text_muted);
    let width = galley.size().x + 42.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let hovered = response.hovered() && enabled;
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), tokens.panel_hover);
    }
    let color = if !enabled {
        tokens.text_faint
    } else if hovered {
        tokens.text
    } else {
        tokens.text_muted
    };
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 15.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        ),
        icon,
        color,
        Color32::TRANSPARENT,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 29.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

fn bulk_icon_button(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    enabled: bool,
    danger: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let hovered = response.hovered() && enabled;
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), tokens.panel_hover);
    }
    let color = if !enabled {
        tokens.text_faint
    } else if danger {
        Color32::from_rgb(255, 133, 137)
    } else if hovered {
        tokens.text
    } else {
        tokens.text_muted
    };
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), egui::vec2(16.0, 16.0)),
        icon,
        color,
        Color32::TRANSPARENT,
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Paints a small heading and a segmented control. Returns the clicked value.
fn customize_segmented_row(
    ui: &mut Ui,
    tokens: &Tokens,
    heading: &str,
    options: &[(&str, &str)],
    current: &str,
) -> Option<String> {
    ui.label(
        RichText::new(heading)
            .font(fonts::regular(11.0))
            .color(tokens.text_faint),
    );
    ui.add_space(4.0);
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (value, label) in options {
            let active = current == *value;
            let (rect, response) = ui.allocate_exact_size(egui::vec2(86.0, 26.0), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, active, *label)
            });
            ui.painter().rect(
                rect,
                CornerRadius::same(6),
                if active {
                    tokens.accent_soft
                } else if response.hovered() {
                    tokens.panel_hover
                } else {
                    tokens.panel_alt
                },
                Stroke::new(1.0, if active { tokens.accent } else { tokens.border }),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                *label,
                fonts::regular(12.0),
                if active {
                    tokens.text
                } else {
                    tokens.text_muted
                },
            );
            if response.clicked() {
                picked = Some((*value).to_owned());
            }
        }
    });
    picked
}

fn customize_toggle_row(ui: &mut Ui, tokens: &Tokens, label: &str, value: &mut bool) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, label));
    if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(2.0, 1.0)),
            CornerRadius::same(6),
            tokens.panel_hover,
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(13.0),
        tokens.text_muted,
    );
    let switch = Rect::from_center_size(
        egui::pos2(rect.right() - 17.0, rect.center().y),
        egui::vec2(30.0, 18.0),
    );
    ui.painter().rect(
        switch,
        CornerRadius::same(9),
        if *value {
            tokens.accent
        } else if tokens.dark {
            Color32::from_rgb(56, 56, 56)
        } else {
            tokens.panel_alt
        },
        Stroke::new(
            1.0,
            if *value {
                tokens.accent
            } else {
                tokens.border_strong
            },
        ),
        egui::StrokeKind::Inside,
    );
    let knob_x = if *value {
        switch.right() - 9.0
    } else {
        switch.left() + 9.0
    };
    ui.painter().circle_filled(
        egui::pos2(knob_x, switch.center().y),
        6.5,
        if *value {
            Color32::WHITE
        } else {
            tokens.text_muted
        },
    );
    if response.clicked() {
        *value = !*value;
        true
    } else {
        false
    }
}

fn customize_link_row(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    value: &str,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{label}: {value}"))
    });
    if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(2.0, 1.0)),
            CornerRadius::same(6),
            tokens.panel_hover,
        );
    }
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 8.0, rect.center().y),
            egui::vec2(14.0, 14.0),
        ),
        icon,
        tokens.text_muted,
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 22.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(13.0),
        tokens.text_muted,
    );
    ui.painter().text(
        egui::pos2(rect.right() - 14.0, rect.center().y),
        Align2::RIGHT_CENTER,
        value,
        fonts::regular(12.0),
        tokens.text_faint,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.right() - 4.0, rect.center().y),
            egui::vec2(10.0, 10.0),
        ),
        Icon::ChevronRight,
        tokens.text_faint,
        Color32::TRANSPARENT,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn select_control(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    accessible: &str,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, accessible));
    let hovered = response.hovered();
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        if hovered {
            tokens.panel_hover
        } else {
            tokens.bg
        },
        Stroke::new(1.0, tokens.border_strong),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(12.0),
        tokens.text,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            egui::vec2(12.0, 12.0),
        ),
        Icon::ChevronDown,
        tokens.text_muted,
        Color32::TRANSPARENT,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn add_task_split(ui: &mut Ui, tokens: &Tokens) -> (egui::Response, egui::Response) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(89.0, 24.0), Sense::hover());
    let main_rect = Rect::from_min_max(rect.min, egui::pos2(rect.left() + 61.0, rect.bottom()));
    let caret_rect = Rect::from_min_max(egui::pos2(rect.left() + 61.0, rect.top()), rect.max);
    let main = ui.interact(
        main_rect,
        ui.scope_id().with("add-task-main"),
        Sense::click(),
    );
    let caret = ui.interact(
        caret_rect,
        ui.scope_id().with("add-task-options"),
        Sense::click(),
    );
    main.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Add Task"));
    caret.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Add Task options"));
    let fill = if tokens.dark {
        Color32::from_rgb(238, 238, 238)
    } else {
        tokens.accent
    };
    let text_color = if tokens.dark {
        Color32::from_rgb(30, 30, 30)
    } else {
        tokens.on_accent
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    let divider = if tokens.dark {
        Color32::from_black_alpha(36)
    } else {
        Color32::from_white_alpha(40)
    };
    ui.painter().vline(
        rect.left() + 61.0,
        (rect.top() + 4.0)..=(rect.bottom() - 4.0),
        Stroke::new(1.0, divider),
    );
    if main.hovered() {
        ui.painter().rect_filled(
            Rect::from_min_max(rect.min, egui::pos2(rect.left() + 61.0, rect.bottom())),
            CornerRadius {
                nw: 6,
                sw: 6,
                ne: 0,
                se: 0,
            },
            if tokens.dark {
                Color32::from_rgb(222, 222, 222)
            } else {
                tokens.accent.gamma_multiply(0.9)
            },
        );
    }
    if caret.hovered() {
        ui.painter().rect_filled(
            Rect::from_min_max(egui::pos2(rect.left() + 62.0, rect.top()), rect.max),
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: 6,
                se: 6,
            },
            if tokens.dark {
                Color32::from_rgb(222, 222, 222)
            } else {
                tokens.accent.gamma_multiply(0.9)
            },
        );
    }
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 11.0, rect.center().y),
            egui::vec2(10.0, 10.0),
        ),
        Icon::Plus,
        text_color,
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Add Task",
        fonts::medium(12.0),
        text_color,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(caret_rect.center(), egui::vec2(12.0, 12.0)),
        Icon::ChevronDown,
        text_color,
        Color32::TRANSPARENT,
    );
    (
        main.on_hover_cursor(egui::CursorIcon::PointingHand),
        caret.on_hover_cursor(egui::CursorIcon::PointingHand),
    )
}

fn toolbar_pill(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    active: bool,
    primary: bool,
) -> egui::Response {
    let (fill, border, text_color) = if primary {
        (tokens.accent, tokens.accent, tokens.on_accent)
    } else if active {
        (
            Color32::from_rgb(34, 27, 83),
            Color32::from_rgb(53, 35, 134),
            Color32::from_rgb(168, 159, 255),
        )
    } else {
        (tokens.bg, tokens.border, tokens.text_muted)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::medium(12.0), text_color);
    let width = galley.size().x + 34.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 24.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    let hovered = response.hovered();
    let fill = if hovered && !primary {
        tokens.panel_hover
    } else {
        fill
    };
    let border = if hovered && !primary {
        tokens.border_strong
    } else {
        border
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(12),
        fill,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 15.0, rect.center().y),
            egui::vec2(14.0, 14.0),
        ),
        icon,
        text_color,
        fill,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn doc_tool(ui: &mut Ui, tokens: &Tokens, label: &str, tooltip: &str) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(12.0), tokens.text_muted);
    let size = egui::vec2((galley.size().x + 12.0).max(26.0), 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
    }
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        if response.hovered() {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

fn filter_token(ui: &mut Ui, tokens: &Tokens, label: &str) -> egui::Response {
    let text = format!("{label}  ×");
    let galley = ui
        .painter()
        .layout_no_wrap(text, fonts::regular(11.5), tokens.text_muted);
    let width = galley.size().x + 18.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 24.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text_muted,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn view_tab(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    icon_color: Option<Color32>,
    label: &str,
    active: bool,
    private: bool,
) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::medium(12.5), tokens.text);
    let width = galley.size().x + 28.0 + if private { 16.0 } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 33.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    let hovered = ui.rect_contains_pointer(rect);
    if hovered && !active {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(2.0, 6.0)),
            CornerRadius::same(RADIUS_SM),
            tokens.panel_alt,
        );
    }
    let content_y = rect.center().y - 4.0;
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 9.0, content_y),
            egui::vec2(18.0, 18.0),
        ),
        icon,
        icon_color.unwrap_or(if active {
            tokens.text
        } else {
            tokens.text_faint
        }),
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 21.0, content_y),
        Align2::LEFT_CENTER,
        label,
        fonts::medium(12.5),
        if active {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    if active {
        ui.painter().rect_filled(
            Rect::from_min_size(
                egui::pos2(rect.left() + 4.0, rect.bottom() - 2.0),
                egui::vec2(rect.width() - 8.0, 2.0),
            ),
            CornerRadius::same(1),
            tokens.text,
        );
    }
    if private {
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(
                egui::pos2(rect.right() - 12.0, content_y),
                egui::vec2(11.0, 11.0),
            ),
            Icon::Lock,
            tokens.text_faint,
            Color32::TRANSPARENT,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn board_empty(ui: &mut Ui, tokens: &Tokens, drop_target: bool, icon: Icon) -> bool {
    if drop_target {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 72.0), Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_MD),
            tokens.accent_soft,
            Stroke::new(1.0, tokens.accent_border),
            StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Drop to move",
            fonts::regular(11.0),
            tokens.accent,
        );
        return false;
    }

    let mut add_clicked = false;
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
                widgets::paint_icon(
                    ui.painter(),
                    icon_rect,
                    icon,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                ui.label(
                    RichText::new("No tasks")
                        .font(fonts::medium(12.0))
                        .color(tokens.text_muted),
                );
            });
            ui.label(
                RichText::new("Add a task to get started")
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
            );
            let label = "Add task";
            let galley = ui.painter().layout_no_wrap(
                label.to_owned(),
                fonts::medium(11.5),
                Color32::PLACEHOLDER,
            );
            let link_width = 12.0 + 4.0 + galley.size().x + 4.0;
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(link_width, 20.0), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
            let hovered = ui.rect_contains_pointer(rect);
            let color = if hovered {
                tokens.accent_hover
            } else {
                tokens.accent
            };
            if hovered {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.accent_soft);
            }
            widgets::paint_icon(
                ui.painter(),
                Rect::from_center_size(
                    egui::pos2(rect.left() + 6.0, rect.center().y),
                    egui::vec2(12.0, 12.0),
                ),
                Icon::Plus,
                color,
                Color32::TRANSPARENT,
            );
            ui.painter().galley(
                egui::pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0),
                galley,
                color,
            );
            add_clicked = response.on_hover_cursor(CursorIcon::PointingHand).clicked();
        });
    add_clicked
}

fn high_priority_count(engine: &Engine) -> usize {
    engine
        .tasks()
        .iter()
        .filter(|task| engine.list_filter().matches(task))
        .filter(|task| {
            !task.is_done()
                && matches!(
                    task.priority,
                    maham_engine::Priority::Urgent | maham_engine::Priority::High
                )
        })
        .count()
}

fn welcome_card(ui: &mut Ui, tokens: &Tokens, width: f32, title: &str, body: &str) {
    Frame::NONE
        .fill(tokens.card)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(15))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((width - 32.0).max(80.0));
                ui.set_min_height(96.0);
                ui.label(
                    RichText::new(title)
                        .font(fonts::medium(13.0))
                        .color(tokens.text),
                );
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(body)
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    fn task(tags: &[&str], created: NaiveDate) -> Task {
        let mut task = Task::new(
            "test-task",
            "Test task",
            created.and_hms_opt(12, 0, 0).expect("valid time").and_utc(),
        );
        task.tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
        task
    }

    fn type_def(id: &str, name: &str) -> TaskTypeDef {
        TaskTypeDef {
            id: id.to_owned(),
            name: name.to_owned(),
            color: "#7B68EE".to_owned(),
            icon: "list".to_owned(),
        }
    }

    fn typed_task(id: &str, task_type: &str) -> Task {
        let mut task = task(&[], date(2026, 12, 1));
        task.id = id.to_owned();
        task.title = id.to_owned();
        task.task_type = task_type.to_owned();
        task
    }

    fn board_task(id: &str, order: Option<f64>) -> Task {
        let mut task = Task::new(
            id,
            id,
            date(2026, 12, 1)
                .and_hms_opt(12, 0, 0)
                .expect("valid time")
                .and_utc(),
        );
        task.order = order;
        task
    }

    fn board_card_rect(top: f32) -> Rect {
        Rect::from_min_size(egui::pos2(0.0, top), egui::vec2(200.0, 50.0))
    }

    fn doc_row(
        id: &str,
        title: &str,
        parent: Option<&str>,
        favorite: bool,
    ) -> (String, String, bool, Option<String>) {
        (
            id.to_owned(),
            title.to_owned(),
            favorite,
            parent.map(str::to_owned),
        )
    }

    #[test]
    fn doc_tree_nests_children_under_parents() {
        let docs = vec![
            doc_row("root", "Handbook", None, false),
            doc_row("child-b", "Beta", Some("root"), false),
            doc_row("child-a", "Alpha", Some("root"), true),
            doc_row("grandchild", "Details", Some("child-a"), false),
            doc_row("other", "Archive", None, false),
        ];

        let rows = doc_tree_rows(&docs, &HashSet::new());
        let order: Vec<(&str, usize)> = rows
            .iter()
            .map(|row| (row.id.as_str(), row.depth))
            .collect();

        assert_eq!(
            order,
            vec![
                ("other", 0),
                ("root", 0),
                ("child-a", 1),
                ("grandchild", 2),
                ("child-b", 1),
            ]
        );
        let parent = rows.iter().find(|row| row.id == "root").expect("root");
        assert!(parent.has_children);
        let child = rows.iter().find(|row| row.id == "child-a").expect("child");
        assert!(child.has_children);
        assert!(child.favorite);
    }

    #[test]
    fn doc_tree_hides_collapsed_subtrees_without_orphaning_them() {
        let docs = vec![
            doc_row("root", "Handbook", None, false),
            doc_row("child", "Child", Some("root"), false),
            doc_row("grandchild", "Grandchild", Some("child"), false),
            doc_row("other", "Archive", None, false),
        ];
        let collapsed: HashSet<String> = ["root".to_owned()].into_iter().collect();

        let rows = doc_tree_rows(&docs, &collapsed);

        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["other", "root"]);
    }

    #[test]
    fn doc_tree_promotes_orphans_and_self_parents_to_roots() {
        let docs = vec![
            doc_row("orphan", "Orphan", Some("missing"), false),
            doc_row("self", "Self", Some("self"), false),
            doc_row("root", "Root", None, false),
        ];

        let rows = doc_tree_rows(&docs, &HashSet::new());
        let order: Vec<(&str, usize)> = rows
            .iter()
            .map(|row| (row.id.as_str(), row.depth))
            .collect();

        assert_eq!(order, vec![("orphan", 0), ("root", 0), ("self", 0)]);
    }

    #[test]
    fn doc_tree_keeps_cyclic_pages_reachable() {
        let docs = vec![
            doc_row("a", "A", Some("b"), false),
            doc_row("b", "B", Some("a"), false),
        ];

        let rows = doc_tree_rows(&docs, &HashSet::new());
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();

        assert_eq!(ids, vec!["a", "b"]);
        assert_eq!(rows[1].depth, 1);
    }

    #[test]
    fn task_type_groups_follow_catalogue_order_and_fall_back_for_deleted_types() {
        let types = vec![
            type_def("task", "Task"),
            type_def("bug", "Bug"),
            type_def("feature", "Feature"),
        ];
        let tasks = vec![
            typed_task("feature-one", "feature"),
            typed_task("deleted-one", "removed"),
            typed_task("bug-one", "BUG"),
            typed_task("task-one", "task"),
        ];

        let groups = task_type_groups(&tasks, &types);

        let keys: Vec<&str> = groups.iter().map(|group| group.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "task_type:task",
                "task_type:bug",
                "task_type:feature",
                "task_type:__unknown"
            ]
        );
        let labels: Vec<&str> = groups.iter().map(|group| group.label.as_str()).collect();
        assert_eq!(labels, ["Task", "Bug", "Feature", "Task"]);
        assert!(groups[3].definition.is_none());
        assert_eq!(
            groups[1]
                .tasks
                .iter()
                .map(|task| task.id.as_str())
                .collect::<Vec<_>>(),
            ["bug-one"]
        );
        assert_eq!(
            groups[3]
                .tasks
                .iter()
                .map(|task| task.id.as_str())
                .collect::<Vec<_>>(),
            ["deleted-one"]
        );
    }

    #[test]
    fn task_type_groups_respect_empty_and_descending_preferences() {
        let types = vec![
            type_def("task", "Task"),
            type_def("bug", "Bug"),
            type_def("feature", "Feature"),
        ];
        let tasks = vec![typed_task("bug-one", "bug")];

        let mut groups = task_type_groups(&tasks, &types);
        finish_groups(&mut groups, true, false, |group| group.tasks.is_empty());
        let keys: Vec<&str> = groups.iter().map(|group| group.key.as_str()).collect();
        assert_eq!(
            keys,
            ["task_type:task", "task_type:bug", "task_type:feature"]
        );
        assert!(groups[0].tasks.is_empty());
        assert!(groups[2].tasks.is_empty());

        let mut groups = task_type_groups(&tasks, &types);
        finish_groups(&mut groups, false, false, |group| group.tasks.is_empty());
        let keys: Vec<&str> = groups.iter().map(|group| group.key.as_str()).collect();
        assert_eq!(keys, ["task_type:bug"]);

        let mut groups = task_type_groups(&tasks, &types);
        finish_groups(&mut groups, true, true, |group| group.tasks.is_empty());
        let keys: Vec<&str> = groups.iter().map(|group| group.key.as_str()).collect();
        assert_eq!(
            keys,
            ["task_type:feature", "task_type:bug", "task_type:task"]
        );
    }

    #[test]
    fn board_insertion_index_reaches_before_first_and_after_last() {
        let first = board_task("first", Some(1.0));
        let dragged = board_task("dragged", Some(2.0));
        let last = board_task("last", Some(3.0));
        let cards = vec![
            (&first, board_card_rect(0.0)),
            (&dragged, board_card_rect(60.0)),
            (&last, board_card_rect(120.0)),
        ];

        assert_eq!(board_insertion_index(&cards, "dragged", 5.0), 0);
        assert_eq!(board_insertion_index(&cards, "dragged", 80.0), 1);
        assert_eq!(board_insertion_index(&cards, "dragged", 200.0), 2);
    }

    #[test]
    fn board_insertion_order_uses_midpoints_and_extends_the_ends() {
        let first = board_task("first", Some(1.0));
        let dragged = board_task("dragged", Some(2.0));
        let last = board_task("last", Some(5.0));
        let cards = vec![
            (&first, board_card_rect(0.0)),
            (&dragged, board_card_rect(60.0)),
            (&last, board_card_rect(120.0)),
        ];

        assert_eq!(board_insertion_order(&cards, "dragged", 0), Some(0.0));
        assert_eq!(board_insertion_order(&cards, "dragged", 1), Some(3.0));
        assert_eq!(board_insertion_order(&cards, "dragged", 2), Some(6.0));
    }

    #[test]
    fn board_insertion_order_skips_unordered_neighbours() {
        let unordered = board_task("unordered", None);
        let dragged = board_task("dragged", None);
        let ordered = board_task("ordered", Some(8.0));
        let cards = vec![
            (&unordered, board_card_rect(0.0)),
            (&dragged, board_card_rect(60.0)),
            (&ordered, board_card_rect(120.0)),
        ];

        assert_eq!(board_insertion_order(&cards, "dragged", 1), Some(7.0));
        assert_eq!(board_insertion_order(&cards, "dragged", 2), Some(9.0));
    }

    #[test]
    fn board_append_order_clears_an_empty_column() {
        let first = board_task("first", None);
        let dragged = board_task("dragged", None);
        let cards = vec![
            (&first, board_card_rect(0.0)),
            (&dragged, board_card_rect(60.0)),
        ];

        assert_eq!(board_insertion_order(&cards, "dragged", 0), None);
        assert_eq!(board_append_order(&cards, "dragged"), 1.0);
    }

    #[test]
    fn board_insertion_line_stays_in_the_gaps() {
        let rects = vec![
            board_card_rect(0.0),
            board_card_rect(60.0),
            board_card_rect(120.0),
        ];

        for index in 0..=rects.len() {
            let y = board_insertion_line_y(&rects, index).expect("line y");
            assert!(
                rects
                    .iter()
                    .all(|rect| y <= rect.top() || y >= rect.bottom()),
                "line at {y} crosses a card for index {index}"
            );
        }
    }

    #[test]
    fn dashboard_tag_counts_order_by_count_then_name() {
        let tasks = vec![
            task(&["Work"], date(2026, 12, 1)),
            task(&["work"], date(2026, 12, 1)),
            task(&["urgent"], date(2026, 12, 1)),
            task(&["Alpha"], date(2026, 12, 1)),
            task(&["beta"], date(2026, 12, 1)),
        ];

        let counts = dashboard_tag_counts(&tasks);

        assert_eq!(
            counts,
            vec![
                ("Work".to_owned(), 2),
                ("Alpha".to_owned(), 1),
                ("beta".to_owned(), 1),
                ("urgent".to_owned(), 1),
            ]
        );
    }

    #[test]
    fn completed_this_week_accepts_due_created_or_closed_dates() {
        let week = WeekStart::Sunday.start_of_week(date(2026, 12, 5));

        let mut due = task(&[], date(2025, 1, 1));
        due.status = "done".to_owned();
        due.status_kind = Status::Done;
        due.due_date = Some(date(2026, 12, 2));

        let mut created = task(&[], date(2026, 12, 3));
        created.status = "done".to_owned();
        created.status_kind = Status::Done;

        let mut closed = task(&[], date(2025, 1, 1));
        closed.status = "done".to_owned();
        closed.status_kind = Status::Done;
        let mut entry = maham_engine::ActivityEntry::new("status", "changed the status");
        entry.created_at = date(2026, 12, 4)
            .and_hms_opt(9, 0, 0)
            .expect("valid time")
            .and_utc();
        closed.activity.push(entry);

        assert!(task_completed_in_week(&due, week));
        assert!(task_completed_in_week(&created, week));
        assert!(task_completed_in_week(&closed, week));
    }

    #[test]
    fn completed_this_week_ignores_open_and_older_tasks() {
        let week = WeekStart::Sunday.start_of_week(date(2026, 12, 5));

        let mut open = task(&[], date(2026, 12, 3));
        open.due_date = Some(date(2026, 12, 2));
        assert!(!task_completed_in_week(&open, week));

        let mut stale = task(&[], date(2025, 1, 1));
        stale.status = "done".to_owned();
        stale.status_kind = Status::Done;
        assert!(!task_completed_in_week(&stale, week));
    }

    #[test]
    fn completed_this_week_totals_follow_the_week_start_preference() {
        let sunday = date(2026, 12, 6);
        let sunday_start = WeekStart::Sunday.start_of_week(sunday);
        let monday_start = WeekStart::Monday.start_of_week(sunday);
        assert_eq!(sunday_start, date(2026, 12, 6));
        assert_eq!(monday_start, date(2026, 11, 30));

        let mut sunday_task = task(&[], date(2026, 12, 6));
        sunday_task.status = "done".to_owned();
        sunday_task.status_kind = Status::Done;

        let mut monday_task = task(&[], date(2026, 12, 7));
        monday_task.status = "done".to_owned();
        monday_task.status_kind = Status::Done;

        assert!(task_completed_in_week(&sunday_task, sunday_start));
        assert!(task_completed_in_week(&sunday_task, monday_start));
        assert!(task_completed_in_week(&monday_task, sunday_start));
        assert!(!task_completed_in_week(&monday_task, monday_start));
    }

    #[test]
    fn calendar_week_label_uses_the_week_start_preference() {
        assert_eq!(
            calendar_week_label(date(2026, 12, 5), WeekStart::Sunday),
            "Nov 29 – Dec 5, 2026"
        );
        assert_eq!(
            calendar_week_label(date(2026, 12, 6), WeekStart::Sunday),
            "Dec 6 – 12, 2026"
        );
        assert_eq!(
            calendar_week_label(date(2026, 12, 6), WeekStart::Monday),
            "Nov 30 – Dec 6, 2026"
        );
        assert_eq!(
            calendar_week_label(date(2026, 12, 7), WeekStart::Monday),
            "Dec 7 – 13, 2026"
        );
    }

    #[test]
    fn shift_year_clamps_a_leap_day() {
        assert_eq!(shift_year(date(2024, 2, 29), 1), date(2025, 2, 28));
        assert_eq!(shift_year(date(2024, 2, 29), -1), date(2023, 2, 28));
        assert_eq!(shift_year(date(2026, 12, 5), 1), date(2027, 12, 5));
    }

    #[test]
    fn date_in_month_like_keeps_the_day_and_clamps_at_month_end() {
        assert_eq!(
            date_in_month_like(date(2026, 1, 31), date(2026, 2, 1)),
            date(2026, 2, 28)
        );
        assert_eq!(
            date_in_month_like(date(2026, 1, 15), date(2026, 3, 1)),
            date(2026, 3, 15)
        );
    }

    #[test]
    fn calendar_agenda_label_covers_thirty_days() {
        assert_eq!(
            calendar_agenda_label(date(2026, 12, 5)),
            "Dec 5 2026 – Jan 3 2027"
        );
        assert_eq!(calendar_agenda_label(date(2026, 6, 1)), "Jun 1 – 30, 2026");
    }

    #[test]
    fn bookmark_urls_must_be_absolute_http_links() {
        assert!(bookmark_url_is_valid("https://example.com"));
        assert!(bookmark_url_is_valid("  http://example.com/path  "));
        assert!(!bookmark_url_is_valid(""));
        assert!(!bookmark_url_is_valid("https://"));
        assert!(!bookmark_url_is_valid("example.com"));
        assert!(!bookmark_url_is_valid("ftp://example.com"));
    }

    #[test]
    fn gantt_edge_at_picks_the_nearest_edge() {
        let bar = Rect::from_min_max(egui::pos2(10.0, 0.0), egui::pos2(110.0, 20.0));
        assert_eq!(
            gantt_edge_at(bar, 11.0, GANTT_EDGE_ZONE, true, true),
            Some(GanttEdge::Start)
        );
        assert_eq!(
            gantt_edge_at(bar, 109.0, GANTT_EDGE_ZONE, true, true),
            Some(GanttEdge::End)
        );
        assert_eq!(gantt_edge_at(bar, 60.0, GANTT_EDGE_ZONE, true, true), None);
        assert_eq!(
            gantt_edge_at(bar, 107.0, GANTT_EDGE_ZONE, true, true),
            Some(GanttEdge::End)
        );
        // A clipped edge is drawn at the viewport boundary but cannot resize.
        assert_eq!(gantt_edge_at(bar, 11.0, GANTT_EDGE_ZONE, false, true), None);
        assert_eq!(
            gantt_edge_at(bar, 109.0, GANTT_EDGE_ZONE, true, false),
            None
        );
    }

    #[test]
    fn gantt_resize_preview_keeps_a_one_day_span() {
        let mut task = task(&[], date(2026, 12, 1));
        task.start_date = Some(date(2026, 12, 2));
        task.due_date = Some(date(2026, 12, 7));

        assert_eq!(
            gantt_resize_preview(
                &task,
                GanttEdge::Start,
                10,
                date(2026, 12, 2),
                date(2026, 12, 7)
            ),
            (date(2026, 12, 7), date(2026, 12, 7))
        );
        assert_eq!(
            gantt_resize_preview(
                &task,
                GanttEdge::End,
                -10,
                date(2026, 12, 2),
                date(2026, 12, 7)
            ),
            (date(2026, 12, 2), date(2026, 12, 2))
        );
    }

    #[test]
    fn gantt_resize_patch_changes_only_the_dragged_edge() {
        let mut task = task(&[], date(2026, 12, 1));
        task.start_date = Some(date(2026, 12, 2));
        task.due_date = Some(date(2026, 12, 7));

        let left = gantt_resize_patch(
            &task,
            GanttEdge::Start,
            2,
            date(2026, 12, 2),
            date(2026, 12, 7),
        );
        assert_eq!(left.start_date, Some(Some(date(2026, 12, 4))));
        assert_eq!(left.due_date, None);

        let right = gantt_resize_patch(
            &task,
            GanttEdge::End,
            -2,
            date(2026, 12, 2),
            date(2026, 12, 7),
        );
        assert_eq!(right.start_date, None);
        assert_eq!(right.due_date, Some(Some(date(2026, 12, 5))));

        let clamped_start = gantt_resize_patch(
            &task,
            GanttEdge::Start,
            10,
            date(2026, 12, 2),
            date(2026, 12, 7),
        );
        assert_eq!(clamped_start.start_date, Some(Some(date(2026, 12, 7))));
        let clamped_end = gantt_resize_patch(
            &task,
            GanttEdge::End,
            -10,
            date(2026, 12, 2),
            date(2026, 12, 7),
        );
        assert_eq!(clamped_end.due_date, Some(Some(date(2026, 12, 2))));
    }

    #[test]
    fn gantt_resize_creates_missing_dates() {
        let mut due_only = task(&[], date(2026, 12, 1));
        due_only.due_date = Some(date(2026, 12, 7));
        assert_eq!(
            gantt_resize_preview(
                &due_only,
                GanttEdge::Start,
                -2,
                date(2026, 12, 7),
                date(2026, 12, 7)
            ),
            (date(2026, 12, 5), date(2026, 12, 7))
        );
        let patch = gantt_resize_patch(
            &due_only,
            GanttEdge::Start,
            -2,
            date(2026, 12, 7),
            date(2026, 12, 7),
        );
        assert_eq!(patch.start_date, Some(Some(date(2026, 12, 5))));
        assert_eq!(patch.due_date, None);

        let mut start_only = task(&[], date(2026, 12, 1));
        start_only.start_date = Some(date(2026, 12, 2));
        assert_eq!(
            gantt_resize_preview(
                &start_only,
                GanttEdge::End,
                3,
                date(2026, 12, 2),
                date(2026, 12, 2)
            ),
            (date(2026, 12, 2), date(2026, 12, 5))
        );
        let patch = gantt_resize_patch(
            &start_only,
            GanttEdge::End,
            3,
            date(2026, 12, 2),
            date(2026, 12, 2),
        );
        assert_eq!(patch.start_date, None);
        assert_eq!(patch.due_date, Some(Some(date(2026, 12, 5))));

        // A single-date bar moves when its only date is dragged: the missing
        // end stays derived from the date that exists.
        assert_eq!(
            gantt_resize_preview(
                &due_only,
                GanttEdge::End,
                -2,
                date(2026, 12, 7),
                date(2026, 12, 7)
            ),
            (date(2026, 12, 5), date(2026, 12, 5))
        );
        let moved = gantt_resize_patch(
            &due_only,
            GanttEdge::End,
            -2,
            date(2026, 12, 7),
            date(2026, 12, 7),
        );
        assert_eq!(moved.start_date, None);
        assert_eq!(moved.due_date, Some(Some(date(2026, 12, 5))));

        assert_eq!(
            gantt_resize_preview(
                &start_only,
                GanttEdge::Start,
                2,
                date(2026, 12, 2),
                date(2026, 12, 2)
            ),
            (date(2026, 12, 4), date(2026, 12, 4))
        );
        let moved = gantt_resize_patch(
            &start_only,
            GanttEdge::Start,
            2,
            date(2026, 12, 2),
            date(2026, 12, 2),
        );
        assert_eq!(moved.start_date, Some(Some(date(2026, 12, 4))));
        assert_eq!(moved.due_date, None);
    }

    fn inbox_task(id: &str, kind: &str, created: chrono::DateTime<chrono::Utc>) -> Task {
        let mut task = task(&[], date(2026, 12, 1));
        task.id = id.to_owned();
        task.title = id.to_owned();
        let mut entry = maham_engine::ActivityEntry::new(kind, kind);
        entry.created_at = created;
        task.activity.push(entry);
        task
    }

    #[test]
    fn inbox_filters_events_and_comment_mentions() {
        let at = date(2026, 12, 1)
            .and_hms_opt(9, 0, 0)
            .expect("valid time")
            .and_utc();

        let assignment = inbox_task("assignment", "assignees", at);
        let status = inbox_task("status", "status", at);
        let due = inbox_task("due", "due", at);
        let other = inbox_task("other", "title", at);

        let mut mentioned = inbox_task("mentioned", "comment", at);
        let mut comment = maham_engine::Comment::new("Please review this, @You.");
        comment.created_at = at;
        mentioned.comments.push(comment);

        let mut plain = inbox_task("plain", "comment", at);
        let mut comment = maham_engine::Comment::new("Looks good to me.");
        comment.created_at = at;
        plain.comments.push(comment);

        let tasks = vec![assignment, status, due, other, mentioned, plain];
        let mut prefs = Preferences::default();

        let items = collect_inbox_items(&tasks, Some("You"), &prefs);
        assert_eq!(items.len(), 6);
        assert_eq!(
            items
                .iter()
                .filter(|item| item.entry.kind == "comment")
                .count(),
            2
        );
        assert_eq!(items.iter().filter(|item| item.mentions_me).count(), 1);

        prefs.notify_comments = false;
        let items = collect_inbox_items(&tasks, Some("You"), &prefs);
        assert_eq!(items.len(), 4);
        assert!(!items.iter().any(|item| item.entry.kind == "comment"));

        prefs.notify_comments = true;
        prefs.notify_only_mentions = true;
        let items = collect_inbox_items(&tasks, Some("You"), &prefs);
        let comments: Vec<&InboxItem> = items
            .iter()
            .filter(|item| item.entry.kind == "comment")
            .collect();
        assert_eq!(comments.len(), 1);
        assert!(comments[0].mentions_me);
        assert_eq!(comments[0].title, "mentioned");

        prefs.notify_only_mentions = false;
        prefs.notify_assignments = false;
        prefs.notify_status_changes = false;
        prefs.notify_due_soon = false;
        let items = collect_inbox_items(&tasks, Some("You"), &prefs);
        assert!(items
            .iter()
            .all(|item| matches!(item.entry.kind.as_str(), "comment" | "title")));

        prefs.notify_inapp = false;
        assert!(collect_inbox_items(&tasks, Some("You"), &prefs).is_empty());
    }

    #[test]
    fn mentions_match_full_names_and_reject_longer_words() {
        assert!(mentions_person("Ping @You about this", "You"));
        assert!(mentions_person("ping @you.", "You"));
        assert!(!mentions_person("ping @Younes", "You"));
        assert!(mentions_person(
            "@Zakher Sikka can you review?",
            "Zakher Sikka"
        ));
        assert!(mentions_person("@Zakher please review", "Zakher Sikka"));
        assert!(!mentions_person("no mention here", "You"));
        assert!(!mentions_person("@You", ""));
    }

    #[test]
    fn inbox_pairs_each_comment_with_its_own_activity_entry() {
        let at = date(2026, 12, 1)
            .and_hms_opt(9, 0, 0)
            .expect("valid time")
            .and_utc();
        let mut task = inbox_task("thread", "comment", at);
        let mut second_entry =
            maham_engine::ActivityEntry::new("comment", "commented on this task");
        second_entry.created_at = at;
        task.activity.push(second_entry);

        let mut first = maham_engine::Comment::new("Looks good to me.");
        first.created_at = at;
        task.comments.push(first);
        let mut second = maham_engine::Comment::new("@You please take a look.");
        second.created_at = at;
        task.comments.push(second);

        let mut prefs = Preferences::default();
        assert_eq!(
            collect_inbox_items(std::slice::from_ref(&task), Some("You"), &prefs).len(),
            2
        );

        prefs.notify_only_mentions = true;
        let items = collect_inbox_items(std::slice::from_ref(&task), Some("You"), &prefs);
        assert_eq!(items.len(), 1);
        assert!(items[0].mentions_me);
    }
}
