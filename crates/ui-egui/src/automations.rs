//! The local automation manager.
//!
//! Each automation has one trigger, optional conditions, and one or more
//! actions applied in order. Recipes are validated and run in the engine.

use std::collections::HashSet;

use chrono::{DateTime, Local, Utc};
use egui::{
    Align2, Color32, ComboBox, CornerRadius, Frame, Id, Modal, RichText, Stroke, TextEdit, Ui,
};
use maham_engine::{
    Automation, AutomationAction, AutomationCondition, AutomationTrigger, Command, Engine,
    Priority, Status, MAX_AUTOMATION_ACTIONS, MAX_AUTOMATION_CONDITIONS,
};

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
    Updated,
    AttachmentAdded,
    ChecklistCompleted,
    TaskArchived,
    TaskRestored,
    Scheduled,
    DependencyResolved,
}

impl TriggerKind {
    const ALL: [TriggerKind; 13] = [
        TriggerKind::Created,
        TriggerKind::StatusChanged,
        TriggerKind::PriorityChanged,
        TriggerKind::AssigneeAdded,
        TriggerKind::DueDateSet,
        TriggerKind::CommentAdded,
        TriggerKind::Updated,
        TriggerKind::AttachmentAdded,
        TriggerKind::ChecklistCompleted,
        TriggerKind::TaskArchived,
        TriggerKind::TaskRestored,
        TriggerKind::Scheduled,
        TriggerKind::DependencyResolved,
    ];

    fn label(self) -> &'static str {
        match self {
            TriggerKind::Created => "Task created",
            TriggerKind::StatusChanged => "Status changes",
            TriggerKind::PriorityChanged => "Priority changes",
            TriggerKind::AssigneeAdded => "Assignee added",
            TriggerKind::DueDateSet => "Due date set",
            TriggerKind::CommentAdded => "Comment added",
            TriggerKind::Updated => "Task updated",
            TriggerKind::AttachmentAdded => "Attachment added",
            TriggerKind::ChecklistCompleted => "Checklist completed",
            TriggerKind::TaskArchived => "Task archived",
            TriggerKind::TaskRestored => "Task restored",
            TriggerKind::Scheduled => "On a schedule",
            TriggerKind::DependencyResolved => "Dependency resolved",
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
            AutomationTrigger::TaskUpdated => TriggerKind::Updated,
            AutomationTrigger::AttachmentAdded => TriggerKind::AttachmentAdded,
            AutomationTrigger::ChecklistCompleted => TriggerKind::ChecklistCompleted,
            AutomationTrigger::TaskArchived => TriggerKind::TaskArchived,
            AutomationTrigger::TaskRestored => TriggerKind::TaskRestored,
            AutomationTrigger::Schedule { .. } => TriggerKind::Scheduled,
            AutomationTrigger::DependencyResolved => TriggerKind::DependencyResolved,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActionKind {
    SetStatus,
    SetPriority,
    AddAssignee,
    RemoveAssignee,
    AddTag,
    RemoveTag,
    AddWatcher,
    SetDueDate,
    SetStartDate,
    SetField,
    AddComment,
    DelayMinutes,
}

impl ActionKind {
    const ALL: [ActionKind; 12] = [
        ActionKind::SetStatus,
        ActionKind::SetPriority,
        ActionKind::AddAssignee,
        ActionKind::RemoveAssignee,
        ActionKind::AddTag,
        ActionKind::RemoveTag,
        ActionKind::AddWatcher,
        ActionKind::SetDueDate,
        ActionKind::SetStartDate,
        ActionKind::SetField,
        ActionKind::AddComment,
        ActionKind::DelayMinutes,
    ];

    fn label(self) -> &'static str {
        match self {
            ActionKind::SetStatus => "Set status",
            ActionKind::SetPriority => "Set priority",
            ActionKind::AddAssignee => "Assign someone",
            ActionKind::RemoveAssignee => "Unassign someone",
            ActionKind::AddTag => "Add tag",
            ActionKind::RemoveTag => "Remove tag",
            ActionKind::AddWatcher => "Add watcher",
            ActionKind::SetDueDate => "Set due date",
            ActionKind::SetStartDate => "Set start date",
            ActionKind::SetField => "Set custom field",
            ActionKind::AddComment => "Add comment",
            ActionKind::DelayMinutes => "Wait (delay)",
        }
    }

    fn from_action(action: &AutomationAction) -> Self {
        match action {
            AutomationAction::SetStatus { .. } => ActionKind::SetStatus,
            AutomationAction::SetPriority { .. } => ActionKind::SetPriority,
            AutomationAction::AddAssignee { .. } => ActionKind::AddAssignee,
            AutomationAction::RemoveAssignee { .. } => ActionKind::RemoveAssignee,
            AutomationAction::AddTag { .. } => ActionKind::AddTag,
            AutomationAction::RemoveTag { .. } => ActionKind::RemoveTag,
            AutomationAction::AddWatcher { .. } => ActionKind::AddWatcher,
            AutomationAction::SetDueDate { .. } => ActionKind::SetDueDate,
            AutomationAction::SetStartDate { .. } => ActionKind::SetStartDate,
            AutomationAction::SetField { .. } => ActionKind::SetField,
            AutomationAction::AddComment { .. } => ActionKind::AddComment,
            AutomationAction::DelayMinutes { .. } => ActionKind::DelayMinutes,
        }
    }
}

/// One editable action row in the automation editor.
#[derive(Debug, Clone)]
struct ActionDraft {
    kind: ActionKind,
    status: String,
    priority: Priority,
    person: String,
    tag: String,
    days: String,
    field: String,
    field_value: String,
    comment: String,
    minutes: String,
}

impl ActionDraft {
    fn new() -> Self {
        Self {
            kind: ActionKind::SetPriority,
            status: String::new(),
            priority: Priority::High,
            person: String::new(),
            tag: String::new(),
            days: "3".to_owned(),
            field: String::new(),
            field_value: String::new(),
            comment: String::new(),
            minutes: "60".to_owned(),
        }
    }

    fn from_action(action: &AutomationAction) -> Self {
        let mut draft = Self {
            kind: ActionKind::from_action(action),
            ..Self::new()
        };
        match action {
            AutomationAction::SetStatus { status } => draft.status = status.clone(),
            AutomationAction::SetPriority { priority } => draft.priority = *priority,
            AutomationAction::AddAssignee { person }
            | AutomationAction::RemoveAssignee { person }
            | AutomationAction::AddWatcher { person } => draft.person = person.clone(),
            AutomationAction::AddTag { tag } | AutomationAction::RemoveTag { tag } => {
                draft.tag = tag.clone()
            }
            AutomationAction::SetDueDate { offset_days }
            | AutomationAction::SetStartDate { offset_days } => {
                draft.days = offset_days.to_string()
            }
            AutomationAction::SetField { field, value } => {
                draft.field = field.clone();
                draft.field_value = value.clone();
            }
            AutomationAction::AddComment { body } => draft.comment = body.clone(),
            AutomationAction::DelayMinutes { minutes } => draft.minutes = minutes.to_string(),
        }
        draft
    }

    fn build(&self) -> Option<AutomationAction> {
        match self.kind {
            ActionKind::SetStatus => Some(AutomationAction::SetStatus {
                status: self.status.clone(),
            })
            .filter(|_| !self.status.trim().is_empty()),
            ActionKind::SetPriority => Some(AutomationAction::SetPriority {
                priority: self.priority,
            }),
            ActionKind::AddAssignee => Some(AutomationAction::AddAssignee {
                person: self.person.clone(),
            })
            .filter(|_| !self.person.trim().is_empty()),
            ActionKind::RemoveAssignee => Some(AutomationAction::RemoveAssignee {
                person: self.person.clone(),
            })
            .filter(|_| !self.person.trim().is_empty()),
            ActionKind::AddTag => Some(AutomationAction::AddTag {
                tag: self.tag.clone(),
            })
            .filter(|_| !self.tag.trim().trim_start_matches('#').is_empty()),
            ActionKind::RemoveTag => Some(AutomationAction::RemoveTag {
                tag: self.tag.clone(),
            })
            .filter(|_| !self.tag.trim().trim_start_matches('#').is_empty()),
            ActionKind::AddWatcher => Some(AutomationAction::AddWatcher {
                person: self.person.clone(),
            })
            .filter(|_| !self.person.trim().is_empty()),
            ActionKind::SetDueDate => self
                .days
                .trim()
                .parse::<i64>()
                .ok()
                .map(|offset_days| AutomationAction::SetDueDate { offset_days }),
            ActionKind::SetStartDate => self
                .days
                .trim()
                .parse::<i64>()
                .ok()
                .map(|offset_days| AutomationAction::SetStartDate { offset_days }),
            ActionKind::SetField => Some(AutomationAction::SetField {
                field: self.field.clone(),
                value: self.field_value.clone(),
            })
            .filter(|_| !self.field.trim().is_empty()),
            ActionKind::AddComment => Some(AutomationAction::AddComment {
                body: self.comment.clone(),
            })
            .filter(|_| !self.comment.trim().is_empty()),
            ActionKind::DelayMinutes => self
                .minutes
                .trim()
                .parse::<i64>()
                .ok()
                .filter(|minutes| (0..=43_200).contains(minutes))
                .map(|minutes| AutomationAction::DelayMinutes { minutes }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConditionKind {
    StatusIs,
    StatusGroupIs,
    PriorityIs,
    AssigneeIncludes,
    CreatorIs,
    TagIncludes,
    TaskTypeIs,
    DueWithinDays,
    FieldEquals,
    FieldNotEquals,
    FieldContains,
    FieldIsEmpty,
    FieldIsNotEmpty,
}

impl ConditionKind {
    const ALL: [ConditionKind; 13] = [
        ConditionKind::StatusIs,
        ConditionKind::StatusGroupIs,
        ConditionKind::PriorityIs,
        ConditionKind::AssigneeIncludes,
        ConditionKind::CreatorIs,
        ConditionKind::TagIncludes,
        ConditionKind::TaskTypeIs,
        ConditionKind::DueWithinDays,
        ConditionKind::FieldEquals,
        ConditionKind::FieldNotEquals,
        ConditionKind::FieldContains,
        ConditionKind::FieldIsEmpty,
        ConditionKind::FieldIsNotEmpty,
    ];

    fn label(self) -> &'static str {
        match self {
            ConditionKind::StatusIs => "Status is",
            ConditionKind::StatusGroupIs => "Status group is",
            ConditionKind::PriorityIs => "Priority is",
            ConditionKind::AssigneeIncludes => "Assigned to",
            ConditionKind::CreatorIs => "Creator is",
            ConditionKind::TagIncludes => "Has tag",
            ConditionKind::TaskTypeIs => "Task type is",
            ConditionKind::DueWithinDays => "Due within days",
            ConditionKind::FieldEquals => "Field equals",
            ConditionKind::FieldNotEquals => "Field does not equal",
            ConditionKind::FieldContains => "Field contains",
            ConditionKind::FieldIsEmpty => "Field is empty",
            ConditionKind::FieldIsNotEmpty => "Field is not empty",
        }
    }

    fn from_condition(condition: &AutomationCondition) -> Self {
        match condition {
            AutomationCondition::StatusIs { .. } => ConditionKind::StatusIs,
            AutomationCondition::StatusGroupIs { .. } => ConditionKind::StatusGroupIs,
            AutomationCondition::PriorityIs { .. } => ConditionKind::PriorityIs,
            AutomationCondition::AssigneeIncludes { .. } => ConditionKind::AssigneeIncludes,
            AutomationCondition::CreatorIs { .. } => ConditionKind::CreatorIs,
            AutomationCondition::TagIncludes { .. } => ConditionKind::TagIncludes,
            AutomationCondition::TaskTypeIs { .. } => ConditionKind::TaskTypeIs,
            AutomationCondition::DueWithinDays { .. } => ConditionKind::DueWithinDays,
            AutomationCondition::FieldEquals { .. } => ConditionKind::FieldEquals,
            AutomationCondition::FieldNotEquals { .. } => ConditionKind::FieldNotEquals,
            AutomationCondition::FieldContains { .. } => ConditionKind::FieldContains,
            AutomationCondition::FieldIsEmpty { .. } => ConditionKind::FieldIsEmpty,
            AutomationCondition::FieldIsNotEmpty { .. } => ConditionKind::FieldIsNotEmpty,
        }
    }

    fn needs_value(self) -> bool {
        matches!(
            self,
            ConditionKind::FieldEquals
                | ConditionKind::FieldNotEquals
                | ConditionKind::FieldContains
        )
    }
}

/// One editable condition row in the automation editor.
#[derive(Debug, Clone)]
struct ConditionDraft {
    kind: ConditionKind,
    status: String,
    group: Status,
    priority: Priority,
    person: String,
    tag: String,
    task_type: String,
    days: String,
    field: String,
    value: String,
}

impl ConditionDraft {
    fn new() -> Self {
        Self {
            kind: ConditionKind::PriorityIs,
            status: String::new(),
            group: Status::Todo,
            priority: Priority::High,
            person: String::new(),
            tag: String::new(),
            task_type: String::new(),
            days: "7".to_owned(),
            field: String::new(),
            value: String::new(),
        }
    }

    fn from_condition(condition: &AutomationCondition) -> Self {
        let mut draft = Self {
            kind: ConditionKind::from_condition(condition),
            ..Self::new()
        };
        match condition {
            AutomationCondition::StatusIs { status } => draft.status = status.clone(),
            AutomationCondition::StatusGroupIs { kind } => draft.group = *kind,
            AutomationCondition::PriorityIs { priority } => draft.priority = *priority,
            AutomationCondition::AssigneeIncludes { person } => draft.person = person.clone(),
            AutomationCondition::CreatorIs { person } => draft.person = person.clone(),
            AutomationCondition::TagIncludes { tag } => draft.tag = tag.clone(),
            AutomationCondition::TaskTypeIs { task_type } => draft.task_type = task_type.clone(),
            AutomationCondition::DueWithinDays { days } => draft.days = days.to_string(),
            AutomationCondition::FieldIsEmpty { field }
            | AutomationCondition::FieldIsNotEmpty { field } => draft.field = field.clone(),
            AutomationCondition::FieldEquals { field, value }
            | AutomationCondition::FieldNotEquals { field, value }
            | AutomationCondition::FieldContains { field, value } => {
                draft.field = field.clone();
                draft.value = value.clone();
            }
        }
        draft
    }

    fn build(&self) -> Option<AutomationCondition> {
        match self.kind {
            ConditionKind::StatusIs => Some(AutomationCondition::StatusIs {
                status: self.status.clone(),
            })
            .filter(|_| !self.status.trim().is_empty()),
            ConditionKind::StatusGroupIs => {
                Some(AutomationCondition::StatusGroupIs { kind: self.group })
            }
            ConditionKind::PriorityIs => Some(AutomationCondition::PriorityIs {
                priority: self.priority,
            }),
            ConditionKind::AssigneeIncludes => Some(AutomationCondition::AssigneeIncludes {
                person: self.person.clone(),
            })
            .filter(|_| !self.person.trim().is_empty()),
            ConditionKind::CreatorIs => Some(AutomationCondition::CreatorIs {
                person: self.person.clone(),
            })
            .filter(|_| !self.person.trim().is_empty()),
            ConditionKind::TagIncludes => Some(AutomationCondition::TagIncludes {
                tag: self.tag.clone(),
            })
            .filter(|_| !self.tag.trim().trim_start_matches('#').is_empty()),
            ConditionKind::TaskTypeIs => Some(AutomationCondition::TaskTypeIs {
                task_type: self.task_type.clone(),
            })
            .filter(|_| !self.task_type.trim().is_empty()),
            ConditionKind::DueWithinDays => self
                .days
                .trim()
                .parse::<i64>()
                .ok()
                .map(|days| AutomationCondition::DueWithinDays { days }),
            ConditionKind::FieldEquals => Some(AutomationCondition::FieldEquals {
                field: self.field.clone(),
                value: self.value.clone(),
            })
            .filter(|_| !self.field.trim().is_empty()),
            ConditionKind::FieldNotEquals => Some(AutomationCondition::FieldNotEquals {
                field: self.field.clone(),
                value: self.value.clone(),
            })
            .filter(|_| !self.field.trim().is_empty()),
            ConditionKind::FieldContains => Some(AutomationCondition::FieldContains {
                field: self.field.clone(),
                value: self.value.clone(),
            })
            .filter(|_| !self.field.trim().is_empty() && !self.value.trim().is_empty()),
            ConditionKind::FieldIsEmpty => Some(AutomationCondition::FieldIsEmpty {
                field: self.field.clone(),
            })
            .filter(|_| !self.field.trim().is_empty()),
            ConditionKind::FieldIsNotEmpty => Some(AutomationCondition::FieldIsNotEmpty {
                field: self.field.clone(),
            })
            .filter(|_| !self.field.trim().is_empty()),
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
    trigger_minutes: String,
    actions: Vec<ActionDraft>,
    conditions: Vec<ConditionDraft>,
    match_all_conditions: bool,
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
            trigger_minutes: "1440".to_owned(),
            actions: vec![ActionDraft::new()],
            conditions: Vec::new(),
            match_all_conditions: true,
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
        let trigger_minutes = match &automation.trigger {
            AutomationTrigger::Schedule { minutes } => minutes.to_string(),
            _ => "1440".to_owned(),
        };
        Self {
            id: Some(automation.id.clone()),
            name: automation.name.clone(),
            trigger: TriggerKind::from_trigger(&automation.trigger),
            trigger_status,
            trigger_priority,
            trigger_minutes,
            actions: if automation.actions.is_empty() {
                vec![ActionDraft::new()]
            } else {
                automation
                    .actions
                    .iter()
                    .map(ActionDraft::from_action)
                    .collect()
            },
            conditions: automation
                .conditions
                .iter()
                .map(ConditionDraft::from_condition)
                .collect(),
            match_all_conditions: automation.match_all_conditions,
            focus: true,
        }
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
                                                RichText::new(automation.actions_label())
                                                    .font(fonts::regular(11.0))
                                                    .color(tokens.text_muted),
                                            );
                                        });
                                        let conditions = automation.conditions_label();
                                        if !conditions.is_empty() {
                                            ui.label(
                                                RichText::new(conditions)
                                                    .font(fonts::regular(11.0))
                                                    .color(tokens.text_faint),
                                            );
                                        }
                                        let pending_count = engine
                                            .pending_automations()
                                            .iter()
                                            .filter(|pending| {
                                                pending.automation_id == automation.id
                                            })
                                            .count();
                                        if pending_count > 0 {
                                            let next_run = engine
                                                .pending_automations()
                                                .iter()
                                                .filter(|pending| {
                                                    pending.automation_id == automation.id
                                                })
                                                .map(|pending| pending.run_at)
                                                .min();
                                            let detail = match next_run {
                                                Some(run_at) => {
                                                    let minutes = (run_at - Utc::now())
                                                        .num_minutes();
                                                    if minutes <= 0 {
                                                        "due now".to_owned()
                                                    } else {
                                                        format!("runs in {minutes} min")
                                                    }
                                                }
                                                None => String::new(),
                                            };
                                            ui.label(
                                                RichText::new(format!(
                                                    "Scheduled delay pending ({pending_count}) · {detail}"
                                                ))
                                                .font(fonts::regular(11.0))
                                                .color(tokens.accent),
                                            );
                                        }
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if widgets::button(
                                                ui,
                                                tokens,
                                                "Duplicate",
                                                ButtonStyle::Ghost,
                                                false,
                                            )
                                            .clicked()
                                            {
                                                action = Some(PageAction::Duplicate(
                                                    automation.id.clone(),
                                                ));
                                            }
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
            Some(PageAction::Duplicate(id)) => {
                match engine.execute(Command::DuplicateAutomation { id }) {
                    Ok(_) => toast.success("Automation duplicated"),
                    Err(err) => toast.error(format!("Could not duplicate automation: {err}")),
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
        let editor_fields = engine.fields().to_vec();
        let mut editor = editor;
        let mut close = false;
        let mut save = false;
        let mut remove_action: Option<usize> = None;
        let mut remove_condition: Option<usize> = None;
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
                    for trigger in TriggerKind::ALL {
                        ui.selectable_value(&mut editor.trigger, trigger, trigger.label());
                    }
                })
                .response
                .widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Automation trigger")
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
                TriggerKind::Scheduled => {
                    ui.add_space(SPACE_1);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Every")
                                .font(fonts::regular(12.0))
                                .color(tokens.text_muted),
                        );
                        let input = ui.add(
                            TextEdit::singleline(&mut editor.trigger_minutes)
                                .font(fonts::regular(13.0))
                                .desired_width(70.0)
                                .margin(egui::Margin::symmetric(8, 6))
                                .id_salt("automation-trigger-minutes"),
                        );
                        input.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::TextInput,
                                true,
                                "Schedule minutes",
                            )
                        });
                        ui.label(
                            RichText::new("minutes (1440 = daily)")
                                .font(fonts::regular(12.0))
                                .color(tokens.text_muted),
                        );
                    });
                }
                _ => {}
            }

            ui.add_space(SPACE_3);
            field_label(ui, tokens, "Then");
            let field_options: Vec<(String, String)> = editor_fields
                .iter()
                .map(|field| (field.id.clone(), field.name.clone()))
                .collect();
            let action_count = editor.actions.len();
            for index in 0..action_count {
                ui.add_space(SPACE_1);
                action_draft_ui(
                    ui,
                    tokens,
                    &mut editor.actions[index],
                    index,
                    &statuses,
                    &people,
                    &field_options,
                    action_count > 1,
                    &mut remove_action,
                );
            }
            if editor.actions.len() < MAX_AUTOMATION_ACTIONS
                && widgets::button(ui, tokens, "+ Add action", ButtonStyle::Ghost, false).clicked()
            {
                editor.actions.push(ActionDraft::new());
            }
            if let Some(index) = remove_action.take() {
                if index < editor.actions.len() && editor.actions.len() > 1 {
                    editor.actions.remove(index);
                }
            }

            ui.add_space(SPACE_3);
            field_label(ui, tokens, "Only when (optional)");
            for index in 0..editor.conditions.len() {
                ui.add_space(SPACE_1);
                condition_draft_ui(
                    ui,
                    tokens,
                    &mut editor.conditions[index],
                    index,
                    &statuses,
                    &people,
                    &field_options,
                    &mut remove_condition,
                );
            }
            if !editor.conditions.is_empty() {
                ui.add_space(SPACE_1);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Match all conditions")
                            .font(fonts::regular(12.0))
                            .color(tokens.text_muted),
                    );
                    let mut all = editor.match_all_conditions;
                    if widgets::switch(ui, tokens, "Match all conditions", &mut all).clicked() {
                        editor.match_all_conditions = all;
                    }
                });
            }
            if editor.conditions.len() < MAX_AUTOMATION_CONDITIONS
                && widgets::button(ui, tokens, "+ Add condition", ButtonStyle::Ghost, false)
                    .clicked()
            {
                editor.conditions.push(ConditionDraft::new());
            }
            if let Some(index) = remove_condition.take() {
                if index < editor.conditions.len() {
                    editor.conditions.remove(index);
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
            let actions: Option<Vec<AutomationAction>> =
                editor.actions.iter().map(ActionDraft::build).collect();
            let conditions: Option<Vec<AutomationCondition>> = editor
                .conditions
                .iter()
                .map(ConditionDraft::build)
                .collect();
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
                TriggerKind::Updated => Some(AutomationTrigger::TaskUpdated),
                TriggerKind::AttachmentAdded => Some(AutomationTrigger::AttachmentAdded),
                TriggerKind::ChecklistCompleted => Some(AutomationTrigger::ChecklistCompleted),
                TriggerKind::TaskArchived => Some(AutomationTrigger::TaskArchived),
                TriggerKind::TaskRestored => Some(AutomationTrigger::TaskRestored),
                TriggerKind::Scheduled => editor
                    .trigger_minutes
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .filter(|minutes| (1..=525_600).contains(minutes))
                    .map(|minutes| AutomationTrigger::Schedule { minutes }),
                TriggerKind::DependencyResolved => Some(AutomationTrigger::DependencyResolved),
            };
            let (Some(trigger), Some(actions), Some(conditions)) = (trigger, actions, conditions)
            else {
                self.error = Some("Complete every action and condition".to_owned());
                self.editor = Some(editor);
                return;
            };
            let result = if let Some(id) = &editor.id {
                let first = actions
                    .first()
                    .cloned()
                    .unwrap_or(AutomationAction::AddComment {
                        body: String::new(),
                    });
                let mut automation =
                    Automation::new(id.clone(), editor.name.clone(), trigger.clone(), first);
                automation.actions = actions;
                automation.conditions = conditions;
                automation.match_all_conditions = editor.match_all_conditions;
                automation.id = id.clone();
                if let Some(existing) = engine.automation(id) {
                    automation.enabled = existing.enabled;
                }
                engine.execute(Command::UpdateAutomation { automation })
            } else {
                engine.execute(Command::AddAutomation {
                    name: editor.name.clone(),
                    trigger: trigger.clone(),
                    actions,
                    conditions,
                    match_all_conditions: editor.match_all_conditions,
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

/// Renders one action row: kind picker, value control, and optional remove.
#[allow(clippy::too_many_arguments)]
fn action_draft_ui(
    ui: &mut Ui,
    tokens: &Tokens,
    draft: &mut ActionDraft,
    index: usize,
    statuses: &[String],
    people: &[String],
    field_options: &[(String, String)],
    removable: bool,
    remove: &mut Option<usize>,
) {
    ui.horizontal(|ui| {
        ComboBox::from_id_salt(format!("automation-action-kind-{index}"))
            .selected_text(draft.kind.label())
            .width(170.0)
            .show_ui(ui, |ui| {
                for kind in ActionKind::ALL {
                    ui.selectable_value(&mut draft.kind, kind, kind.label());
                }
            })
            .response
            .widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::ComboBox,
                    true,
                    format!("Action type {index}"),
                )
            });
        if removable && widgets::button(ui, tokens, "Remove", ButtonStyle::Ghost, false).clicked() {
            *remove = Some(index);
        }
    });
    ui.add_space(SPACE_1);
    match draft.kind {
        ActionKind::SetStatus => {
            if draft.status.is_empty() {
                draft.status = statuses.first().cloned().unwrap_or_default();
            }
            ComboBox::from_id_salt(format!("automation-action-status-{index}"))
                .selected_text(if draft.status.is_empty() {
                    "Choose status"
                } else {
                    &draft.status
                })
                .width(220.0)
                .show_ui(ui, |ui| {
                    for status in statuses {
                        ui.selectable_value(&mut draft.status, status.clone(), status);
                    }
                });
        }
        ActionKind::SetPriority => {
            ComboBox::from_id_salt(format!("automation-action-priority-{index}"))
                .selected_text(draft.priority.label())
                .width(220.0)
                .show_ui(ui, |ui| {
                    for priority in Priority::ALL {
                        ui.selectable_value(&mut draft.priority, priority, priority.label());
                    }
                });
        }
        ActionKind::AddAssignee | ActionKind::RemoveAssignee | ActionKind::AddWatcher => {
            if draft.person.is_empty() {
                draft.person = people.first().cloned().unwrap_or_default();
            }
            ComboBox::from_id_salt(format!("automation-action-person-{index}"))
                .selected_text(if draft.person.is_empty() {
                    "Choose person"
                } else {
                    &draft.person
                })
                .width(220.0)
                .show_ui(ui, |ui| {
                    for person in people {
                        ui.selectable_value(&mut draft.person, person.clone(), person);
                    }
                });
        }
        ActionKind::AddTag | ActionKind::RemoveTag => {
            let tag = ui.add(
                TextEdit::singleline(&mut draft.tag)
                    .font(fonts::regular(13.0))
                    .hint_text("tag")
                    .margin(egui::Margin::symmetric(10, 8))
                    .desired_width(220.0)
                    .id_salt(format!("automation-action-tag-{index}")),
            );
            tag.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Tag"));
        }
        ActionKind::SetDueDate | ActionKind::SetStartDate => {
            days_input(
                ui,
                tokens,
                &mut draft.days,
                &format!("automation-action-days-{index}"),
            );
        }
        ActionKind::SetField => {
            field_picker(ui, draft, index, field_options, "automation-action-field");
            ui.add_space(SPACE_1);
            let value = ui.add(
                TextEdit::singleline(&mut draft.field_value)
                    .font(fonts::regular(13.0))
                    .hint_text("Value")
                    .margin(egui::Margin::symmetric(10, 8))
                    .desired_width(220.0)
                    .id_salt(format!("automation-action-field-value-{index}")),
            );
            value.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Field value")
            });
        }
        ActionKind::AddComment => {
            ui.add(
                TextEdit::multiline(&mut draft.comment)
                    .font(fonts::regular(13.0))
                    .hint_text("Comment to post")
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .margin(egui::Margin::symmetric(10, 8))
                    .id_salt(format!("automation-action-comment-{index}")),
            );
        }
        ActionKind::DelayMinutes => {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Wait")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
                let input = ui.add(
                    TextEdit::singleline(&mut draft.minutes)
                        .font(fonts::regular(13.0))
                        .desired_width(70.0)
                        .margin(egui::Margin::symmetric(8, 6))
                        .id_salt(format!("automation-action-minutes-{index}")),
                );
                input.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Delay minutes")
                });
                ui.label(
                    RichText::new("minutes, then continue")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
            });
        }
    }
}

/// Renders one condition row: kind picker, value control, and remove.
#[allow(clippy::too_many_arguments)]
fn condition_draft_ui(
    ui: &mut Ui,
    tokens: &Tokens,
    draft: &mut ConditionDraft,
    index: usize,
    statuses: &[String],
    people: &[String],
    field_options: &[(String, String)],
    remove: &mut Option<usize>,
) {
    ui.horizontal(|ui| {
        ComboBox::from_id_salt(format!("automation-condition-kind-{index}"))
            .selected_text(draft.kind.label())
            .width(190.0)
            .show_ui(ui, |ui| {
                for kind in ConditionKind::ALL {
                    ui.selectable_value(&mut draft.kind, kind, kind.label());
                }
            });
        if widgets::button(ui, tokens, "Remove", ButtonStyle::Ghost, false).clicked() {
            *remove = Some(index);
        }
    });
    ui.add_space(SPACE_1);
    match draft.kind {
        ConditionKind::StatusIs => {
            if draft.status.is_empty() {
                draft.status = statuses.first().cloned().unwrap_or_default();
            }
            ComboBox::from_id_salt(format!("automation-condition-status-{index}"))
                .selected_text(if draft.status.is_empty() {
                    "Choose status"
                } else {
                    &draft.status
                })
                .width(220.0)
                .show_ui(ui, |ui| {
                    for status in statuses {
                        ui.selectable_value(&mut draft.status, status.clone(), status);
                    }
                });
        }
        ConditionKind::StatusGroupIs => {
            ComboBox::from_id_salt(format!("automation-condition-group-{index}"))
                .selected_text(draft.group.label())
                .width(220.0)
                .show_ui(ui, |ui| {
                    for group in Status::ALL {
                        ui.selectable_value(&mut draft.group, group, group.label());
                    }
                });
        }
        ConditionKind::PriorityIs => {
            ComboBox::from_id_salt(format!("automation-condition-priority-{index}"))
                .selected_text(draft.priority.label())
                .width(220.0)
                .show_ui(ui, |ui| {
                    for priority in Priority::ALL {
                        ui.selectable_value(&mut draft.priority, priority, priority.label());
                    }
                });
        }
        ConditionKind::AssigneeIncludes | ConditionKind::CreatorIs => {
            if draft.person.is_empty() {
                draft.person = people.first().cloned().unwrap_or_default();
            }
            ComboBox::from_id_salt(format!("automation-condition-person-{index}"))
                .selected_text(if draft.person.is_empty() {
                    "Choose person"
                } else {
                    &draft.person
                })
                .width(220.0)
                .show_ui(ui, |ui| {
                    for person in people {
                        ui.selectable_value(&mut draft.person, person.clone(), person);
                    }
                });
        }
        ConditionKind::TagIncludes => {
            let tag = ui.add(
                TextEdit::singleline(&mut draft.tag)
                    .font(fonts::regular(13.0))
                    .hint_text("tag")
                    .margin(egui::Margin::symmetric(10, 8))
                    .desired_width(220.0)
                    .id_salt(format!("automation-condition-tag-{index}")),
            );
            tag.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Tag"));
        }
        ConditionKind::TaskTypeIs => {
            let task_type = ui.add(
                TextEdit::singleline(&mut draft.task_type)
                    .font(fonts::regular(13.0))
                    .hint_text("task type id")
                    .margin(egui::Margin::symmetric(10, 8))
                    .desired_width(220.0)
                    .id_salt(format!("automation-condition-type-{index}")),
            );
            task_type.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Task type")
            });
        }
        ConditionKind::DueWithinDays => {
            days_input(
                ui,
                tokens,
                &mut draft.days,
                &format!("automation-condition-days-{index}"),
            );
        }
        ConditionKind::FieldEquals
        | ConditionKind::FieldNotEquals
        | ConditionKind::FieldContains
        | ConditionKind::FieldIsEmpty
        | ConditionKind::FieldIsNotEmpty => {
            field_picker(
                ui,
                draft,
                index,
                field_options,
                "automation-condition-field",
            );
            if draft.kind.needs_value() {
                ui.add_space(SPACE_1);
                let value = ui.add(
                    TextEdit::singleline(&mut draft.value)
                        .font(fonts::regular(13.0))
                        .hint_text("Value")
                        .margin(egui::Margin::symmetric(10, 8))
                        .desired_width(220.0)
                        .id_salt(format!("automation-condition-value-{index}")),
                );
                value.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Field value")
                });
            }
        }
    }
}

fn days_input(ui: &mut Ui, tokens: &Tokens, days: &mut String, salt: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("In")
                .font(fonts::regular(12.0))
                .color(tokens.text_muted),
        );
        let input = ui.add(
            TextEdit::singleline(days)
                .font(fonts::regular(13.0))
                .desired_width(60.0)
                .margin(egui::Margin::symmetric(8, 6))
                .id_salt(salt.to_owned()),
        );
        input.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Days from today")
        });
        ui.label(
            RichText::new("days")
                .font(fonts::regular(12.0))
                .color(tokens.text_muted),
        );
    });
}

/// Field picker shared by SetField actions and field conditions. The draft
/// stores the field id in whichever struct field the caller passes through
/// the `field` slot accessor below.
fn field_picker<T>(
    ui: &mut Ui,
    target: &mut T,
    index: usize,
    field_options: &[(String, String)],
    salt_prefix: &str,
) where
    T: FieldDraft,
{
    let current = target.field_value().clone();
    let label = field_options
        .iter()
        .find(|(id, _)| *id == current)
        .map_or_else(|| "Choose field".to_owned(), |(_, name)| name.clone());
    ComboBox::from_id_salt(format!("{salt_prefix}-{index}"))
        .selected_text(label)
        .width(220.0)
        .show_ui(ui, |ui| {
            for (id, name) in field_options {
                if ui.selectable_label(current == *id, name).clicked() {
                    target.set_field_value(id.clone());
                }
            }
        });
}

trait FieldDraft {
    fn field_value(&self) -> &String;
    fn set_field_value(&mut self, value: String);
}

impl FieldDraft for ActionDraft {
    fn field_value(&self) -> &String {
        &self.field
    }
    fn set_field_value(&mut self, value: String) {
        self.field = value;
    }
}

impl FieldDraft for ConditionDraft {
    fn field_value(&self) -> &String {
        &self.field
    }
    fn set_field_value(&mut self, value: String) {
        self.field = value;
    }
}

enum PageAction {
    Edit(String),
    Duplicate(String),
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
