//! The local automation manager.
//!
//! Each automation has exactly one trigger and one action, which keeps the
//! recipe easy to reason about and safe to evaluate inside the engine.

use std::collections::HashSet;

use chrono::{DateTime, Local, Utc};
use egui::{
    Align2, Color32, ComboBox, CornerRadius, Frame, Id, Modal, RichText, Stroke, TextEdit, Ui,
};
use maham_engine::{Automation, AutomationAction, AutomationTrigger, Command, Engine, Priority};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_SM, RADIUS_XL, SPACE_1, SPACE_2, SPACE_3};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TriggerKind {
    Created,
    StatusChanged,
    PriorityChanged,
    AssigneeAdded,
    DueDateSet,
    CommentAdded,
}

impl TriggerKind {
    fn label(self) -> &'static str {
        match self {
            TriggerKind::Created => "Task created",
            TriggerKind::StatusChanged => "Status changes",
            TriggerKind::PriorityChanged => "Priority changes",
            TriggerKind::AssigneeAdded => "Assignee added",
            TriggerKind::DueDateSet => "Due date set",
            TriggerKind::CommentAdded => "Comment added",
        }
    }

    fn from_trigger(trigger: &AutomationTrigger) -> Self {
        match trigger {
            AutomationTrigger::TaskCreated => TriggerKind::Created,
            AutomationTrigger::StatusChanged { .. } => TriggerKind::StatusChanged,
            AutomationTrigger::PriorityChanged { .. } => TriggerKind::PriorityChanged,
            AutomationTrigger::AssigneeAdded => TriggerKind::AssigneeAdded,
            AutomationTrigger::DueDateSet => TriggerKind::DueDateSet,
            AutomationTrigger::CommentAdded => TriggerKind::CommentAdded,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActionKind {
    SetStatus,
    SetPriority,
    AddAssignee,
    AddTag,
    SetDueDate,
    AddComment,
}

impl ActionKind {
    fn label(self) -> &'static str {
        match self {
            ActionKind::SetStatus => "Set status",
            ActionKind::SetPriority => "Set priority",
            ActionKind::AddAssignee => "Assign someone",
            ActionKind::AddTag => "Add tag",
            ActionKind::SetDueDate => "Set due date",
            ActionKind::AddComment => "Add comment",
        }
    }

    fn from_action(action: &AutomationAction) -> Self {
        match action {
            AutomationAction::SetStatus { .. } => ActionKind::SetStatus,
            AutomationAction::SetPriority { .. } => ActionKind::SetPriority,
            AutomationAction::AddAssignee { .. } => ActionKind::AddAssignee,
            AutomationAction::AddTag { .. } => ActionKind::AddTag,
            AutomationAction::SetDueDate { .. } => ActionKind::SetDueDate,
            AutomationAction::AddComment { .. } => ActionKind::AddComment,
        }
    }
}

#[derive(Debug, Clone)]
struct AutomationEditor {
    id: Option<String>,
    name: String,
    trigger: TriggerKind,
    trigger_status: Option<String>,
    trigger_priority: Option<Priority>,
    action: ActionKind,
    action_status: String,
    action_priority: Priority,
    action_person: String,
    action_tag: String,
    action_due_days: String,
    action_comment: String,
    focus: bool,
}

impl AutomationEditor {
    fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            trigger: TriggerKind::Created,
            trigger_status: None,
            trigger_priority: None,
            action: ActionKind::SetPriority,
            action_status: String::new(),
            action_priority: Priority::High,
            action_person: String::new(),
            action_tag: String::new(),
            action_due_days: "3".to_owned(),
            action_comment: String::new(),
            focus: true,
        }
    }

    fn edit(automation: &Automation) -> Self {
        let trigger_status = match &automation.trigger {
            AutomationTrigger::StatusChanged { status } => status.clone(),
            _ => None,
        };
        let trigger_priority = match &automation.trigger {
            AutomationTrigger::PriorityChanged { priority } => *priority,
            _ => None,
        };
        let mut editor = Self {
            id: Some(automation.id.clone()),
            name: automation.name.clone(),
            trigger: TriggerKind::from_trigger(&automation.trigger),
            trigger_status,
            trigger_priority,
            action: ActionKind::from_action(&automation.action),
            action_status: String::new(),
            action_priority: Priority::High,
            action_person: String::new(),
            action_tag: String::new(),
            action_due_days: "3".to_owned(),
            action_comment: String::new(),
            focus: true,
        };
        match &automation.action {
            AutomationAction::SetStatus { status } => editor.action_status = status.clone(),
            AutomationAction::SetPriority { priority } => editor.action_priority = *priority,
            AutomationAction::AddAssignee { person } => editor.action_person = person.clone(),
            AutomationAction::AddTag { tag } => editor.action_tag = tag.clone(),
            AutomationAction::SetDueDate { offset_days } => {
                editor.action_due_days = offset_days.to_string();
            }
            AutomationAction::AddComment { body } => editor.action_comment = body.clone(),
        }
        editor
    }
}

#[derive(Debug, Default)]
pub struct AutomationsPage {
    editor: Option<AutomationEditor>,
    delete: Option<String>,
    error: Option<String>,
    open_runs: HashSet<String>,
}

impl AutomationsPage {
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens the New automation modal, for example from the command palette.
    pub fn open_new(&mut self) {
        self.editor = Some(AutomationEditor::new());
        self.error = None;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let mut action = None;
        let mut toggle = None;
        let automations = engine.automations().to_vec();

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Automations")
                        .font(fonts::semibold(20.0))
                        .color(tokens.text),
                );
                ui.label(
                    RichText::new("Run a local rule whenever a task changes.")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, tokens, "New automation", ButtonStyle::Primary, false)
                    .clicked()
                {
                    self.open_new();
                }
            });
        });
        ui.add_space(SPACE_3);

        if let Some(id) = self.delete.clone() {
            if let Some(automation) = automations
                .iter()
                .find(|automation| automation.id == id)
                .cloned()
            {
                Frame::NONE
                    .fill(tokens.danger_soft)
                    .stroke(Stroke::new(1.0, tokens.danger_border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("Delete {}?", automation.name))
                                .font(fonts::semibold(12.5))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new("Existing task changes are kept.")
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                        );
                        ui.add_space(SPACE_2);
                        ui.horizontal(|ui| {
                            if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                action = Some(PageAction::CancelDelete);
                            }
                            if widgets::button(ui, tokens, "Delete", ButtonStyle::Danger, false)
                                .clicked()
                            {
                                action = Some(PageAction::ConfirmDelete);
                            }
                        });
                    });
                ui.add_space(SPACE_3);
            } else {
                self.delete = None;
            }
        }

        let mut clear_history = None;

        if automations.is_empty() {
            empty_state(ui, tokens);
        } else {
            egui::ScrollArea::vertical()
                .id_salt("automations-list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = SPACE_2;
                    for automation in &automations {
                        Frame::NONE
                            .fill(tokens.card)
                            .stroke(Stroke::new(1.0, tokens.border))
                            .corner_radius(CornerRadius::same(RADIUS_SM))
                            .inner_margin(egui::Margin::same(14))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (icon, _) = ui.allocate_exact_size(
                                        egui::vec2(28.0, 28.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        icon,
                                        CornerRadius::same(RADIUS_SM),
                                        tokens.accent_soft,
                                    );
                                    widgets::paint_icon(
                                        ui.painter(),
                                        icon.shrink(7.0),
                                        Icon::Sparkles,
                                        tokens.accent,
                                        Color32::TRANSPARENT,
                                    );
                                    ui.add_space(10.0);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(&automation.name)
                                                .font(fonts::medium(13.0))
                                                .color(tokens.text),
                                        );
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(automation.trigger.label())
                                                    .font(fonts::regular(11.0))
                                                    .color(tokens.text_muted),
                                            );
                                            ui.label(
                                                RichText::new("→")
                                                    .font(fonts::regular(11.0))
                                                    .color(tokens.text_faint),
                                            );
                                            ui.label(
                                                RichText::new(automation.action.label())
                                                    .font(fonts::regular(11.0))
                                                    .color(tokens.text_muted),
                                            );
                                        });
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if widgets::icon_button_sized(
                                                ui,
                                                tokens,
                                                Icon::Trash,
                                                &format!("Delete {}", automation.name),
                                                false,
                                                28.0,
                                            )
                                            .clicked()
                                            {
                                                action =
                                                    Some(PageAction::Delete(automation.id.clone()));
                                            }
                                            if widgets::icon_button_sized(
                                                ui,
                                                tokens,
                                                Icon::Pencil,
                                                &format!("Edit {}", automation.name),
                                                false,
                                                28.0,
                                            )
                                            .clicked()
                                            {
                                                action =
                                                    Some(PageAction::Edit(automation.id.clone()));
                                            }
                                            let mut enabled = automation.enabled;
                                            let response = widgets::switch(
                                                ui,
                                                tokens,
                                                &format!("Enable {}", automation.name),
                                                &mut enabled,
                                            );
                                            if response.clicked() {
                                                toggle = Some((automation.id.clone(), enabled));
                                            }
                                        },
                                    );
                                });

                                ui.add_space(SPACE_1);
                                let expanded = self.open_runs.contains(&automation.id);
                                if history_toggle(ui, tokens, automation, expanded).clicked() {
                                    if expanded {
                                        self.open_runs.remove(&automation.id);
                                    } else {
                                        self.open_runs.insert(automation.id.clone());
                                    }
                                }
                                if expanded {
                                    ui.add_space(SPACE_1);
                                    if run_history(ui, tokens, automation) {
                                        clear_history = Some(automation.id.clone());
                                    }
                                }
                            });
                    }
                });
        }

        if let Some(id) = clear_history {
            action = Some(PageAction::ClearHistory(id));
        }

        match action {
            Some(PageAction::Edit(id)) => {
                if let Some(automation) = engine.automation(&id) {
                    self.editor = Some(AutomationEditor::edit(automation));
                    self.error = None;
                }
            }
            Some(PageAction::Delete(id)) => self.delete = Some(id),
            Some(PageAction::ConfirmDelete) => {
                if let Some(id) = self.delete.take() {
                    match engine.execute(Command::DeleteAutomation { id: id.clone() }) {
                        Ok(_) => {
                            self.open_runs.remove(&id);
                            toast.success("Automation deleted");
                        }
                        Err(err) => toast.error(format!("Could not delete automation: {err}")),
                    }
                }
            }
            Some(PageAction::ClearHistory(id)) => {
                match engine.execute(Command::ClearAutomationRuns { id }) {
                    Ok(_) => toast.success("Automation history cleared"),
                    Err(err) => toast.error(format!("Could not clear history: {err}")),
                }
            }
            Some(PageAction::CancelDelete) => self.delete = None,
            None => {}
        }
        if let Some((id, enabled)) = toggle {
            if let Err(err) = engine.execute(Command::SetAutomationEnabled { id, enabled }) {
                toast.error(format!("Could not update automation: {err}"));
            }
        }

        self.show_editor(ui, tokens, engine, toast);
    }

    fn show_editor(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let statuses = automation_statuses(engine);
        let people = engine.assignees();
        let mut editor = editor;
        let mut close = false;
        let mut save = false;
        let modal = Modal::new(Id::unique("automation-editor"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .inner_margin(egui::Margin::same(20))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                Modal::default_area(Id::unique("automation-editor"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ui.ctx(), |ui| {
            ui.set_width(460.0);
            ui.label(
                RichText::new(if editor.id.is_some() {
                    "Edit automation"
                } else {
                    "New automation"
                })
                .font(fonts::semibold(17.0))
                .color(tokens.text),
            );
            ui.add_space(SPACE_3);
            field_label(ui, tokens, "Name");
            let name = ui.add(
                TextEdit::singleline(&mut editor.name)
                    .font(fonts::regular(13.0))
                    .hint_text("High priority intake")
                    .margin(egui::Margin::symmetric(10, 8))
                    .desired_width(f32::INFINITY)
                    .id_salt("automation-name"),
            );
            name.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Automation name")
            });
            if editor.focus {
                name.request_focus();
                editor.focus = false;
            }

            ui.add_space(SPACE_3);
            field_label(ui, tokens, "When");
            ComboBox::from_id_salt("automation-trigger")
                .selected_text(editor.trigger.label())
                .width(260.0)
                .show_ui(ui, |ui| {
                    for trigger in [
                        TriggerKind::Created,
                        TriggerKind::StatusChanged,
                        TriggerKind::PriorityChanged,
                        TriggerKind::AssigneeAdded,
                        TriggerKind::DueDateSet,
                        TriggerKind::CommentAdded,
                    ] {
                        ui.selectable_value(&mut editor.trigger, trigger, trigger.label());
                    }
                });
            match editor.trigger {
                TriggerKind::StatusChanged => {
                    ui.add_space(SPACE_1);
                    ComboBox::from_id_salt("automation-trigger-status")
                        .selected_text(
                            editor
                                .trigger_status
                                .clone()
                                .unwrap_or_else(|| "Any status".to_owned()),
                        )
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut editor.trigger_status, None, "Any status");
                            for status in &statuses {
                                ui.selectable_value(
                                    &mut editor.trigger_status,
                                    Some(status.clone()),
                                    status,
                                );
                            }
                        });
                }
                TriggerKind::PriorityChanged => {
                    ui.add_space(SPACE_1);
                    let label = editor
                        .trigger_priority
                        .map(Priority::label)
                        .unwrap_or("Any priority");
                    ComboBox::from_id_salt("automation-trigger-priority")
                        .selected_text(label)
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut editor.trigger_priority, None, "Any priority");
                            for priority in Priority::ALL {
                                ui.selectable_value(
                                    &mut editor.trigger_priority,
                                    Some(priority),
                                    priority.label(),
                                );
                            }
                        });
                }
                _ => {}
            }

            ui.add_space(SPACE_3);
            field_label(ui, tokens, "Then");
            ComboBox::from_id_salt("automation-action")
                .selected_text(editor.action.label())
                .width(260.0)
                .show_ui(ui, |ui| {
                    for action in [
                        ActionKind::SetStatus,
                        ActionKind::SetPriority,
                        ActionKind::AddAssignee,
                        ActionKind::AddTag,
                        ActionKind::SetDueDate,
                        ActionKind::AddComment,
                    ] {
                        ui.selectable_value(&mut editor.action, action, action.label());
                    }
                });
            ui.add_space(SPACE_1);
            match editor.action {
                ActionKind::SetStatus => {
                    if editor.action_status.is_empty() {
                        editor.action_status = statuses.first().cloned().unwrap_or_default();
                    }
                    ComboBox::from_id_salt("automation-action-status")
                        .selected_text(if editor.action_status.is_empty() {
                            "Choose status"
                        } else {
                            &editor.action_status
                        })
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for status in &statuses {
                                ui.selectable_value(
                                    &mut editor.action_status,
                                    status.clone(),
                                    status,
                                );
                            }
                        });
                }
                ActionKind::SetPriority => {
                    ComboBox::from_id_salt("automation-action-priority")
                        .selected_text(editor.action_priority.label())
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for priority in Priority::ALL {
                                ui.selectable_value(
                                    &mut editor.action_priority,
                                    priority,
                                    priority.label(),
                                );
                            }
                        });
                }
                ActionKind::AddAssignee => {
                    if editor.action_person.is_empty() {
                        editor.action_person = people.first().cloned().unwrap_or_default();
                    }
                    ComboBox::from_id_salt("automation-action-person")
                        .selected_text(if editor.action_person.is_empty() {
                            "Choose person"
                        } else {
                            &editor.action_person
                        })
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for person in &people {
                                ui.selectable_value(
                                    &mut editor.action_person,
                                    person.clone(),
                                    person,
                                );
                            }
                        });
                }
                ActionKind::AddTag => {
                    let tag = ui.add(
                        TextEdit::singleline(&mut editor.action_tag)
                            .font(fonts::regular(13.0))
                            .hint_text("tag")
                            .margin(egui::Margin::symmetric(10, 8))
                            .desired_width(220.0)
                            .id_salt("automation-action-tag"),
                    );
                    tag.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Tag")
                    });
                }
                ActionKind::SetDueDate => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("In")
                                .font(fonts::regular(12.0))
                                .color(tokens.text_muted),
                        );
                        let days = ui.add(
                            TextEdit::singleline(&mut editor.action_due_days)
                                .font(fonts::regular(13.0))
                                .desired_width(60.0)
                                .margin(egui::Margin::symmetric(8, 6))
                                .id_salt("automation-action-days"),
                        );
                        days.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::TextInput,
                                true,
                                "Days from today",
                            )
                        });
                        ui.label(
                            RichText::new("days")
                                .font(fonts::regular(12.0))
                                .color(tokens.text_muted),
                        );
                    });
                }
                ActionKind::AddComment => {
                    ui.add(
                        TextEdit::multiline(&mut editor.action_comment)
                            .font(fonts::regular(13.0))
                            .hint_text("Comment to post")
                            .desired_width(f32::INFINITY)
                            .desired_rows(2)
                            .margin(egui::Margin::symmetric(10, 8))
                            .id_salt("automation-action-comment"),
                    );
                }
            }

            if let Some(error) = &self.error {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(error)
                        .font(fonts::regular(11.0))
                        .color(tokens.danger),
                );
            }
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "Save", ButtonStyle::Primary, false).clicked() {
                    save = true;
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    close = true;
                }
            });
        });

        if save {
            let action = match editor.action {
                ActionKind::SetStatus => Some(AutomationAction::SetStatus {
                    status: editor.action_status.clone(),
                }),
                ActionKind::SetPriority => Some(AutomationAction::SetPriority {
                    priority: editor.action_priority,
                }),
                ActionKind::AddAssignee => Some(AutomationAction::AddAssignee {
                    person: editor.action_person.clone(),
                }),
                ActionKind::AddTag => Some(AutomationAction::AddTag {
                    tag: editor.action_tag.clone(),
                }),
                ActionKind::SetDueDate => editor
                    .action_due_days
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .map(|offset_days| AutomationAction::SetDueDate { offset_days }),
                ActionKind::AddComment => Some(AutomationAction::AddComment {
                    body: editor.action_comment.clone(),
                }),
            };
            let trigger = match editor.trigger {
                TriggerKind::Created => Some(AutomationTrigger::TaskCreated),
                TriggerKind::StatusChanged => Some(AutomationTrigger::StatusChanged {
                    status: editor.trigger_status.clone(),
                }),
                TriggerKind::PriorityChanged => Some(AutomationTrigger::PriorityChanged {
                    priority: editor.trigger_priority,
                }),
                TriggerKind::AssigneeAdded => Some(AutomationTrigger::AssigneeAdded),
                TriggerKind::DueDateSet => Some(AutomationTrigger::DueDateSet),
                TriggerKind::CommentAdded => Some(AutomationTrigger::CommentAdded),
            };
            let (Some(trigger), Some(action)) = (trigger, action) else {
                self.error = Some("Choose a valid action".to_owned());
                self.editor = Some(editor);
                return;
            };
            let result = if let Some(id) = &editor.id {
                let mut automation = Automation::new(
                    id.clone(),
                    editor.name.clone(),
                    trigger.clone(),
                    action.clone(),
                );
                automation.id = id.clone();
                if let Some(existing) = engine.automation(id) {
                    automation.enabled = existing.enabled;
                }
                engine.execute(Command::UpdateAutomation { automation })
            } else {
                engine.execute(Command::AddAutomation {
                    name: editor.name.clone(),
                    trigger: trigger.clone(),
                    action: action.clone(),
                })
            };
            match result {
                Ok(outcome) => {
                    self.editor = None;
                    self.error = None;
                    if let Some(notice) = outcome.notice {
                        toast.success(notice);
                    }
                }
                Err(err) => {
                    self.error = Some(err.to_string());
                    self.editor = Some(editor);
                }
            }
        } else if close {
            self.editor = None;
            self.error = None;
        } else {
            self.editor = Some(editor);
        }
    }
}

enum PageAction {
    Edit(String),
    Delete(String),
    ConfirmDelete,
    ClearHistory(String),
    CancelDelete,
}

/// A clickable disclosure row that opens one automation's run history.
fn history_toggle(
    ui: &mut Ui,
    tokens: &Tokens,
    automation: &Automation,
    expanded: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(1.0), 24.0),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("Recent runs for {}", automation.name),
        )
    });
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), tokens.panel_alt);
    }
    let icon = if expanded {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    widgets::paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(
            egui::pos2(rect.left() + 9.0, rect.center().y),
            egui::vec2(12.0, 12.0),
        ),
        icon,
        tokens.text_faint,
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Recent runs",
        fonts::medium(11.0),
        tokens.text_muted,
    );
    if !automation.runs.is_empty() {
        ui.painter().text(
            egui::pos2(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            automation.runs.len().to_string(),
            fonts::regular(10.5),
            tokens.text_faint,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Paints the run list for one automation. Returns true when Clear history was
/// clicked.
fn run_history(ui: &mut Ui, tokens: &Tokens, automation: &Automation) -> bool {
    let mut clear = false;
    Frame::NONE
        .fill(tokens.panel_alt)
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = SPACE_1;
            if automation.runs.is_empty() {
                ui.label(
                    RichText::new("No runs yet")
                        .font(fonts::medium(11.5))
                        .color(tokens.text_muted),
                );
                ui.label(
                    RichText::new("Runs appear here whenever this automation fires.")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
                return;
            }
            for (index, run) in automation.runs.iter().enumerate() {
                if index > 0 {
                    widgets::divider(ui, tokens);
                }
                ui.horizontal(|ui| {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    let (icon, color) = if run.error.is_some() {
                        (Icon::Close, tokens.danger)
                    } else {
                        (Icon::CheckCircle, tokens.success)
                    };
                    widgets::paint_icon(ui.painter(), icon_rect, icon, color, Color32::TRANSPARENT);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&run.task_title)
                                    .font(fonts::medium(12.0))
                                    .color(tokens.text),
                            );
                            if !run.task_key.is_empty() && run.task_key != run.task_title {
                                ui.label(
                                    RichText::new(&run.task_key)
                                        .font(fonts::regular(10.5))
                                        .color(tokens.text_faint),
                                );
                            }
                        });
                        ui.label(
                            RichText::new(&run.action)
                                .font(fonts::regular(11.5))
                                .color(tokens.text_muted),
                        );
                        if let Some(error) = &run.error {
                            ui.label(
                                RichText::new(error)
                                    .font(fonts::regular(11.0))
                                    .color(tokens.danger),
                            );
                        }
                        let time = ui.label(
                            RichText::new(format!("{} · {}", run.trigger, relative_time(run.at)))
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        );
                        time.on_hover_text(
                            run.at
                                .with_timezone(&Local)
                                .format("%b %-d, %Y at %H:%M")
                                .to_string(),
                        );
                    });
                });
            }
            ui.add_space(SPACE_1);
            if widgets::button(ui, tokens, "Clear history", ButtonStyle::Ghost, false).clicked() {
                clear = true;
            }
        });
    clear
}

fn relative_time(at: DateTime<Utc>) -> String {
    let delta = Utc::now().signed_duration_since(at);
    if delta.num_seconds() < 60 {
        "just now".to_owned()
    } else if delta.num_minutes() < 60 {
        format!("{}m ago", delta.num_minutes())
    } else if delta.num_hours() < 24 {
        format!("{}h ago", delta.num_hours())
    } else if delta.num_days() < 7 {
        format!("{}d ago", delta.num_days())
    } else {
        at.with_timezone(&Local).format("%b %-d").to_string()
    }
}

fn automation_statuses(engine: &Engine) -> Vec<String> {
    let mut names = Vec::new();
    for status in engine
        .config()
        .statuses
        .iter()
        .chain(engine.config().space_statuses.values().flatten())
    {
        if !names
            .iter()
            .any(|name: &String| name.eq_ignore_ascii_case(&status.name))
        {
            names.push(status.name.clone());
        }
    }
    names.sort_by_key(|name| name.to_lowercase());
    names
}

fn field_label(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.label(
        RichText::new(text)
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
}

fn empty_state(ui: &mut Ui, tokens: &Tokens) {
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_SM),
            tokens.panel_alt,
            Stroke::new(1.0, tokens.border),
            egui::StrokeKind::Inside,
        );
        widgets::paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0)),
            Icon::Sparkles,
            tokens.text_muted,
            Color32::TRANSPARENT,
        );
        ui.add_space(SPACE_2);
        ui.label(
            RichText::new("No automations yet")
                .font(fonts::semibold(15.0))
                .color(tokens.text),
        );
        ui.label(
            RichText::new("React to task changes without leaving the workspace.")
                .font(fonts::regular(12.0))
                .color(tokens.text_muted),
        );
    });
}
