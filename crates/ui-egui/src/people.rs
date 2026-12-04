//! The local People directory.
//!
//! Tasks keep storing assignee names in Markdown. This page manages the
//! workspace registry that supplies stable colours, titles, and contact data.

use egui::{
    Align2, Color32, CornerRadius, Frame, Id, Margin, Modal, RichText, Stroke, TextEdit, Ui,
};
use maham_engine::{Command, Engine, Person, Task};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_SM, RADIUS_XL, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const PERSON_COLORS: [&str; 12] = [
    "#7B68EE", "#4A9EFF", "#2ECC71", "#F5B700", "#FF7A45", "#E5484D", "#B36BFF", "#00C2A8",
    "#FF66C4", "#7C828D", "#26A4FF", "#A8D600",
];

#[derive(Debug, Clone)]
struct PersonEditor {
    id: Option<String>,
    name: String,
    title: String,
    email: String,
    color: String,
    focus: bool,
}

impl PersonEditor {
    fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            title: String::new(),
            email: String::new(),
            color: PERSON_COLORS[0].to_owned(),
            focus: true,
        }
    }

    fn edit(person: &Person) -> Self {
        Self {
            id: Some(person.id.clone()),
            name: person.name.clone(),
            title: person.title.clone(),
            email: person.email.clone(),
            color: person.color.clone(),
            focus: true,
        }
    }
}

#[derive(Debug, Default)]
pub struct PeoplePage {
    editor: Option<PersonEditor>,
    delete: Option<String>,
    error: Option<String>,
}

enum Action {
    Add,
    Edit(String),
    Save,
    Cancel,
    ConfirmDelete,
    CancelDelete,
}

impl PeoplePage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        tasks: &[Task],
        toast: &mut ToastState,
    ) {
        let mut action = None;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("People")
                        .font(fonts::semibold(20.0))
                        .color(tokens.text),
                );
                ui.label(
                    RichText::new("Local teammates used by assignees and workload.")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, tokens, "Add person", ButtonStyle::Primary, false).clicked()
                {
                    action = Some(Action::Add);
                }
            });
        });
        ui.add_space(SPACE_4);

        if let Some(id) = &self.delete {
            if let Some(person) = engine
                .people()
                .iter()
                .find(|person| &person.id == id)
                .cloned()
            {
                Frame::NONE
                    .fill(tokens.danger_soft)
                    .stroke(Stroke::new(1.0, tokens.danger_border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("Remove {}?", person.name))
                                .font(fonts::semibold(12.5))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new("Their assignments will be cleared from every task.")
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
                            if widgets::button(ui, tokens, "Remove", ButtonStyle::Danger, false)
                                .clicked()
                            {
                                action = Some(Action::ConfirmDelete);
                            }
                        });
                    });
                ui.add_space(SPACE_3);
            }
        }

        let people = engine.people().to_vec();
        if people.is_empty() {
            ui.label(
                RichText::new("No people yet.")
                    .font(fonts::regular(12.0))
                    .color(tokens.text_faint),
            );
            return;
        }

        let mut delete_confirm = self.delete.clone();
        egui::ScrollArea::vertical()
            .id_salt("people-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = SPACE_2;
                for person in &people {
                    let count = tasks
                        .iter()
                        .filter(|task| {
                            task.assignees
                                .iter()
                                .any(|name| name.eq_ignore_ascii_case(&person.name))
                        })
                        .count();
                    let width = ui.available_width();
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(width, 58.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.card);
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(RADIUS_SM),
                        Stroke::new(1.0, tokens.border),
                        egui::StrokeKind::Inside,
                    );
                    let color = crate::theme::parse_color(&person.color).unwrap_or(tokens.accent);
                    let avatar = egui::pos2(rect.left() + 28.0, rect.center().y);
                    ui.painter().circle_filled(avatar, 16.0, color);
                    ui.painter().text(
                        avatar,
                        Align2::CENTER_CENTER,
                        person_initials(&person.name),
                        fonts::semibold(11.0),
                        Color32::WHITE,
                    );
                    let mut detail = person.title.clone();
                    if !person.email.is_empty() {
                        if !detail.is_empty() {
                            detail.push_str(" · ");
                        }
                        detail.push_str(&person.email);
                    }
                    ui.painter().text(
                        egui::pos2(rect.left() + 54.0, rect.top() + 21.0),
                        Align2::LEFT_CENTER,
                        &person.name,
                        fonts::medium(13.0),
                        tokens.text,
                    );
                    if !detail.is_empty() {
                        ui.painter().text(
                            egui::pos2(rect.left() + 54.0, rect.top() + 39.0),
                            Align2::LEFT_CENTER,
                            detail,
                            fonts::regular(11.0),
                            tokens.text_muted,
                        );
                    }
                    ui.painter().text(
                        egui::pos2(rect.right() - 92.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        if count == 1 {
                            "1 task".to_owned()
                        } else {
                            format!("{count} tasks")
                        },
                        fonts::regular(11.0),
                        tokens.text_faint,
                    );

                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink2(egui::vec2(8.0, 8.0)))
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    child.spacing_mut().item_spacing.x = 4.0;
                    let can_delete = people.len() > 1;
                    child.add_enabled_ui(can_delete, |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            tokens,
                            Icon::Trash,
                            &format!("Delete {}", person.name),
                            false,
                            28.0,
                        )
                        .clicked()
                        {
                            delete_confirm = Some(person.id.clone());
                        }
                    });
                    if widgets::icon_button_sized(
                        &mut child,
                        tokens,
                        Icon::Pencil,
                        &format!("Edit {}", person.name),
                        false,
                        28.0,
                    )
                    .clicked()
                    {
                        action = Some(Action::Edit(person.id.clone()));
                    }
                }
            });
        self.delete = delete_confirm;

        if let Some(editor) = self.editor.as_mut() {
            let modal = Modal::new(Id::unique("person-editor"))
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
                    Modal::default_area(Id::unique("person-editor"))
                        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
                );
            modal.show(ui.ctx(), |ui| {
                ui.set_width(420.0);
                ui.label(
                    RichText::new(if editor.id.is_some() {
                        "Edit person"
                    } else {
                        "Add person"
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
                let response = ui.add(
                    TextEdit::singleline(&mut editor.name)
                        .font(fonts::regular(13.0))
                        .hint_text("Full name")
                        .margin(Margin::symmetric(10, 8))
                        .desired_width(f32::INFINITY)
                        .id_salt("person-name"),
                );
                if editor.focus {
                    response.request_focus();
                    editor.focus = false;
                }
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new("Title")
                        .font(fonts::medium(11.0))
                        .color(tokens.text_muted),
                );
                ui.add(
                    TextEdit::singleline(&mut editor.title)
                        .font(fonts::regular(13.0))
                        .hint_text("Role or title")
                        .margin(Margin::symmetric(10, 8))
                        .desired_width(f32::INFINITY)
                        .id_salt("person-title"),
                );
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new("Email")
                        .font(fonts::medium(11.0))
                        .color(tokens.text_muted),
                );
                ui.add(
                    TextEdit::singleline(&mut editor.email)
                        .font(fonts::regular(13.0))
                        .hint_text("name@example.com")
                        .margin(Margin::symmetric(10, 8))
                        .desired_width(f32::INFINITY)
                        .id_salt("person-email"),
                );
                ui.add_space(SPACE_3);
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
                            let Some(hex) = PERSON_COLORS.get(index) else {
                                continue;
                            };
                            let color = crate::theme::parse_color(hex).unwrap_or(tokens.accent);
                            let (rect, swatch) = ui
                                .allocate_exact_size(egui::vec2(30.0, 26.0), egui::Sense::click());
                            swatch.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    format!("Colour {hex}"),
                                )
                            });
                            if *hex == editor.color {
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(RADIUS_SM),
                                    Stroke::new(2.0, tokens.text),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            ui.painter().rect_filled(
                                rect.shrink(5.0),
                                CornerRadius::same(3),
                                color,
                            );
                            if swatch.clicked() {
                                editor.color = (*hex).to_owned();
                            }
                        }
                    });
                    ui.add_space(SPACE_1);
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
                        action = Some(Action::Save);
                    }
                    if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        action = Some(Action::Cancel);
                    }
                });
            });
        }

        match action {
            Some(Action::Add) => {
                self.error = None;
                self.editor = Some(PersonEditor::new());
            }
            Some(Action::Edit(id)) => {
                if let Some(person) = engine.people().iter().find(|person| person.id == id) {
                    self.error = None;
                    self.editor = Some(PersonEditor::edit(person));
                }
            }
            Some(Action::Cancel) => {
                self.editor = None;
                self.error = None;
            }
            Some(Action::Save) => {
                if let Some(editor) = self.editor.clone() {
                    let result = match &editor.id {
                        Some(id) => engine.execute(Command::UpdatePerson {
                            id: id.clone(),
                            name: editor.name.clone(),
                            email: editor.email.clone(),
                            title: editor.title.clone(),
                            color: editor.color.clone(),
                        }),
                        None => engine.execute(Command::AddPerson {
                            name: editor.name.clone(),
                            email: editor.email.clone(),
                            title: editor.title.clone(),
                            color: editor.color.clone(),
                        }),
                    };
                    match result {
                        Ok(outcome) => {
                            self.editor = None;
                            self.error = None;
                            if let Some(notice) = outcome.notice {
                                toast.success(notice);
                            }
                        }
                        Err(err) => self.error = Some(err.to_string()),
                    }
                }
            }
            Some(Action::ConfirmDelete) => {
                if let Some(id) = self.delete.take() {
                    match engine.execute(Command::DeletePerson { id }) {
                        Ok(_) => {
                            self.error = None;
                            toast.success("Person removed");
                        }
                        Err(err) => self.error = Some(err.to_string()),
                    }
                }
            }
            Some(Action::CancelDelete) => {
                self.delete = None;
            }
            None => {}
        }
    }
}

fn person_initials(name: &str) -> String {
    let mut parts = name.split_whitespace();
    let first = parts.next().unwrap_or("");
    let last = parts.last().unwrap_or("");
    let mut initials = String::new();
    if let Some(ch) = first.chars().next() {
        initials.push(ch.to_ascii_uppercase());
    }
    if !last.is_empty() && last != first {
        if let Some(ch) = last.chars().next() {
            initials.push(ch.to_ascii_uppercase());
        }
    }
    if initials.is_empty() {
        "?".to_owned()
    } else {
        initials
    }
}
