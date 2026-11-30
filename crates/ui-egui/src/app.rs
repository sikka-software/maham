//! The composed Maham application.

use std::path::PathBuf;
use std::time::Duration;

use egui::{
    Align, Align2, CentralPanel, CornerRadius, Frame, Key, Layout, Margin, Modifiers, Panel, Rect,
    RichText, Sense, Stroke, Ui,
};
use maham_engine::{
    Command, Engine, Filter, GitStatus, ListFilter, Status, Task, TaskPatch, Theme,
};

use crate::editor::EditorState;
use crate::fonts;
use crate::palette::{
    ListEditAction, ListEditorState, NewTaskDraft, NewTaskState, PaletteAction, PaletteState,
};
use crate::platform::{Platform, WebPlatform};
use crate::settings::{Preferences, SettingsAction, SettingsPage};
use crate::theme::{
    self, AccentScheme, Tokens, CONTROL_HEIGHT, RADIUS_LG, RADIUS_MD, RADIUS_SM, SPACE_1, SPACE_2,
    SPACE_3, SPACE_4, SPACE_5, SPACE_6, TOP_BAR_HEIGHT,
};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const SIDEBAR_FOOTER_HEIGHT: f32 = 72.0;

pub struct MahamApp {
    engine: Engine,
    platform: Box<dyn Platform>,
    editor: EditorState,
    palette: PaletteState,
    new_task: NewTaskState,
    list_editor: ListEditorState,
    settings: SettingsPage,
    prefs: Preferences,
    saved_prefs: Preferences,
    applied: Option<(Theme, AccentScheme, f32)>,
    toast: ToastState,
    tokens: Tokens,
    search_draft: String,
    focus_search: bool,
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
            prefs,
            saved_prefs,
            applied,
            toast: ToastState::default(),
            tokens,
            search_draft,
            focus_search: false,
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
                self.toast.info("Workspace opened");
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

        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F)) {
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

    fn show_top_bar(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        Panel::top("topbar")
            .exact_size(TOP_BAR_HEIGHT)
            .frame(
                Frame::NONE
                    .fill(tokens.panel)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ui, |ui| {
                let inner_width = ui.available_width();
                ui.horizontal_centered(|ui| {
                    let brand = self.brand_block(ui, &tokens);
                    let brand_width = brand.response.rect.width();

                    if self.engine.has_workspace() {
                        let actions_width = 200.0;
                        let search_width = 400.0_f32
                            .min((inner_width - brand_width - actions_width - 24.0).max(240.0));
                        let spacer = ((inner_width - search_width) / 2.0 - brand_width).max(12.0);
                        ui.add_space(spacer);
                        self.search_field(ui, &tokens, search_width);

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            self.sync_button(ui, &tokens);
                            ui.add_space(SPACE_2);

                            let (icon, tip) = if self.prefs.theme == Theme::Dark {
                                (Icon::Moon, "Switch to light theme")
                            } else {
                                (Icon::Sun, "Switch to dark theme")
                            };
                            if widgets::icon_button(ui, &tokens, icon, tip, false).clicked() {
                                self.prefs.theme = self.prefs.theme.toggled();
                            }
                            ui.add_space(SPACE_1);
                            if widgets::icon_button(
                                ui,
                                &tokens,
                                Icon::Settings,
                                "Settings (Ctrl/Cmd ,)",
                                self.settings.is_open(),
                            )
                            .clicked()
                            {
                                self.settings.toggle();
                            }
                            ui.add_space(SPACE_1);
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
                        });
                    } else {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let (icon, tip) = if self.prefs.theme == Theme::Dark {
                                (Icon::Moon, "Switch to light theme")
                            } else {
                                (Icon::Sun, "Switch to dark theme")
                            };
                            if widgets::icon_button(ui, &tokens, icon, tip, false).clicked() {
                                self.prefs.theme = self.prefs.theme.toggled();
                            }
                            ui.add_space(SPACE_1);
                            if widgets::icon_button(
                                ui,
                                &tokens,
                                Icon::Settings,
                                "Settings (Ctrl/Cmd ,)",
                                self.settings.is_open(),
                            )
                            .clicked()
                            {
                                self.settings.toggle();
                            }
                            if self.platform.supports_folder_picking() {
                                ui.add_space(SPACE_2);
                                if widgets::button(
                                    ui,
                                    &tokens,
                                    "Open folder…",
                                    ButtonStyle::Secondary,
                                    false,
                                )
                                .clicked()
                                {
                                    self.open_workspace_dialog();
                                }
                            }
                        });
                    }
                });
            });
    }

    fn brand_block(&mut self, ui: &mut Ui, tokens: &Tokens) -> egui::InnerResponse<()> {
        let workspace = self.engine.workspace().cloned();
        let task_count = self.engine.tasks().len();
        let tooltip = workspace
            .as_ref()
            .and_then(|workspace| workspace.root.as_ref())
            .map(|root| root.display().to_string())
            .unwrap_or_else(|| "In-browser demo workspace".to_owned());
        let subtitle = match &workspace {
            Some(workspace) => format!("{} · {task_count} tasks", workspace.kind.label()),
            None => "Local-first Markdown tasks".to_owned(),
        };
        let title = workspace
            .as_ref()
            .map(|workspace| workspace.label.clone())
            .unwrap_or_else(|| "Maham".to_owned());

        let response = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            widgets::brand_mark(ui, tokens, 30.0);

            ui.vertical(|ui| {
                ui.set_max_width(200.0);
                ui.add_space(1.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                let title_response = ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .font(fonts::medium(13.0))
                            .color(tokens.text),
                    )
                    .truncate()
                    .selectable(false),
                );
                let subtitle_response = ui.add(
                    egui::Label::new(
                        RichText::new(subtitle)
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    )
                    .truncate()
                    .selectable(false),
                );
                title_response.on_hover_text(tooltip.clone());
                subtitle_response.on_hover_text(tooltip);
            });

            if workspace.is_some() && self.platform.supports_folder_picking() {
                ui.add_space(8.0);
                if widgets::icon_button(ui, tokens, Icon::Folder, "Open another folder", false)
                    .clicked()
                {
                    self.open_workspace_dialog();
                }
            }
        });
        response
    }
    fn search_field(&mut self, ui: &mut Ui, tokens: &Tokens, width: f32) {
        let clear_hint = !self.search_draft.is_empty();
        let result = widgets::search_input(
            ui,
            tokens,
            &mut self.search_draft,
            widgets::SearchInput {
                width,
                height: 32.0,
                text_size: 13.0,
                icon_size: 15.0,
                placeholder: "Search tasks",
                hint: Some(if clear_hint { "×" } else { "/" }),
                hint_tooltip: Some(if clear_hint {
                    "Clear search"
                } else {
                    "Press / to search"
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
    fn sync_button(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let status = self.engine.git_status().clone();
        let info = self.engine.git_info().clone();
        let can_sync = self.engine.can_sync_git();
        let enabled = can_sync && !status.is_syncing();
        let (label, dot) = match &status {
            GitStatus::Syncing => ("Syncing…", tokens.accent),
            GitStatus::Synced => ("Synced", tokens.success),
            GitStatus::Error(_) => ("Retry", tokens.danger),
            GitStatus::Idle => (
                "Sync Git",
                if !can_sync {
                    tokens.text_faint
                } else if info.is_repo {
                    tokens.text_muted
                } else {
                    tokens.accent
                },
            ),
        };

        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(112.0, CONTROL_HEIGHT),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let hovered = enabled && ui.rect_contains_pointer(rect);
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_SM),
            if hovered {
                tokens.panel_alt
            } else {
                tokens.card
            },
            Stroke::new(1.0, tokens.border),
            egui::StrokeKind::Inside,
        );
        ui.painter()
            .circle_filled(egui::pos2(rect.left() + 14.0, rect.center().y), 3.0, dot);
        ui.painter().text(
            egui::pos2(rect.left() + 24.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            fonts::medium(12.0),
            if enabled {
                tokens.text
            } else {
                tokens.text_faint
            },
        );
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        let detail = self.engine.git_detail().map(str::to_owned);
        let last_sync = self.engine.git_last_sync();
        let repo_summary = if info.is_repo {
            info.summary()
        } else {
            "No repository yet — the first sync initializes one.".to_owned()
        };
        let response = response.on_hover_ui(|ui| {
            ui.label(
                RichText::new("Git sync")
                    .font(fonts::semibold(12.0))
                    .color(tokens.text),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(repo_summary)
                    .font(fonts::regular(11.0))
                    .color(tokens.text_muted),
            );
            if let Some(detail) = &detail {
                ui.label(
                    RichText::new(detail)
                        .font(fonts::regular(11.0))
                        .color(tokens.text_muted),
                );
            }
            if let Some(last) = last_sync {
                ui.label(
                    RichText::new(format!(
                        "Last sync {}",
                        last.with_timezone(&chrono::Local).format("%H:%M")
                    ))
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
                );
            }
            if !can_sync {
                ui.label(
                    RichText::new("Available in the desktop app with a local folder.")
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                );
            }
        });
        if response.clicked() && enabled {
            self.sync_git();
        }
    }

    fn show_sidebar(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        let mut create_list = false;
        let mut pending_rename: Option<String> = None;
        let mut pending_delete: Option<String> = None;

        Panel::left("sidebar")
            .resizable(true)
            .default_size(248.0)
            .min_size(228.0)
            .max_size(300.0)
            .frame(
                Frame::NONE
                    .fill(tokens.panel)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .inner_margin(Margin::symmetric(12, 16)),
            )
            .show(ui, |ui| {
                if widgets::button_icon(
                    ui,
                    &tokens,
                    Icon::Plus,
                    "New task",
                    ButtonStyle::Primary,
                    true,
                )
                .clicked()
                {
                    self.open_new_task();
                }
                ui.add_space(SPACE_5);

                let scroll_height = (ui.available_height() - SIDEBAR_FOOTER_HEIGHT).max(140.0);
                egui::ScrollArea::vertical()
                    .id_salt("sidebar-scroll")
                    .max_height(scroll_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            widgets::section_label(ui, &tokens, "Filters");
                        });
                        ui.add_space(SPACE_2);
                        let counts = self.engine.counts();
                        let active_filter = self.engine.filter();
                        for filter in Filter::ALL {
                            let icon = match filter {
                                Filter::All => Icon::Inbox,
                                Filter::Today => Icon::Calendar,
                                Filter::Todo => Icon::Circle,
                                Filter::InProgress => Icon::Clock,
                                Filter::Done => Icon::CheckCircle,
                            };
                            if widgets::sidebar_row(
                                ui,
                                &tokens,
                                icon,
                                filter.label(),
                                counts.for_filter(filter),
                                active_filter == filter,
                            )
                            .clicked()
                            {
                                let _ = self.engine.execute(Command::SetFilter { filter });
                            }
                        }

                        ui.add_space(SPACE_5);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            widgets::section_label(ui, &tokens, "Lists");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button(ui, &tokens, Icon::Plus, "New list", false)
                                    .clicked()
                                {
                                    create_list = true;
                                }
                            });
                        });
                        ui.add_space(SPACE_2);

                        let active_list = self.engine.list_filter().clone();
                        let inbox_selected = matches!(active_list, ListFilter::Inbox);
                        if widgets::sidebar_list_row(
                            ui,
                            &tokens,
                            "Inbox",
                            self.engine.inbox_count(),
                            inbox_selected,
                        )
                        .on_hover_text("Tasks that are not in a list")
                        .clicked()
                        {
                            let next = if inbox_selected {
                                ListFilter::Any
                            } else {
                                ListFilter::Inbox
                            };
                            let _ = self.engine.execute(Command::SetListFilter { list: next });
                        }

                        for (name, count) in self.engine.list_summaries() {
                            let selected = active_list == ListFilter::List(name.clone());
                            let response =
                                widgets::sidebar_list_row(ui, &tokens, &name, count, selected);
                            if response.clicked() {
                                let next = if selected {
                                    ListFilter::Any
                                } else {
                                    ListFilter::List(name.clone())
                                };
                                let _ = self.engine.execute(Command::SetListFilter { list: next });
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

                        ui.add_space(SPACE_5);
                        let tag_filter = self.engine.tag_filter().map(str::to_owned);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            widgets::section_label(ui, &tokens, "Tags");
                            if tag_filter.is_some() {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new("Clear")
                                                    .font(fonts::medium(10.5))
                                                    .color(tokens.text_faint),
                                            )
                                            .sense(Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        let _ = self
                                            .engine
                                            .execute(Command::SetTagFilter { tag: None });
                                    }
                                });
                            }
                        });
                        ui.add_space(SPACE_2);

                        let tags = self.engine.tag_counts();
                        if tags.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Tags appear here as you add them.")
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_faint),
                                );
                            });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                for (tag, count) in tags {
                                    let selected = tag_filter
                                        .as_deref()
                                        .is_some_and(|active| active.eq_ignore_ascii_case(&tag));
                                    if widgets::tag_chip(ui, &tokens, &tag, count, selected)
                                        .clicked()
                                    {
                                        let next = if selected { None } else { Some(tag.clone()) };
                                        let _ = self
                                            .engine
                                            .execute(Command::SetTagFilter { tag: next });
                                    }
                                }
                            });
                        }
                        ui.add_space(SPACE_2);
                    });

                ui.add_space(SPACE_3);
                self.sidebar_footer(ui, &tokens);
            });

        if create_list {
            self.list_editor.open_create();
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
            .frame(
                Frame::NONE
                    .fill(tokens.bg)
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(ui, |ui| {
                let visible: Vec<Task> = self.engine.visible_tasks().into_iter().cloned().collect();
                self.central_header(ui, &tokens, visible.len());
                ui.add_space(SPACE_4);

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
                    egui::ScrollArea::vertical()
                        .id_salt("task-list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.show_list_view(ui, &tokens, &visible, grouped);
                            ui.add_space(SPACE_5);
                        });
                }
            });
    }

    fn show_list_view(&mut self, ui: &mut Ui, tokens: &Tokens, visible: &[Task], grouped: bool) {
        if grouped {
            let open: Vec<&Task> = visible.iter().filter(|task| !task.is_done()).collect();
            let done: Vec<&Task> = visible.iter().filter(|task| task.is_done()).collect();
            if !open.is_empty() {
                self.task_group(ui, tokens, "Open", tokens.text_faint, &open);
            }
            if !done.is_empty() {
                if !open.is_empty() {
                    ui.add_space(SPACE_5);
                }
                self.task_group(ui, tokens, "Completed", tokens.success, &done);
            }
        } else {
            let all: Vec<&Task> = visible.iter().collect();
            self.task_group(ui, tokens, "Tasks", tokens.text_faint, &all);
        }
    }

    fn task_group(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        label: &str,
        color: egui::Color32,
        tasks: &[&Task],
    ) {
        let today = self.engine.today();
        let selected = self.engine.selected_key().map(str::to_owned);
        self.group_heading(ui, tokens, label, tasks.len(), color);
        ui.add_space(SPACE_2);

        Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                widgets::table_header(ui, tokens);
                for (index, &task) in tasks.iter().enumerate() {
                    let response = widgets::task_table_row(
                        ui,
                        tokens,
                        task,
                        today,
                        selected.as_deref() == Some(task.key().as_str()),
                        index + 1 == tasks.len(),
                    );
                    self.handle_task_response(task, response);
                }
            });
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

    fn group_heading(
        &self,
        ui: &mut Ui,
        tokens: &Tokens,
        label: &str,
        count: usize,
        color: egui::Color32,
    ) {
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, color);
            ui.add_space(4.0);
            ui.label(
                RichText::new(label.to_uppercase())
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(count.to_string())
                    .font(fonts::medium(11.0))
                    .color(tokens.text_faint),
            );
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

    fn central_header(&mut self, ui: &mut Ui, tokens: &Tokens, visible: usize) {
        let (title, subtitle) = self.header_copy(visible);
        ui.label(
            RichText::new(self.breadcrumb())
                .font(fonts::regular(11.0))
                .color(tokens.text_faint),
        );
        ui.add_space(SPACE_1);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .font(fonts::semibold(26.0))
                    .color(tokens.text),
            );
            let galley = ui.painter().layout_no_wrap(
                visible.to_string(),
                fonts::medium(11.0),
                tokens.text_muted,
            );
            let (count_rect, _) =
                ui.allocate_exact_size(egui::vec2(galley.size().x + 14.0, 20.0), Sense::hover());
            ui.painter()
                .rect_filled(count_rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
            ui.painter().galley(
                egui::pos2(
                    count_rect.center().x - galley.size().x / 2.0,
                    count_rect.center().y - galley.size().y / 2.0,
                ),
                galley,
                tokens.text_muted,
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                ui.add_space(SPACE_1);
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
                ui.add_space(SPACE_1);
                ui.allocate_ui_with_layout(
                    egui::vec2(176.0, CONTROL_HEIGHT),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let selected = if self.prefs.board_view { 1 } else { 0 };
                        if let Some(next) = widgets::segmented(
                            ui,
                            tokens,
                            "view-mode",
                            &[("List", None), ("Board", None)],
                            Some(selected),
                        ) {
                            self.prefs.board_view = next == 1;
                        }
                    },
                );
            });
        });
        ui.add_space(SPACE_1);
        ui.label(
            RichText::new(subtitle)
                .font(fonts::regular(12.5))
                .color(tokens.text_muted),
        );
    }

    fn breadcrumb(&self) -> String {
        let scope = match self.engine.list_filter() {
            ListFilter::Any => "Workspace",
            ListFilter::Inbox => "Inbox",
            ListFilter::List(name) => name.as_str(),
        };
        let view = match self.engine.tag_filter() {
            Some(tag) => format!("#{tag}"),
            None => match self.engine.filter() {
                Filter::All => "All tasks".to_owned(),
                filter => filter.label().to_owned(),
            },
        };
        if scope == view {
            view
        } else {
            format!("{scope} / {view}")
        }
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
        Panel::right("inspector")
            .resizable(true)
            .default_size(368.0)
            .min_size(320.0)
            .max_size(480.0)
            .frame(
                Frame::NONE
                    .fill(tokens.panel)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .inner_margin(Margin::symmetric(20, 16)),
            )
            .show(ui, |ui| {
                self.editor
                    .show(ui, &tokens, &mut self.engine, &mut self.toast);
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

    fn refresh(&mut self) {
        match self.engine.execute(Command::Refresh) {
            Ok(outcome) => {
                if let Some(notice) = outcome.notice {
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
        self.engine.poll();
        self.handle_git_transition();
        self.sync_preferences(&ctx);

        if self.search_draft != self.engine.query() {
            self.search_draft = self.engine.query().to_owned();
        }

        self.handle_shortcuts(&ctx);
        self.editor.sync(&mut self.engine, &mut self.toast);

        self.show_top_bar(ui);
        if self.settings.is_open() {
            self.show_settings(ui);
        } else if self.engine.has_workspace() {
            self.show_sidebar(ui);
            if self.engine.selected_key().is_some() {
                self.show_inspector(ui);
            }
            self.show_central(ui);
        } else {
            self.show_welcome(ui);
        }

        self.show_modals(&ctx);
        self.editor
            .maybe_autosave(&mut self.engine, &mut self.toast);
        self.toast.show(&ctx, &self.tokens);
        self.schedule_repaint(&ctx);
    }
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
