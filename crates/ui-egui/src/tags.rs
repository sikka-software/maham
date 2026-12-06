//! Workspace tag manager.
//!
//! Tags are plain strings on each task, so the manager edits every task that
//! uses a tag and then rewrites the affected Markdown files. Renaming onto an
//! existing spelling merges the two tags instead of creating a duplicate.

use egui::{Align2, CornerRadius, Frame, Id, Margin, Modal, RichText, Stroke, TextEdit, Ui};
use maham_engine::{Command, Engine};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_SM, RADIUS_XL, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon};

#[derive(Debug, Clone)]
struct TagEditor {
    from: String,
    name: String,
    focus: bool,
}

impl TagEditor {
    fn new(tag: &str) -> Self {
        Self {
            from: tag.to_owned(),
            name: tag.to_owned(),
            focus: true,
        }
    }
}

#[derive(Debug, Default)]
pub struct TagManager {
    open: bool,
    editor: Option<TagEditor>,
    confirm_delete: Option<String>,
    error: Option<String>,
}

enum Action {
    Edit(String),
    Save,
    CancelEditor,
    RequestDelete(String),
    ConfirmDelete,
    CancelDelete,
    Close,
}

impl TagManager {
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

        let tags = engine.tag_usage();
        let delete_target = self
            .confirm_delete
            .as_ref()
            .and_then(|name| tags.iter().find(|(tag, _)| tag == name))
            .cloned();
        let mut action = None;
        let modal = Modal::new(Id::unique("tag-manager"))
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
                Modal::default_area(Id::unique("tag-manager"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );

        modal.show(ctx, |ui| {
            ui.set_width(520.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Tags")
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
                    "Tags are stored on each task. Renaming updates every task and saved filter that uses the name.",
                )
                .font(fonts::regular(12.0))
                .color(tokens.text_muted),
            );
            ui.add_space(SPACE_3);

            egui::ScrollArea::vertical()
                .id_salt("tag-manager-list")
                .max_height(300.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if tags.is_empty() {
                        ui.label(
                            RichText::new(
                                "No tags yet. Add a tag from a task's Tags field, then come back to rename, merge, or delete it.",
                            )
                            .font(fonts::regular(11.5))
                            .color(tokens.text_faint),
                        );
                        return;
                    }
                    for (tag, count) in &tags {
                        let row = tag_row(ui, tokens, tag, *count);
                        if row.edit {
                            action = Some(Action::Edit(tag.clone()));
                        }
                        if row.delete {
                            action = Some(Action::RequestDelete(tag.clone()));
                        }
                        ui.add_space(SPACE_1);
                    }
                });

            if let Some((name, count)) = &delete_target {
                ui.add_space(SPACE_3);
                Frame::NONE
                    .fill(tokens.danger_soft)
                    .stroke(Stroke::new(1.0, tokens.danger_border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("Delete #{name}?"))
                                .font(fonts::semibold(12.0))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new(match count {
                                0 => "No tasks use this tag.".to_owned(),
                                1 => "1 task will lose this tag.".to_owned(),
                                count => format!("{count} tasks will lose this tag."),
                            })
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
                            if widgets::button(ui, tokens, "Delete tag", ButtonStyle::Danger, false)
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
                if let Some(editor) = self.editor.as_mut() {
                    editor_form(ui, tokens, editor, &tags, &mut action);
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
            Some(Action::Edit(tag)) => {
                self.error = None;
                self.confirm_delete = None;
                self.editor = Some(TagEditor::new(&tag));
            }
            Some(Action::CancelEditor) => {
                self.editor = None;
                self.error = None;
            }
            Some(Action::Save) => {
                if let Some(editor) = self.editor.clone() {
                    let candidate = normalize_tag_input(&editor.name);
                    let target = tags
                        .iter()
                        .find(|(tag, _)| {
                            tag.eq_ignore_ascii_case(&candidate)
                                && tag.as_str() != editor.from.as_str()
                        })
                        .map(|(tag, _)| tag.clone());
                    let result = match target {
                        Some(target) => engine.execute(Command::MergeTags {
                            from: editor.from.clone(),
                            into: target,
                        }),
                        None => engine.execute(Command::RenameTag {
                            from: editor.from.clone(),
                            to: candidate,
                        }),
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
            Some(Action::RequestDelete(tag)) => {
                self.editor = None;
                self.confirm_delete = Some(tag);
                self.error = None;
            }
            Some(Action::CancelDelete) => {
                self.confirm_delete = None;
            }
            Some(Action::ConfirmDelete) => {
                if let Some(tag) = self.confirm_delete.take() {
                    match engine.execute(Command::DeleteTag { tag }) {
                        Ok(_) => {
                            self.editor = None;
                            self.error = None;
                        }
                        Err(err) => self.error = Some(err.to_string()),
                    }
                }
            }
            None => {}
        }
    }
}

struct RowAction {
    edit: bool,
    delete: bool,
}

fn tag_row(ui: &mut Ui, tokens: &Tokens, tag: &str, count: usize) -> RowAction {
    let mut action = RowAction {
        edit: false,
        delete: false,
    };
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
            .max_rect(rect.shrink2(egui::vec2(8.0, 7.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 7.0;

    let (icon_rect, _) = child.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
    child.painter().rect_filled(
        icon_rect,
        CornerRadius::same(6),
        Tokens::with_alpha(tokens.accent, 30),
    );
    widgets::paint_icon(
        child.painter(),
        icon_rect.shrink(5.0),
        Icon::Tag,
        tokens.accent,
        tokens.panel_alt,
    );
    child.label(
        RichText::new(format!("#{tag}"))
            .font(fonts::medium(13.0))
            .color(tokens.text),
    );

    child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if widgets::icon_button_sized(
            ui,
            tokens,
            Icon::Trash,
            &format!("Delete {tag}"),
            false,
            24.0,
        )
        .clicked()
        {
            action.delete = true;
        }
        if widgets::icon_button_sized(
            ui,
            tokens,
            Icon::Pencil,
            &format!("Edit {tag}"),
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

fn editor_form(
    ui: &mut Ui,
    tokens: &Tokens,
    editor: &mut TagEditor,
    tags: &[(String, usize)],
    action: &mut Option<Action>,
) {
    ui.label(
        RichText::new(format!("Rename #{}", editor.from))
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
                .hint_text("Tag name")
                .margin(Margin::symmetric(10, 8))
                .desired_width(f32::INFINITY)
                .id_salt("tag-manager-name"),
        )
        .accessible_name("Tag name");
    if editor.focus {
        response.request_focus();
        editor.focus = false;
    }

    let candidate = normalize_tag_input(&editor.name);
    let valid = tag_name_valid(&candidate);
    let unchanged = candidate == editor.from;
    let target = tags
        .iter()
        .find(|(tag, _)| {
            tag.eq_ignore_ascii_case(&candidate) && tag.as_str() != editor.from.as_str()
        })
        .map(|(tag, _)| tag.clone());
    ui.add_space(SPACE_1);
    if !valid {
        ui.label(
            RichText::new("Tags cannot be empty or contain spaces or commas.")
                .font(fonts::regular(10.5))
                .color(tokens.danger),
        );
    } else if let Some(target) = &target {
        ui.label(
            RichText::new(format!(
                "#{} already exists. Saving will merge this tag into it.",
                target
            ))
            .font(fonts::regular(10.5))
            .color(tokens.text_faint),
        );
    }
    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        ui.add_enabled_ui(valid && !unchanged, |ui| {
            let label = if target.is_some() {
                "Merge tag"
            } else {
                "Save tag"
            };
            if widgets::button(ui, tokens, label, ButtonStyle::Primary, false).clicked() {
                *action = Some(Action::Save);
            }
        });
        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
            *action = Some(Action::CancelEditor);
        }
    });
}

fn normalize_tag_input(raw: &str) -> String {
    raw.trim().trim_start_matches('#').trim().to_owned()
}

fn tag_name_valid(tag: &str) -> bool {
    !tag.is_empty() && !tag.chars().any(char::is_whitespace) && !tag.contains(',')
}
