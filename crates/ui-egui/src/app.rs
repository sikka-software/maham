//! The composed Maham application.

use std::path::PathBuf;
use std::time::Duration;

use egui::{
    Align, Align2, CentralPanel, CornerRadius, Frame, Key, Layout, Margin, Modifiers, Panel,
    RichText, Sense, Stroke, TextEdit, Ui,
};
use maham_engine::{Command, Engine, Filter, GitStatus, ListFilter, Task, Theme};

use crate::editor::EditorState;
use crate::fonts;
use crate::palette::{ListEditAction, ListEditorState, NewTaskState, PaletteAction, PaletteState};
use crate::platform::{Platform, WebPlatform};
use crate::theme::{self, Tokens, RADIUS_LG, RADIUS_MD, RADIUS_SM};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const SIDEBAR_FOOTER_HEIGHT: f32 = 208.0;

pub struct MahamApp {
    engine: Engine,
    platform: Box<dyn Platform>,
    editor: EditorState,
    palette: PaletteState,
    new_task: NewTaskState,
    list_editor: ListEditorState,
    toast: ToastState,
    tokens: Tokens,
    applied_theme: Option<Theme>,
    search_draft: String,
    focus_search: bool,
    last_git_status: GitStatus,
}

impl MahamApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: Engine,
        mut platform: Box<dyn Platform>,
    ) -> Self {
        fonts::install(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, engine.theme());

        let last_workspace = if engine.has_workspace() {
            None
        } else {
            platform.last_workspace()
        };

        let tokens = Tokens::for_theme(engine.theme());
        let last_git_status = engine.git_status().clone();
        let search_draft = engine.query().to_owned();
        let applied_theme = Some(engine.theme());
        let mut app = Self {
            engine,
            platform,
            editor: EditorState::default(),
            palette: PaletteState::default(),
            new_task: NewTaskState::default(),
            list_editor: ListEditorState::default(),
            toast: ToastState::default(),
            tokens,
            applied_theme,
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
        self.engine.list_filter().name().map(str::to_owned)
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
                let _ = self.engine.execute(Command::ToggleTheme);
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
            .exact_size(60.0)
            .frame(
                Frame::NONE
                    .fill(tokens.panel)
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    self.brand_block(ui, &tokens);

                    if self.engine.has_workspace() {
                        for filter in Filter::QUICK {
                            let selected = self.engine.filter() == filter;
                            if widgets::chip_button(ui, &tokens, filter.label(), selected, true)
                                .clicked()
                            {
                                let _ = self.engine.execute(Command::SetFilter { filter });
                            }
                        }
                        let active_list = self.engine.list_filter().clone();
                        if active_list.is_active() {
                            let label = format!("{}  ×", active_list.label());
                            if widgets::chip_button(ui, &tokens, &label, true, true)
                                .on_hover_text("Clear list filter")
                                .clicked()
                            {
                                let _ = self.engine.execute(Command::SetListFilter {
                                    list: ListFilter::Any,
                                });
                            }
                        }
                        if let Some(tag) = self.engine.tag_filter().map(str::to_owned) {
                            if widgets::chip_button(ui, &tokens, &format!("#{tag}  ×"), true, true)
                                .on_hover_text("Clear tag filter")
                                .clicked()
                            {
                                let _ = self.engine.execute(Command::SetTagFilter { tag: None });
                            }
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            self.sync_button(ui, &tokens);
                            let theme = self.engine.theme();
                            let (icon, tip) = if theme == Theme::Dark {
                                (Icon::Moon, "Switch to light theme")
                            } else {
                                (Icon::Sun, "Switch to dark theme")
                            };
                            if widgets::icon_button(ui, &tokens, icon, tip, false).clicked() {
                                let _ = self.engine.execute(Command::ToggleTheme);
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
                            self.search_field(ui, &tokens, 212.0);
                        });
                    } else {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let theme = self.engine.theme();
                            let (icon, tip) = if theme == Theme::Dark {
                                (Icon::Moon, "Switch to light theme")
                            } else {
                                (Icon::Sun, "Switch to dark theme")
                            };
                            if widgets::icon_button(ui, &tokens, icon, tip, false).clicked() {
                                let _ = self.engine.execute(Command::ToggleTheme);
                            }
                            if self.platform.supports_folder_picking() {
                                ui.add_space(6.0);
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

    fn brand_block(&mut self, ui: &mut Ui, tokens: &Tokens) {
        widgets::brand_mark(ui, tokens, 30.0);
        ui.add_space(9.0);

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

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let title_response = ui.add_sized(
                [158.0, 16.0],
                egui::Label::new(
                    RichText::new(title)
                        .font(fonts::semibold(13.0))
                        .color(tokens.text),
                )
                .truncate()
                .selectable(false),
            );
            let subtitle_response = ui.add_sized(
                [158.0, 14.0],
                egui::Label::new(
                    RichText::new(subtitle)
                        .font(fonts::regular(10.0))
                        .color(tokens.text_faint),
                )
                .truncate()
                .selectable(false),
            );
            title_response.on_hover_text(tooltip.clone());
            subtitle_response.on_hover_text(tooltip);
        });

        if workspace.is_some() && self.platform.supports_folder_picking() {
            ui.add_space(2.0);
            if widgets::icon_button(ui, tokens, Icon::Folder, "Open another folder", false)
                .clicked()
            {
                self.open_workspace_dialog();
            }
        }
        ui.add_space(18.0);
    }

    fn search_field(&mut self, ui: &mut Ui, tokens: &Tokens, width: f32) {
        let (rect, bg_response) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::click());
        let hovered = bg_response.hovered();
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_SM),
            tokens.panel_alt,
            Stroke::new(
                1.0,
                if hovered {
                    tokens.border_strong
                } else {
                    tokens.border
                },
            ),
            egui::StrokeKind::Inside,
        );

        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 17.0, rect.center().y),
            egui::vec2(14.0, 14.0),
        );
        widgets::paint_icon(
            ui.painter(),
            icon_rect,
            Icon::Search,
            tokens.text_faint,
            tokens.panel_alt,
        );

        let hint_rect = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 17.0, rect.center().y),
            egui::vec2(18.0, 18.0),
        );
        let edit_rect = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 30.0, rect.top() + 5.0),
            egui::pos2(hint_rect.left() - 4.0, rect.bottom() - 5.0),
        );

        let response = ui
            .scope_builder(
                egui::UiBuilder::new()
                    .max_rect(edit_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.search_draft)
                            .font(fonts::regular(11.5))
                            .text_color(tokens.text)
                            .hint_text("Search tasks")
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_width(edit_rect.width())
                            .align(Align2::LEFT_CENTER)
                            .id_salt("top-search"),
                    )
                },
            )
            .inner;

        if bg_response.clicked() && !response.has_focus() {
            response.request_focus();
        }
        if self.focus_search {
            response.request_focus();
            self.focus_search = false;
        }
        if response.changed() {
            let query = self.search_draft.clone();
            let _ = self.engine.execute(Command::SetQuery { query });
        }

        let clear_hint = !self.search_draft.is_empty();
        ui.painter().rect(
            hint_rect,
            CornerRadius::same(4),
            tokens.panel_alt,
            Stroke::new(1.0, tokens.border),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            hint_rect.center(),
            Align2::CENTER_CENTER,
            if clear_hint { "×" } else { "/" },
            fonts::medium(10.0),
            tokens.text_faint,
        );
        if bg_response.clicked()
            && hint_rect
                .contains(ui.input(|input| input.pointer.interact_pos().unwrap_or_default()))
            && clear_hint
        {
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
            egui::vec2(104.0, 32.0),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let hovered = enabled && ui.rect_contains_pointer(rect);
        let fill = if hovered {
            tokens.panel_hover
        } else {
            tokens.panel_alt
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_SM),
            if enabled { fill } else { tokens.panel_alt },
            Stroke::new(1.0, tokens.border),
            egui::StrokeKind::Inside,
        );
        ui.painter()
            .circle_filled(egui::pos2(rect.left() + 14.0, rect.center().y), 3.0, dot);
        ui.painter().text(
            egui::pos2(rect.left() + 23.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            fonts::medium(11.5),
            if enabled {
                tokens.text
            } else {
                tokens.text_faint
            },
        );
        if enabled {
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
                    .font(fonts::regular(10.5))
                    .color(tokens.text_muted),
            );
            if let Some(detail) = &detail {
                ui.label(
                    RichText::new(detail)
                        .font(fonts::regular(10.5))
                        .color(tokens.text_muted),
                );
            }
            if let Some(last) = last_sync {
                ui.label(
                    RichText::new(format!(
                        "Last sync {}",
                        last.with_timezone(&chrono::Local).format("%H:%M")
                    ))
                    .font(fonts::regular(10.0))
                    .color(tokens.text_faint),
                );
            }
            if !can_sync {
                ui.label(
                    RichText::new("Available in the desktop app with a local folder.")
                        .font(fonts::regular(10.0))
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
            .default_size(222.0)
            .min_size(198.0)
            .max_size(280.0)
            .frame(
                Frame::NONE
                    .fill(tokens.panel)
                    .inner_margin(Margin::symmetric(12, 14)),
            )
            .show(ui, |ui| {
                if widgets::button(ui, &tokens, "+  New task", ButtonStyle::Primary, true).clicked()
                {
                    self.open_new_task();
                }
                ui.add_space(16.0);

                widgets::section_label(ui, &tokens, "Filters");
                ui.add_space(3.0);
                let counts = self.engine.counts();
                let active_filter = self.engine.filter();
                for filter in Filter::ALL {
                    let dot = match filter {
                        Filter::All => Some(tokens.text_faint),
                        Filter::Today => Some(tokens.accent),
                        Filter::Todo => Some(tokens.text_muted),
                        Filter::InProgress => Some(tokens.warning),
                        Filter::Done => Some(tokens.success),
                    };
                    if widgets::sidebar_row(
                        ui,
                        &tokens,
                        filter.label(),
                        counts.for_filter(filter),
                        dot,
                        active_filter == filter,
                    )
                    .clicked()
                    {
                        let _ = self.engine.execute(Command::SetFilter { filter });
                    }
                }

                ui.add_space(15.0);
                let scroll_height = (ui.available_height() - SIDEBAR_FOOTER_HEIGHT).max(120.0);
                egui::ScrollArea::vertical()
                    .id_salt("sidebar-scroll")
                    .max_height(scroll_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            widgets::section_label(ui, &tokens, "Lists");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button(ui, &tokens, Icon::Plus, "New list", false)
                                    .clicked()
                                {
                                    create_list = true;
                                }
                            });
                        });
                        ui.add_space(3.0);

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

                        ui.add_space(16.0);
                        let tag_filter = self.engine.tag_filter().map(str::to_owned);
                        ui.horizontal(|ui| {
                            widgets::section_label(ui, &tokens, "Tags");
                            if tag_filter.is_some() {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new("Clear")
                                                    .font(fonts::medium(9.5))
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
                        ui.add_space(3.0);

                        let tags = self.engine.tag_counts();
                        if tags.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Tags appear here as you add them.")
                                    .font(fonts::regular(10.5))
                                    .color(tokens.text_faint),
                            );
                        } else {
                            for (tag, count) in tags {
                                let selected = tag_filter
                                    .as_deref()
                                    .is_some_and(|active| active.eq_ignore_ascii_case(&tag));
                                if widgets::sidebar_row(
                                    ui,
                                    &tokens,
                                    &format!("#{tag}"),
                                    count,
                                    None,
                                    selected,
                                )
                                .clicked()
                                {
                                    let next = if selected { None } else { Some(tag.clone()) };
                                    let _ =
                                        self.engine.execute(Command::SetTagFilter { tag: next });
                                }
                            }
                        }
                    });

                ui.add_space(8.0);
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
        let counts = self.engine.counts();
        let fraction = if counts.all == 0 {
            0.0
        } else {
            counts.done as f32 / counts.all as f32
        };

        Frame::NONE
            .fill(tokens.panel_alt)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(Margin::same(11))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Progress")
                            .font(fonts::medium(10.0))
                            .color(tokens.text_faint),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{} / {}", counts.done, counts.all))
                                .font(fonts::medium(10.0))
                                .color(tokens.text_muted),
                        );
                    });
                });
                ui.add_space(6.0);
                widgets::progress_bar(ui, tokens, fraction);
            });

        ui.add_space(9.0);
        let info = self.engine.git_info();
        let can_sync = self.engine.can_sync_git();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Git")
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (label, color) = if !can_sync {
                    ("Desktop only".to_owned(), tokens.text_faint)
                } else if info.is_repo {
                    (info.summary(), tokens.success)
                } else {
                    ("Not initialized".to_owned(), tokens.text_faint)
                };
                ui.label(
                    RichText::new(label)
                        .font(fonts::regular(10.5))
                        .color(tokens.text_muted),
                );
                let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 2.5, color);
            });
        });

        ui.add_space(8.0);
        if self.platform.supports_folder_picking() {
            if widgets::button(ui, tokens, "Open folder…", ButtonStyle::Secondary, true).clicked()
            {
                self.open_workspace_dialog();
            }
        } else {
            ui.label(
                RichText::new("Demo workspace · changes stay in memory")
                    .font(fonts::regular(9.5))
                    .color(tokens.text_faint),
            );
        }
        ui.add_space(7.0);
        ui.horizontal(|ui| {
            widgets::keycap(ui, tokens, command_key_label());
            ui.label(
                RichText::new("Commands")
                    .font(fonts::regular(9.5))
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
                    .inner_margin(Margin::symmetric(22, 16)),
            )
            .show(ui, |ui| {
                let visible: Vec<Task> = self.engine.visible_tasks().into_iter().cloned().collect();
                self.central_header(ui, &tokens, visible.len());
                ui.add_space(14.0);

                if visible.is_empty() {
                    self.central_empty(ui, &tokens);
                    return;
                }

                let today = self.engine.today();
                let selected = self.engine.selected_key().map(str::to_owned);
                let filter = self.engine.filter();
                let grouped = filter == Filter::All
                    && self.engine.query().is_empty()
                    && self.engine.tag_filter().is_none();

                egui::ScrollArea::vertical()
                    .id_salt("task-list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if grouped {
                            let open: Vec<&Task> =
                                visible.iter().filter(|task| !task.is_done()).collect();
                            let done: Vec<&Task> =
                                visible.iter().filter(|task| task.is_done()).collect();
                            let has_open = !open.is_empty();
                            let has_done = !done.is_empty();
                            if has_open {
                                self.group_heading(ui, &tokens, "Open", open.len());
                                for &task in &open {
                                    self.task_item(ui, &tokens, task, today, selected.as_deref());
                                }
                            }
                            if has_open && has_done {
                                ui.add_space(12.0);
                            }
                            if has_done {
                                self.group_heading(ui, &tokens, "Completed", done.len());
                                for &task in &done {
                                    self.task_item(ui, &tokens, task, today, selected.as_deref());
                                }
                            }
                        } else {
                            for task in &visible {
                                self.task_item(ui, &tokens, task, today, selected.as_deref());
                            }
                        }
                        ui.add_space(16.0);
                    });
            });
    }

    fn task_item(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        task: &Task,
        today: chrono::NaiveDate,
        selected: Option<&str>,
    ) {
        let response = widgets::task_row(
            ui,
            tokens,
            task,
            today,
            selected == Some(task.key().as_str()),
        );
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
    }

    fn group_heading(&self, ui: &mut Ui, tokens: &Tokens, label: &str, count: usize) {
        ui.horizontal(|ui| {
            widgets::section_label(ui, tokens, label);
            ui.label(
                RichText::new(count.to_string())
                    .font(fonts::medium(9.5))
                    .color(tokens.text_faint),
            );
        });
        ui.add_space(2.0);
    }

    fn central_header(&mut self, ui: &mut Ui, tokens: &Tokens, visible: usize) {
        let (title, subtitle) = self.header_copy(visible);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(
                    RichText::new(title)
                        .font(fonts::semibold(24.0))
                        .color(tokens.text),
                );
                ui.label(
                    RichText::new(subtitle)
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, tokens, "+  New task", ButtonStyle::Secondary, false)
                    .clicked()
                {
                    self.open_new_task();
                }
                ui.add_space(4.0);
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
            let (rect, _) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), Sense::hover());
            ui.painter().rect(
                rect,
                CornerRadius::same(RADIUS_LG),
                tokens.panel_alt,
                Stroke::new(1.0, tokens.border),
                egui::StrokeKind::Inside,
            );
            widgets::paint_icon(
                ui.painter(),
                rect.shrink(13.0),
                if has_tasks { Icon::Search } else { Icon::Check },
                tokens.text_faint,
                tokens.panel_alt,
            );
            ui.add_space(14.0);
            ui.label(
                RichText::new(if has_tasks {
                    "No tasks match"
                } else {
                    "Your workspace is ready"
                })
                .font(fonts::semibold(16.0))
                .color(tokens.text),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(if has_tasks {
                    "Try a different filter or clear your search."
                } else {
                    "Create a task and Maham will write its Markdown file inside tasks/."
                })
                .font(fonts::regular(11.5))
                .color(tokens.text_faint),
            );
            ui.add_space(14.0);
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
                if widgets::button(ui, tokens, "+  New task", ButtonStyle::Primary, false).clicked()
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
            .default_size(378.0)
            .min_size(322.0)
            .max_size(520.0)
            .frame(
                Frame::NONE
                    .fill(tokens.panel)
                    .inner_margin(Margin::symmetric(20, 16)),
            )
            .show(ui, |ui| {
                self.editor
                    .show(ui, &tokens, &mut self.engine, &mut self.toast);
            });
    }

    fn show_welcome(&mut self, ui: &mut Ui) {
        let tokens = self.tokens;
        CentralPanel::default()
            .frame(Frame::NONE.fill(tokens.bg))
            .show(ui, |ui| {
                let rect = ui.max_rect();
                ui.painter().circle_filled(
                    egui::pos2(rect.center().x, rect.top() + 120.0),
                    280.0,
                    Tokens::with_alpha(tokens.accent, if tokens.dark { 12 } else { 8 }),
                );

                ui.add_space((ui.available_height() * 0.11).clamp(24.0, 90.0));
                let content_width = 720.0_f32.min(ui.available_width() - 24.0);
                let left = ((ui.available_width() - content_width) * 0.5).max(0.0);
                let card_gap = 10.0;
                let card_width = ((content_width - card_gap * 2.0) / 3.0).max(160.0);

                ui.horizontal(|ui| {
                    ui.add_space(left);
                    ui.allocate_ui_with_layout(
                        egui::vec2(content_width, ui.available_height()),
                        Layout::top_down(Align::Center),
                        |ui| {
                            widgets::brand_mark(ui, &tokens, 54.0);
                            ui.add_space(16.0);
                            ui.label(
                                RichText::new("Tasks that stay yours.")
                                    .font(fonts::semibold(32.0))
                                    .color(tokens.text),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(
                                    "A local-first Markdown task manager. Every task is a plain file on your disk — no account, no lock-in.",
                                )
                                .font(fonts::regular(13.0))
                                .color(tokens.text_muted),
                            );
                            ui.add_space(20.0);

                            ui.allocate_ui_with_layout(
                                egui::vec2(196.0, 34.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    if self.platform.supports_folder_picking()
                                        && widgets::button(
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
                            ui.add_space(8.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(230.0, 20.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    widgets::keycap(ui, &tokens, "Ctrl/Cmd O");
                                    ui.label(
                                        RichText::new("to open a folder")
                                            .font(fonts::regular(10.0))
                                            .color(tokens.text_faint),
                                    );
                                },
                            );
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(
                                    "Maham creates a tasks/ folder inside the folder you choose and never touches anything else.",
                                )
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                            );

                            ui.add_space(34.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(
                                    card_width * 3.0 + card_gap * 2.0,
                                    106.0,
                                ),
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
            if let Some((title, list)) = self.new_task.show(ctx, &self.tokens, &lists) {
                match self.engine.execute(Command::CreateTask { title, list }) {
                    Ok(_) => {}
                    Err(err) => self.toast.error(format!("Could not create task: {err}")),
                }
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

        if self.applied_theme != Some(self.engine.theme()) {
            theme::apply(&ctx, self.engine.theme());
            self.applied_theme = Some(self.engine.theme());
        }
        self.tokens = Tokens::for_theme(self.engine.theme());

        if self.search_draft != self.engine.query() {
            self.search_draft = self.engine.query().to_owned();
        }

        self.handle_shortcuts(&ctx);
        self.editor.sync(&mut self.engine, &mut self.toast);

        self.show_top_bar(ui);
        if self.engine.has_workspace() {
            self.show_sidebar(ui);
            self.show_inspector(ui);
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
        .fill(tokens.panel)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((width - 28.0).max(80.0));
                ui.set_min_height(74.0);
                ui.label(
                    RichText::new(title)
                        .font(fonts::semibold(12.0))
                        .color(tokens.text),
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new(body)
                        .font(fonts::regular(10.5))
                        .color(tokens.text_muted),
                );
            });
        });
}
