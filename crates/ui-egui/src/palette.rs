//! Command palette (Ctrl/Cmd+K), quick-create, and list dialogs.

use std::collections::BTreeMap;

use chrono::{Local, NaiveDate};
use egui::{
    epaint::Shadow, os::OperatingSystem, Align, Align2, Color32, CornerRadius, Frame, Id, Key,
    Label, Layout, Margin, Modal, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit,
};
use maham_engine::{
    list_folder, list_name, list_space, Engine, FieldDef, FieldKind, Filter, ListFilter,
    ListTemplate, Priority, TaskTypeDef, WorkspaceConfig,
};

use crate::fonts;
use crate::settings::{CustomCommand, CustomCommandKind};
use crate::shortcuts::{self, ShortcutAction};
use crate::theme::{Tokens, RADIUS_SM, RADIUS_XL, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_5};
use crate::widgets::{self, ButtonStyle, Icon, PaletteLeading};

fn display_list(key: &str) -> String {
    match (list_space(key), list_folder(key)) {
        (Some(space), Some(folder)) => {
            format!("{space} / {folder} / {}", list_name(key))
        }
        (Some(space), None) => format!("{space} / {}", list_name(key)),
        _ => list_name(key).to_owned(),
    }
}

fn modal_frame(tokens: &Tokens) -> Frame {
    Frame::NONE
        .fill(tokens.card)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_XL))
        .inner_margin(Margin::same(20))
        .shadow(Shadow {
            offset: [0, 16],
            blur: 48,
            spread: 0,
            color: tokens.shadow,
        })
}

fn status_field(
    ui: &mut egui::Ui,
    tokens: &Tokens,
    statuses: &[maham_engine::StatusDef],
    status: &mut String,
) {
    let current = statuses
        .iter()
        .find(|candidate| candidate.id == *status)
        .or_else(|| statuses.first());
    let Some(current) = current else {
        return;
    };
    let name = current.name.to_uppercase();
    let color = tokens.status_def_color(current);
    let galley = ui
        .painter()
        .layout_no_wrap(name.clone(), fonts::semibold(10.5), tokens.text);
    let width = (galley.size().x + 58.0).max(98.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Status: {name}"))
    });
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    ui.painter()
        .circle_filled(egui::pos2(rect.left() + 14.0, rect.center().y), 4.0, color);
    ui.painter().galley(
        egui::pos2(rect.left() + 25.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            egui::vec2(9.0, 9.0),
        ),
        Icon::ChevronDown,
        tokens.text_faint,
        fill,
    );
    egui::Popup::menu(&response).show(|ui| {
        widgets::menu_ui(ui, tokens);
        for candidate in statuses {
            if widgets::menu_item_selected(
                ui,
                tokens,
                Icon::Circle,
                &candidate.name,
                tokens.status_def_color(candidate),
                candidate.id == *status,
            )
            .clicked()
            {
                *status = candidate.id.clone();
                ui.close();
            }
        }
    });
}

#[derive(Debug, Clone)]
pub enum PaletteAction {
    NewTask,
    NewSpace,
    NewFolder,
    NewList,
    NewDoc,
    NewWhiteboard,
    NewDashboard,
    NewGoal,
    NewPerson,
    NewAutomation,
    Home,
    Inbox,
    Docs,
    Dashboards,
    Goals,
    OpenWorkspace,
    SyncGit,
    ToggleTheme,
    OpenSettings,
    LockNow,
    ManageStatuses,
    ManageTaskTypes,
    Search,
    People,
    Whiteboards,
    Automations,
    Refresh,
    Filter(Filter),
    List(ListFilter),
    SelectTask(String),
    /// An action on the task currently selected in the engine.
    Task(TaskAction),
    /// Sets the selected task's status to one catalogue id.
    TaskStatus(String),
    /// Sets the selected task's priority.
    TaskPriority(Priority),
    /// Moves the selected task to one list identity.
    TaskMoveToList(String),
    /// A user-defined command from Settings.
    CustomCommand(CustomCommand),
}

/// Actions the palette offers for the selected task. They mirror the task
/// panel and bulk bar commands, and the labels follow the task's current state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskAction {
    ToggleStatus,
    AdvanceStatus,
    NewSubtask,
    AssignToMe,
    DueToday,
    DueTomorrow,
    ToggleWatch,
    Duplicate,
    DuplicateWithOptions,
    Archive,
    CopyKey,
    Delete,
}

impl TaskAction {
    const ALL: [Self; 12] = [
        Self::ToggleStatus,
        Self::AdvanceStatus,
        Self::NewSubtask,
        Self::AssignToMe,
        Self::DueToday,
        Self::DueTomorrow,
        Self::ToggleWatch,
        Self::Duplicate,
        Self::DuplicateWithOptions,
        Self::Archive,
        Self::CopyKey,
        Self::Delete,
    ];

    fn label(self, done: bool, watching: bool) -> &'static str {
        match self {
            Self::ToggleStatus if done => "Reopen task",
            Self::ToggleStatus => "Complete task",
            Self::AdvanceStatus => "Advance status",
            Self::NewSubtask => "New subtask",
            Self::AssignToMe => "Assign to me",
            Self::DueToday => "Set due today",
            Self::DueTomorrow => "Set due tomorrow",
            Self::ToggleWatch if watching => "Unwatch task",
            Self::ToggleWatch => "Watch task",
            Self::Duplicate => "Duplicate task",
            Self::DuplicateWithOptions => "Duplicate task…",
            Self::Archive => "Archive task",
            Self::CopyKey => "Copy task key",
            Self::Delete => "Delete task",
        }
    }

    /// A right-aligned descriptor. Task actions have no dedicated shortcuts,
    /// so these are labels rather than keys.
    fn hint(self) -> &'static str {
        match self {
            Self::ToggleStatus => "Status",
            Self::AdvanceStatus => "Cycle",
            Self::NewSubtask => "Child",
            Self::AssignToMe => "Assignee",
            Self::DueToday | Self::DueTomorrow => "Due",
            Self::ToggleWatch => "Watcher",
            Self::Duplicate => "Copy",
            Self::DuplicateWithOptions => "Options",
            Self::Archive => "Hide",
            Self::CopyKey => "Clipboard",
            Self::Delete => "Confirm",
        }
    }

    fn icon(self, done: bool, watching: bool) -> Icon {
        match self {
            Self::ToggleStatus if done => Icon::Repeat,
            Self::ToggleStatus => Icon::CheckCircle,
            Self::AdvanceStatus => Icon::Repeat,
            Self::NewSubtask => Icon::Layers,
            Self::AssignToMe => Icon::UserCheck,
            Self::DueToday => Icon::Calendar,
            Self::DueTomorrow => Icon::CalendarDays,
            Self::ToggleWatch if watching => Icon::Eye,
            Self::ToggleWatch => Icon::Bell,
            Self::Duplicate | Self::DuplicateWithOptions => Icon::Layers,
            Self::Archive => Icon::Archive,
            Self::CopyKey => Icon::Tag,
            Self::Delete => Icon::Trash,
        }
    }

    fn keywords(self) -> &'static str {
        match self {
            Self::ToggleStatus => "complete reopen done close status task",
            Self::AdvanceStatus => "advance next cycle status task",
            Self::NewSubtask => "create add subtask child task",
            Self::AssignToMe => "assign me owner person task",
            Self::DueToday => "due today date deadline task",
            Self::DueTomorrow => "due tomorrow date deadline task",
            Self::ToggleWatch => "watch unwatch watcher follow notifications task",
            Self::Duplicate => "duplicate copy clone task",
            Self::DuplicateWithOptions => {
                "duplicate copy clone options subtasks comments attachments task"
            }
            Self::Archive => "archive hide task",
            Self::CopyKey => "copy key link id clipboard task",
            Self::Delete => "delete remove trash task",
        }
    }

    fn matches(self, query: &str, done: bool, watching: bool) -> bool {
        if query.is_empty() {
            return true;
        }
        self.label(done, watching).to_lowercase().contains(query)
            || self.keywords().to_lowercase().contains(query)
    }
}

/// A command row in the palette. Commands are static; their action and enabled
/// state are resolved against the engine when the palette is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaletteCommand {
    NewTask,
    NewSpace,
    NewFolder,
    NewList,
    NewDoc,
    NewWhiteboard,
    NewDashboard,
    NewGoal,
    NewPerson,
    NewAutomation,
    Home,
    Inbox,
    Docs,
    Whiteboards,
    Dashboards,
    Goals,
    People,
    Automations,
    Settings,
    LockNow,
    Search,
    ToggleTheme,
    SyncGit,
    OpenWorkspace,
    Refresh,
    ManageStatuses,
    ManageTaskTypes,
}

impl PaletteCommand {
    const ALL: [Self; 27] = [
        Self::NewTask,
        Self::NewSpace,
        Self::NewFolder,
        Self::NewList,
        Self::NewDoc,
        Self::NewWhiteboard,
        Self::NewDashboard,
        Self::NewGoal,
        Self::NewPerson,
        Self::NewAutomation,
        Self::Home,
        Self::Inbox,
        Self::Docs,
        Self::Whiteboards,
        Self::Dashboards,
        Self::Goals,
        Self::People,
        Self::Automations,
        Self::Settings,
        Self::LockNow,
        Self::Search,
        Self::ToggleTheme,
        Self::SyncGit,
        Self::OpenWorkspace,
        Self::Refresh,
        Self::ManageStatuses,
        Self::ManageTaskTypes,
    ];

    /// The short set shown before the user types. Keeping it to four rows makes
    /// the empty palette a launchpad instead of a dump of every command.
    const CURATED: [Self; 4] = [Self::NewTask, Self::Search, Self::NewDoc, Self::Settings];

    fn label(self) -> &'static str {
        match self {
            Self::NewTask => "New task",
            Self::NewSpace => "New space",
            Self::NewFolder => "New folder",
            Self::NewList => "New list",
            Self::NewDoc => "New doc",
            Self::NewWhiteboard => "New whiteboard",
            Self::NewDashboard => "New dashboard",
            Self::NewGoal => "New goal",
            Self::NewPerson => "New person",
            Self::NewAutomation => "New automation",
            Self::Home => "Open My Tasks",
            Self::Inbox => "Open Inbox",
            Self::Docs => "Open Docs",
            Self::Whiteboards => "Open Whiteboards",
            Self::Dashboards => "Open Dashboards",
            Self::Goals => "Open Goals",
            Self::People => "Open People",
            Self::Automations => "Open Automations",
            Self::Settings => "Open Settings",
            Self::LockNow => "Lock now",
            Self::Search => "Search workspace",
            Self::ToggleTheme => "Toggle theme",
            Self::SyncGit => "Sync Git",
            Self::OpenWorkspace => "Open workspace folder",
            Self::Refresh => "Refresh from disk",
            Self::ManageStatuses => "Manage statuses",
            Self::ManageTaskTypes => "Manage task types",
        }
    }

    /// A right-aligned hint. Real shortcuts come from the registry so a
    /// customized binding is shown correctly; everything else is a category.
    fn hint(self, shortcuts: &BTreeMap<String, String>, os: OperatingSystem) -> String {
        if let Some(action) = self.shortcut() {
            if let Some(binding) = shortcuts::primary_binding(action, shortcuts) {
                return binding.display_for(os);
            }
        }
        self.category().to_owned()
    }

    /// The registry action behind a command, when it has one.
    fn shortcut(self) -> Option<ShortcutAction> {
        match self {
            Self::NewTask => Some(ShortcutAction::NewTask),
            Self::Inbox => Some(ShortcutAction::OpenInbox),
            Self::Docs => Some(ShortcutAction::OpenDocs),
            Self::Settings => Some(ShortcutAction::OpenSettings),
            Self::Search => Some(ShortcutAction::SearchWorkspace),
            Self::ToggleTheme => Some(ShortcutAction::ToggleTheme),
            Self::OpenWorkspace => Some(ShortcutAction::OpenWorkspaceFolder),
            _ => None,
        }
    }

    fn category(self) -> &'static str {
        match self {
            Self::NewTask => "Task",
            Self::NewSpace => "Space",
            Self::NewFolder => "Folder",
            Self::NewList => "Folder",
            Self::NewDoc => "Doc",
            Self::NewWhiteboard => "Canvas",
            Self::NewDashboard => "Cards",
            Self::NewGoal => "Goal",
            Self::NewPerson => "Person",
            Self::NewAutomation => "Rule",
            Self::Home => "My Tasks",
            Self::Inbox => "Inbox",
            Self::Docs => "Doc",
            Self::Whiteboards => "Canvas",
            Self::Dashboards => "Chart",
            Self::Goals => "Goal",
            Self::People => "Directory",
            Self::Automations => "Rules",
            Self::Settings => "Workspace",
            Self::LockNow => "Security",
            Self::Search => "Tasks",
            Self::ToggleTheme => "Theme",
            Self::SyncGit => "Git",
            Self::OpenWorkspace => "Folder",
            Self::Refresh => "Reload",
            Self::ManageStatuses => "Statuses",
            Self::ManageTaskTypes => "Task types",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::NewTask => Icon::Plus,
            Self::NewSpace => Icon::Layers,
            Self::NewFolder => Icon::Folder,
            Self::NewList => Icon::List,
            Self::NewDoc | Self::Docs => Icon::Doc,
            Self::NewWhiteboard | Self::Whiteboards => Icon::Sticky,
            Self::NewDashboard | Self::Dashboards => Icon::Chart,
            Self::NewGoal | Self::Goals => Icon::Trophy,
            Self::NewPerson => Icon::UserPlus,
            Self::People => Icon::Users,
            Self::NewAutomation | Self::Automations => Icon::Sparkles,
            Self::Home => Icon::Home,
            Self::Inbox => Icon::Inbox,
            Self::Settings => Icon::Settings,
            Self::LockNow => Icon::Lock,
            Self::Search => Icon::Search,
            Self::ToggleTheme => Icon::Lightbulb,
            Self::SyncGit | Self::Refresh => Icon::Repeat,
            Self::OpenWorkspace => Icon::Folder,
            Self::ManageStatuses => Icon::Sliders,
            Self::ManageTaskTypes => Icon::Tag,
        }
    }

    fn action(self) -> PaletteAction {
        match self {
            Self::NewTask => PaletteAction::NewTask,
            Self::NewSpace => PaletteAction::NewSpace,
            Self::NewFolder => PaletteAction::NewFolder,
            Self::NewList => PaletteAction::NewList,
            Self::NewDoc => PaletteAction::NewDoc,
            Self::NewWhiteboard => PaletteAction::NewWhiteboard,
            Self::NewDashboard => PaletteAction::NewDashboard,
            Self::NewGoal => PaletteAction::NewGoal,
            Self::NewPerson => PaletteAction::NewPerson,
            Self::NewAutomation => PaletteAction::NewAutomation,
            Self::Home => PaletteAction::Home,
            Self::Inbox => PaletteAction::Inbox,
            Self::Docs => PaletteAction::Docs,
            Self::Whiteboards => PaletteAction::Whiteboards,
            Self::Dashboards => PaletteAction::Dashboards,
            Self::Goals => PaletteAction::Goals,
            Self::People => PaletteAction::People,
            Self::Automations => PaletteAction::Automations,
            Self::Settings => PaletteAction::OpenSettings,
            Self::LockNow => PaletteAction::LockNow,
            Self::Search => PaletteAction::Search,
            Self::ToggleTheme => PaletteAction::ToggleTheme,
            Self::SyncGit => PaletteAction::SyncGit,
            Self::OpenWorkspace => PaletteAction::OpenWorkspace,
            Self::Refresh => PaletteAction::Refresh,
            Self::ManageStatuses => PaletteAction::ManageStatuses,
            Self::ManageTaskTypes => PaletteAction::ManageTaskTypes,
        }
    }

    fn enabled(self, engine: &Engine, can_pick_folder: bool, app_lock_active: bool) -> bool {
        match self {
            Self::SyncGit => engine.can_sync_git() && !engine.git_status().is_syncing(),
            Self::OpenWorkspace => can_pick_folder,
            Self::LockNow => app_lock_active,
            Self::Settings | Self::ToggleTheme => true,
            _ => engine.has_workspace(),
        }
    }

    fn matches(self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        self.label().to_lowercase().contains(query)
            || self.keywords().to_lowercase().contains(query)
    }

    /// Extra search words, so typing "home" or "go to docs" still finds the
    /// matching navigation command.
    fn keywords(self) -> &'static str {
        match self {
            Self::Home => "home my tasks go to home go to my tasks",
            Self::Inbox => "inbox go to inbox",
            Self::Docs => "docs document go to docs",
            Self::Whiteboards => "whiteboards canvas go to whiteboards",
            Self::Dashboards => "dashboards chart go to dashboards",
            Self::Goals => "goals goal go to goals",
            Self::People => "people directory teammates go to people",
            Self::Automations => "automations rules go to automations",
            Self::Settings => "settings preferences go to settings",
            Self::LockNow => "lock screen passcode privacy security",
            Self::Search => "search find everything",
            Self::NewTask => "create add task",
            Self::NewSpace => "create add space workspace",
            Self::NewFolder => "create add folder",
            Self::NewList => "create add list",
            Self::NewDoc => "create add document",
            Self::NewWhiteboard => "create add canvas",
            Self::NewDashboard => "create add chart",
            Self::NewGoal => "create add goal",
            Self::NewPerson => "create add teammate",
            Self::NewAutomation => "create add rule",
            Self::ManageTaskTypes => "task types type manager catalogue",
            _ => "",
        }
    }
}

#[derive(Default)]
pub struct PaletteState {
    open: bool,
    query: String,
    selected: usize,
    focus: bool,
}

impl PaletteState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    #[allow(dead_code)]
    pub fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.focus = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.focus = false;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &Engine,
        can_pick_folder: bool,
        app_lock_active: bool,
        shortcuts: &BTreeMap<String, String>,
        custom_commands: &[CustomCommand],
        recent_commands: &mut Vec<String>,
    ) -> Option<PaletteAction> {
        if !self.open {
            return None;
        }

        // Consume these before the search text edit so they drive the list.
        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if escape {
            self.close();
            return None;
        }
        let up = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp));
        let down = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown));
        let enter = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));

        let mut action: Option<PaletteAction> = None;
        let mut chosen_label: Option<String> = None;
        let mut close_after = false;

        let modal = Modal::new(Id::unique("command-palette"))
            .backdrop_color(tokens.overlay)
            .frame(modal_frame(tokens))
            .area(
                Modal::default_area(Id::unique("command-palette"))
                    .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 72.0)),
            );

        let response = modal.show(ctx, |ui| {
            ui.set_width(560.0);

            let search = widgets::search_input(
                ui,
                tokens,
                &mut self.query,
                widgets::SearchInput {
                    width: 560.0,
                    height: 32.0,
                    text_size: 13.0,
                    icon_size: 15.0,
                    placeholder: "Search tasks or run a command…",
                    hint: None,
                    hint_tooltip: None,
                    id_salt: "palette-search",
                    focus_ring: true,
                    background: None,
                },
            );
            if self.focus {
                search.text.request_focus();
                self.focus = false;
            }
            if search.text.changed() {
                self.selected = 0;
            }

            ui.add_space(SPACE_4);
            let query = self.query.trim().to_lowercase();
            let mut items = build_items(
                engine,
                &query,
                can_pick_folder,
                app_lock_active,
                tokens,
                shortcuts,
                ctx.os(),
                custom_commands,
            );
            if query.is_empty() {
                let recent = recent_command_items(
                    recent_commands,
                    engine,
                    can_pick_folder,
                    app_lock_active,
                    shortcuts,
                    ctx.os(),
                    custom_commands,
                );
                if !recent.is_empty() {
                    let labels: Vec<String> =
                        recent.iter().map(|item| item.label.clone()).collect();
                    items.retain(|item| {
                        !labels
                            .iter()
                            .any(|label| label.eq_ignore_ascii_case(&item.label))
                    });
                    let mut combined = recent;
                    combined.extend(items);
                    items = combined;
                }
            }
            let count = items.len();

            if count == 0 {
                ui.add_space(SPACE_5);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Nothing matches that search.")
                            .font(fonts::regular(12.5))
                            .color(tokens.text_muted),
                    );
                });
                ui.add_space(SPACE_5);
            } else {
                if down {
                    self.selected = (self.selected + 1) % count;
                }
                if up {
                    self.selected = (self.selected + count - 1) % count;
                }
                self.selected = self.selected.min(count - 1);
                if enter {
                    if let Some(item) = items.get(self.selected) {
                        if item.enabled {
                            action = Some(item.action.clone());
                            if matches!(item.section, "Commands" | "Custom" | "Recent") {
                                chosen_label = Some(item.label.clone());
                            }
                            close_after = true;
                        }
                    }
                }

                egui::ScrollArea::vertical()
                    .id_salt("palette-results")
                    .max_height(360.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let mut last_section = "";
                        for (index, item) in items.iter().enumerate() {
                            if item.section != last_section {
                                if !last_section.is_empty() {
                                    ui.add_space(SPACE_2);
                                }
                                ui.label(
                                    RichText::new(item.section.to_uppercase())
                                        .font(fonts::medium(11.0))
                                        .color(tokens.text_faint),
                                );
                                ui.add_space(SPACE_1);
                                last_section = item.section;
                            }
                            let row = widgets::palette_row(
                                ui,
                                tokens,
                                &item.label,
                                &item.hint,
                                self.selected == index,
                                item.enabled,
                                item.leading,
                            );
                            if row.hovered() && item.enabled {
                                self.selected = index;
                            }
                            if row.clicked() && item.enabled {
                                action = Some(item.action.clone());
                                if matches!(item.section, "Commands" | "Custom" | "Recent") {
                                    chosen_label = Some(item.label.clone());
                                }
                                close_after = true;
                            }
                        }
                    });
            }

            ui.add_space(SPACE_3);
            let separator = ui.available_rect_before_wrap();
            ui.painter().hline(
                separator.x_range(),
                ui.cursor().top(),
                Stroke::new(1.0, tokens.border),
            );
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                widgets::keycap(ui, tokens, "↑↓");
                ui.label(
                    RichText::new("navigate")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(SPACE_2);
                widgets::keycap(ui, tokens, "Enter");
                ui.label(
                    RichText::new("run")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("close")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                    widgets::keycap(ui, tokens, "Esc");
                });
            });
        });

        if response.backdrop_response.clicked() {
            close_after = true;
        }
        if let Some(label) = chosen_label {
            recent_commands.retain(|existing| !existing.eq_ignore_ascii_case(&label));
            recent_commands.insert(0, label);
            recent_commands.truncate(6);
        }
        if close_after {
            self.close();
        }
        action
    }
}

struct Item {
    section: &'static str,
    label: String,
    hint: String,
    action: PaletteAction,
    enabled: bool,
    leading: Option<PaletteLeading>,
}

fn command_item(
    command: PaletteCommand,
    engine: &Engine,
    can_pick_folder: bool,
    app_lock_active: bool,
    shortcuts: &BTreeMap<String, String>,
    os: OperatingSystem,
) -> Item {
    Item {
        section: "Commands",
        label: command.label().to_owned(),
        hint: command.hint(shortcuts, os),
        action: command.action(),
        enabled: command.enabled(engine, can_pick_folder, app_lock_active),
        leading: Some(PaletteLeading::Icon(command.icon())),
    }
}

/// Rows for the selected task. They sit under their own "Task" heading so a
/// user can act on the task they are looking at without leaving the palette.
fn task_action_items(engine: &Engine, query: &str) -> Vec<Item> {
    let Some(task) = engine.selected_task() else {
        return Vec::new();
    };
    let done = task.is_done();
    let watching = engine.active_current_person().is_some_and(|person| {
        task.watchers
            .iter()
            .any(|watcher| watcher.eq_ignore_ascii_case(&person.name))
    });

    TaskAction::ALL
        .iter()
        .filter(|action| action.matches(query, done, watching))
        .map(|action| Item {
            section: "Task",
            label: action.label(done, watching).to_owned(),
            hint: action.hint().to_owned(),
            action: PaletteAction::Task(*action),
            enabled: true,
            leading: Some(PaletteLeading::Icon(action.icon(done, watching))),
        })
        .collect()
}

/// Status and priority choices for the selected task. They only appear once the
/// user types something that matches, keeping the empty palette compact.
fn task_choice_items(engine: &Engine, query: &str) -> Vec<Item> {
    let Some(task) = engine.selected_task() else {
        return Vec::new();
    };
    let mut items = Vec::new();
    let status_generic = "status".contains(query) || query.contains("status");
    for status in engine.config().statuses_for_list(task.list.as_deref()) {
        let label = format!("Set status: {}", status.name);
        if !status_generic && !label.to_lowercase().contains(query) {
            continue;
        }
        let icon = match status.kind {
            maham_engine::Status::Done => Icon::CheckCircle,
            maham_engine::Status::InProgress => Icon::Circle,
            maham_engine::Status::Todo => Icon::Circle,
        };
        items.push(Item {
            section: "Status",
            label,
            hint: "Status".to_owned(),
            action: PaletteAction::TaskStatus(status.id.clone()),
            enabled: true,
            leading: Some(PaletteLeading::Icon(icon)),
        });
    }
    let priority_generic = "priority".contains(query) || query.contains("priority");
    for priority in Priority::ALL {
        let label = format!("Set priority: {}", priority.label());
        if !priority_generic && !label.to_lowercase().contains(query) {
            continue;
        }
        items.push(Item {
            section: "Priority",
            label,
            hint: "Priority".to_owned(),
            action: PaletteAction::TaskPriority(priority),
            enabled: true,
            leading: Some(PaletteLeading::Icon(Icon::Flag)),
        });
    }
    let list_generic = ["move", "list", "location"]
        .iter()
        .any(|keyword| keyword.contains(query) || query.contains(keyword));
    for list in engine.lists() {
        let label = format!("Move to {}", display_list(list));
        if !list_generic && !label.to_lowercase().contains(query) {
            continue;
        }
        items.push(Item {
            section: "List",
            label,
            hint: "Move".to_owned(),
            action: PaletteAction::TaskMoveToList(list.clone()),
            enabled: true,
            leading: Some(PaletteLeading::Icon(Icon::List)),
        });
    }
    items
}

fn custom_command_item(command: &CustomCommand) -> Item {
    Item {
        section: "Custom",
        label: command.name.clone(),
        hint: command.action.label().to_owned(),
        action: PaletteAction::CustomCommand(command.clone()),
        enabled: true,
        leading: Some(PaletteLeading::Icon(match command.action {
            CustomCommandKind::OpenLink => Icon::ExternalLink,
            CustomCommandKind::CopyText => Icon::Doc,
        })),
    }
}

#[allow(clippy::too_many_arguments)]
fn recent_command_items(
    labels: &[String],
    engine: &Engine,
    can_pick_folder: bool,
    app_lock_active: bool,
    shortcuts: &BTreeMap<String, String>,
    os: OperatingSystem,
    custom_commands: &[CustomCommand],
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for label in labels {
        if items.len() >= 6 {
            break;
        }
        if !seen.insert(label.to_lowercase()) {
            continue;
        }
        if let Some(command) = PaletteCommand::ALL
            .iter()
            .copied()
            .find(|command| command.label() == label)
        {
            let mut item = command_item(
                command,
                engine,
                can_pick_folder,
                app_lock_active,
                shortcuts,
                os,
            );
            item.section = "Recent";
            items.push(item);
        } else if let Some(command) = custom_commands
            .iter()
            .find(|command| command.name == *label)
        {
            let mut item = custom_command_item(command);
            item.section = "Recent";
            items.push(item);
        }
    }
    items
}

#[allow(clippy::too_many_arguments)]
fn build_items(
    engine: &Engine,
    query: &str,
    can_pick_folder: bool,
    app_lock_active: bool,
    tokens: &Tokens,
    shortcuts: &BTreeMap<String, String>,
    os: OperatingSystem,
    custom_commands: &[CustomCommand],
) -> Vec<Item> {
    let mut items = Vec::new();
    let task_items = task_action_items(engine, query);

    if query.is_empty() {
        items.extend(task_items);
        for command in PaletteCommand::CURATED {
            items.push(command_item(
                command,
                engine,
                can_pick_folder,
                app_lock_active,
                shortcuts,
                os,
            ));
        }
        for command in custom_commands.iter().take(6) {
            items.push(custom_command_item(command));
        }
        return items;
    }

    items.extend(task_items);
    items.extend(task_choice_items(engine, query));
    for command in PaletteCommand::ALL {
        if command.matches(query) {
            items.push(command_item(
                command,
                engine,
                can_pick_folder,
                app_lock_active,
                shortcuts,
                os,
            ));
        }
    }
    for command in custom_commands {
        if command.name.to_lowercase().contains(query)
            || command.value.to_lowercase().contains(query)
        {
            items.push(custom_command_item(command));
        }
    }

    let matches = |haystack: &str| haystack.to_lowercase().contains(query);

    for filter in Filter::QUICK {
        let label = format!("Go to {}", filter.label());
        if matches(&label) {
            items.push(Item {
                section: "Views",
                label,
                hint: "Filter".to_owned(),
                action: PaletteAction::Filter(filter),
                enabled: true,
                leading: None,
            });
        }
    }

    let mut list_views = vec![ListFilter::Inbox];
    list_views.extend(engine.lists().iter().cloned().map(ListFilter::List));
    for list in list_views {
        let label = format!("Go to {}", display_list(list.label()));
        if matches(&label) {
            items.push(Item {
                section: "Lists",
                label,
                hint: "List".to_owned(),
                action: PaletteAction::List(list),
                enabled: true,
                leading: None,
            });
        }
    }

    let task_limit = 20;
    let mut shown = 0;
    for task in engine.tasks() {
        if shown >= task_limit {
            break;
        }
        if !task.matches_query(query) {
            continue;
        }
        let hint = match &task.list {
            Some(list) => format!("{} · {}", task.status_label(), display_list(list)),
            None => task.status_label().to_owned(),
        };
        items.push(Item {
            section: "Tasks",
            label: task.title.clone(),
            hint,
            action: PaletteAction::SelectTask(task.key()),
            enabled: true,
            leading: Some(PaletteLeading::Dot(tokens.task_status_color(task))),
        });
        shown += 1;
    }

    items
}

// ---------------------------------------------------------------------------
// New task

fn new_task_tab(ui: &mut egui::Ui, tokens: &Tokens, label: &str, active: bool) -> bool {
    let font = if active {
        fonts::semibold(13.0)
    } else {
        fonts::regular(13.0)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let width = (galley.size().x + 16.0).max(36.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 54.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    let color = if active || response.hovered() {
        tokens.text
    } else {
        tokens.text_muted
    };
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    if active {
        ui.painter().hline(
            (rect.left() + 5.0)..=(rect.right() - 5.0),
            rect.bottom() - 1.0,
            Stroke::new(2.0, tokens.text),
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn new_task_focus_color(tokens: &Tokens) -> Color32 {
    // The New task dialog echoes ClickUp's warm focus outline on the title
    // field regardless of the workspace accent scheme.
    if tokens.dark {
        Color32::from_rgb(245, 139, 59)
    } else {
        Color32::from_rgb(222, 107, 25)
    }
}

fn task_close_button(ui: &mut egui::Ui, tokens: &Tokens, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(14),
        fill,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), egui::vec2(13.0, 13.0)),
        Icon::Close,
        tokens.text_muted,
        fill,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

fn task_icon_button(
    ui: &mut egui::Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    active: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let hovered = response.hovered();
    let fill = if active {
        tokens.accent_soft
    } else if hovered {
        tokens.panel_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(14), fill);
    }
    let color = if active {
        tokens.accent
    } else if hovered {
        tokens.text
    } else {
        tokens.text_muted
    };
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), egui::vec2(15.0, 15.0)),
        icon,
        color,
        fill,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

fn task_chip(
    ui: &mut egui::Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    tint: Color32,
    accessible_name: &str,
) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(11.5), Color32::PLACEHOLDER);
    let width = 52.0 + galley.size().x;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, accessible_name));
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 16.0, rect.center().y),
            egui::vec2(13.0, 13.0),
        ),
        icon,
        tint,
        fill,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            egui::vec2(9.0, 9.0),
        ),
        Icon::ChevronDown,
        tokens.text_faint,
        fill,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn task_soft_button(
    ui: &mut egui::Ui,
    tokens: &Tokens,
    icon: Option<Icon>,
    label: &str,
    accessible_name: &str,
) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(11.5), Color32::PLACEHOLDER);
    let icon_space = if icon.is_some() { 18.0 } else { 0.0 };
    let width = (24.0 + icon_space + galley.size().x).max(36.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, accessible_name));
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    if let Some(icon) = icon {
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(
                egui::pos2(rect.left() + 16.0, rect.center().y),
                egui::vec2(12.0, 12.0),
            ),
            icon,
            tokens.text_muted,
            fill,
        );
    }
    ui.painter().galley(
        egui::pos2(
            rect.left() + 12.0 + icon_space,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        tokens.text_muted,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn task_create_split(
    ui: &mut egui::Ui,
    tokens: &Tokens,
    enabled: bool,
) -> (egui::Response, egui::Response) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(146.0, 34.0), Sense::hover());
    let split_x = rect.right() - 30.0;
    let primary_rect = Rect::from_min_max(rect.min, egui::pos2(split_x, rect.bottom()));
    let chevron_rect = Rect::from_min_max(egui::pos2(split_x, rect.top()), rect.max);
    let mut primary = ui.interact(
        primary_rect,
        ui.scope_id().with("new-task-create"),
        Sense::click(),
    );
    let mut chevron = ui.interact(
        chevron_rect,
        ui.scope_id().with("new-task-create-more"),
        Sense::click(),
    );
    primary.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "Create task"));
    chevron.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, enabled, "More create options")
    });
    let (fill, text_color, icon_color) = if !enabled {
        (tokens.panel_alt, tokens.text_faint, tokens.text_faint)
    } else if primary.hovered() || chevron.hovered() {
        (tokens.accent_hover, tokens.on_accent, tokens.on_accent)
    } else {
        (tokens.accent, tokens.on_accent, tokens.on_accent)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    if enabled && chevron.hovered() {
        ui.painter().rect_filled(
            chevron_rect,
            CornerRadius {
                nw: 0,
                ne: 6,
                sw: 0,
                se: 6,
            },
            Tokens::with_alpha(tokens.on_accent, 28),
        );
    }
    ui.painter().vline(
        split_x,
        (rect.top() + 6.0)..=(rect.bottom() - 6.0),
        Stroke::new(
            1.0,
            Tokens::with_alpha(
                if enabled {
                    Color32::BLACK
                } else {
                    tokens.border
                },
                70,
            ),
        ),
    );
    let galley = ui.painter().layout_no_wrap(
        "Create task".to_owned(),
        fonts::medium(12.5),
        Color32::PLACEHOLDER,
    );
    ui.painter().galley(
        egui::pos2(
            primary_rect.center().x - galley.size().x / 2.0,
            primary_rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text_color,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(chevron_rect.center(), egui::vec2(12.0, 12.0)),
        Icon::ChevronDown,
        icon_color,
        fill,
    );
    if enabled {
        primary = primary.on_hover_cursor(egui::CursorIcon::PointingHand);
        chevron = chevron.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    (primary, chevron)
}

fn field_kind_hint(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::LongText => "Add text",
        FieldKind::Number => "0",
        FieldKind::Currency => "0.00",
        FieldKind::Date => "YYYY-MM-DD",
        FieldKind::Labels => "Comma-separated labels",
        FieldKind::Email => "name@example.com",
        FieldKind::Phone => "Phone number",
        FieldKind::Url => "https://",
        FieldKind::Rating => "0-5",
        FieldKind::Progress | FieldKind::Percent => "0-100",
        FieldKind::Location => "lat,lng,label",
        FieldKind::DateRange => "start,end",
        FieldKind::People => "Comma-separated names",
        FieldKind::Relationship => "Comma-separated task ids",
        _ => "Value",
    }
}

/// Status a fresh New task dialog starts on before the workspace default or a
/// filter is applied.
const NEUTRAL_STATUS: &str = "todo";
/// Task type a fresh New task dialog starts on.
const DEFAULT_TASK_TYPE: &str = "task";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewTaskOther {
    Doc,
    Reminder,
    Whiteboard,
    Dashboard,
}

#[derive(Default)]
pub struct NewTaskState {
    open: bool,
    title: String,
    notes: String,
    list: Option<String>,
    priority: Priority,
    status: String,
    task_type: String,
    assignees: Vec<String>,
    due_text: String,
    tags_text: String,
    due_invalid: bool,
    focus: bool,
    error: Option<String>,
    expanded: bool,
    show_custom_fields: bool,
    field_values: BTreeMap<String, String>,
    attachments: Vec<std::path::PathBuf>,
    watch: bool,
}

/// Everything the user filled in before the task file is created.
#[derive(Debug, Clone)]
pub struct NewTaskDraft {
    pub title: String,
    pub list: Option<String>,
    pub status: String,
    pub task_type: String,
    pub assignees: Vec<String>,
    pub priority: Priority,
    pub due_date: Option<NaiveDate>,
    pub tags: Vec<String>,
    pub notes: String,
    /// Keep the modal open with the same properties after creating.
    pub another: bool,
    pub fields: BTreeMap<String, String>,
    pub attachments: Vec<std::path::PathBuf>,
    pub watchers: Vec<String>,
}

pub enum NewTaskOutcome {
    Create(NewTaskDraft),
    FromTemplate {
        template: String,
        list: Option<String>,
    },
    OpenOther(NewTaskOther),
    OpenFieldManager,
    PickAttachments,
}

impl NewTaskState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn list(&self) -> Option<&str> {
        self.list.as_deref()
    }

    pub fn open(&mut self, list: Option<String>) {
        self.open = true;
        self.title.clear();
        self.notes.clear();
        self.list = list;
        self.priority = Priority::None;
        self.status = NEUTRAL_STATUS.to_owned();
        self.task_type = DEFAULT_TASK_TYPE.to_owned();
        self.assignees.clear();
        self.due_text.clear();
        self.tags_text.clear();
        self.due_invalid = false;
        self.focus = true;
        self.error = None;
        self.expanded = false;
        self.show_custom_fields = false;
        self.field_values.clear();
        self.attachments.clear();
        self.watch = true;
    }

    /// Current title/notes for draft persistence.
    pub fn title_notes(&self) -> (String, String) {
        (self.title.clone(), self.notes.clone())
    }

    /// Restores a saved draft into an empty dialog.
    pub fn restore_draft(&mut self, title: &str, notes: &str) {
        if self.title.is_empty() && !title.is_empty() {
            self.title = title.to_owned();
        }
        if self.notes.is_empty() && !notes.is_empty() {
            self.notes = notes.to_owned();
        }
    }

    /// Reopens the dialog with every property from a draft that failed
    /// validation (for example a missing required custom field).
    pub fn restore_draft_state(&mut self, draft: &NewTaskDraft, message: String) {
        self.open = true;
        self.title = draft.title.clone();
        self.notes = draft.notes.clone();
        self.list = draft.list.clone();
        self.priority = draft.priority;
        self.status = draft.status.clone();
        self.task_type = draft.task_type.clone();
        self.assignees = draft.assignees.clone();
        self.due_text = draft
            .due_date
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        self.tags_text = draft.tags.join(", ");
        self.due_invalid = false;
        self.focus = true;
        self.error = Some(message);
        self.show_custom_fields = true;
        self.field_values = draft.fields.clone();
        self.attachments = draft.attachments.clone();
        self.watch = !draft.watchers.is_empty();
    }

    /// Prefills the due-date text (calendar click-to-create).
    pub fn set_due_text(&mut self, text: String) {
        self.due_text = text;
        self.due_invalid = false;
    }

    /// Adds files chosen by the shell's attachment picker.
    pub fn add_attachments(&mut self, paths: Vec<std::path::PathBuf>) {
        for path in paths {
            if !self.attachments.contains(&path) {
                self.attachments.push(path);
            }
        }
    }

    /// Applies the list's default task type unless a filter already chose one.
    pub fn apply_default_task_type(&mut self, task_type: String) {
        if self.task_type == DEFAULT_TASK_TYPE {
            self.task_type = task_type;
        }
    }

    /// Applies the workspace default status unless a filter already chose one.
    pub fn apply_default_status(&mut self, status: String) {
        if self.status == NEUTRAL_STATUS {
            self.status = status;
        }
    }

    /// Prefills the dialog from the active filters.
    ///
    /// Only fields still at their neutral value are filled, so a status or list
    /// chosen by another flow wins. `status` must be a concrete status id that
    /// still exists; callers pass `None` for preset filters such as "To do".
    pub fn apply_filter_defaults(
        &mut self,
        status: Option<String>,
        priority: Option<Priority>,
        assignee: Option<String>,
        tag: Option<String>,
        task_type: Option<String>,
        due_today: bool,
    ) {
        if self.status == NEUTRAL_STATUS {
            if let Some(status) = status {
                self.status = status;
            }
        }
        if self.priority == Priority::None {
            self.priority = priority.unwrap_or(Priority::None);
        }
        if self.assignees.is_empty() {
            self.assignees.extend(assignee);
        }
        if self.tags_text.trim().is_empty() {
            self.tags_text = tag.unwrap_or_default();
        }
        if self.task_type == DEFAULT_TASK_TYPE {
            self.task_type = task_type.unwrap_or_else(|| DEFAULT_TASK_TYPE.to_owned());
        }
        if due_today && self.due_text.trim().is_empty() {
            self.due_text = Local::now().format("%Y-%m-%d").to_string();
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.title.clear();
        self.notes.clear();
        self.list = None;
        self.priority = Priority::None;
        self.status = NEUTRAL_STATUS.to_owned();
        self.task_type = DEFAULT_TASK_TYPE.to_owned();
        self.assignees.clear();
        self.due_text.clear();
        self.tags_text.clear();
        self.due_invalid = false;
        self.focus = false;
        self.expanded = false;
        self.show_custom_fields = false;
        self.field_values.clear();
        self.attachments.clear();
        self.watch = true;
    }

    /// Reopens the dialog after "Create & add another", keeping the chosen
    /// location, status, type, priority, and assignees while clearing text.
    pub fn reopen(&mut self) {
        self.open = true;
        self.title.clear();
        self.notes.clear();
        self.tags_text.clear();
        self.due_text.clear();
        self.due_invalid = false;
        self.focus = true;
        self.error = None;
        self.field_values.clear();
        self.attachments.clear();
    }

    /// Returns the finished draft when the user confirms.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        lists: &[String],
        config: &WorkspaceConfig,
        task_types: &[TaskTypeDef],
    ) -> Option<NewTaskOutcome> {
        if !self.open {
            return None;
        }

        let statuses = config.statuses_for_list(self.list.as_deref()).to_vec();
        if !statuses.iter().any(|status| status.id == self.status) {
            self.status = config
                .default_status_for_list(self.list.as_deref())
                .id
                .clone();
        }
        if !task_types
            .iter()
            .any(|task_type| task_type.id == self.task_type)
        {
            self.task_type = task_types
                .first()
                .map(|task_type| task_type.id.clone())
                .unwrap_or_else(|| DEFAULT_TASK_TYPE.to_owned());
        }
        let field_defs: Vec<FieldDef> = config
            .fields_for_list(self.list.as_deref())
            .into_iter()
            .filter(|field| !matches!(field.kind, FieldKind::Formula | FieldKind::Rollup))
            .cloned()
            .collect();
        self.field_values
            .retain(|id, _| field_defs.iter().any(|field| &field.id == id));
        let focus_color = new_task_focus_color(tokens);

        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if escape {
            self.close();
            return None;
        }
        let enter = ctx.input(|input| input.key_pressed(Key::Enter));
        let submit_combo =
            ctx.input(|input| input.modifiers.command && input.key_pressed(Key::Enter));

        let mut submitted = false;
        let mut close = false;
        let mut another = false;
        let mut template_request: Option<String> = None;
        let mut other_tab: Option<NewTaskOther> = None;
        let mut open_field_manager = false;
        let mut pick_attachments = false;
        let mut remove_attachment: Option<usize> = None;

        let modal = Modal::new(Id::unique("new-task"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .inner_margin(Margin::ZERO)
                    .shadow(Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                Modal::default_area(Id::unique("new-task"))
                    .default_size(egui::vec2(690.0, 580.0))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );

        let response = modal.show(ctx, |ui| {
            let width = if self.expanded { 860.0 } else { 650.0 };
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;

            // Header tabs + window actions.
            let header_width = ui.available_width();
            let (header_rect, _) =
                ui.allocate_exact_size(egui::vec2(header_width, 54.0), Sense::hover());
            ui.painter().hline(
                header_rect.x_range(),
                header_rect.bottom(),
                Stroke::new(1.0, tokens.border),
            );
            let inner_header = Rect::from_min_max(
                egui::pos2(header_rect.left() + 22.0, header_rect.top()),
                egui::pos2(header_rect.right() - 18.0, header_rect.bottom()),
            );
            let mut header_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner_header)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            header_ui.spacing_mut().item_spacing.x = 8.0;
            for (label, other) in [
                ("Task", None),
                ("Doc", Some(NewTaskOther::Doc)),
                ("Reminder", Some(NewTaskOther::Reminder)),
                ("Whiteboard", Some(NewTaskOther::Whiteboard)),
                ("Dashboard", Some(NewTaskOther::Dashboard)),
            ] {
                if new_task_tab(&mut header_ui, tokens, label, other.is_none()) {
                    if let Some(other) = other {
                        other_tab = Some(other);
                    }
                }
            }
            header_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if task_close_button(ui, tokens, "Close new task").clicked() {
                    close = true;
                }
                if task_icon_button(
                    ui,
                    tokens,
                    Icon::Maximize,
                    if self.expanded {
                        "Collapse new task dialog"
                    } else {
                        "Expand new task dialog"
                    },
                    self.expanded,
                )
                .clicked()
                {
                    self.expanded = !self.expanded;
                }
            });

            // Scrollable body.
            let body_height = if self.expanded { 620.0 } else { 424.0 };
            egui::ScrollArea::vertical()
                .id_salt("new-task-body")
                .max_height(body_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    Frame::NONE
                        .inner_margin(Margin {
                            left: 24,
                            right: 24,
                            top: 16,
                            bottom: 10,
                        })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 0.0;

                            // List and task type chips.
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let list_label =
                                    self.list.as_deref().map(list_name).unwrap_or("Inbox");
                                let list_response = task_chip(
                                    ui,
                                    tokens,
                                    Icon::List,
                                    list_label,
                                    tokens.text_muted,
                                    &format!("List: {list_label}"),
                                );
                                egui::Popup::menu(&list_response).show(|ui| {
                                    widgets::menu_ui(ui, tokens);
                                    ui.set_min_width(240.0);
                                    widgets::menu_header(ui, tokens, "Select list");
                                    if widgets::menu_item_selected(
                                        ui,
                                        tokens,
                                        Icon::Inbox,
                                        "Inbox",
                                        tokens.text_muted,
                                        self.list.is_none(),
                                    )
                                    .clicked()
                                    {
                                        self.list = None;
                                        ui.close();
                                    }
                                    for name in lists {
                                        let label = display_list(name);
                                        if widgets::menu_item_selected(
                                            ui,
                                            tokens,
                                            Icon::List,
                                            &label,
                                            tokens.text_muted,
                                            self.list.as_deref() == Some(name.as_str()),
                                        )
                                        .clicked()
                                        {
                                            self.list = Some(name.clone());
                                            ui.close();
                                        }
                                    }
                                });

                                let current_type =
                                    task_types.iter().find(|item| item.id == self.task_type);
                                let type_label = current_type
                                    .map(|item| item.name.as_str())
                                    .unwrap_or("Task");
                                let type_icon = current_type
                                    .map(|item| widgets::task_type_icon(&item.icon))
                                    .unwrap_or(Icon::List);
                                let type_color = current_type
                                    .and_then(|item| crate::theme::parse_color(&item.color))
                                    .unwrap_or(tokens.text_muted);
                                let type_response = task_chip(
                                    ui,
                                    tokens,
                                    type_icon,
                                    type_label,
                                    type_color,
                                    &format!("Task type: {type_label}"),
                                );
                                egui::Popup::menu(&type_response).show(|ui| {
                                    widgets::menu_ui(ui, tokens);
                                    ui.set_min_width(210.0);
                                    for task_type in task_types {
                                        let icon = widgets::task_type_icon(&task_type.icon);
                                        let color = crate::theme::parse_color(&task_type.color)
                                            .unwrap_or(tokens.text_muted);
                                        if widgets::menu_item_selected(
                                            ui,
                                            tokens,
                                            icon,
                                            &task_type.name,
                                            color,
                                            task_type.id == self.task_type,
                                        )
                                        .clicked()
                                        {
                                            self.task_type = task_type.id.clone();
                                            ui.close();
                                        }
                                    }
                                });
                            });
                            ui.add_space(10.0);

                            // Title input.
                            let title_frame = Frame::NONE
                                .fill(tokens.bg)
                                .stroke(Stroke::new(1.0, tokens.border_strong))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(12, 11));
                            let title_field = title_frame.show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let response = ui
                                    .add(
                                        TextEdit::singleline(&mut self.title)
                                            .font(fonts::semibold(15.0))
                                            .text_color(tokens.text)
                                            .hint_text("Task Name or type '/' for commands")
                                            .frame(Frame::NONE)
                                            .margin(Margin::ZERO)
                                            .desired_width(f32::INFINITY)
                                            .id_salt("new-task-title"),
                                    )
                                    .accessible_name("New task title");
                                if self.focus {
                                    response.request_focus();
                                    self.focus = false;
                                }
                                if response.changed() {
                                    self.error = None;
                                }
                                if enter && response.has_focus() && !self.title.trim().is_empty() {
                                    submitted = true;
                                    close = true;
                                }
                                response
                            });
                            if title_field.inner.has_focus() {
                                ui.painter().rect_stroke(
                                    title_field.response.rect,
                                    CornerRadius::same(8),
                                    Stroke::new(1.5, focus_color),
                                    StrokeKind::Inside,
                                );
                            }
                            ui.add_space(8.0);

                            // Description / notes.
                            let notes_response = ui.add(
                                TextEdit::multiline(&mut self.notes)
                                    .font(fonts::regular(13.0))
                                    .text_color(tokens.text)
                                    .hint_text("Add description, or write with AI")
                                    .frame(Frame::NONE)
                                    .margin(Margin::symmetric(2, 6))
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(4)
                                    .id_salt("new-task-notes"),
                            );
                            notes_response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::TextInput,
                                    true,
                                    "New task notes",
                                )
                            });
                            ui.add_space(10.0);

                            // Compact property chips.
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                                status_field(ui, tokens, &statuses, &mut self.status);

                                let active_people: Vec<_> = config
                                    .people
                                    .iter()
                                    .filter(|person| person.is_active())
                                    .collect();
                                if !active_people.is_empty() {
                                    let assignee_tint = if self.assignees.is_empty() {
                                        tokens.text_muted
                                    } else {
                                        tokens.accent
                                    };
                                    let assignee_response = task_chip(
                                        ui,
                                        tokens,
                                        Icon::Users,
                                        "Assignee",
                                        assignee_tint,
                                        "Assignee",
                                    );
                                    egui::Popup::menu(&assignee_response).show(|ui| {
                                        widgets::menu_ui(ui, tokens);
                                        ui.set_min_width(220.0);
                                        widgets::menu_header(ui, tokens, "Assignees");
                                        for person in &active_people {
                                            let selected = self.assignees.iter().any(|assignee| {
                                                assignee.eq_ignore_ascii_case(&person.name)
                                            });
                                            let color = crate::theme::parse_color(&person.color)
                                                .unwrap_or(tokens.accent);
                                            let label = if person.is_agent() {
                                                format!("{} · AI", person.name)
                                            } else {
                                                person.name.clone()
                                            };
                                            if widgets::menu_item_selected(
                                                ui,
                                                tokens,
                                                Icon::Users,
                                                &label,
                                                color,
                                                selected,
                                            )
                                            .clicked()
                                            {
                                                if selected {
                                                    self.assignees.retain(|assignee| {
                                                        !assignee.eq_ignore_ascii_case(&person.name)
                                                    });
                                                } else {
                                                    self.assignees.push(person.name.clone());
                                                }
                                            }
                                        }
                                    });
                                }

                                let due_valid = parse_due(&self.due_text).ok().flatten();
                                let due_label = if self.due_text.trim().is_empty() {
                                    "Due date".to_owned()
                                } else if let Some(date) = due_valid {
                                    date.format("%b %-d").to_string()
                                } else {
                                    "Due date".to_owned()
                                };
                                let due_tint = if self.due_invalid {
                                    tokens.danger
                                } else if due_valid.is_some() {
                                    tokens.accent
                                } else {
                                    tokens.text_muted
                                };
                                let due_response = task_chip(
                                    ui,
                                    tokens,
                                    Icon::Calendar,
                                    &due_label,
                                    due_tint,
                                    "Due date",
                                );
                                egui::Popup::menu(&due_response)
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show(|ui| {
                                        widgets::menu_ui(ui, tokens);
                                        ui.set_min_width(240.0);
                                        widgets::menu_header(ui, tokens, "Due date");
                                        let edit = ui
                                            .add(
                                                TextEdit::singleline(&mut self.due_text)
                                                    .hint_text("YYYY-MM-DD")
                                                    .font(fonts::regular(12.5))
                                                    .desired_width(f32::INFINITY)
                                                    .margin(Margin::symmetric(8, 6))
                                                    .id_salt("new-task-due"),
                                            )
                                            .accessible_name("New task due date");
                                        if edit.changed() {
                                            self.due_invalid = false;
                                        }
                                        if self.due_invalid {
                                            ui.label(
                                                RichText::new("Use a date like 2026-12-01.")
                                                    .font(fonts::regular(10.5))
                                                    .color(tokens.danger),
                                            );
                                        }
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            if widgets::button(
                                                ui,
                                                tokens,
                                                "Today",
                                                ButtonStyle::Secondary,
                                                false,
                                            )
                                            .clicked()
                                            {
                                                self.due_text =
                                                    Local::now().format("%Y-%m-%d").to_string();
                                                self.due_invalid = false;
                                                ui.close();
                                            }
                                            if widgets::button(
                                                ui,
                                                tokens,
                                                "Tomorrow",
                                                ButtonStyle::Secondary,
                                                false,
                                            )
                                            .clicked()
                                            {
                                                self.due_text = (Local::now().date_naive()
                                                    + chrono::Duration::days(1))
                                                .format("%Y-%m-%d")
                                                .to_string();
                                                self.due_invalid = false;
                                                ui.close();
                                            }
                                            if widgets::button(
                                                ui,
                                                tokens,
                                                "Clear",
                                                ButtonStyle::Ghost,
                                                false,
                                            )
                                            .clicked()
                                            {
                                                self.due_text.clear();
                                                self.due_invalid = false;
                                                ui.close();
                                            }
                                        });
                                    });

                                let priority_label = if self.priority == Priority::None {
                                    "Priority".to_owned()
                                } else {
                                    self.priority.label().to_owned()
                                };
                                let priority_tint = if self.priority == Priority::None {
                                    tokens.text_muted
                                } else {
                                    tokens.priority_color(self.priority)
                                };
                                let priority_response = task_chip(
                                    ui,
                                    tokens,
                                    Icon::Flag,
                                    &priority_label,
                                    priority_tint,
                                    "Priority",
                                );
                                egui::Popup::menu(&priority_response).show(|ui| {
                                    widgets::menu_ui(ui, tokens);
                                    ui.set_min_width(200.0);
                                    for priority in Priority::ALL {
                                        let color = tokens.priority_color(priority);
                                        if widgets::menu_item_selected(
                                            ui,
                                            tokens,
                                            Icon::Flag,
                                            priority.label(),
                                            color,
                                            priority == self.priority,
                                        )
                                        .clicked()
                                        {
                                            self.priority = priority;
                                            ui.close();
                                        }
                                    }
                                });

                                let tags = parse_tags(&self.tags_text);
                                let tags_label = if tags.is_empty() {
                                    "Tags".to_owned()
                                } else if tags.len() == 1 {
                                    tags[0].clone()
                                } else {
                                    format!("Tags · {}", tags.len())
                                };
                                let tags_tint = if tags.is_empty() {
                                    tokens.text_muted
                                } else {
                                    tokens.accent
                                };
                                let tags_response = task_chip(
                                    ui,
                                    tokens,
                                    Icon::Tag,
                                    &tags_label,
                                    tags_tint,
                                    "Tags",
                                );
                                egui::Popup::menu(&tags_response)
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show(|ui| {
                                        widgets::menu_ui(ui, tokens);
                                        ui.set_min_width(240.0);
                                        widgets::menu_header(ui, tokens, "Tags");
                                        ui.add(
                                            TextEdit::singleline(&mut self.tags_text)
                                                .font(fonts::regular(12.5))
                                                .hint_text("Comma-separated, e.g. design, launch")
                                                .desired_width(f32::INFINITY)
                                                .margin(Margin::symmetric(8, 6))
                                                .id_salt("new-task-tags"),
                                        )
                                        .accessible_name("New task tags");
                                        ui.label(
                                            RichText::new("Separate tags with commas.")
                                                .font(fonts::regular(10.0))
                                                .color(tokens.text_faint),
                                        );
                                    });

                                let more_response = task_chip(
                                    ui,
                                    tokens,
                                    Icon::Plus,
                                    "More",
                                    tokens.text_muted,
                                    "More task options",
                                );
                                egui::Popup::menu(&more_response).show(|ui| {
                                    widgets::menu_ui(ui, tokens);
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::Plus,
                                        "Create & add another",
                                        tokens.text,
                                    )
                                    .clicked()
                                    {
                                        if !self.title.trim().is_empty() {
                                            submitted = true;
                                            another = true;
                                        }
                                        ui.close();
                                    }
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::Sliders,
                                        if self.show_custom_fields {
                                            "Hide custom fields"
                                        } else {
                                            "Show custom fields"
                                        },
                                        tokens.text_muted,
                                    )
                                    .clicked()
                                    {
                                        self.show_custom_fields = !self.show_custom_fields;
                                        ui.close();
                                    }
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::Close,
                                        "Clear details",
                                        tokens.text_muted,
                                    )
                                    .clicked()
                                    {
                                        self.priority = Priority::None;
                                        self.assignees.clear();
                                        self.due_text.clear();
                                        self.tags_text.clear();
                                        self.due_invalid = false;
                                        self.field_values.clear();
                                        ui.close();
                                    }
                                });
                            });

                            if self.due_invalid {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Use a date like 2026-12-01.")
                                        .font(fonts::regular(10.5))
                                        .color(tokens.danger),
                                );
                            }
                            if let Some(error) = &self.error {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(error)
                                        .font(fonts::regular(11.5))
                                        .color(tokens.danger),
                                );
                            }

                            ui.add_space(18.0);
                            ui.label(
                                RichText::new("Fields")
                                    .font(fonts::semibold(11.0))
                                    .color(tokens.text_muted),
                            );
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                                if task_soft_button(
                                    ui,
                                    tokens,
                                    None,
                                    if self.show_custom_fields {
                                        "Hide custom fields"
                                    } else {
                                        "Show custom fields"
                                    },
                                    "Show custom fields",
                                )
                                .clicked()
                                {
                                    self.show_custom_fields = !self.show_custom_fields;
                                }
                                if task_soft_button(
                                    ui,
                                    tokens,
                                    Some(Icon::Plus),
                                    "Create new field",
                                    "Create new field",
                                )
                                .clicked()
                                {
                                    open_field_manager = true;
                                }
                            });

                            if self.show_custom_fields {
                                ui.add_space(8.0);
                                Frame::NONE
                                    .fill(tokens.panel_alt)
                                    .stroke(Stroke::new(1.0, tokens.border))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        if field_defs.is_empty() {
                                            ui.label(
                                                RichText::new(
                                                    "No custom fields for this list yet.",
                                                )
                                                .font(fonts::regular(11.0))
                                                .color(tokens.text_faint),
                                            );
                                        }
                                        for field in &field_defs {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 10.0;
                                                let label = if field.required {
                                                    format!("{} *", field.name)
                                                } else {
                                                    field.name.clone()
                                                };
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(150.0, 24.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.add(Label::new(
                                                            RichText::new(label)
                                                                .font(fonts::regular(11.5))
                                                                .color(tokens.text_muted),
                                                        ));
                                                    },
                                                );
                                                let value = self
                                                    .field_values
                                                    .entry(field.id.clone())
                                                    .or_default();
                                                match field.kind {
                                                    FieldKind::Checkbox => {
                                                        let mut checked = matches!(
                                                            value
                                                                .trim()
                                                                .to_ascii_lowercase()
                                                                .as_str(),
                                                            "true" | "yes" | "done" | "1"
                                                        );
                                                        if widgets::checkbox(
                                                            ui,
                                                            tokens,
                                                            &field.name,
                                                            &mut checked,
                                                        )
                                                        .clicked()
                                                        {
                                                            *value = if checked {
                                                                "true".to_owned()
                                                            } else {
                                                                "false".to_owned()
                                                            };
                                                        }
                                                    }
                                                    FieldKind::Select => {
                                                        let selected = if value.is_empty() {
                                                            "Empty"
                                                        } else {
                                                            value.as_str()
                                                        };
                                                        egui::ComboBox::from_id_salt((
                                                            "new-task-field-select",
                                                            &field.id,
                                                        ))
                                                        .selected_text(selected)
                                                        .width(220.0)
                                                        .show_ui(ui, |ui| {
                                                            ui.selectable_value(
                                                                value,
                                                                String::new(),
                                                                "Empty",
                                                            );
                                                            for option in &field.options {
                                                                ui.selectable_value(
                                                                    value,
                                                                    option.clone(),
                                                                    option,
                                                                );
                                                            }
                                                        });
                                                    }
                                                    _ => {
                                                        ui.add(
                                                            TextEdit::singleline(value)
                                                                .font(fonts::regular(12.0))
                                                                .hint_text(field_kind_hint(
                                                                    field.kind,
                                                                ))
                                                                .desired_width(230.0)
                                                                .margin(Margin::symmetric(8, 5))
                                                                .id_salt((
                                                                    "new-task-field-input",
                                                                    &field.id,
                                                                )),
                                                        )
                                                        .accessible_name(format!(
                                                            "New task {}",
                                                            field.name
                                                        ));
                                                    }
                                                }
                                            });
                                            ui.add_space(4.0);
                                        }
                                    });
                            }

                            if !self.attachments.is_empty() {
                                ui.add_space(10.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                                    ui.label(
                                        RichText::new("Attachments")
                                            .font(fonts::medium(11.0))
                                            .color(tokens.text_muted),
                                    );
                                    for (index, path) in self.attachments.iter().enumerate() {
                                        let name = path
                                            .file_name()
                                            .and_then(|name| name.to_str())
                                            .unwrap_or("file")
                                            .to_owned();
                                        Frame::NONE
                                            .fill(tokens.panel_alt)
                                            .stroke(Stroke::new(1.0, tokens.border))
                                            .corner_radius(CornerRadius::same(4))
                                            .inner_margin(Margin::symmetric(8, 4))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    ui.label(
                                                        RichText::new(name)
                                                            .font(fonts::regular(10.5))
                                                            .color(tokens.text_muted),
                                                    );
                                                    if widgets::icon_button_sized(
                                                        ui,
                                                        tokens,
                                                        Icon::Close,
                                                        "Remove attachment",
                                                        false,
                                                        16.0,
                                                    )
                                                    .clicked()
                                                    {
                                                        remove_attachment = Some(index);
                                                    }
                                                });
                                            });
                                    }
                                });
                            }
                        });
                });

            // Footer.
            let footer_width = ui.available_width();
            let (rule, _) = ui.allocate_exact_size(egui::vec2(footer_width, 1.0), Sense::hover());
            ui.painter().hline(
                rule.x_range(),
                rule.center().y,
                Stroke::new(1.0, tokens.border),
            );
            Frame::NONE
                .inner_margin(Margin {
                    left: 24,
                    right: 24,
                    top: 10,
                    bottom: 12,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let templates_response = task_soft_button(
                            ui,
                            tokens,
                            Some(Icon::Sparkles),
                            "Templates",
                            "Templates",
                        );
                        egui::Popup::menu(&templates_response).show(|ui| {
                            ui.set_min_width(220.0);
                            widgets::menu_ui(ui, tokens);
                            if config.task_templates.is_empty() {
                                widgets::menu_header(ui, tokens, "No task templates yet");
                            }
                            for template in &config.task_templates {
                                if widgets::menu_item(
                                    ui,
                                    tokens,
                                    Icon::Layers,
                                    &template.name,
                                    tokens.text,
                                )
                                .clicked()
                                {
                                    template_request = Some(template.id.clone());
                                    close = true;
                                    ui.close();
                                }
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let can_create = !self.title.trim().is_empty();
                            let (create_response, more_response) =
                                task_create_split(ui, tokens, can_create);
                            egui::Popup::menu(&more_response).show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                if widgets::menu_item(
                                    ui,
                                    tokens,
                                    Icon::Plus,
                                    "Create & add another",
                                    if can_create {
                                        tokens.text
                                    } else {
                                        tokens.text_faint
                                    },
                                )
                                .clicked()
                                {
                                    if can_create {
                                        submitted = true;
                                        another = true;
                                    }
                                    ui.close();
                                }
                            });
                            if create_response.clicked() && can_create {
                                submitted = true;
                                close = true;
                            }
                            if self.watch {
                                ui.label(
                                    RichText::new("1")
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_muted),
                                );
                            }
                            if task_icon_button(
                                ui,
                                tokens,
                                Icon::Bell,
                                if self.watch {
                                    "Stop watching task"
                                } else {
                                    "Watch task"
                                },
                                self.watch,
                            )
                            .clicked()
                            {
                                self.watch = !self.watch;
                            }
                            if task_icon_button(
                                ui,
                                tokens,
                                Icon::Paperclip,
                                "Attach files",
                                !self.attachments.is_empty(),
                            )
                            .clicked()
                            {
                                pick_attachments = true;
                            }
                        });
                    });
                });
        });

        if response.backdrop_response.clicked() {
            close = true;
        }
        if let Some(index) = remove_attachment {
            if index < self.attachments.len() {
                self.attachments.remove(index);
            }
        }
        if pick_attachments {
            return Some(NewTaskOutcome::PickAttachments);
        }
        if open_field_manager {
            return Some(NewTaskOutcome::OpenFieldManager);
        }
        if let Some(other) = other_tab {
            self.close();
            return Some(NewTaskOutcome::OpenOther(other));
        }
        if submit_combo && !self.title.trim().is_empty() {
            submitted = true;
            close = true;
        }

        let mut draft = None;
        if submitted {
            match parse_due(&self.due_text) {
                Ok(due_date) => {
                    let watcher = config
                        .people
                        .iter()
                        .find(|person| person.id == "you" && person.is_active())
                        .or_else(|| config.people.iter().find(|person| person.is_active()))
                        .map(|person| person.name.clone());
                    let watchers: Vec<String> = if self.watch {
                        watcher.into_iter().collect()
                    } else {
                        Vec::new()
                    };
                    draft = Some(NewTaskDraft {
                        title: self.title.trim().to_owned(),
                        list: self.list.clone(),
                        status: self.status.clone(),
                        task_type: self.task_type.clone(),
                        assignees: self.assignees.clone(),
                        priority: self.priority,
                        due_date,
                        tags: parse_tags(&self.tags_text),
                        notes: self.notes.clone(),
                        another,
                        fields: self
                            .field_values
                            .iter()
                            .filter(|(_, value)| !value.trim().is_empty())
                            .map(|(id, value)| (id.clone(), value.clone()))
                            .collect(),
                        attachments: self.attachments.clone(),
                        watchers,
                    });
                }
                Err(()) => {
                    self.due_invalid = true;
                    close = false;
                }
            }
        }
        if let Some(template) = template_request {
            let list = self.list.clone();
            self.close();
            return Some(NewTaskOutcome::FromTemplate { template, list });
        }
        if close {
            self.close();
        }
        draft.map(NewTaskOutcome::Create)
    }
}

fn parse_due(raw: &str) -> Result<Option<NaiveDate>, ()> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map(Some)
        .map_err(|_| ())
}

fn parse_tags(raw: &str) -> Vec<String> {
    raw.split([',', ';'])
        .flat_map(str::split_whitespace)
        .map(|tag| tag.trim().trim_start_matches('#').to_owned())
        .filter(|tag| !tag.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// List create / rename

#[derive(Debug, Clone, Default)]
pub enum ListEditMode {
    #[default]
    Create,
    Rename {
        from: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEditAction {
    Create {
        space: String,
        folder: Option<String>,
        name: String,
    },
    CreateFromTemplate {
        space: String,
        folder: Option<String>,
        name: Option<String>,
        template: String,
        shift_dates: bool,
    },
    Rename {
        from: String,
        to: String,
    },
}

#[derive(Default)]
pub struct ListEditorState {
    open: bool,
    mode: ListEditMode,
    name: String,
    spaces: Vec<String>,
    space_colors: std::collections::BTreeMap<String, egui::Color32>,
    space: String,
    folders: Vec<String>,
    folder: Option<String>,
    template: Option<String>,
    shift_dates: bool,
    focus: bool,
}

impl ListEditorState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open_create(
        &mut self,
        spaces: Vec<String>,
        folders: Vec<String>,
        space: Option<String>,
        folder: Option<String>,
        space_colors: std::collections::BTreeMap<String, egui::Color32>,
    ) {
        self.open = true;
        self.mode = ListEditMode::Create;
        self.name.clear();
        self.space = space.unwrap_or_else(|| spaces.first().cloned().unwrap_or_default());
        self.spaces = spaces;
        self.space_colors = space_colors;
        self.folders = folders;
        self.folder = folder.map(|folder| {
            folder
                .strip_prefix(&format!("{}/", list_space(&folder).unwrap_or_default()))
                .unwrap_or(&folder)
                .to_owned()
        });
        self.template = None;
        self.shift_dates = false;
        self.focus = true;
    }

    pub fn open_rename(&mut self, from: &str) {
        self.open = true;
        self.mode = ListEditMode::Rename {
            from: from.to_owned(),
        };
        self.name = list_name(from).to_owned();
        self.space = list_space(from).unwrap_or_default().to_owned();
        self.folder = list_folder(from).map(str::to_owned);
        self.spaces.clear();
        self.folders.clear();
        self.focus = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.mode = ListEditMode::Create;
        self.name.clear();
        self.spaces.clear();
        self.space.clear();
        self.folders.clear();
        self.folder = None;
        self.template = None;
        self.shift_dates = false;
        self.focus = false;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        templates: &[ListTemplate],
    ) -> Option<ListEditAction> {
        if !self.open {
            return None;
        }

        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if escape {
            self.close();
            return None;
        }
        let enter = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));

        let renaming = matches!(self.mode, ListEditMode::Rename { .. });
        let mut submitted = false;
        let mut close = false;

        let frame = Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(RADIUS_XL))
            .inner_margin(Margin::ZERO)
            .shadow(Shadow {
                offset: [0, 18],
                blur: 48,
                spread: 0,
                color: tokens.shadow,
            });
        let modal = Modal::new(Id::unique("list-editor"))
            .backdrop_color(tokens.overlay)
            .frame(frame)
            .area(
                Modal::default_area(Id::unique("list-editor"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, -20.0)),
            );

        let response = modal.show(ctx, |ui| {
            ui.set_width(520.0);
            ui.spacing_mut().item_spacing.y = 0.0;

            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.label(
                    RichText::new(if renaming { "Rename List" } else { "Create List" })
                        .font(fonts::semibold(18.0))
                        .color(tokens.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(14.0);
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.label(
                    RichText::new(if renaming {
                        "Rename this list. Its tasks stay where they are."
                    } else {
                        "Lists are folders inside a space. Every task in the list is a Markdown file."
                    })
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
                );
            });
            ui.add_space(18.0);

            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.set_width(480.0);
                    if !renaming {
                        ui.label(
                            RichText::new("Space")
                                .font(fonts::medium(12.0))
                                .color(tokens.text_muted),
                        );
                        ui.add_space(6.0);
                        let (field, response) =
                            ui.allocate_exact_size(egui::vec2(480.0, 34.0), Sense::click());
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                format!("Space: {}", self.space),
                            )
                        });
                        ui.painter().rect(
                            field,
                            CornerRadius::same(RADIUS_SM),
                            tokens.panel_alt,
                            Stroke::new(1.0, tokens.border),
                            StrokeKind::Inside,
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                egui::pos2(field.left() + 17.0, field.center().y),
                                egui::vec2(14.0, 14.0),
                            ),
                            Icon::Folder,
                            tokens.accent,
                            Color32::TRANSPARENT,
                        );
                        ui.painter().text(
                            egui::pos2(field.left() + 33.0, field.center().y),
                            Align2::LEFT_CENTER,
                            &self.space,
                            fonts::regular(13.0),
                            tokens.text,
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                egui::pos2(field.right() - 16.0, field.center().y),
                                egui::vec2(11.0, 11.0),
                            ),
                            Icon::ChevronDown,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        egui::Popup::menu(&response).show(|ui| {
                            widgets::menu_ui(ui, tokens);
                            for space in &self.spaces {
                                let selected = *space == self.space;
                                if widgets::menu_item_selected(
                                    ui,
                                    tokens,
                                    Icon::Folder,
                                    space,
                                    if selected {
                                        tokens.accent
                                    } else {
                                        self.space_colors
                                            .get(space)
                                            .copied()
                                            .unwrap_or(tokens.info)
                                    },
                                    selected,
                                )
                                .clicked()
                                {
                                    self.space = space.clone();
                                    ui.close();
                                }
                            }
                        });
                        ui.add_space(14.0);

                        let mut folder_names: Vec<String> = self
                            .folders
                            .iter()
                            .filter(|folder| list_space(folder) == Some(self.space.as_str()))
                            .map(|folder| {
                                folder
                                    .strip_prefix(&format!("{}/", self.space))
                                    .unwrap_or(folder)
                                    .to_owned()
                            })
                            .collect();
                        folder_names.sort_by_key(|name| name.to_lowercase());
                        if let Some(folder) = &self.folder {
                            if !folder_names.iter().any(|name| name == folder) {
                                self.folder = None;
                            }
                        }
                        ui.label(
                            RichText::new("Folder (optional)")
                                .font(fonts::medium(12.0))
                                .color(tokens.text_muted),
                        );
                        ui.add_space(6.0);
                        let (folder_field, folder_response) =
                            ui.allocate_exact_size(egui::vec2(480.0, 34.0), Sense::click());
                        folder_response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                format!(
                                    "Folder: {}",
                                    self.folder.as_deref().unwrap_or("No folder")
                                ),
                            )
                        });
                        ui.painter().rect(
                            folder_field,
                            CornerRadius::same(RADIUS_SM),
                            tokens.panel_alt,
                            Stroke::new(1.0, tokens.border),
                            StrokeKind::Inside,
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                egui::pos2(folder_field.left() + 17.0, folder_field.center().y),
                                egui::vec2(14.0, 14.0),
                            ),
                            Icon::Folder,
                            tokens.text_muted,
                            Color32::TRANSPARENT,
                        );
                        ui.painter().text(
                            egui::pos2(folder_field.left() + 33.0, folder_field.center().y),
                            Align2::LEFT_CENTER,
                            self.folder.as_deref().unwrap_or("No folder"),
                            fonts::regular(13.0),
                            if self.folder.is_some() {
                                tokens.text
                            } else {
                                tokens.text_faint
                            },
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                egui::pos2(folder_field.right() - 16.0, folder_field.center().y),
                                egui::vec2(11.0, 11.0),
                            ),
                            Icon::ChevronDown,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        egui::Popup::menu(&folder_response).show(|ui| {
                            widgets::menu_ui(ui, tokens);
                            if widgets::menu_item_selected(
                                ui,
                                tokens,
                                Icon::Inbox,
                                "No folder",
                                tokens.text_muted,
                                self.folder.is_none(),
                            )
                            .clicked()
                            {
                                self.folder = None;
                                ui.close();
                            }
                            for folder in &folder_names {
                                let selected = self.folder.as_deref() == Some(folder.as_str());
                                if widgets::menu_item_selected(
                                    ui,
                                    tokens,
                                    Icon::Folder,
                                    folder,
                                    if selected { tokens.accent } else { tokens.info },
                                    selected,
                                )
                                .clicked()
                                {
                                    self.folder = Some(folder.clone());
                                    ui.close();
                                }
                            }
                        });
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("Start from a template")
                                .font(fonts::medium(12.0))
                                .color(tokens.text_muted),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let selected_name = self
                                .template
                                .as_deref()
                                .and_then(|id| {
                                    templates
                                        .iter()
                                        .find(|template| template.id == id)
                                        .map(|template| template.name.as_str())
                                })
                                .unwrap_or("Blank list");
                            let picker = widgets::button(
                                ui,
                                tokens,
                                selected_name,
                                ButtonStyle::Secondary,
                                false,
                            );
                            egui::Popup::menu(&picker).show(|ui| {
                                ui.set_min_width(220.0);
                                widgets::menu_ui(ui, tokens);
                                if widgets::menu_item_selected(
                                    ui,
                                    tokens,
                                    Icon::List,
                                    "Blank list",
                                    tokens.text_muted,
                                    self.template.is_none(),
                                )
                                .clicked()
                                {
                                    self.template = None;
                                    ui.close();
                                }
                                for template in templates {
                                    if widgets::menu_item_selected(
                                        ui,
                                        tokens,
                                        Icon::Layers,
                                        &template.name,
                                        tokens.info,
                                        self.template.as_deref() == Some(template.id.as_str()),
                                    )
                                    .clicked()
                                    {
                                        self.template = Some(template.id.clone());
                                        if self.name.trim().is_empty() {
                                            self.name = template.name.clone();
                                        }
                                        ui.close();
                                    }
                                }
                            });
                            if self.template.is_some() {
                                widgets::checkbox(
                                    ui,
                                    tokens,
                                    "Shift dates to today",
                                    &mut self.shift_dates,
                                );
                            }
                        });
                        ui.add_space(14.0);
                    }
                    ui.label(
                        RichText::new("List name")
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
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(tile.center(), egui::vec2(16.0, 16.0)),
                            Icon::List,
                            tokens.accent,
                            Color32::TRANSPARENT,
                        );
                        let field = Frame::NONE
                            .fill(tokens.panel_alt)
                            .stroke(Stroke::new(1.0, tokens.border))
                            .corner_radius(CornerRadius::same(RADIUS_SM))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(428.0);
                                let response = ui
                                    .add(
                                        TextEdit::singleline(&mut self.name)
                                            .font(fonts::regular(13.0))
                                            .text_color(tokens.text)
                                            .hint_text("e.g. Sprint 42, Campaigns, Content")
                                            .frame(Frame::NONE)
                                            .margin(Margin::ZERO)
                                            .desired_width(f32::INFINITY)
                                            .id_salt("list-editor-name"),
                                    )
                                    .accessible_name("List name");
                                if self.focus {
                                    response.request_focus();
                                    self.focus = false;
                                }
                                if enter
                                    && (!self.name.trim().is_empty()
                                        || (!renaming && self.template.is_some()))
                                    && (renaming || !self.space.is_empty())
                                {
                                    submitted = true;
                                    close = true;
                                }
                                response
                            });
                        if field.inner.has_focus() {
                            widgets::paint_focus_ring(ui, tokens, field.response.rect);
                        }
                    });
                });
            });
            ui.add_space(28.0);

            let (footer, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 60.0), Sense::hover());
            ui.painter()
                .hline(footer.x_range(), footer.top(), Stroke::new(1.0, tokens.border));
            ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(20.0);
                        let confirm = if renaming { "Rename list" } else { "Create list" };
                        if widgets::button(ui, tokens, confirm, ButtonStyle::Primary, false).clicked()
                            && (!self.name.trim().is_empty()
                                || (!renaming && self.template.is_some()))
                            && (renaming || !self.space.is_empty())
                        {
                            submitted = true;
                            close = true;
                        }
                    });
                });
            });
        });

        if response.backdrop_response.clicked() {
            close = true;
        }

        let action = submitted.then(|| {
            let name = self.name.trim().to_owned();
            match &self.mode {
                ListEditMode::Create => {
                    if let Some(template) = self.template.clone() {
                        ListEditAction::CreateFromTemplate {
                            space: self.space.clone(),
                            folder: self.folder.clone(),
                            name: (!name.is_empty()).then_some(name),
                            template,
                            shift_dates: self.shift_dates,
                        }
                    } else {
                        ListEditAction::Create {
                            space: self.space.clone(),
                            folder: self.folder.clone(),
                            name,
                        }
                    }
                }
                ListEditMode::Rename { from } => ListEditAction::Rename {
                    from: from.clone(),
                    to: name,
                },
            }
        });
        if close {
            self.close();
        }
        action
    }
}

/// One command row offered inside the Command Bar search dialog.
#[derive(Clone)]
pub(crate) struct SearchCommand {
    pub label: String,
    pub hint: String,
    pub icon: Icon,
    pub action: PaletteAction,
}

/// Commands matching a Command Bar query. A leading `/` or `>` shows every
/// command (the ClickUp Command Bar convention); otherwise the label and
/// keywords are searched.
#[allow(clippy::too_many_arguments)]
pub(crate) fn search_commands(
    engine: &Engine,
    query: &str,
    slash: bool,
    can_pick_folder: bool,
    app_lock_active: bool,
    shortcuts: &BTreeMap<String, String>,
    os: OperatingSystem,
    custom_commands: &[CustomCommand],
) -> Vec<SearchCommand> {
    let needle = query.trim().to_lowercase();
    let mut items = Vec::new();
    for command in PaletteCommand::ALL {
        if command == PaletteCommand::Search {
            continue;
        }
        if !command.enabled(engine, can_pick_folder, app_lock_active) {
            continue;
        }
        if !slash && !needle.is_empty() && !command.matches(&needle) {
            continue;
        }
        items.push(SearchCommand {
            label: command.label().to_owned(),
            hint: command.hint(shortcuts, os),
            icon: command.icon(),
            action: command.action(),
        });
    }
    for command in custom_commands {
        if !slash
            && !needle.is_empty()
            && !command.name.to_lowercase().contains(&needle)
            && !command.value.to_lowercase().contains(&needle)
        {
            continue;
        }
        items.push(SearchCommand {
            label: command.name.clone(),
            hint: command.action.label().to_owned(),
            icon: match command.action {
                CustomCommandKind::OpenLink => Icon::ExternalLink,
                CustomCommandKind::CopyText => Icon::Doc,
            },
            action: PaletteAction::CustomCommand(command.clone()),
        });
    }
    if engine.selected_task().is_some() {
        let mut push_item = |item: Item| {
            if !item.enabled {
                return;
            }
            let icon = match item.leading {
                Some(PaletteLeading::Icon(icon)) => icon,
                Some(PaletteLeading::Dot(_)) => Icon::Circle,
                None => Icon::List,
            };
            items.push(SearchCommand {
                label: item.label,
                hint: item.hint,
                icon,
                action: item.action,
            });
        };
        for item in task_action_items(engine, &needle) {
            push_item(item);
        }
        if !needle.is_empty() {
            for item in task_choice_items(engine, &needle) {
                push_item(item);
            }
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened() -> NewTaskState {
        let mut state = NewTaskState::default();
        state.open(None);
        state
    }

    #[test]
    fn recent_commands_rebuild_known_entries_only() {
        let engine = Engine::sample();
        let commands = vec![CustomCommand {
            id: "cmd-daily".to_owned(),
            name: "Daily note".to_owned(),
            action: CustomCommandKind::CopyText,
            value: "Today".to_owned(),
        }];
        let items = recent_command_items(
            &[
                "Lock now".to_owned(),
                "Missing command".to_owned(),
                "LOCK NOW".to_owned(),
                "Daily note".to_owned(),
            ],
            &engine,
            false,
            false,
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &commands,
        );
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item.section == "Recent"));
        assert!(items
            .iter()
            .any(|item| matches!(item.action, PaletteAction::LockNow)));
        assert!(items
            .iter()
            .any(|item| matches!(item.action, PaletteAction::CustomCommand(_))));
    }

    #[test]
    fn space_and_folder_commands_match_creation_queries() {
        let engine = Engine::sample();
        let items = build_items(
            &engine,
            "space",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        assert!(items
            .iter()
            .any(|item| matches!(item.action, PaletteAction::NewSpace)));
        let items = build_items(
            &engine,
            "folder",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        assert!(items
            .iter()
            .any(|item| matches!(item.action, PaletteAction::NewFolder)));
    }

    #[test]
    fn task_status_and_priority_choices_match_queries() {
        let engine = Engine::sample();
        let items = build_items(
            &engine,
            "status",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        assert!(items
            .iter()
            .any(|item| matches!(item.action, PaletteAction::TaskStatus(_))));
        let items = build_items(
            &engine,
            "high",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        assert!(items
            .iter()
            .any(|item| { matches!(item.action, PaletteAction::TaskPriority(Priority::High)) }));
        let items = build_items(
            &engine,
            "move",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        assert!(items
            .iter()
            .any(|item| matches!(item.action, PaletteAction::TaskMoveToList(_))));
    }

    #[test]
    fn new_subtask_is_a_task_action_only_with_a_selection() {
        let mut engine = Engine::sample();
        let items = build_items(
            &engine,
            "subtask",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        assert!(items.first().is_some_and(|item| matches!(
            &item.action,
            PaletteAction::Task(TaskAction::NewSubtask)
        )));
        engine
            .execute(maham_engine::Command::SelectTask { key: None })
            .unwrap();
        let items = build_items(
            &engine,
            "subtask",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        assert!(!items
            .iter()
            .any(|item| { matches!(item.action, PaletteAction::Task(TaskAction::NewSubtask)) }));
    }

    #[test]
    fn custom_commands_appear_and_match_queries() {
        let engine = Engine::sample();
        let commands = vec![CustomCommand {
            id: "cmd-copy-standup".to_owned(),
            name: "Copy standup notes".to_owned(),
            action: CustomCommandKind::CopyText,
            value: "Yesterday: ...".to_owned(),
        }];
        let items = build_items(
            &engine,
            "standup",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &commands,
        );
        assert!(items.iter().any(|item| {
            item.label == "Copy standup notes"
                && matches!(item.action, PaletteAction::CustomCommand(_))
        }));
    }

    #[test]
    fn filter_defaults_fill_neutral_fields() {
        let mut state = opened();
        state.apply_filter_defaults(
            Some("in-review".to_owned()),
            Some(Priority::High),
            Some("Layla Haddad".to_owned()),
            Some("design".to_owned()),
            Some("bug".to_owned()),
            true,
        );

        assert_eq!(state.status, "in-review");
        assert_eq!(state.priority, Priority::High);
        assert_eq!(state.assignees, vec!["Layla Haddad".to_owned()]);
        assert_eq!(state.tags_text, "design");
        assert_eq!(state.task_type, "bug");
        assert_eq!(state.due_text, Local::now().format("%Y-%m-%d").to_string());
    }

    #[test]
    fn filter_defaults_keep_values_already_chosen() {
        let mut state = opened();
        state.status = "blocked".to_owned();
        state.priority = Priority::Low;
        state.assignees = vec!["You".to_owned()];
        state.tags_text = "launch".to_owned();
        state.task_type = "feature".to_owned();
        state.due_text = "2026-12-31".to_owned();

        state.apply_filter_defaults(
            Some("in-review".to_owned()),
            Some(Priority::Urgent),
            Some("Layla Haddad".to_owned()),
            Some("design".to_owned()),
            Some("bug".to_owned()),
            true,
        );

        assert_eq!(state.status, "blocked");
        assert_eq!(state.priority, Priority::Low);
        assert_eq!(state.assignees, vec!["You".to_owned()]);
        assert_eq!(state.tags_text, "launch");
        assert_eq!(state.task_type, "feature");
        assert_eq!(state.due_text, "2026-12-31");
    }

    #[test]
    fn default_status_fills_only_a_neutral_status() {
        let mut state = opened();
        state.apply_default_status("backlog".to_owned());
        assert_eq!(state.status, "backlog");

        let mut state = opened();
        state.apply_filter_defaults(Some("in-review".to_owned()), None, None, None, None, false);
        state.apply_default_status("backlog".to_owned());
        assert_eq!(state.status, "in-review");
    }

    #[test]
    fn due_filter_ignores_other_due_conditions() {
        let mut state = opened();
        state.apply_filter_defaults(None, None, None, None, None, false);
        assert!(state.due_text.is_empty());
    }

    fn palette_tokens() -> Tokens {
        Tokens::for_theme(
            maham_engine::Theme::Dark,
            crate::theme::AccentScheme::default(),
            false,
        )
    }

    #[test]
    fn every_required_command_is_available() {
        let required = [
            "New task",
            "New list",
            "New doc",
            "New whiteboard",
            "New dashboard",
            "New goal",
            "New person",
            "New automation",
            "Open My Tasks",
            "Open Inbox",
            "Open Docs",
            "Open Whiteboards",
            "Open Dashboards",
            "Open Goals",
            "Open People",
            "Open Automations",
            "Open Settings",
            "Lock now",
            "Toggle theme",
            "Sync Git",
            "Search workspace",
        ];
        for label in required {
            assert!(
                PaletteCommand::ALL
                    .iter()
                    .any(|command| command.label() == label),
                "missing command {label:?}"
            );
        }

        let mut labels = std::collections::HashSet::new();
        for command in PaletteCommand::ALL {
            assert!(
                labels.insert(command.label()),
                "duplicate command label {:?}",
                command.label()
            );
        }
    }

    #[test]
    fn lock_now_needs_a_configured_lock() {
        let engine = Engine::sample();
        let locked_items = build_items(
            &engine,
            "lock now",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        let item = locked_items
            .iter()
            .find(|item| item.label == "Lock now")
            .expect("lock command");
        assert!(!item.enabled);

        let available_items = build_items(
            &engine,
            "lock now",
            false,
            true,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        let item = available_items
            .iter()
            .find(|item| item.label == "Lock now")
            .expect("lock command");
        assert!(item.enabled);
    }

    #[test]
    fn empty_query_shows_only_the_curated_commands() {
        let mut engine = Engine::sample();
        engine
            .execute(maham_engine::Command::SelectTask { key: None })
            .unwrap();
        let items = build_items(
            &engine,
            "",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();

        assert_eq!(
            labels,
            ["New task", "Search workspace", "New doc", "Open Settings"]
        );
        assert!(items.iter().all(|item| item.section == "Commands"));
        assert!(items
            .iter()
            .all(|item| matches!(item.leading, Some(PaletteLeading::Icon(_)))));
    }

    #[test]
    fn task_actions_require_a_selected_task() {
        let mut engine = Engine::sample();
        engine
            .execute(maham_engine::Command::SelectTask { key: None })
            .unwrap();

        for query in ["", "task", "complete", "due", "delete"] {
            let items = build_items(
                &engine,
                query,
                false,
                false,
                &palette_tokens(),
                &BTreeMap::new(),
                OperatingSystem::from_target_os(),
                &[],
            );
            assert!(
                items.iter().all(|item| item.section != "Task"),
                "query {query:?} exposed task actions without a selection"
            );
        }
    }

    #[test]
    fn selected_task_shows_task_actions_first() {
        let engine = Engine::sample();
        assert!(engine.selected_key().is_some(), "sample selects a task");
        let items = build_items(
            &engine,
            "",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );

        assert_eq!(items.first().map(|item| item.section), Some("Task"));
        let task_items: Vec<&Item> = items.iter().filter(|item| item.section == "Task").collect();
        assert_eq!(task_items.len(), TaskAction::ALL.len());

        let labels: Vec<&str> = task_items.iter().map(|item| item.label.as_str()).collect();
        for label in [
            "Assign to me",
            "Set due today",
            "Set due tomorrow",
            "Duplicate task",
            "Duplicate task…",
            "Archive task",
            "Copy task key",
            "Delete task",
        ] {
            assert!(labels.contains(&label), "missing task action {label:?}");
        }
        assert!(
            labels.contains(&"Complete task") || labels.contains(&"Reopen task"),
            "missing the status action"
        );
        assert!(
            task_items
                .iter()
                .all(|item| matches!(item.leading, Some(PaletteLeading::Icon(_)))),
            "task actions need an icon"
        );
    }

    #[test]
    fn complete_and_reopen_labels_follow_the_task_status() {
        let mut engine = Engine::sample();
        let key = engine
            .selected_key()
            .expect("sample selects a task")
            .to_owned();
        if engine.task(&key).is_some_and(|task| task.is_done()) {
            engine
                .execute(maham_engine::Command::ToggleStatus { key: key.clone() })
                .unwrap();
        }

        let open_items = build_items(
            &engine,
            "status",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        assert!(open_items
            .iter()
            .any(|item| item.section == "Task" && item.label == "Complete task"));
        assert!(open_items.iter().all(|item| item.label != "Reopen task"));

        engine
            .execute(maham_engine::Command::ToggleStatus { key })
            .unwrap();
        let done_items = build_items(
            &engine,
            "status",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        assert!(done_items
            .iter()
            .any(|item| item.section == "Task" && item.label == "Reopen task"));
        assert!(done_items.iter().all(|item| item.label != "Complete task"));
    }

    #[test]
    fn task_actions_are_filtered_by_query() {
        let engine = Engine::sample();
        let items = build_items(
            &engine,
            "due",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );
        let labels: Vec<&str> = items
            .iter()
            .filter(|item| item.section == "Task")
            .map(|item| item.label.as_str())
            .collect();

        assert_eq!(labels, ["Set due today", "Set due tomorrow"]);
    }

    #[test]
    fn matching_commands_stay_above_task_results() {
        let engine = Engine::sample();
        let items = build_items(
            &engine,
            "task",
            false,
            false,
            &palette_tokens(),
            &BTreeMap::new(),
            OperatingSystem::from_target_os(),
            &[],
        );

        assert!(items.iter().any(|item| item.label == "New task"));
        assert!(items.iter().any(|item| item.label == "Open My Tasks"));

        let last_command = items
            .iter()
            .rposition(|item| item.section == "Commands")
            .expect("matched commands");
        let first_task = items
            .iter()
            .position(|item| item.section == "Tasks")
            .unwrap_or(items.len());
        assert!(
            last_command < first_task,
            "commands must render above task results"
        );
    }

    #[test]
    fn home_is_reachable_by_its_sidebar_name() {
        assert!(PaletteCommand::Home.matches("home"));
        assert!(PaletteCommand::Home.matches("my tasks"));
        assert!(PaletteCommand::Home.matches("go to home"));
        assert!(!PaletteCommand::Home.matches("docs"));
    }
}
