//! Workspace task type manager.
//!
//! Task types are workspace metadata: every task stores the stable id, while
//! the manager owns names, colours, icons, and catalogue order. Deleting a type
//! moves its tasks back to the built-in `task` type so files never keep a
//! dangling id.

use egui::{Align2, CornerRadius, Frame, Id, Margin, Modal, RichText, Stroke, TextEdit, Ui};
use maham_engine::{Command, Engine, TaskTypeDef, TASK_TYPE_ICONS};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_SM, RADIUS_XL, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon};

/// ClickUp's catalogue palette, shared with the status manager.
const TYPE_COLORS: [&str; 12] = [
    "#87909E", "#4A9EFF", "#2ECC71", "#F5B700", "#FF7A45", "#E5484D", "#B36BFF", "#00C2A8",
    "#FF66C4", "#7C828D", "#26A4FF", "#A8D600",
];

#[derive(Debug, Clone)]
struct TypeEditor {
    /// `None` while adding; the stable id while editing.
    id: Option<String>,
    name: String,
    color: String,
    icon: String,
    scope_key: String,
    scope_label: Option<String>,
    focus: bool,
}

impl TypeEditor {
    fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            color: TYPE_COLORS[0].to_owned(),
            icon: TASK_TYPE_ICONS[0].to_owned(),
            scope_key: String::new(),
            scope_label: None,
            focus: true,
        }
    }

    fn edit(task_type: &TaskTypeDef) -> Self {
        Self {
            id: Some(task_type.id.clone()),
            name: task_type.name.clone(),
            color: task_type.color.clone(),
            icon: task_type.icon.clone(),
            scope_key: String::new(),
            scope_label: task_type.scope_label(),
            focus: true,
        }
    }
}

#[derive(Debug, Default)]
pub struct TaskTypeManager {
    open: bool,
    editor: Option<TypeEditor>,
    confirm_delete: Option<String>,
    error: Option<String>,
}

enum Action {
    Add,
    Edit(String),
    Save,
    CancelEditor,
    RequestDelete(String),
    ConfirmDelete,
    CancelDelete,
    Move(String, isize),
    Close,
}

impl TaskTypeManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.editor = None;
        self.confirm_delete = None;
        self.error = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.editor = None;
        self.confirm_delete = None;
        self.error = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, tokens: &Tokens, engine: &mut Engine) {
        if !self.open {
            return;
        }

        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            if self.editor.take().is_some() {
                // Escape closes the inline editor first.
            } else if self.confirm_delete.take().is_some() {
                // Then the delete confirmation.
            } else {
                self.close();
                return;
            }
        }

        let types = engine.config().task_types.clone();
        let counts: Vec<usize> = types
            .iter()
            .map(|task_type| {
                engine
                    .tasks()
                    .iter()
                    .filter(|task| task.task_type.eq_ignore_ascii_case(&task_type.id))
                    .count()
            })
            .collect();
        let delete_target = self
            .confirm_delete
            .as_ref()
            .and_then(|id| types.iter().position(|task_type| &task_type.id == id))
            .map(|index| (types[index].clone(), counts[index]));
        let fallback_name = types
            .iter()
            .find(|task_type| task_type.id == "task")
            .map(|task_type| task_type.name.clone())
            .unwrap_or_else(|| "Task".to_owned());
        let mut action = None;
        let modal = Modal::new(Id::unique("task-type-manager"))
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
                Modal::default_area(Id::unique("task-type-manager"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );

        modal.show(ctx, |ui| {
            ui.set_width(500.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Task types")
                        .font(fonts::semibold(18.0))
                        .color(tokens.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        action = Some(Action::Close);
                    }
                });
            });
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new(
                    "Task types group work across the workspace. Tasks keep their type when you rename it.",
                )
                .font(fonts::regular(12.0))
                .color(tokens.text_muted),
            );
            ui.add_space(SPACE_3);

            egui::ScrollArea::vertical()
                .id_salt("task-type-manager-list")
                .max_height(300.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (index, task_type) in types.iter().enumerate() {
                        let row = task_type_row(
                            ui,
                            tokens,
                            task_type,
                            counts[index],
                            index,
                            types.len(),
                        );
                        if row.edit {
                            action = Some(Action::Edit(task_type.id.clone()));
                        }
                        if row.up {
                            action = Some(Action::Move(task_type.id.clone(), -1));
                        }
                        if row.down {
                            action = Some(Action::Move(task_type.id.clone(), 1));
                        }
                        if row.delete {
                            action = Some(Action::RequestDelete(task_type.id.clone()));
                        }
                        ui.add_space(SPACE_1);
                    }
                });

            ui.add_space(SPACE_2);
            if widgets::button(ui, tokens, "Add task type", ButtonStyle::Secondary, false).clicked()
            {
                action = Some(Action::Add);
            }

            if let Some((target, count)) = &delete_target {
                ui.add_space(SPACE_3);
                Frame::NONE
                    .fill(tokens.danger_soft)
                    .stroke(Stroke::new(1.0, tokens.danger_border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        let detail = match count {
                            0 => "No tasks use this task type.".to_owned(),
                            1 => format!("1 task will move to {fallback_name}."),
                            count => format!("{count} tasks will move to {fallback_name}."),
                        };
                        ui.label(
                            RichText::new(format!("Delete \"{}\"?", target.name))
                                .font(fonts::semibold(12.0))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new(detail)
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                        );
                        ui.add_space(SPACE_2);
                        ui.horizontal(|ui| {
                            if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                action = Some(Action::CancelDelete);
                            }
                            if widgets::button(
                                ui,
                                tokens,
                                "Delete task type",
                                ButtonStyle::Danger,
                                false,
                            )
                            .clicked()
                            {
                                action = Some(Action::ConfirmDelete);
                            }
                        });
                    });
            }

            if self.editor.is_some() {
                ui.add_space(SPACE_4);
                ui.separator();
                ui.add_space(SPACE_3);
                let mut scopes = vec![(String::new(), "Workspace".to_owned())];
                for space in engine.spaces() {
                    scopes.push((format!("space:{space}"), format!("Space · {space}")));
                }
                for folder in engine.folders() {
                    scopes.push((format!("folder:{folder}"), format!("Folder · {folder}")));
                }
                for list in engine.lists() {
                    scopes.push((format!("list:{list}"), format!("List · {list}")));
                }
                if let Some(editor) = self.editor.as_mut() {
                    editor_form(ui, tokens, editor, &scopes, &mut action);
                }
            }

            if let Some(error) = &self.error {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(error)
                        .font(fonts::regular(11.0))
                        .color(tokens.danger),
                );
            }
        });

        match action {
            Some(Action::Close) => self.close(),
            Some(Action::Add) => {
                self.error = None;
                self.confirm_delete = None;
                self.editor = Some(TypeEditor::new());
            }
            Some(Action::Edit(id)) => {
                if let Some(task_type) = types.iter().find(|task_type| task_type.id == id) {
                    self.error = None;
                    self.confirm_delete = None;
                    self.editor = Some(TypeEditor::edit(task_type));
                }
            }
            Some(Action::CancelEditor) => {
                self.editor = None;
                self.error = None;
            }
            Some(Action::Save) => {
                if let Some(editor) = self.editor.clone() {
                    let result = match &editor.id {
                        Some(id) => engine.execute(Command::UpdateTaskType {
                            id: id.clone(),
                            name: editor.name.clone(),
                            color: editor.color.clone(),
                            icon: editor.icon.clone(),
                        }),
                        None => {
                            let (space, folder, list) = split_scope_key(&editor.scope_key);
                            engine.execute(Command::AddTaskType {
                                name: editor.name.clone(),
                                color: editor.color.clone(),
                                icon: editor.icon.clone(),
                                space,
                                folder,
                                list,
                            })
                        }
                    };
                    match result {
                        Ok(_) => {
                            self.editor = None;
                            self.error = None;
                        }
                        Err(err) => self.error = Some(err.to_string()),
                    }
                }
            }
            Some(Action::RequestDelete(id)) => {
                self.editor = None;
                self.confirm_delete = Some(id);
                self.error = None;
            }
            Some(Action::CancelDelete) => {
                self.confirm_delete = None;
            }
            Some(Action::ConfirmDelete) => {
                if let Some(id) = self.confirm_delete.take() {
                    match engine.execute(Command::DeleteTaskType { id }) {
                        Ok(_) => {
                            self.editor = None;
                            self.error = None;
                        }
                        Err(err) => self.error = Some(err.to_string()),
                    }
                }
            }
            Some(Action::Move(id, offset)) => {
                if let Err(err) = engine.execute(Command::ReorderTaskType { id, offset }) {
                    self.error = Some(err.to_string());
                }
            }
            None => {}
        }
    }
}

struct RowAction {
    edit: bool,
    up: bool,
    down: bool,
    delete: bool,
}

fn task_type_row(
    ui: &mut Ui,
    tokens: &Tokens,
    task_type: &TaskTypeDef,
    count: usize,
    index: usize,
    total: usize,
) -> RowAction {
    let mut action = RowAction {
        edit: false,
        up: false,
        down: false,
        delete: false,
    };
    let color = crate::theme::parse_color(&task_type.color).unwrap_or(tokens.accent);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 44.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_SM),
        Stroke::new(1.0, tokens.border),
        egui::StrokeKind::Inside,
    );

    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(6.0, 6.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 6.0;

    child.add_enabled_ui(index > 0, |ui| {
        if widgets::icon_button_sized(
            ui,
            tokens,
            Icon::ChevronUp,
            &format!("Move {} up", task_type.name),
            false,
            24.0,
        )
        .clicked()
        {
            action.up = true;
        }
    });
    child.add_enabled_ui(index + 1 < total, |ui| {
        if widgets::icon_button_sized(
            ui,
            tokens,
            Icon::ChevronDown,
            &format!("Move {} down", task_type.name),
            false,
            24.0,
        )
        .clicked()
        {
            action.down = true;
        }
    });

    let (icon_rect, _) = child.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
    child.painter().rect_filled(
        icon_rect,
        CornerRadius::same(6),
        Tokens::with_alpha(color, 34),
    );
    widgets::paint_icon(
        child.painter(),
        icon_rect.shrink(4.0),
        widgets::task_type_icon(&task_type.icon),
        color,
        tokens.panel_alt,
    );
    child.label(
        RichText::new(&task_type.name)
            .font(fonts::medium(13.0))
            .color(tokens.text),
    );
    if task_type.id == "task" {
        child.label(
            RichText::new("Default")
                .font(fonts::medium(9.5))
                .color(tokens.text_faint),
        );
    }
    if let Some(scope) = task_type.scope_label() {
        child.label(
            RichText::new(scope)
                .font(fonts::regular(10.0))
                .color(tokens.text_faint),
        );
    }

    child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let deletable = task_type.id != "task";
        ui.add_enabled_ui(deletable, |ui| {
            let response = widgets::icon_button_sized(
                ui,
                tokens,
                Icon::Trash,
                &format!("Delete {}", task_type.name),
                false,
                24.0,
            );
            if deletable && response.clicked() {
                action.delete = true;
            }
        });
        if widgets::icon_button_sized(
            ui,
            tokens,
            Icon::Pencil,
            &format!("Edit {}", task_type.name),
            false,
            24.0,
        )
        .clicked()
        {
            action.edit = true;
        }
        ui.label(
            RichText::new(match count {
                0 => "No tasks".to_owned(),
                1 => "1 task".to_owned(),
                count => format!("{count} tasks"),
            })
            .font(fonts::regular(10.5))
            .color(tokens.text_faint),
        );
    });

    action
}

fn split_scope_key(key: &str) -> (Option<String>, Option<String>, Option<String>) {
    if let Some(space) = key.strip_prefix("space:") {
        return (Some(space.to_owned()), None, None);
    }
    if let Some(folder) = key.strip_prefix("folder:") {
        return (None, Some(folder.to_owned()), None);
    }
    if let Some(list) = key.strip_prefix("list:") {
        return (None, None, Some(list.to_owned()));
    }
    (None, None, None)
}

fn editor_form(
    ui: &mut Ui,
    tokens: &Tokens,
    editor: &mut TypeEditor,
    scopes: &[(String, String)],
    action: &mut Option<Action>,
) {
    ui.label(
        RichText::new(if editor.id.is_some() {
            "Edit task type"
        } else {
            "New task type"
        })
        .font(fonts::semibold(13.0))
        .color(tokens.text),
    );
    ui.add_space(SPACE_2);

    ui.label(
        RichText::new("Name")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_1);
    let response = ui
        .add(
            TextEdit::singleline(&mut editor.name)
                .font(fonts::regular(13.0))
                .text_color(tokens.text)
                .hint_text("Task type name")
                .margin(Margin::symmetric(10, 8))
                .desired_width(f32::INFINITY)
                .id_salt("task-type-manager-name"),
        )
        .accessible_name("Task type name");
    if editor.focus {
        response.request_focus();
        editor.focus = false;
    }
    ui.add_space(SPACE_3);

    if let Some(label) = &editor.scope_label {
        ui.label(
            RichText::new(label)
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
        );
        ui.add_space(SPACE_3);
    } else {
        ui.label(
            RichText::new("Scope")
                .font(fonts::medium(11.0))
                .color(tokens.text_muted),
        );
        ui.add_space(SPACE_1);
        let selected = scopes
            .iter()
            .find(|(key, _)| key == &editor.scope_key)
            .map(|(_, label)| label.as_str())
            .unwrap_or("Workspace");
        let scope_button = widgets::button(
            ui,
            tokens,
            &format!("Scope: {selected}"),
            ButtonStyle::Secondary,
            false,
        );
        egui::Popup::menu(&scope_button).show(|ui| {
            ui.set_min_width(220.0);
            widgets::menu_ui(ui, tokens);
            for (key, label) in scopes {
                if widgets::menu_item_selected(
                    ui,
                    tokens,
                    Icon::Grid,
                    label,
                    tokens.text,
                    &editor.scope_key == key,
                )
                .clicked()
                {
                    editor.scope_key = key.clone();
                    ui.close();
                }
            }
        });
        ui.add_space(SPACE_3);
    }

    ui.label(
        RichText::new("Colour")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_1);
    for row in 0..2 {
        ui.horizontal(|ui| {
            for column in 0..6 {
                let index = row * 6 + column;
                let Some(hex) = TYPE_COLORS.get(index) else {
                    continue;
                };
                let color = crate::theme::parse_color(hex).unwrap_or(tokens.text_faint);
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(30.0, 26.0), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::Button,
                        true,
                        *hex == editor.color,
                        format!("Task type colour {hex}"),
                    )
                });
                let selected = *hex == editor.color;
                if selected {
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(RADIUS_SM),
                        Stroke::new(2.0, tokens.text),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.painter()
                    .rect_filled(rect.shrink(5.0), CornerRadius::same(3), color);
                if response.clicked() {
                    editor.color = (*hex).to_owned();
                }
            }
        });
        ui.add_space(SPACE_1);
    }
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Hex")
                .font(fonts::medium(11.0))
                .color(tokens.text_muted),
        );
        ui.add(
            TextEdit::singleline(&mut editor.color)
                .font(fonts::mono(12.0))
                .text_color(tokens.text)
                .hint_text("#7B68EE")
                .char_limit(7)
                .margin(Margin::symmetric(8, 5))
                .desired_width(100.0)
                .id_salt("task-type-manager-color"),
        )
        .accessible_name("Task type colour hex");
    });
    ui.add_space(SPACE_3);

    ui.label(
        RichText::new("Icon")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_1);
    for row in 0..2 {
        ui.horizontal(|ui| {
            for column in 0..8 {
                let index = row * 8 + column;
                let Some(id) = TASK_TYPE_ICONS.get(index) else {
                    continue;
                };
                let selected = editor.icon == *id;
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(32.0, 28.0), egui::Sense::click());
                let label = format!("Task type icon {id}");
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, selected, &label)
                });
                if selected {
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(RADIUS_SM),
                        tokens.accent_soft,
                    );
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(RADIUS_SM),
                        Stroke::new(1.0, tokens.accent_border),
                        egui::StrokeKind::Inside,
                    );
                }
                let color = if selected {
                    tokens.accent
                } else {
                    tokens.text_muted
                };
                if response.hovered() && !selected {
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(RADIUS_SM),
                        tokens.panel_hover,
                    );
                }
                widgets::paint_icon(
                    ui.painter(),
                    rect.shrink(6.0),
                    widgets::task_type_icon(id),
                    color,
                    tokens.card,
                );
                if response.clicked() {
                    editor.icon = (*id).to_owned();
                }
            }
        });
        ui.add_space(SPACE_1);
    }

    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        if widgets::button(ui, tokens, "Save task type", ButtonStyle::Primary, false).clicked() {
            *action = Some(Action::Save);
        }
        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
            *action = Some(Action::CancelEditor);
        }
    });
}
