//! Command palette (Ctrl/Cmd+K) and the quick-create dialog.

use egui::{Align, Align2, Id, Key, Layout, Margin, Modal, Modifiers, Sense, Stroke, TextEdit};
use maham_engine::{Engine, Filter, ListFilter};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_LG, RADIUS_SM};
use crate::widgets::{self, ButtonStyle, Icon};

#[derive(Debug, Clone)]
pub enum PaletteAction {
    NewTask,
    NewList,
    OpenWorkspace,
    SyncGit,
    ToggleTheme,
    Refresh,
    Filter(Filter),
    List(ListFilter),
    SelectTask(String),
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

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &Engine,
        can_pick_folder: bool,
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
        let mut close_after = false;

        let frame = egui::Frame::NONE
            .fill(tokens.panel)
            .stroke(Stroke::new(1.0, tokens.border_strong))
            .corner_radius(egui::CornerRadius::same(RADIUS_LG))
            .inner_margin(Margin::same(14));

        let modal = Modal::new(Id::unique("command-palette"))
            .backdrop_color(tokens.overlay)
            .frame(frame)
            .area(
                Modal::default_area(Id::unique("command-palette"))
                    .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 82.0)),
            );

        let response = modal.show(ctx, |ui| {
            ui.set_width(552.0);

            let query_frame = egui::Frame::NONE
                .fill(tokens.panel_alt)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(egui::CornerRadius::same(RADIUS_SM))
                .inner_margin(Margin::symmetric(10, 7));
            query_frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (search_rect, _) =
                        ui.allocate_exact_size(egui::vec2(15.0, 15.0), Sense::hover());
                    widgets::paint_icon(
                        ui.painter(),
                        search_rect,
                        Icon::Search,
                        tokens.text_faint,
                        tokens.panel_alt,
                    );
                    let response = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .font(fonts::regular(14.0))
                            .text_color(tokens.text)
                            .hint_text("Search tasks or run a command…")
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .id_salt("palette-search"),
                    );
                    if self.focus {
                        response.request_focus();
                        self.focus = false;
                    }
                    if response.changed() {
                        self.selected = 0;
                    }
                });
            });

            ui.add_space(10.0);
            let query = self.query.trim().to_lowercase();
            let items = build_items(engine, &query, can_pick_folder, tokens);
            let count = items.len();

            if count == 0 {
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new("Nothing matches that search.")
                            .font(fonts::regular(12.0))
                            .color(tokens.text_muted),
                    );
                });
                ui.add_space(18.0);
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
                                    ui.add_space(6.0);
                                }
                                ui.label(
                                    egui::RichText::new(item.section)
                                        .font(fonts::medium(9.5))
                                        .color(tokens.text_faint),
                                );
                                ui.add_space(2.0);
                                last_section = item.section;
                            }
                            let row = widgets::palette_row(
                                ui,
                                tokens,
                                &item.label,
                                &item.hint,
                                self.selected == index,
                                item.enabled,
                                item.dot,
                            );
                            if row.hovered() && item.enabled {
                                self.selected = index;
                            }
                            if row.clicked() && item.enabled {
                                action = Some(item.action.clone());
                                close_after = true;
                            }
                        }
                    });
            }

            ui.add_space(8.0);
            ui.painter().hline(
                ui.available_rect_before_wrap().x_range(),
                ui.cursor().top(),
                Stroke::new(1.0, tokens.border),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                widgets::keycap(ui, tokens, "↑↓");
                ui.label(
                    egui::RichText::new("navigate")
                        .font(fonts::regular(10.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(4.0);
                widgets::keycap(ui, tokens, "Enter");
                ui.label(
                    egui::RichText::new("run")
                        .font(fonts::regular(10.0))
                        .color(tokens.text_faint),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    widgets::keycap(ui, tokens, "Esc");
                    ui.label(
                        egui::RichText::new("close")
                            .font(fonts::regular(10.0))
                            .color(tokens.text_faint),
                    );
                });
            });
        });

        if response.backdrop_response.clicked() {
            close_after = true;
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
    dot: Option<egui::Color32>,
}

fn build_items(engine: &Engine, query: &str, can_pick_folder: bool, tokens: &Tokens) -> Vec<Item> {
    let mut items = Vec::new();
    let matches = |haystack: &str| query.is_empty() || haystack.to_lowercase().contains(query);

    let commands = [
        (
            "New task",
            "Ctrl/Cmd N",
            PaletteAction::NewTask,
            engine.has_workspace(),
        ),
        (
            "New list",
            "Folder",
            PaletteAction::NewList,
            engine.has_workspace(),
        ),
        (
            "Sync Git",
            "Git",
            PaletteAction::SyncGit,
            engine.can_sync_git() && !engine.git_status().is_syncing(),
        ),
        (
            "Refresh from disk",
            "Reload",
            PaletteAction::Refresh,
            engine.has_workspace(),
        ),
        (
            "Open workspace folder",
            "Folder",
            PaletteAction::OpenWorkspace,
            can_pick_folder,
        ),
        ("Toggle theme", "Theme", PaletteAction::ToggleTheme, true),
    ];
    for (label, hint, action, enabled) in commands {
        if matches(label) {
            items.push(Item {
                section: "Commands",
                label: label.to_owned(),
                hint: hint.to_owned(),
                action,
                enabled,
                dot: None,
            });
        }
    }

    for filter in Filter::QUICK {
        let label = format!("Go to {}", filter.label());
        if matches(&label) {
            items.push(Item {
                section: "Views",
                label,
                hint: "Filter".to_owned(),
                action: PaletteAction::Filter(filter),
                enabled: true,
                dot: None,
            });
        }
    }

    let mut list_views = vec![ListFilter::Inbox];
    list_views.extend(engine.lists().iter().cloned().map(ListFilter::List));
    for list in list_views {
        let label = format!("Go to {}", list.label());
        if matches(&label) {
            items.push(Item {
                section: "Lists",
                label,
                hint: "List".to_owned(),
                action: PaletteAction::List(list),
                enabled: true,
                dot: None,
            });
        }
    }

    let task_limit = if query.is_empty() { 5 } else { 20 };
    let mut shown = 0;
    for task in engine.tasks() {
        if shown >= task_limit {
            break;
        }
        if !query.is_empty() && !task.matches_query(query) {
            continue;
        }
        let hint = match &task.list {
            Some(list) => format!("{} · {}", task.status.label(), list),
            None => task.status.label().to_owned(),
        };
        items.push(Item {
            section: "Tasks",
            label: task.title.clone(),
            hint,
            action: PaletteAction::SelectTask(task.key()),
            enabled: true,
            dot: Some(tokens.status_color(task.status)),
        });
        shown += 1;
    }

    items
}

// ---------------------------------------------------------------------------
// Quick create

#[derive(Default)]
pub struct NewTaskState {
    open: bool,
    title: String,
    list: Option<String>,
    focus: bool,
}

impl NewTaskState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, list: Option<String>) {
        self.open = true;
        self.title.clear();
        self.list = list;
        self.focus = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.title.clear();
        self.list = None;
        self.focus = false;
    }

    /// Returns the title and chosen list when the user confirms.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        lists: &[String],
    ) -> Option<(String, Option<String>)> {
        if !self.open {
            return None;
        }

        let escape = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if escape {
            self.close();
            return None;
        }
        let enter = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));

        let mut submitted = false;
        let mut close = false;

        let frame = egui::Frame::NONE
            .fill(tokens.panel)
            .stroke(Stroke::new(1.0, tokens.border_strong))
            .corner_radius(egui::CornerRadius::same(RADIUS_LG))
            .inner_margin(Margin::same(18));

        let modal = Modal::new(Id::unique("new-task"))
            .backdrop_color(tokens.overlay)
            .frame(frame)
            .area(
                Modal::default_area(Id::unique("new-task"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, -40.0)),
            );

        let response = modal.show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label(
                egui::RichText::new("New task")
                    .font(fonts::semibold(18.0))
                    .color(tokens.text),
            );
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(
                    "A Markdown file will be created in the workspace's tasks folder.",
                )
                .font(fonts::regular(11.5))
                .color(tokens.text_muted),
            );
            ui.add_space(12.0);

            let field = egui::Frame::NONE
                .fill(tokens.panel_alt)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(egui::CornerRadius::same(RADIUS_SM))
                .inner_margin(Margin::symmetric(10, 8));
            field.show(ui, |ui| {
                let response = ui.add(
                    TextEdit::singleline(&mut self.title)
                        .font(fonts::medium(14.0))
                        .text_color(tokens.text)
                        .hint_text("What needs doing?")
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .id_salt("new-task-title"),
                );
                if self.focus {
                    response.request_focus();
                    self.focus = false;
                }
                if enter && !self.title.trim().is_empty() {
                    submitted = true;
                    close = true;
                }
            });

            ui.add_space(12.0);
            widgets::field_label(ui, tokens, "List");
            ui.add_space(5.0);
            egui::ScrollArea::vertical()
                .id_salt("new-task-lists")
                .max_height(92.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if widgets::selectable_pill(
                            ui,
                            tokens,
                            "Inbox",
                            self.list.is_none(),
                            tokens.text_faint,
                        )
                        .clicked()
                        {
                            self.list = None;
                        }
                        for name in lists {
                            let selected = self.list.as_deref() == Some(name.as_str());
                            if widgets::selectable_pill(ui, tokens, name, selected, tokens.accent)
                                .clicked()
                            {
                                self.list = Some(name.clone());
                            }
                        }
                    });
                });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, tokens, "Create task", ButtonStyle::Primary, false)
                        .clicked()
                        && !self.title.trim().is_empty()
                    {
                        submitted = true;
                        close = true;
                    }
                    if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("Enter to create · Esc to close")
                    .font(fonts::regular(10.0))
                    .color(tokens.text_faint),
            );
        });

        if response.backdrop_response.clicked() {
            close = true;
        }
        let result = submitted.then(|| (self.title.trim().to_owned(), self.list.clone()));
        if close {
            self.close();
        }
        result
    }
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
    Create(String),
    Rename { from: String, to: String },
}

#[derive(Default)]
pub struct ListEditorState {
    open: bool,
    mode: ListEditMode,
    name: String,
    focus: bool,
}

impl ListEditorState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open_create(&mut self) {
        self.open = true;
        self.mode = ListEditMode::Create;
        self.name.clear();
        self.focus = true;
    }

    pub fn open_rename(&mut self, from: &str) {
        self.open = true;
        self.mode = ListEditMode::Rename {
            from: from.to_owned(),
        };
        self.name = from.to_owned();
        self.focus = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.mode = ListEditMode::Create;
        self.name.clear();
        self.focus = false;
    }

    pub fn show(&mut self, ctx: &egui::Context, tokens: &Tokens) -> Option<ListEditAction> {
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

        let frame = egui::Frame::NONE
            .fill(tokens.panel)
            .stroke(Stroke::new(1.0, tokens.border_strong))
            .corner_radius(egui::CornerRadius::same(RADIUS_LG))
            .inner_margin(Margin::same(18));

        let modal = Modal::new(Id::unique("list-editor"))
            .backdrop_color(tokens.overlay)
            .frame(frame)
            .area(
                Modal::default_area(Id::unique("list-editor"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, -40.0)),
            );

        let response = modal.show(ctx, |ui| {
            ui.set_width(390.0);
            ui.label(
                egui::RichText::new(if renaming { "Rename list" } else { "New list" })
                    .font(fonts::semibold(18.0))
                    .color(tokens.text),
            );
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(
                    "Lists are folders inside tasks/. Move tasks into them from the inspector.",
                )
                .font(fonts::regular(11.5))
                .color(tokens.text_muted),
            );
            ui.add_space(12.0);

            let field = egui::Frame::NONE
                .fill(tokens.panel_alt)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(egui::CornerRadius::same(RADIUS_SM))
                .inner_margin(Margin::symmetric(10, 8));
            field.show(ui, |ui| {
                let response = ui.add(
                    TextEdit::singleline(&mut self.name)
                        .font(fonts::medium(14.0))
                        .text_color(tokens.text)
                        .hint_text("List name")
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .id_salt("list-editor-name"),
                );
                if self.focus {
                    response.request_focus();
                    self.focus = false;
                }
                if enter && !self.name.trim().is_empty() {
                    submitted = true;
                    close = true;
                }
            });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let confirm = if renaming {
                        "Rename list"
                    } else {
                        "Create list"
                    };
                    if widgets::button(ui, tokens, confirm, ButtonStyle::Primary, false).clicked()
                        && !self.name.trim().is_empty()
                    {
                        submitted = true;
                        close = true;
                    }
                    if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("Enter to save · Esc to close")
                    .font(fonts::regular(10.0))
                    .color(tokens.text_faint),
            );
        });

        if response.backdrop_response.clicked() {
            close = true;
        }

        let action = submitted.then(|| {
            let name = self.name.trim().to_owned();
            match &self.mode {
                ListEditMode::Create => ListEditAction::Create(name),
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
