//! The composed Maham application.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use egui::{
    Align, Align2, CentralPanel, Color32, CornerRadius, Frame, Key, Layout, Margin, Modifiers,
    Panel, Rect, RichText, Sense, Stroke, Ui,
};
use maham_engine::{
    ColumnConfig, Command, Engine, FieldValue, Filter, GitStatus, ListFilter, Status, Task,
    TaskPatch, Theme,
};

use crate::columns::{CellEditorAction, CellEditorState, ColumnManagerAction, ColumnManagerState};
use crate::editor::EditorState;
use crate::fonts;
use crate::palette::{
    ListEditAction, ListEditorState, NewTaskDraft, NewTaskState, PaletteAction, PaletteState,
};
use crate::platform::{Platform, WebPlatform};
use crate::settings::{Preferences, SettingsAction, SettingsPage};
use crate::table;
use crate::theme::{
    self, AccentScheme, Tokens, CONTROL_HEIGHT, ICON_BUTTON_SIZE, INSPECTOR_WIDTH, MENU_BAR_HEIGHT,
    RADIUS_LG, RADIUS_MD, RADIUS_SM, RAIL_WIDTH, SIDEBAR_ROW_HEIGHT, SIDEBAR_WIDTH, SPACE_1,
    SPACE_2, SPACE_3, SPACE_4, SPACE_5, SPACE_6, TITLE_BAR_HEIGHT, WORKSPACE_BAR_HEIGHT,
};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const SIDEBAR_FOOTER_HEIGHT: f32 = 72.0;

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
    ToggleGrouping,
    SyncGit,
    Minimize,
    Maximize,
    CloseWindow,
    Shortcuts,
    About,
}

pub struct MahamApp {
    engine: Engine,
    platform: Box<dyn Platform>,
    editor: EditorState,
    palette: PaletteState,
    new_task: NewTaskState,
    list_editor: ListEditorState,
    settings: SettingsPage,
    column_manager: ColumnManagerState,
    cell_editor: Option<CellEditorState>,
    prefs: Preferences,
    saved_prefs: Preferences,
    applied: Option<(Theme, AccentScheme, f32)>,
    toast: ToastState,
    tokens: Tokens,
    search_draft: String,
    focus_search: bool,
    quick_add: String,
    quick_add_focus: bool,
    group_by_category: bool,
    collapsed_groups: HashSet<String>,
    last_git_status: GitStatus,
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
        let applied = Some((prefs.theme, prefs.accent, prefs.scale));
        let mut app = Self {
            engine,
            platform,
            editor: EditorState::default(),
            palette: PaletteState::default(),
            new_task: NewTaskState::default(),
            list_editor: ListEditorState::default(),
            settings: SettingsPage::default(),
            column_manager: ColumnManagerState::default(),
            cell_editor: None,
            prefs,
            saved_prefs,
            applied,
            toast: ToastState::default(),
            tokens,
            search_draft,
            focus_search: false,
            quick_add: String::new(),
            quick_add_focus: false,
            group_by_category: true,
            collapsed_groups: HashSet::new(),
            last_git_status,
        };

        if let Some(path) = last_workspace {
            if path.exists() {
                if let Err(err) = app.engine.execute(Command::OpenWorkspace { path }) {
                    app.report_open_error(err);
                }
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
        self.engine.list_filter().name().map(str::to_owned)
    }

    fn create_task(&mut self, draft: NewTaskDraft) {
        let NewTaskDraft {
            title,
            list,
            status,
            priority,
            due_date,
            tags,
            notes,
        } = draft;

        match self.engine.execute(Command::CreateTask { title, list }) {
            Ok(outcome) => {
                let Some(key) = outcome.task else {
                    self.toast
                        .error("Could not create task: the engine did not report it");
                    return;
                };
                let patch = TaskPatch {
                    status: Some(status),
                    priority: Some(priority),
                    due_date: Some(due_date),
                    tags: Some(tags),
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
            }
            Err(err) => self.toast.error(format!("Could not create task: {err}")),
        }
    }

    fn open_new_task(&mut self) {
        let list = self.default_list();
        self.new_task.open(list);
    }

    fn run_list_action(&mut self, action: ListEditAction) {
        match action {
            ListEditAction::Create(name) => {
                match self.engine.execute(Command::CreateList { name }) {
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

        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Comma)) {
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

        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::K)) {
            if self.palette.is_open() {
                self.palette.close();
            } else if !self.new_task.is_open() && !self.list_editor.is_open() {
                self.palette.open();
            }
        }

        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::N))
            && self.engine.has_workspace()
            && !self.new_task.is_open()
            && !self.list_editor.is_open()
        {
            self.palette.close();
            self.open_new_task();
        }

        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::S)) {
            let was_dirty = self.editor.is_dirty();
            self.editor.flush(&mut self.engine, &mut self.toast);
            if was_dirty && !self.editor.is_dirty() {
                self.toast.success("Saved");
            }
        }

        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F))
            || ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::J))
        {
            self.focus_search = true;
        }

        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::O))
            && self.platform.supports_folder_picking()
        {
            self.open_workspace_dialog();
        }

        if !ctx.egui_wants_keyboard_input()
            && !self.palette.is_open()
            && !self.new_task.is_open()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Slash))
        {
            self.focus_search = true;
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

    fn handle_palette_action(&mut self, action: PaletteAction) {
        match action {
            PaletteAction::NewTask => {
                if self.engine.has_workspace() {
                    self.open_new_task();
                }
            }
            PaletteAction::NewList => {
                if self.engine.has_workspace() {
                    self.list_editor.open_create();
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

    fn show_workspace_tabs(&mut self, ctx: &egui::Context) {
        let tokens = self.tokens;
        let top = TITLE_BAR_HEIGHT + MENU_BAR_HEIGHT + WORKSPACE_BAR_HEIGHT;
        let current = self.engine.list_filter().clone();
        let second = match &current {
            ListFilter::List(name) => name.clone(),
            ListFilter::Inbox => "Inbox".to_owned(),
            ListFilter::Any => "Today".to_owned(),
        };
        let first_active =
            matches!(current, ListFilter::Any) && self.engine.filter() == Filter::All;
        let tabs: [(&str, Icon, bool); 2] = [
            ("All tasks", Icon::Grid, first_active),
            (second.as_str(), Icon::List, !first_active),
        ];
        let mut chosen: Option<usize> = None;
        egui::Area::new(egui::Id::unique("workspace-tabs"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(0.0, top))
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(406.0, 35.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, CornerRadius::ZERO, tokens.bg);
                for (index, (label, icon, active)) in tabs.iter().enumerate() {
                    let tab = Rect::from_min_size(
                        rect.min + egui::vec2(8.0 + index as f32 * 196.0, 5.0),
                        egui::vec2(188.0, 30.0),
                    );
                    let response = ui.interact(
                        tab,
                        ui.scope_id().with(("workspace-tab", index)),
                        Sense::click(),
                    );
                    if *active {
                        ui.painter()
                            .rect_filled(tab, CornerRadius::same(6), tokens.panel_alt);
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(tab, CornerRadius::same(6), tokens.panel_hover);
                    }
                    let color = if *active {
                        tokens.text
                    } else {
                        tokens.text_muted
                    };
                    widgets::paint_icon(
                        ui.painter(),
                        Rect::from_center_size(
                            egui::pos2(tab.left() + 17.0, tab.center().y),
                            egui::vec2(14.0, 14.0),
                        ),
                        *icon,
                        color,
                        Color32::TRANSPARENT,
                    );
                    let galley = ui.painter().layout_no_wrap(
                        (*label).to_owned(),
                        fonts::medium(12.5),
                        color,
                    );
                    ui.painter().galley(
                        egui::pos2(tab.left() + 30.0, tab.center().y - galley.size().y / 2.0),
                        galley,
                        color,
                    );
                    if response.clicked() {
                        chosen = Some(index);
                    }
                }
            });
        match chosen {
            Some(0) => {
                let _ = self.engine.execute(Command::SetFilter {
                    filter: Filter::All,
                });
                let _ = self.engine.execute(Command::SetListFilter {
                    list: ListFilter::Any,
                });
                self.prefs.board_view = false;
            }
            Some(1) => {
                let list = match &current {
                    ListFilter::Any => {
                        let _ = self.engine.execute(Command::SetFilter {
                            filter: Filter::Today,
                        });
                        ListFilter::Any
                    }
                    other => other.clone(),
                };
                let _ = self.engine.execute(Command::SetListFilter { list });
                self.prefs.board_view = false;
            }
            _ => {}
        }
    }

    fn workspace_label(&self) -> String {
        self.engine
            .workspace()
            .map(|workspace| workspace.label.clone())
            .unwrap_or_else(|| "Maham".to_owned())
    }

    fn view_name(&self) -> String {
        self.header_copy(0).0
    }

    fn show_title_bar(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        Panel::top("titlebar")
            .exact_size(TITLE_BAR_HEIGHT)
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

                let kind = if self.prefs.board_view {
                    "Board"
                } else {
                    "List"
                };
                let title = format!(
                    "{} | {} ({})",
                    self.view_name(),
                    self.workspace_label(),
                    kind
                );
                let icon_rect = Rect::from_center_size(
                    egui::pos2(rect.left() + 14.0, rect.center().y),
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
                    egui::pos2(rect.left() + 27.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    title,
                    fonts::regular(11.5),
                    tokens.text_muted,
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
            .frame(
                Frame::NONE
                    .fill(tokens.chrome_menu)
                    .inner_margin(Margin::symmetric(6, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.spacing_mut().button_padding = egui::vec2(9.0, 2.0);
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.style_mut()
                        .text_styles
                        .insert(egui::TextStyle::Button, fonts::regular(12.0));
                    ui.style_mut()
                        .text_styles
                        .insert(egui::TextStyle::Body, fonts::regular(12.0));

                    ui.menu_button("File", |ui| {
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
                        if ui.button("List").clicked() {
                            action = Some(ChromeAction::ListView);
                            ui.close();
                        }
                        if ui.button("Board").clicked() {
                            action = Some(ChromeAction::BoardView);
                            ui.close();
                        }
                        ui.separator();
                        let grouped = if self.prefs.group_completed {
                            "✓ Group by status"
                        } else {
                            "Group by status"
                        };
                        if ui.button(grouped).clicked() {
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
                        ui.separator();
                        if ui.button("Close task panel").clicked() {
                            action = Some(ChromeAction::CloseTask);
                            ui.close();
                        }
                    });
                    ui.menu_button("History", |ui| {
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
                    ui.menu_button("Help", |ui| {
                        if ui.button("Keyboard shortcuts").clicked() {
                            action = Some(ChromeAction::Shortcuts);
                            ui.close();
                        }
                        if ui.button("About Maham").clicked() {
                            action = Some(ChromeAction::About);
                            ui.close();
                        }
                    });
                });
            });

        match action {
            Some(ChromeAction::NewTask) => self.open_new_task(),
            Some(ChromeAction::NewList) => self.list_editor.open_create(),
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
            Some(ChromeAction::Find) => self.focus_search = true,
            Some(ChromeAction::Palette) => self.palette.open(),
            Some(ChromeAction::ToggleTheme) => {
                self.prefs.theme = self.prefs.theme.toggled();
            }
            Some(ChromeAction::Settings) => self.settings.toggle(),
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
            Some(ChromeAction::ListView) => self.prefs.board_view = false,
            Some(ChromeAction::BoardView) => self.prefs.board_view = true,
            Some(ChromeAction::ToggleGrouping) => {
                self.prefs.group_completed = !self.prefs.group_completed;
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
            Some(ChromeAction::Shortcuts) => self
                .toast
                .info("Ctrl K commands · Ctrl N new task · Ctrl F search · Ctrl , settings"),
            Some(ChromeAction::About) => self
                .toast
                .info("Maham — local-first Markdown tasks, one file per task"),
            None => {}
        }
    }

    fn show_workspace_bar(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        Panel::top("workspacebar")
            .exact_size(WORKSPACE_BAR_HEIGHT)
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                let rect = ui.max_rect();
                let center_width = (rect.width() * 0.185).clamp(260.0, 350.0);
                let center = Rect::from_center_size(
                    egui::pos2(rect.center().x, rect.center().y),
                    egui::vec2(center_width, 30.0),
                );

                let left_rect = Rect::from_min_max(
                    egui::pos2(rect.left() + 12.0, rect.top()),
                    egui::pos2(center.left() - 12.0, rect.bottom()),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        let (icon_rect, icon_response) =
                            ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::click());
                        ui.painter()
                            .rect_filled(icon_rect, CornerRadius::same(7), tokens.accent);
                        ui.painter().text(
                            icon_rect.center(),
                            Align2::CENTER_CENTER,
                            self.workspace_label()
                                .chars()
                                .find(|ch| ch.is_alphanumeric())
                                .unwrap_or('M')
                                .to_uppercase()
                                .to_string(),
                            fonts::semibold(12.0),
                            tokens.on_accent,
                        );
                        icon_response.clone().on_hover_text("Open workspace folder");
                        if icon_response.clicked() && self.platform.supports_folder_picking() {
                            self.open_workspace_dialog();
                        }
                        ui.add_space(8.0);
                        let name = ui.add(
                            egui::Label::new(
                                RichText::new(self.workspace_label())
                                    .font(fonts::semibold(13.0))
                                    .color(tokens.text),
                            )
                            .selectable(false)
                            .sense(Sense::click()),
                        );
                        name.clone().on_hover_text(
                            self.engine
                                .workspace()
                                .and_then(|workspace| workspace.root.clone())
                                .map(|root| root.display().to_string())
                                .unwrap_or_else(|| "In-browser demo workspace".to_owned()),
                        );
                        if name.clicked() && self.platform.supports_folder_picking() {
                            self.open_workspace_dialog();
                        }
                        let (chevron, _) =
                            ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                        widgets::paint_icon(
                            ui.painter(),
                            chevron,
                            Icon::ChevronDown,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        ui.add_space(8.0);
                        if widgets::icon_button(ui, &tokens, Icon::Gift, "What's new", false)
                            .clicked()
                        {
                            self.toast.info("Nothing new right now");
                        }
                    },
                );

                let arrows = Rect::from_min_max(
                    egui::pos2(center.left() - 76.0, rect.top()),
                    egui::pos2(center.left() - 8.0, rect.bottom()),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(arrows)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (icon, tip) in
                            [(Icon::ArrowLeft, "Back"), (Icon::ArrowRight, "Forward")]
                        {
                            if widgets::icon_button(ui, &tokens, icon, tip, false).clicked() {
                                self.toast.info("View history isn't part of Maham yet");
                            }
                        }
                    },
                );

                ui.scope_builder(egui::UiBuilder::new().max_rect(center), |ui| {
                    self.search_field(ui, &tokens, center.width());
                });

                let right_rect = Rect::from_min_max(
                    egui::pos2(center.right() + 12.0, rect.top()),
                    egui::pos2(rect.right() - 10.0, rect.bottom()),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(right_rect)
                        .layout(Layout::right_to_left(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;

                        let (avatar, avatar_response) =
                            ui.allocate_exact_size(egui::vec2(26.0, 26.0), Sense::click());
                        ui.painter()
                            .circle_filled(avatar.center(), 13.0, tokens.accent);
                        ui.painter().text(
                            avatar.center(),
                            Align2::CENTER_CENTER,
                            self.workspace_label()
                                .chars()
                                .find(|ch| ch.is_alphanumeric())
                                .unwrap_or('M')
                                .to_uppercase()
                                .to_string(),
                            fonts::semibold(11.0),
                            tokens.on_accent,
                        );
                        if avatar_response.on_hover_text("Settings").clicked() {
                            self.settings.open();
                        }

                        let (icon, tip) = if self.prefs.theme == Theme::Dark {
                            (Icon::Moon, "Switch to light theme")
                        } else {
                            (Icon::Sun, "Switch to dark theme")
                        };
                        if widgets::icon_button(ui, &tokens, icon, tip, false).clicked() {
                            self.prefs.theme = self.prefs.theme.toggled();
                        }

                        if widgets::icon_button(
                            ui,
                            &tokens,
                            Icon::List,
                            "Command palette (Ctrl/Cmd K)",
                            false,
                        )
                        .clicked()
                        {
                            self.palette.open();
                        }

                        self.sync_icon(ui, &tokens);

                        if widgets::icon_button(
                            ui,
                            &tokens,
                            Icon::Calendar,
                            "Today",
                            self.engine.filter() == Filter::Today,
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
                        }

                        if widgets::icon_button(ui, &tokens, Icon::Inbox, "Inbox", false).clicked()
                        {
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::All,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::Inbox,
                            });
                            self.prefs.board_view = false;
                        }
                    },
                );
            });
    }

    fn sync_icon(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let status = self.engine.git_status().clone();
        let enabled = self.engine.can_sync_git() && !status.is_syncing();
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ICON_BUTTON_SIZE, ICON_BUTTON_SIZE),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
        }
        let color = match &status {
            GitStatus::Syncing => tokens.accent,
            GitStatus::Synced => tokens.success,
            GitStatus::Error(_) => tokens.danger,
            GitStatus::Idle if enabled => tokens.text_muted,
            GitStatus::Idle => tokens.text_faint,
        };
        widgets::paint_icon(
            ui.painter(),
            rect.shrink(7.0),
            Icon::Refresh,
            color,
            Color32::TRANSPARENT,
        );
        if response.clicked() {
            self.sync_git();
        }
        response.on_hover_text("Sync Git");
    }

    fn search_field(&mut self, ui: &mut Ui, tokens: &Tokens, width: f32) {
        let clear_hint = !self.search_draft.is_empty();
        let result = widgets::search_input(
            ui,
            tokens,
            &mut self.search_draft,
            widgets::SearchInput {
                width,
                height: 30.0,
                text_size: 13.0,
                icon_size: 14.0,
                placeholder: "Search",
                hint: Some(if clear_hint { "×" } else { "Ctrl J" }),
                hint_tooltip: Some(if clear_hint {
                    "Clear search"
                } else {
                    "Search (Ctrl J)"
                }),
                id_salt: "top-search",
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
        let board_active = self.prefs.board_view;
        let filter = self.engine.filter();
        let list_filter = self.engine.list_filter().clone();
        let home_active =
            !board_active && filter == Filter::All && matches!(list_filter, ListFilter::Any);
        let planner_active = !board_active && filter == Filter::Today;
        let done_active = !board_active && filter == Filter::Done;
        let open_count = self
            .engine
            .tasks()
            .iter()
            .filter(|task| !task.is_done())
            .count();

        Panel::left("nav-rail")
            .exact_size(RAIL_WIDTH)
            .resizable(false)
            .frame(Frame::NONE.fill(tokens.panel))
            .show(ui, |ui| {
                let (top_bg, _) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 35.0), Sense::hover());
                ui.painter()
                    .rect_filled(top_bg, CornerRadius::ZERO, tokens.bg);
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
                        let _ = self.engine.execute(Command::SetFilter {
                            filter: Filter::All,
                        });
                        let _ = self.engine.execute(Command::SetListFilter {
                            list: ListFilter::Any,
                        });
                        self.prefs.board_view = false;
                    }
                    if rail_item(ui, &tokens, Icon::Planet, "Spaces", false, None).clicked() {
                        let _ = self.engine.execute(Command::SetListFilter {
                            list: ListFilter::Any,
                        });
                    }
                    if rail_item(ui, &tokens, Icon::Bag, "Planner", planner_active, None).clicked()
                    {
                        let _ = self.engine.execute(Command::SetFilter {
                            filter: Filter::Today,
                        });
                        let _ = self.engine.execute(Command::SetListFilter {
                            list: ListFilter::Any,
                        });
                        self.prefs.board_view = false;
                    }
                    if rail_item(ui, &tokens, Icon::Doc, "Docs", false, None).clicked() {
                        self.toast.info("Docs aren't part of Maham yet");
                    }
                    if rail_item(ui, &tokens, Icon::Chart, "Dashboard", false, None).clicked() {
                        let counts = self.engine.counts();
                        self.toast.info(format!(
                            "{} open · {} in progress · {} done",
                            counts.open(),
                            counts.in_progress,
                            counts.done
                        ));
                    }
                    if rail_item(ui, &tokens, Icon::Trophy, "Goals", done_active, None).clicked() {
                        let _ = self.engine.execute(Command::SetFilter {
                            filter: Filter::Done,
                        });
                        let _ = self.engine.execute(Command::SetListFilter {
                            list: ListFilter::Any,
                        });
                        self.prefs.board_view = false;
                    }
                    if rail_item(ui, &tokens, Icon::More, "More", false, None).clicked() {
                        self.palette.open();
                    }
                });

                let remaining = (ui.available_height() - 160.0).max(0.0);
                ui.add_space(remaining);
                ui.vertical_centered(|ui| {
                    if rail_item(ui, &tokens, Icon::Flask, "Labs", false, None).clicked() {
                        self.settings.open();
                    }
                    if rail_item(ui, &tokens, Icon::Download, "Install", false, None).clicked() {
                        self.toast
                            .info("Use the Maham installer to update the desktop app");
                    }
                    if rail_item(
                        ui,
                        &tokens,
                        Icon::Settings,
                        "Settings",
                        self.settings.is_open(),
                        None,
                    )
                    .clicked()
                    {
                        self.settings.toggle();
                    }
                    if rail_item(ui, &tokens, Icon::Help, "Help", false, None).clicked() {
                        self.toast
                            .info("Ctrl K commands · Ctrl N new task · Ctrl F search");
                    }
                });
            });
    }

    fn show_sidebar(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let mut create_list = false;
        let mut create_task = false;
        let mut pending_rename: Option<String> = None;
        let mut pending_delete: Option<String> = None;
        let workspace_label = self.workspace_label();
        let counts = self.engine.counts();
        let active_filter = self.engine.filter();
        let active_list = self.engine.list_filter().clone();
        let personal = self
            .engine
            .list_summaries()
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("Personal"));

        Panel::left("sidebar")
            .resizable(true)
            .default_size(SIDEBAR_WIDTH)
            .min_size(240.0)
            .max_size(330.0)
            .frame(
                Frame::NONE
                    .fill(tokens.panel)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .inner_margin(Margin {
                        left: 1,
                        right: 12,
                        top: 0,
                        bottom: 4,
                    }),
            )
            .show(ui, |ui| {
                let (top_bg, _) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 35.0), Sense::hover());
                ui.painter()
                    .rect_filled(top_bg, CornerRadius::ZERO, tokens.bg);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Home")
                            .font(fonts::semibold(20.0))
                            .color(tokens.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.scope(|ui| {
                            ui.spacing_mut().button_padding = egui::vec2(11.0, 4.0);
                            ui.spacing_mut().interact_size = egui::vec2(30.0, 28.0);
                            ui.style_mut().visuals.widgets.inactive.weak_bg_fill = tokens.panel_alt;
                            ui.style_mut().visuals.widgets.inactive.bg_fill = tokens.panel_alt;
                            ui.menu_button(
                                RichText::new("+")
                                    .font(fonts::semibold(15.0))
                                    .color(tokens.text),
                                |ui| {
                                    if ui.button("New list").clicked() {
                                        create_list = true;
                                        ui.close();
                                    }
                                    if ui.button("New task").clicked() {
                                        create_task = true;
                                        ui.close();
                                    }
                                },
                            );
                        });
                    });
                });
                ui.add_space(4.0);

                let scroll_height = (ui.available_height() - SIDEBAR_FOOTER_HEIGHT).max(140.0);
                egui::ScrollArea::vertical()
                    .id_salt("sidebar-scroll")
                    .max_height(scroll_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let all_selected = !self.prefs.board_view
                            && active_filter == Filter::All
                            && matches!(active_list, ListFilter::Any);
                        if sidebar_row_icon(ui, &tokens, Icon::Plus, "New", 0, false, None)
                            .clicked()
                        {
                            create_task = true;
                        }
                        let inbox_selected =
                            !self.prefs.board_view && matches!(active_list, ListFilter::Inbox);
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Inbox,
                            "Inbox",
                            self.engine.inbox_count(),
                            inbox_selected,
                            None,
                        )
                        .clicked()
                        {
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::All,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::Inbox,
                            });
                            self.prefs.board_view = false;
                        }
                        for (icon, label, tip) in [
                            (Icon::Comment, "Replies", "Replies aren't part of Maham yet"),
                            (
                                Icon::Comment,
                                "Assigned Comments",
                                "Assigned comments aren't part of Maham yet",
                            ),
                            (Icon::Doc, "Posts", "Posts aren't part of Maham yet"),
                        ] {
                            if sidebar_row_icon(ui, &tokens, icon, label, 0, false, None).clicked()
                            {
                                self.toast.info(tip);
                            }
                        }
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Grid,
                            "All Spaces",
                            0,
                            all_selected,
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
                        }
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::List,
                            "All Tasks",
                            self.engine.tasks().len(),
                            all_selected,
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
                        }
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::CheckCircle,
                            "My Tasks",
                            counts.for_filter(Filter::All),
                            false,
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
                        }
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Users,
                            "Assigned to me",
                            0,
                            false,
                            None,
                        )
                        .clicked()
                        {
                            self.toast.info("Assigned to me isn't part of Maham yet");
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
                            } else {
                                self.toast.info("No Personal list yet");
                            }
                        }
                        if sidebar_row_icon(ui, &tokens, Icon::More, "More", 0, false, None)
                            .clicked()
                        {
                            self.palette.open();
                        }

                        ui.add_space(SPACE_4);
                        sidebar_section(ui, &tokens, "Energy", false);
                        ui.add_space(1.0);
                        for (name, count) in self.engine.list_summaries() {
                            let selected = active_list == ListFilter::List(name.clone());
                            let response = sidebar_row_icon(
                                ui,
                                &tokens,
                                Icon::Folder,
                                &name,
                                count,
                                selected,
                                Some(list_color(&name)),
                            );
                            if response.clicked() {
                                let next = if selected {
                                    ListFilter::Any
                                } else {
                                    ListFilter::List(name.clone())
                                };
                                let _ = self.engine.execute(Command::SetFilter {
                                    filter: Filter::All,
                                });
                                let _ = self.engine.execute(Command::SetListFilter { list: next });
                                self.prefs.board_view = false;
                            }
                            response.context_menu(|ui| {
                                if ui.button("Rename list").clicked() {
                                    pending_rename = Some(name.clone());
                                    ui.close();
                                }
                                if ui.button("Delete list").clicked() {
                                    pending_delete = Some(name.clone());
                                    ui.close();
                                }
                            });
                        }

                        ui.add_space(SPACE_4);
                        sidebar_section(ui, &tokens, "Favorites", false);
                        ui.add_space(1.0);
                        let workspace_selected =
                            matches!(active_list, ListFilter::Any) && !self.prefs.board_view;
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Grid,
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
                        }

                        ui.add_space(SPACE_4);
                        if sidebar_section(ui, &tokens, "Spaces", true) {
                            create_list = true;
                        }
                        ui.add_space(1.0);
                        let inbox_selected =
                            matches!(active_list, ListFilter::Inbox) && !self.prefs.board_view;
                        if sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Inbox,
                            "Inbox",
                            self.engine.inbox_count(),
                            inbox_selected,
                            None,
                        )
                        .clicked()
                        {
                            let _ = self.engine.execute(Command::SetFilter {
                                filter: Filter::All,
                            });
                            let _ = self.engine.execute(Command::SetListFilter {
                                list: ListFilter::Inbox,
                            });
                            self.prefs.board_view = false;
                        }

                        ui.add_space(SPACE_4);
                        sidebar_section(ui, &tokens, "People", false);
                        ui.add_space(1.0);
                        sidebar_row_icon(
                            ui,
                            &tokens,
                            Icon::Users,
                            "You",
                            0,
                            false,
                            Some(tokens.accent),
                        );
                        ui.add_space(SPACE_2);
                    });

                ui.add_space(SPACE_3);
                self.sidebar_footer(ui, &tokens);
            });

        if create_list {
            self.list_editor.open_create();
        }
        if create_task {
            self.open_new_task();
        }
        if let Some(from) = pending_rename {
            self.list_editor.open_rename(&from);
        }
        if let Some(name) = pending_delete {
            self.delete_list(name);
        }
    }

    fn sidebar_footer(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let rect = ui.available_rect_before_wrap();
        ui.painter()
            .hline(rect.x_range(), rect.top(), Stroke::new(1.0, tokens.border));
        ui.add_space(SPACE_3);

        ui.horizontal(|ui| {
            widgets::keycap(ui, tokens, command_key_label());
            ui.label(
                RichText::new("Commands")
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, tokens, Icon::Refresh, "Reload from disk", false)
                    .clicked()
                {
                    match self.engine.execute(Command::Refresh) {
                        Ok(outcome) => {
                            if let Some(notice) = outcome.notice {
                                self.toast.info(notice);
                            }
                        }
                        Err(err) => self.toast.error(format!("Could not refresh: {err}")),
                    }
                }
            });
        });
    }

    fn show_central(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        CentralPanel::default()
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin {
                left: 17,
                right: 8,
                top: 0,
                bottom: 0,
            }))
            .show(ui, |ui| {
                let visible: Vec<Task> = self.engine.visible_tasks().into_iter().cloned().collect();
                self.central_header(ui, &tokens, visible.len());

                if visible.is_empty() {
                    self.central_empty(ui, &tokens);
                    return;
                }

                let filter = self.engine.filter();
                let grouped = self.prefs.group_completed
                    && filter == Filter::All
                    && self.engine.query().is_empty()
                    && self.engine.tag_filter().is_none();

                if self.prefs.board_view {
                    self.show_board(ui, &tokens, &visible);
                } else {
                    self.show_list_view(ui, &tokens, &visible, grouped);
                }
            });
    }

    fn show_list_view(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task], grouped: bool) {
        let config = self.engine.config().clone();
        let layout = table::TableLayout::new(ui.available_width(), &config);
        let today = self.engine.today();
        let selected = self.engine.selected_key().map(str::to_owned);
        let mut header_response = None;

        egui::ScrollArea::both()
            .id_salt("task-table-scroll")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                header_response = Some(table::header(ui, tokens, &layout, &config));

                let group_width = layout.total_width.max(ui.available_width());
                if grouped {
                    let category = if self.group_by_category {
                        self.engine
                            .config()
                            .fields
                            .iter()
                            .find(|field| field.name.eq_ignore_ascii_case("Category"))
                            .cloned()
                    } else {
                        None
                    };
                    let mut groups: Vec<(String, Vec<&Task>, Color32, Option<Status>)> = Vec::new();
                    if let Some(field) = &category {
                        for option in &field.options {
                            let tasks: Vec<&Task> = visible
                                .iter()
                                .filter(|task| {
                                    task.field(&field.id)
                                        .and_then(FieldValue::as_text)
                                        .is_some_and(|value| value == option)
                                })
                                .collect();
                            groups.push((option.clone(), tasks, table::option_color(option), None));
                        }
                        let empty: Vec<&Task> = visible
                            .iter()
                            .filter(|task| {
                                task.field(&field.id)
                                    .and_then(FieldValue::as_text)
                                    .is_none()
                            })
                            .collect();
                        if !empty.is_empty() {
                            groups.push(("Empty".to_owned(), empty, Color32::TRANSPARENT, None));
                        }
                    } else {
                        for status in Status::ALL {
                            let tasks: Vec<&Task> = visible
                                .iter()
                                .filter(|task| task.status == status)
                                .collect();
                            groups.push((
                                status.label().to_owned(),
                                tasks,
                                tokens.status_color(status),
                                Some(status),
                            ));
                        }
                    }
                    for (label, tasks, color, status) in groups {
                        if tasks.is_empty() {
                            continue;
                        }
                        let collapsed = self.collapsed_groups.contains(&label);
                        let group = table::group_header(
                            ui,
                            tokens,
                            group_width,
                            &label,
                            tasks.len(),
                            color,
                            collapsed,
                        );
                        if group.toggle {
                            if collapsed {
                                self.collapsed_groups.remove(&label);
                            } else {
                                self.collapsed_groups.insert(label.clone());
                            }
                        }
                        if group.add {
                            if let Some(status) = status {
                                self.new_task.open_with_status(self.default_list(), status);
                            } else {
                                self.open_new_task();
                            }
                        }
                        if !collapsed {
                            for task in tasks {
                                let row = table::row(
                                    ui,
                                    tokens,
                                    &layout,
                                    task,
                                    today,
                                    selected.as_deref() == Some(task.key().as_str()),
                                );
                                self.handle_table_row(task, row);
                            }
                        }
                    }
                } else {
                    for task in visible {
                        let row = table::row(
                            ui,
                            tokens,
                            &layout,
                            task,
                            today,
                            selected.as_deref() == Some(task.key().as_str()),
                        );
                        self.handle_table_row(task, row);
                    }
                }

                self.quick_add_row(ui, tokens, &layout);
                ui.add_space(SPACE_5);
            });

        if let Some(response) = header_response {
            self.handle_table_header(response);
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
            let mut config = self.engine.config().clone();
            config.set_column_width(&id, width);
            self.apply_columns(config.columns);
        }
        if response.open_columns {
            self.column_manager.toggle();
        }
    }

    fn apply_columns(&mut self, columns: Vec<ColumnConfig>) {
        if let Err(err) = self.engine.execute(Command::SetColumns { columns }) {
            self.toast.error(format!("Could not update columns: {err}"));
        }
    }

    fn handle_table_row(&mut self, task: &Task, response: table::RowResponse) {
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
        if let Some(request) = response.edit {
            self.cell_editor = CellEditorState::open(&self.engine, &request);
        }
        if response.select {
            let _ = self.engine.execute(Command::SelectTask {
                key: Some(task.key()),
            });
        }
        if response.open_comments {
            self.editor.open_comments();
        }

        if let Some(row_response) = response.response {
            let done = task.is_done();
            let key = task.key();
            row_response.context_menu(|ui| {
                let toggle = if done {
                    "Mark as to do"
                } else {
                    "Mark as done"
                };
                if ui.button(toggle).clicked() {
                    let _ = self
                        .engine
                        .execute(Command::ToggleStatus { key: key.clone() });
                    ui.close();
                }
                if ui.button("Open details").clicked() {
                    let _ = self.engine.execute(Command::SelectTask {
                        key: Some(key.clone()),
                    });
                    ui.close();
                }
            });
        }
    }

    fn quick_add_row(&mut self, ui: &mut Ui, tokens: &Tokens, layout: &table::TableLayout) {
        let width = layout.total_width.max(ui.available_width());
        let (rect, row_response) =
            ui.allocate_exact_size(egui::vec2(width, table::ROW_HEIGHT), Sense::click());
        if row_response.clicked() {
            self.quick_add_focus = true;
        }
        let painter = ui.painter();

        let plus_rect = Rect::from_center_size(
            egui::pos2(rect.left() + 17.0, rect.center().y),
            egui::vec2(18.0, 18.0),
        );
        let plus_response = ui.interact(
            plus_rect,
            ui.scope_id().with("quick-add-plus"),
            Sense::click(),
        );
        widgets::paint_icon(
            painter,
            plus_rect.shrink(3.0),
            Icon::Plus,
            if plus_response.hovered() {
                tokens.text
            } else {
                tokens.text_faint
            },
            Color32::TRANSPARENT,
        );
        if plus_response.clicked() {
            self.quick_add_focus = true;
        }

        if let Some(title_slot) = layout.title_slot() {
            let edit_rect = Rect::from_min_max(
                egui::pos2(rect.left() + title_slot.x + 10.0, rect.top() + 6.0),
                egui::pos2(
                    rect.left() + title_slot.x + title_slot.width - 10.0,
                    rect.bottom() - 6.0,
                ),
            );
            let response = ui
                .put(
                    edit_rect,
                    egui::TextEdit::singleline(&mut self.quick_add)
                        .frame(Frame::NONE)
                        .hint_text("Add a task…")
                        .font(fonts::regular(13.0)),
                )
                .accessible_name("Quick add task");
            if self.quick_add_focus {
                response.request_focus();
                self.quick_add_focus = false;
            }
            let enter = ui.input(|input| input.key_pressed(Key::Enter));
            let focused = response.has_focus() || response.lost_focus();
            if enter && focused && !self.quick_add.trim().is_empty() {
                match self.engine.execute(Command::CreateTask {
                    title: self.quick_add.trim().to_owned(),
                    list: self.default_list(),
                }) {
                    Ok(_) => {
                        self.quick_add.clear();
                        self.quick_add_focus = true;
                    }
                    Err(err) => self.toast.error(format!("Could not add task: {err}")),
                }
            }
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

        let done = task.is_done();
        response.response.context_menu(|ui| {
            let toggle = if done {
                "Mark as to do"
            } else {
                "Mark as done"
            };
            if ui.button(toggle).clicked() {
                let _ = self
                    .engine
                    .execute(Command::ToggleStatus { key: task.key() });
                ui.close();
            }
            if ui.button("Open details").clicked() {
                let _ = self.engine.execute(Command::SelectTask {
                    key: Some(task.key()),
                });
                ui.close();
            }
        });
    }

    fn show_board(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task]) {
        let today = self.engine.today();
        let selected = self.engine.selected_key().map(str::to_owned);
        let height = ui.available_height();
        let column_width = ((ui.available_width() - 24.0) / 3.0).max(150.0);
        let dragging_status = egui::DragAndDrop::payload::<widgets::BoardDrag>(ui.ctx())
            .and_then(|drag| self.engine.task(&drag.key).map(|task| task.status));
        let mut pending_drop: Option<(String, Status)> = None;

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_3;
            for status in Status::ALL.iter().copied() {
                ui.allocate_ui_with_layout(
                    egui::vec2(column_width, height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(column_width);
                        let column_rect =
                            Rect::from_min_size(ui.cursor().min, egui::vec2(column_width, height));
                        let accepts_drop =
                            dragging_status.is_some_and(|dragging| dragging != status);
                        let drop_target = accepts_drop
                            && ui.ctx().rect_contains_pointer(ui.layer_id(), column_rect);

                        if drop_target && ui.ctx().input(|input| input.pointer.primary_released()) {
                            if let Some(drag) =
                                egui::DragAndDrop::take_payload::<widgets::BoardDrag>(ui.ctx())
                            {
                                pending_drop = Some((drag.key.clone(), status));
                            }
                        }

                        Frame::NONE
                            .fill(if drop_target {
                                tokens.accent_soft
                            } else {
                                tokens.panel
                            })
                            .stroke(Stroke::new(
                                if drop_target { 1.5 } else { 1.0 },
                                if drop_target {
                                    tokens.accent
                                } else {
                                    tokens.border
                                },
                            ))
                            .corner_radius(CornerRadius::same(RADIUS_LG))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_min_height((height - 16.0).max(120.0));
                                let tasks: Vec<&Task> = visible
                                    .iter()
                                    .filter(|task| task.status == status)
                                    .collect();

                                ui.horizontal(|ui| {
                                    let (dot, _) = ui
                                        .allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        dot.center(),
                                        3.0,
                                        tokens.status_color(status),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(status.label().to_uppercase())
                                            .font(fonts::medium(11.0))
                                            .color(tokens.text_muted),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(tasks.len().to_string())
                                                .font(fonts::medium(11.0))
                                                .color(tokens.text_faint),
                                        );
                                    });
                                });
                                ui.add_space(SPACE_2);
                                let line = ui.available_rect_before_wrap();
                                ui.painter().hline(
                                    line.x_range(),
                                    line.top(),
                                    Stroke::new(1.0, tokens.border),
                                );
                                ui.add_space(SPACE_2);

                                egui::ScrollArea::vertical()
                                    .id_salt(("board-column", status.label()))
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = SPACE_2;
                                        if tasks.is_empty() {
                                            board_empty(ui, tokens, drop_target);
                                        }
                                        for task in tasks {
                                            let response = widgets::board_card(
                                                ui,
                                                tokens,
                                                task,
                                                today,
                                                selected.as_deref() == Some(task.key().as_str()),
                                            );
                                            self.handle_task_response(task, response);
                                        }
                                        ui.add_space(SPACE_2);
                                    });
                            });
                    },
                );
            }
        });

        if let Some((key, status)) = pending_drop {
            let patch = TaskPatch {
                status: Some(status),
                ..Default::default()
            };
            if let Err(err) = self.engine.execute(Command::UpdateTask { key, patch }) {
                self.toast.error(format!("Could not move task: {err}"));
            }
        }
    }

    fn central_header(&mut self, ui: &mut Ui, tokens: &Tokens, _visible: usize) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let list_label = match self.engine.list_filter() {
            ListFilter::Any => "All tasks".to_owned(),
            ListFilter::Inbox => "Inbox".to_owned(),
            ListFilter::List(name) => name.clone(),
        };
        let (list_icon, list_color) = match self.engine.list_filter() {
            ListFilter::Any => (Icon::Grid, tokens.accent),
            ListFilter::Inbox => (Icon::Inbox, tokens.text_faint),
            ListFilter::List(name) => (Icon::Folder, list_color(name)),
        };

        ui.add_space(32.0);
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, 37.0),
            Layout::left_to_right(Align::Center),
            |ui| {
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

                let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
                ui.painter()
                    .rect_filled(icon_rect, CornerRadius::same(4), list_color);
                widgets::paint_icon(
                    ui.painter(),
                    icon_rect.shrink(3.5),
                    list_icon,
                    Color32::WHITE,
                    list_color,
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(&list_label)
                        .font(fonts::semibold(15.0))
                        .color(tokens.text),
                );
                let (star_rect, star) =
                    ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::click());
                widgets::paint_icon(
                    ui.painter(),
                    star_rect.shrink(3.0),
                    Icon::Star,
                    if star.hovered() {
                        tokens.warning
                    } else {
                        tokens.text_faint
                    },
                    Color32::TRANSPARENT,
                );
                if star.on_hover_text("Favorite").clicked() {
                    self.toast.info("Favorites aren't part of Maham yet");
                }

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
                    if ui.button("Customize columns").clicked() {
                        self.column_manager.toggle();
                        ui.close();
                    }
                    if ui.button("Clear filters").clicked() {
                        let _ = self.engine.execute(Command::SetFilter {
                            filter: Filter::All,
                        });
                        let _ = self.engine.execute(Command::SetTagFilter { tag: None });
                        let _ = self.engine.execute(Command::SetListFilter {
                            list: ListFilter::Any,
                        });
                        let _ = self.engine.execute(Command::SetQuery {
                            query: String::new(),
                        });
                        self.search_draft.clear();
                        ui.close();
                    }
                    ui.separator();
                    let mut columns: Vec<(String, String)> = Vec::new();
                    for column in self.engine.config().visible_columns() {
                        let field = maham_engine::field_id_from_column(&column.id)
                            .and_then(|id| self.engine.config().field(id));
                        columns.push((column.id.clone(), table::column_title(&column.id, field)));
                    }
                    for (id, label) in columns {
                        let active = self.engine.sort().is_some_and(|sort| sort.column == id);
                        let marker = if active { " ✓" } else { "" };
                        if ui.button(format!("Sort by {label}{marker}")).clicked() {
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

        ui.add_space(10.0);
        let grouped = self.prefs.group_completed && !self.prefs.board_view;
        let width = ui.available_width();
        let tabs = ui.allocate_ui_with_layout(
            egui::vec2(width, 33.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                if view_tab(ui, tokens, Icon::Hash, None, "Channel", false).clicked() {
                    self.toast.info("Channel isn't part of Maham yet");
                }
                if view_tab(
                    ui,
                    tokens,
                    Icon::Grid,
                    None,
                    "By Department",
                    grouped && self.group_by_category,
                )
                .clicked()
                {
                    self.prefs.group_completed = true;
                    self.group_by_category = true;
                    self.prefs.board_view = false;
                }
                if view_tab(
                    ui,
                    tokens,
                    Icon::Grid,
                    None,
                    "By Status",
                    grouped && !self.group_by_category,
                )
                .clicked()
                {
                    self.prefs.group_completed = true;
                    self.group_by_category = false;
                    self.prefs.board_view = false;
                }
                if view_tab(
                    ui,
                    tokens,
                    Icon::Grid,
                    None,
                    "All",
                    !grouped && !self.prefs.board_view,
                )
                .clicked()
                {
                    self.prefs.group_completed = false;
                    self.prefs.board_view = false;
                }
                if view_tab(
                    ui,
                    tokens,
                    Icon::CalendarDays,
                    Some(Color32::from_rgb(255, 158, 73)),
                    "Calendar",
                    false,
                )
                .clicked()
                {
                    self.toast.info("Calendar isn't part of Maham yet");
                }
                if view_tab(
                    ui,
                    tokens,
                    Icon::Board,
                    Some(Color32::from_rgb(74, 158, 255)),
                    "Board",
                    self.prefs.board_view,
                )
                .clicked()
                {
                    self.prefs.board_view = true;
                    self.column_manager.close();
                }
                let add_view = add_view_tab(ui, tokens);
                egui::Popup::menu(&add_view).show(|ui| {
                    if ui.button("List").clicked() {
                        self.prefs.board_view = false;
                        ui.close();
                    }
                    if ui.button("Board").clicked() {
                        self.prefs.board_view = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Customize columns").clicked() {
                        self.column_manager.toggle();
                        ui.close();
                    }
                });
            },
        );
        ui.painter().hline(
            tabs.response.rect.x_range(),
            tabs.response.rect.bottom(),
            Stroke::new(1.0, tokens.border),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let chip_response = filter_chip(
                ui,
                tokens,
                if self.group_by_category {
                    "Category"
                } else {
                    "Status"
                },
            );
            egui::Popup::menu(&chip_response).show(|ui| {
                let category = if self.group_by_category && self.prefs.group_completed {
                    "✓ Group by category"
                } else {
                    "Group by category"
                };
                if ui.button(category).clicked() {
                    self.prefs.group_completed = true;
                    self.group_by_category = true;
                    ui.close();
                }
                let status = if !self.group_by_category && self.prefs.group_completed {
                    "✓ Group by status"
                } else {
                    "Group by status"
                };
                if ui.button(status).clicked() {
                    self.prefs.group_completed = true;
                    self.group_by_category = false;
                    ui.close();
                }
                if ui.button("Group by none").clicked() {
                    self.prefs.group_completed = false;
                    ui.close();
                }
                ui.separator();
                if ui.button("Clear filters").clicked() {
                    let _ = self.engine.execute(Command::SetFilter {
                        filter: Filter::All,
                    });
                    let _ = self.engine.execute(Command::SetTagFilter { tag: None });
                    let _ = self.engine.execute(Command::SetListFilter {
                        list: ListFilter::Any,
                    });
                    let _ = self.engine.execute(Command::SetQuery {
                        query: String::new(),
                    });
                    self.search_draft.clear();
                    ui.close();
                }
            });

            let filter_response = widgets::icon_button(ui, tokens, Icon::Sliders, "Filters", false);
            egui::Popup::menu(&filter_response).show(|ui| {
                for filter in Filter::ALL {
                    let label = if self.engine.filter() == filter {
                        format!("✓ {}", filter.label())
                    } else {
                        filter.label().to_owned()
                    };
                    if ui.button(label).clicked() {
                        let _ = self.engine.execute(Command::SetFilter { filter });
                        let _ = self.engine.execute(Command::SetListFilter {
                            list: ListFilter::Any,
                        });
                        self.prefs.board_view = false;
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Clear filters").clicked() {
                    let _ = self.engine.execute(Command::SetFilter {
                        filter: Filter::All,
                    });
                    let _ = self.engine.execute(Command::SetTagFilter { tag: None });
                    let _ = self.engine.execute(Command::SetListFilter {
                        list: ListFilter::Any,
                    });
                    let _ = self.engine.execute(Command::SetQuery {
                        query: String::new(),
                    });
                    self.search_draft.clear();
                    ui.close();
                }
            });

            if let Some(tag) = self.engine.tag_filter().map(str::to_owned) {
                if filter_token(ui, tokens, &format!("#{tag}")).clicked() {
                    let _ = self.engine.execute(Command::SetTagFilter { tag: None });
                }
            }
        });
    }

    fn header_copy(&self, visible: usize) -> (String, String) {
        let counts = self.engine.scoped_counts();
        let tag = self.engine.tag_filter();
        let query = self.engine.query().trim();
        let title = match tag {
            Some(tag) => format!("#{tag}"),
            None => {
                let filter = self.engine.filter();
                match (self.engine.list_filter(), filter) {
                    (ListFilter::Any, Filter::All) => "All tasks".to_owned(),
                    (ListFilter::Any, filter) => filter.label().to_owned(),
                    (ListFilter::Inbox, Filter::All) => "Inbox".to_owned(),
                    (ListFilter::List(name), Filter::All) => name.clone(),
                    (scope, filter) => format!("{} · {}", scope.label(), filter.label()),
                }
            }
        };
        let noun = if visible == 1 { "task" } else { "tasks" };
        let subtitle = if !query.is_empty() {
            format!("{visible} {noun} matching “{query}”")
        } else if tag.is_some() {
            format!("{visible} {noun} · {} open", counts.open())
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
                if has_tasks { Icon::Search } else { Icon::Check },
                tokens.text_faint,
                tokens.panel_alt,
            );
            ui.add_space(SPACE_4);
            ui.label(
                RichText::new(if has_tasks {
                    "No tasks match"
                } else {
                    "Your workspace is ready"
                })
                .font(fonts::semibold(16.0))
                .color(tokens.text),
            );
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new(if has_tasks {
                    "Try a different filter or clear your search."
                } else {
                    "Create a task and Maham will write its Markdown file inside tasks/."
                })
                .font(fonts::regular(12.5))
                .color(tokens.text_muted),
            );
            ui.add_space(SPACE_4);
            ui.horizontal(|ui| {
                if has_tasks
                    && (self.engine.filter() != Filter::All
                        || !self.engine.query().is_empty()
                        || self.engine.tag_filter().is_some()
                        || self.engine.list_filter().is_active())
                    && widgets::button(ui, tokens, "Clear filters", ButtonStyle::Secondary, false)
                        .clicked()
                {
                    let _ = self.engine.execute(Command::SetFilter {
                        filter: Filter::All,
                    });
                    let _ = self.engine.execute(Command::SetTagFilter { tag: None });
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

    fn show_inspector(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let inspector_width = (ui.available_width() * 0.5).clamp(360.0, INSPECTOR_WIDTH);
        Panel::right("inspector")
            .resizable(true)
            .show_separator_line(false)
            .default_size(inspector_width)
            .min_size(360.0)
            .max_size(760.0)
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin {
                left: 0,
                right: 12,
                top: 0,
                bottom: 0,
            }))
            .show(ui, |ui| {
                // ClickUp floats the task panel below the sidebar breadcrumb
                // row, so the top 28 px stay chrome and the panel border only
                // starts below it.
                let panel = ui.max_rect();
                let top = panel.top() + 28.0;
                ui.painter()
                    .hline(panel.x_range(), top, Stroke::new(1.0, tokens.border));
                ui.painter().vline(
                    panel.left() + 0.5,
                    top..=panel.bottom(),
                    Stroke::new(1.0, tokens.border),
                );
                ui.painter().vline(
                    panel.right() + 6.0,
                    top..=(panel.bottom() - 7.0),
                    Stroke::new(1.0, tokens.border),
                );
                self.editor
                    .show(ui, &tokens, &mut self.engine, &mut self.toast);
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
            if let Some(draft) = self.new_task.show(ctx, &self.tokens, &lists) {
                self.create_task(draft);
            }
            return;
        }

        let can_pick_folder = self.platform.supports_folder_picking();
        if let Some(action) = self
            .palette
            .show(ctx, &self.tokens, &self.engine, can_pick_folder)
        {
            self.handle_palette_action(action);
        }
    }

    fn show_settings(&mut self, ui: &mut Ui) {
        let action = self.settings.show(
            ui,
            &self.tokens,
            &self.engine,
            &mut self.prefs,
            self.platform.supports_folder_picking(),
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
                self.toast.info("Settings reset to defaults");
            }
        }
    }

    fn handle_column_manager_action(&mut self, action: ColumnManagerAction) {
        match action {
            ColumnManagerAction::Close => {}
            ColumnManagerAction::SetColumns(columns) => self.apply_columns(columns),
            ColumnManagerAction::AddField {
                name,
                kind,
                options,
            } => match self.engine.execute(Command::AddField {
                name,
                kind,
                options,
            }) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        self.toast.info(notice);
                    }
                }
                Err(err) => self.toast.error(format!("Could not add field: {err}")),
            },
            ColumnManagerAction::UpdateField {
                id,
                name,
                kind,
                options,
            } => match self.engine.execute(Command::UpdateField {
                id,
                name,
                kind,
                options,
            }) {
                Ok(_) => self.toast.info("Column updated"),
                Err(err) => self.toast.error(format!("Could not update field: {err}")),
            },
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
        ctx.request_repaint_after(Duration::from_secs_f32(interval));
    }
}

impl eframe::App for MahamApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(not(target_arch = "wasm32"))]
        self.handle_window_edges(&ctx);
        self.engine.poll();
        self.handle_git_transition();
        self.sync_preferences(&ctx);

        if self.search_draft != self.engine.query() {
            self.search_draft = self.engine.query().to_owned();
        }

        self.handle_shortcuts(&ctx);
        self.editor.sync(&mut self.engine, &mut self.toast);

        self.show_chrome(ui);
        self.show_workspace_tabs(&ctx);
        if self.settings.is_open() {
            self.show_settings(ui);
        } else if self.engine.has_workspace() {
            self.show_nav_rail(ui);
            self.show_sidebar(ui);
            if self.engine.selected_key().is_some() {
                self.show_inspector(ui);
            }
            self.show_central(ui);
        } else {
            self.show_welcome(ui);
        }

        self.show_modals(&ctx);
        if let Some(action) = self
            .column_manager
            .show(&ctx, &self.tokens, self.engine.config())
        {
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
        self.toast.show(&ctx, &self.tokens);
        self.schedule_repaint(&ctx);
    }
}

fn rail_item(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    active: bool,
    badge: Option<usize>,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 62.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    let hovered = ui.rect_contains_pointer(rect);
    let icon_center = egui::pos2(rect.center().x, rect.top() + 20.0);
    let color = rail_color(label);
    if active {
        ui.painter()
            .circle_filled(icon_center, 19.0, Tokens::with_alpha(color, 38));
        ui.painter()
            .circle_filled(icon_center, 15.0, Tokens::with_alpha(color, 92));
    } else if hovered {
        ui.painter()
            .circle_filled(icon_center, 16.0, tokens.panel_alt);
    }
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(icon_center, egui::vec2(18.0, 18.0)),
        icon,
        if active {
            Color32::WHITE
        } else if hovered {
            color
        } else {
            color.gamma_multiply(0.86)
        },
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        egui::pos2(rect.center().x, rect.bottom() - 13.0),
        Align2::CENTER_CENTER,
        label,
        fonts::regular(9.0),
        if active {
            tokens.text
        } else {
            tokens.text_faint
        },
    );
    if let Some(count) = badge.filter(|count| *count > 0) {
        let badge_rect = Rect::from_min_size(
            egui::pos2(icon_center.x + 3.0, icon_center.y - 17.0),
            egui::vec2(21.0, 14.0),
        );
        ui.painter()
            .rect_filled(badge_rect, CornerRadius::same(7), tokens.badge);
        ui.painter().text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            if count > 99 {
                "99+".to_owned()
            } else {
                count.to_string()
            },
            fonts::semibold(8.5),
            Color32::WHITE,
        );
    }
    response.on_hover_text(label)
}

fn rail_color(label: &str) -> Color32 {
    match label {
        "Home" => Color32::from_rgb(228, 91, 255),
        "Spaces" => Color32::from_rgb(110, 155, 255),
        "Planner" => Color32::from_rgb(176, 124, 255),
        "Docs" => Color32::from_rgb(242, 201, 76),
        "Dashboard" => Color32::from_rgb(76, 209, 160),
        "Goals" => Color32::from_rgb(249, 217, 0),
        "Labs" => Color32::from_rgb(76, 209, 160),
        "Install" => Color32::from_rgb(110, 155, 255),
        _ => Color32::from_rgb(180, 180, 180),
    }
}

fn sidebar_section(ui: &mut Ui, tokens: &Tokens, label: &str, add: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), Sense::hover());
    ui.painter().text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::medium(11.5),
        tokens.text_faint,
    );
    let mut clicked = false;
    if add {
        let plus = Rect::from_center_size(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            egui::vec2(18.0, 18.0),
        );
        let response = ui.interact(
            plus,
            ui.scope_id().with(("sidebar-add", label)),
            Sense::click(),
        );
        if response.hovered() {
            ui.painter()
                .rect_filled(plus, CornerRadius::same(4), tokens.panel_hover);
        }
        widgets::paint_icon(
            ui.painter(),
            plus.shrink(3.0),
            Icon::Plus,
            if response.hovered() {
                tokens.text
            } else {
                tokens.text_faint
            },
            Color32::TRANSPARENT,
        );
        clicked = response.clicked();
    }
    clicked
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
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, SIDEBAR_ROW_HEIGHT), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let hovered = ui.rect_contains_pointer(rect);
    if selected || hovered {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(5),
            if selected {
                tokens.panel_alt
            } else {
                tokens.panel_hover
            },
        );
    }
    let icon_center = egui::pos2(rect.left() + 18.0, rect.center().y);
    match color {
        Some(fill) => {
            let square = Rect::from_center_size(icon_center, egui::vec2(18.0, 18.0));
            ui.painter()
                .rect_filled(square, CornerRadius::same(4), fill);
            widgets::paint_icon(ui.painter(), square.shrink(4.0), icon, Color32::WHITE, fill);
        }
        None => widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(icon_center, egui::vec2(16.0, 16.0)),
            icon,
            if selected {
                tokens.text
            } else {
                tokens.text_muted
            },
            Color32::TRANSPARENT,
        ),
    }

    let text_left = rect.left() + 33.0;
    let text_right = rect.right() - if count > 0 { 35.0 } else { 8.0 };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::regular(13.0), tokens.text);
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
    if count > 0 {
        ui.painter().text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            fonts::regular(11.5),
            tokens.text_faint,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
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

fn filter_chip(ui: &mut Ui, tokens: &Tokens, label: &str) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(12.0), tokens.on_accent);
    let width = galley.size().x + 34.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 26.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Group by {label}"))
    });
    let fill = if response.hovered() {
        tokens.accent_hover
    } else {
        tokens.accent
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);

    // Layered-sheet glyph, like ClickUp's group-by chip.
    let layers = Rect::from_center_size(
        egui::pos2(rect.left() + 13.0, rect.center().y),
        egui::vec2(13.0, 13.0),
    );
    let stroke = Stroke::new(1.1, tokens.on_accent);
    for offset in [3.0_f32, 0.0, -3.0] {
        ui.painter().add(egui::Shape::line(
            vec![
                egui::pos2(layers.left(), layers.center().y + offset * 0.55),
                egui::pos2(layers.center().x, layers.center().y + offset * 0.55 - 2.5),
                egui::pos2(layers.right(), layers.center().y + offset * 0.55),
            ],
            stroke,
        ));
    }
    ui.painter().galley(
        egui::pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.on_accent,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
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
) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::medium(12.5), tokens.text);
    let width = galley.size().x + 42.0;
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
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(
            egui::pos2(rect.left() + 13.0, rect.center().y),
            egui::vec2(15.0, 15.0),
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
        egui::pos2(rect.left() + 27.0, rect.center().y),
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
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn board_empty(ui: &mut Ui, tokens: &Tokens, drop_target: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 64.0), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_MD),
        if drop_target {
            tokens.accent_soft
        } else {
            tokens.panel_alt
        },
        Stroke::new(
            1.0,
            if drop_target {
                tokens.accent_border
            } else {
                tokens.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        if drop_target {
            "Drop to move"
        } else {
            "No tasks"
        },
        fonts::regular(11.0),
        if drop_target {
            tokens.accent
        } else {
            tokens.text_faint
        },
    );
}

fn high_priority_count(engine: &Engine) -> usize {
    engine
        .tasks()
        .iter()
        .filter(|task| engine.list_filter().matches(task))
        .filter(|task| !task.is_done() && task.priority == maham_engine::Priority::High)
        .count()
}

fn command_key_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "\u{2318} K"
    } else {
        "Ctrl K"
    }
}

fn welcome_card(ui: &mut Ui, tokens: &Tokens, width: f32, title: &str, body: &str) {
    Frame::NONE
        .fill(tokens.card)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(16))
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
