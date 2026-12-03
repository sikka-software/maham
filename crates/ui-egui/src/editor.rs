//! The right-hand inspector / Markdown editor.

use std::collections::BTreeMap;
use std::time::Duration;

use web_time::Instant;

use chrono::{DateTime, Datelike, Local, NaiveDate, Utc};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense,
    Stroke, StrokeKind, TextEdit, Ui, UiBuilder,
};
use maham_engine::{
    list_name, list_space, Checklist, ChecklistItem, Command, Engine, FieldDef, FieldKind,
    FieldValue, Priority, Status, Task, TaskPatch,
};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const AUTOSAVE_DELAY: Duration = Duration::from_millis(650);

#[derive(Default)]
pub struct EditorState {
    task_key: Option<String>,
    title: String,
    body: String,
    tags: Vec<String>,
    assignees: Vec<String>,
    checklists: Vec<Checklist>,
    due_text: String,
    tag_input: String,
    assignee_input: String,
    subtask_input: String,
    checklist_inputs: BTreeMap<String, String>,
    dirty: bool,
    last_edit: Option<Instant>,
    confirm_delete: bool,
    due_invalid: bool,
    title_error: bool,
    base: Option<Task>,
    field_drafts: BTreeMap<String, String>,
    comment_draft: String,
    tab: EditorTab,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum EditorTab {
    #[default]
    Properties,
    Comments,
}

impl EditorState {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn load(&mut self, task: &Task) {
        self.task_key = Some(task.key());
        self.title = task.title.clone();
        self.body = task.body.clone();
        self.tags = task.tags.clone();
        self.assignees = task.assignees.clone();
        self.checklists = task.checklists.clone();
        self.due_text = task
            .due_date
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        self.tag_input.clear();
        self.assignee_input.clear();
        self.subtask_input.clear();
        self.checklist_inputs.clear();
        self.dirty = false;
        self.last_edit = None;
        self.confirm_delete = false;
        self.due_invalid = false;
        self.title_error = false;
        self.base = Some(task.clone());
        self.field_drafts = task
            .fields
            .iter()
            .map(|(id, value)| (id.clone(), field_value_text(value)))
            .collect();
        self.comment_draft.clear();
    }

    /// Keeps the inspector in step with engine selection and external edits.
    pub fn sync(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let selected_key = engine.selected_key().map(str::to_owned);
        if self.task_key != selected_key {
            // Save whatever was being edited before swapping documents.
            self.flush(engine, toast);
            match engine.selected_task().cloned() {
                Some(task) => self.load(&task),
                None => self.clear(),
            }
            return;
        }

        match engine.selected_task().cloned() {
            Some(task) => {
                if !self.dirty && self.base.as_ref() != Some(&task) {
                    self.load(&task);
                }
            }
            None if self.task_key.is_some() => self.clear(),
            None => {}
        }
    }

    /// Called after user input; schedules a debounced save.
    pub fn mark_edited(&mut self) {
        self.dirty = true;
        self.last_edit = Some(Instant::now());
        self.title_error = self.title.trim().is_empty();
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn maybe_autosave(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        if !self.dirty {
            return;
        }
        if self.task_key.is_none() {
            return;
        }
        if self.title.trim().is_empty() {
            self.title_error = true;
            return;
        }
        let Some(last_edit) = self.last_edit else {
            return;
        };
        if last_edit.elapsed() < AUTOSAVE_DELAY {
            return;
        }
        self.save_title_and_body(engine, toast);
    }

    /// Immediately writes pending title/body changes (selection changes and
    /// Ctrl/Cmd+S). Uses the previous title if the field was temporarily empty.
    pub fn flush(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        if !self.dirty || self.task_key.is_none() {
            return;
        }
        if self.title.trim().is_empty() {
            if let Some(base) = &self.base {
                self.title = base.title.clone();
                self.title_error = false;
            }
        }
        if self.title.trim().is_empty() {
            return;
        }
        self.save_title_and_body(engine, toast);
    }

    fn save_title_and_body(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let patch = TaskPatch {
            title: Some(self.title.trim().to_owned()),
            body: Some(self.body.clone()),
            ..Default::default()
        };
        match engine.execute(Command::UpdateTask {
            key: key.clone(),
            patch,
        }) {
            Ok(_) => {
                self.dirty = false;
                self.last_edit = None;
                self.title_error = false;
                if let Some(task) = engine.task(&key) {
                    self.base = Some(task.clone());
                    self.title = task.title.clone();
                }
            }
            Err(err) => {
                toast.error(format!("Could not save task: {err}"));
                // Stop retrying until the next edit.
                self.last_edit = None;
            }
        }
    }

    fn dispatch_meta_patch(
        &mut self,
        engine: &mut Engine,
        toast: &mut ToastState,
        patch: TaskPatch,
    ) -> bool {
        let Some(key) = self.task_key.clone() else {
            return false;
        };
        match engine.execute(Command::UpdateTask {
            key: key.clone(),
            patch,
        }) {
            Ok(_) => {
                if let Some(task) = engine.task(&key) {
                    self.base = Some(task.clone());
                    self.tags = task.tags.clone();
                    self.assignees = task.assignees.clone();
                    self.checklists = task.checklists.clone();
                }
                true
            }
            Err(err) => {
                toast.error(format!("Could not update task: {err}"));
                false
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(task) = engine.selected_task().cloned() else {
            widgets::empty_inspector(ui, tokens);
            return;
        };
        if self.task_key.as_deref() != Some(task.key().as_str()) {
            self.load(&task);
        }

        if self.tab == EditorTab::Properties && self.confirm_delete {
            egui::Panel::bottom("inspector-delete-confirm")
                .resizable(false)
                .frame(
                    Frame::NONE
                        .fill(tokens.panel)
                        .inner_margin(Margin::symmetric(0, 8)),
                )
                .show(ui, |ui| {
                    let rect = ui.available_rect_before_wrap();
                    ui.painter()
                        .hline(rect.x_range(), rect.top(), Stroke::new(1.0, tokens.border));
                    ui.add_space(SPACE_2);
                    self.show_delete_confirm(ui, tokens, engine, toast);
                });
        }

        self.show_header(ui, tokens, engine, toast, &task);
        ui.add_space(4.0);

        ui.horizontal_top(|ui| {
            // Reserve the rail exactly. Letting the rail's 28 px buttons
            // overflow a narrower remainder made the resizable panel request
            // a few extra pixels every pass, so it crept wider on each frame.
            ui.spacing_mut().item_spacing.x = 0.0;
            let rail_width = 36.0;
            let rail_gap = 9.0;
            let rail_pad = 2.0;
            let body_pad = match self.tab {
                EditorTab::Properties => 42.0,
                EditorTab::Comments => 17.0,
            };
            let content_width =
                (ui.available_width() - rail_width - rail_gap - rail_pad - body_pad - 1.0)
                    .max(220.0);
            ui.add_space(body_pad);
            ui.allocate_ui_with_layout(
                vec2(content_width, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| match self.tab {
                    EditorTab::Properties => {
                        self.show_properties_tab(ui, tokens, engine, toast, &task)
                    }
                    EditorTab::Comments => self.show_comments_tab(ui, tokens, engine, toast, &task),
                },
            );
            ui.add_space(rail_gap);
            ui.allocate_ui_with_layout(
                vec2(rail_width, ui.available_height()),
                Layout::top_down(Align::Center),
                |ui| {
                    self.show_tools_rail(ui, tokens, toast);
                },
            );
            ui.add_space(rail_pad);
        });
    }

    fn show_properties_tab(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        task: &Task,
    ) {
        egui::ScrollArea::vertical()
            .id_salt("inspector-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(18.0);
                self.show_task_meta(ui, tokens, task);
                ui.add_space(12.0);
                self.show_title(ui, tokens);

                ui.add_space(16.0);
                self.show_status(ui, tokens, engine, toast);
                self.show_assignees(ui, tokens, engine, toast);
                self.show_due_date(ui, tokens, engine, toast);
                self.show_priority(ui, tokens, engine, toast);
                self.show_tags(ui, tokens, engine, toast);

                ui.add_space(SPACE_4);
                widgets::divider(ui, tokens);

                self.show_notes(ui, tokens);
                self.show_custom_fields(ui, tokens, engine, toast);
                self.show_dependencies(ui, tokens, engine, toast);
                self.show_subtasks(ui, tokens, engine, toast);
                self.show_checklists(ui, tokens, engine, toast);
                ui.add_space(SPACE_3);
            });
    }

    fn show_comments_tab(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        task: &Task,
    ) {
        let key = task.key();
        egui::Panel::bottom("comments-composer")
            .exact_size(174.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin {
                left: 0,
                right: 17,
                top: 0,
                bottom: 0,
            }))
            .show(ui, |ui| {
                self.show_comment_composer(ui, tokens, engine, toast, &key);
            });

        let width = ui.available_width();
        let (header, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let header_top = header.top() + 5.0;
        let comments =
            ui.painter()
                .layout_no_wrap("Comments".to_owned(), fonts::semibold(14.0), tokens.text);
        ui.painter().galley(
            pos2(header.left(), header_top),
            comments.clone(),
            tokens.text,
        );
        ui.painter().text(
            pos2(header.left() + comments.size().x + 8.0, header_top + 1.0),
            Align2::LEFT_TOP,
            format!(
                "Created {}",
                task.created_at.with_timezone(&Local).format("%-d %b %Y")
            ),
            fonts::regular(11.0),
            tokens.text_faint,
        );
        let count = task.comments.len();
        let icon_y = header.top() + 13.0;
        let search = comment_header_icon(
            ui,
            tokens,
            pos2(header.right() - 93.5, icon_y),
            Icon::Search,
            tokens.text_muted,
            "Search comments",
        );
        if search.clicked() {
            toast.info("Comment search isn't part of Maham yet");
        }
        let bell_color = if count > 0 {
            tokens.accent
        } else {
            tokens.text_muted
        };
        let bell = comment_header_icon(
            ui,
            tokens,
            pos2(header.right() - 66.5, icon_y),
            Icon::Bell,
            bell_color,
            "Comment notifications",
        );
        if bell.clicked() {
            toast.info("Comment notifications aren't part of Maham yet");
        }
        ui.painter().text(
            pos2(header.right() - 50.0, icon_y),
            Align2::CENTER_CENTER,
            count.to_string(),
            fonts::medium(12.0),
            if count > 0 {
                tokens.accent
            } else {
                tokens.text_faint
            },
        );
        let filter = comment_header_icon(
            ui,
            tokens,
            pos2(header.right() - 25.5, icon_y),
            Icon::Sliders,
            tokens.text_muted,
            "Filter comments",
        );
        if filter.clicked() {
            toast.info("Comment filters aren't part of Maham yet");
        }
        ui.painter().hline(
            (header.left() - 17.0)..=header.right(),
            header.bottom(),
            Stroke::new(1.0, tokens.border),
        );
        ui.add_space(6.0);

        let comments = self
            .base
            .as_ref()
            .map(|task| task.comments.clone())
            .unwrap_or_default();
        let mut remove: Option<String> = None;
        let activity_height = 98.0;
        let feed_height = (ui.available_height() - activity_height).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("comments-scroll")
            .max_height(feed_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for comment in &comments {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let (avatar, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                        ui.painter()
                            .circle_filled(avatar.center(), 12.0, tokens.accent);
                        ui.painter().text(
                            avatar.center(),
                            Align2::CENTER_CENTER,
                            comment
                                .author
                                .chars()
                                .next()
                                .unwrap_or('Y')
                                .to_uppercase()
                                .to_string(),
                            fonts::semibold(10.0),
                            tokens.on_accent,
                        );
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.label(
                                    RichText::new(&comment.author)
                                        .font(fonts::semibold(12.0))
                                        .color(tokens.text),
                                );
                                ui.label(
                                    RichText::new(relative_time(comment.created_at))
                                        .font(fonts::regular(10.5))
                                        .color(tokens.text_faint),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::icon_button(
                                        ui,
                                        tokens,
                                        Icon::Close,
                                        "Delete comment",
                                        false,
                                    )
                                    .clicked()
                                    {
                                        remove = Some(comment.id.clone());
                                    }
                                });
                            });
                            ui.label(
                                RichText::new(&comment.body)
                                    .font(fonts::regular(12.5))
                                    .color(tokens.text_muted),
                            );
                        });
                    });
                    ui.add_space(10.0);
                }
            });

        // Latest activity block, pinned above the composer like ClickUp.
        let block = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 90.0));
        let line_left = block.left() - 17.0;
        let activity_left = block.left() + 11.0;
        let activity_right = block.left() + block.width() - 17.0;
        let line_y = block.top() + 14.0;
        ui.painter().hline(
            line_left..=activity_right,
            line_y,
            Stroke::new(1.0, tokens.border),
        );
        let created = task.created_at.with_timezone(&Local);
        let date_label = long_date(created.date_naive());
        let chip_galley =
            ui.painter()
                .layout_no_wrap(date_label, fonts::semibold(11.5), tokens.text);
        let chip = Rect::from_center_size(
            pos2((line_left + activity_right) / 2.0, line_y),
            vec2(chip_galley.size().x + 34.0, 19.0),
        );
        ui.painter().rect(
            chip,
            CornerRadius::same(10),
            tokens.bg,
            Stroke::new(1.0, tokens.border),
            StrokeKind::Inside,
        );
        ui.painter().galley(
            pos2(
                chip.left() + 11.0,
                chip.center().y - chip_galley.size().y / 2.0,
            ),
            chip_galley,
            tokens.text,
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(pos2(chip.right() - 11.0, chip.center().y), vec2(9.0, 9.0)),
            Icon::ChevronDown,
            tokens.text,
            tokens.bg,
        );
        let activity_y = block.top() + 51.0;
        let activity_color = tokens.text_faint.gamma_multiply(1.1);
        ui.painter().text(
            pos2(activity_left, activity_y),
            Align2::LEFT_CENTER,
            "You created this task",
            fonts::regular(12.0),
            activity_color,
        );
        ui.painter().text(
            pos2(activity_right - 21.0, activity_y),
            Align2::RIGHT_CENTER,
            created.format("%-I:%M %p").to_string(),
            fonts::regular(11.0),
            activity_color,
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(pos2(activity_right + 12.0, activity_y), vec2(10.0, 10.0)),
            Icon::ChevronDown,
            tokens.text_faint,
            tokens.bg,
        );

        if let Some(comment) = remove {
            match engine.execute(Command::DeleteComment {
                key: key.clone(),
                comment,
            }) {
                Ok(_) => {
                    if let Some(task) = engine.task(&key) {
                        self.base = Some(task.clone());
                    }
                }
                Err(err) => toast.error(format!("Could not delete comment: {err}")),
            }
        }
    }

    fn show_comment_composer(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        key: &str,
    ) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        let outer = Rect::from_min_size(ui.cursor().min, vec2(width, 118.0));
        ui.painter()
            .rect_filled(outer, CornerRadius::same(8), tokens.card);
        ui.add_space(5.0);

        // Comment / Post pills, 23 px tall with 7 px below.
        let (tabs, _) = ui.allocate_exact_size(vec2(width, 23.0), Sense::hover());
        let comment_galley =
            ui.painter()
                .layout_no_wrap("Comment".to_owned(), fonts::semibold(12.0), tokens.text);
        let pill = Rect::from_min_size(
            pos2(tabs.left() + 4.0, tabs.top()),
            vec2(comment_galley.size().x + 12.0, tabs.height()),
        );
        ui.painter()
            .rect_filled(pill, CornerRadius::same(6), tokens.panel_alt);
        ui.painter().galley(
            pos2(
                pill.left() + 6.0,
                pill.center().y - comment_galley.size().y / 2.0,
            ),
            comment_galley,
            tokens.text,
        );
        let post_rect = Rect::from_min_size(
            pos2(pill.right() + 6.0, tabs.top()),
            vec2(40.0, tabs.height()),
        );
        ui.painter().text(
            pos2(post_rect.left(), post_rect.center().y),
            Align2::LEFT_CENTER,
            "Post",
            fonts::regular(12.0),
            tokens.text_muted,
        );
        let post_response = ui.interact(
            post_rect,
            ui.scope_id().with("comment-post-tab"),
            Sense::click(),
        );
        if post_response.clicked() {
            toast.info("Posts aren't part of Maham yet");
        }

        ui.add_space(7.0);

        // The composer is one rounded box with the input above and the
        // toolbar below, matching ClickUp's comment composer.
        let (rect, _) = ui.allocate_exact_size(vec2(width, 80.0), Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(8),
            tokens.panel_alt.gamma_multiply(1.06),
            Stroke::new(1.0, tokens.border_strong.gamma_multiply(0.85)),
            StrokeKind::Inside,
        );
        let edit_rect = Rect::from_min_size(
            pos2(rect.left() + 10.0, rect.top() + 6.0),
            vec2(rect.width() - 20.0, 34.0),
        );
        ui.put(
            edit_rect,
            TextEdit::multiline(&mut self.comment_draft)
                .font(fonts::regular(13.0))
                .text_color(tokens.text)
                .hint_text("Write a comment")
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .desired_width(edit_rect.width())
                .desired_rows(1)
                .id_salt("editor-comment"),
        )
        .accessible_name("Write a comment");
        ui.advance_cursor_after_rect(rect);

        let cy = rect.bottom() - 20.0;
        // Left toolbar: add, emoji, attach, GIF, mention, @, card.
        let add = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 21.0, cy),
            15.0,
            Icon::Plus,
            "Add",
        );
        if add.clicked() {
            toast.info("Attachments aren't part of Maham yet");
        }
        let emoji = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 51.0, cy),
            15.0,
            Icon::Smile,
            "Emoji",
        );
        if emoji.clicked() {
            toast.info("The emoji picker isn't part of Maham yet");
        }
        let attach = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 81.0, cy),
            12.0,
            Icon::Paperclip,
            "Attach a file",
        );
        if attach.clicked() {
            toast.info("Attachments aren't part of Maham yet");
        }
        let sticker = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 111.0, cy),
            14.0,
            Icon::SmilePlus,
            "Add a sticker",
        );
        if sticker.clicked() {
            toast.info("Stickers aren't part of Maham yet");
        }
        let gif = gif_button(ui, tokens, pos2(rect.left() + 141.0, cy));
        if gif.clicked() {
            toast.info("GIFs aren't part of Maham yet");
        }
        let mention = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 171.0, cy),
            14.0,
            Icon::Users,
            "Mention someone",
        );
        if mention.clicked() {
            toast.info("Mentions aren't part of Maham yet");
        }
        let at = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 201.0, cy),
            14.0,
            Icon::AtSign,
            "Insert a field",
        );
        if at.clicked() {
            toast.info("Fields aren't part of Maham yet");
        }
        let card = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 231.0, cy),
            16.0,
            Icon::Board,
            "Insert a card",
        );
        if card.clicked() {
            toast.info("Cards aren't part of Maham yet");
        }
        // Right toolbar: microphone and the split send button.
        let mic = composer_icon(
            ui,
            tokens,
            pos2(rect.right() - 78.0, cy),
            19.0,
            Icon::Mic,
            "Record a voice comment",
        );
        if mic.clicked() {
            toast.info("Voice comments aren't part of Maham yet");
        }
        let send_rect = Rect::from_min_size(
            pos2(rect.right() - 57.0, rect.bottom() - 33.0),
            vec2(58.0, 25.0),
        );
        let divider_x = send_rect.left() + 32.0;
        let send_response = ui.interact(
            Rect::from_min_max(send_rect.min, pos2(divider_x, send_rect.bottom())),
            ui.scope_id().with("comment-send"),
            Sense::click(),
        );
        send_response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Send comment"));
        let send_fill = if send_response.hovered() {
            tokens.panel_hover
        } else {
            tokens.border
        };
        ui.painter()
            .rect_filled(send_rect, CornerRadius::same(6), send_fill);
        ui.painter().vline(
            divider_x,
            (send_rect.top() + 5.0)..=(send_rect.bottom() - 5.0),
            Stroke::new(1.0, tokens.text_faint.gamma_multiply(0.5)),
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(
                pos2(send_rect.left() + 13.0, send_rect.center().y),
                vec2(14.0, 14.0),
            ),
            Icon::Send,
            if self.comment_draft.trim().is_empty() {
                tokens.text_muted
            } else {
                tokens.text
            },
            send_fill,
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(
                pos2(send_rect.right() - 18.0, send_rect.center().y),
                vec2(12.0, 12.0),
            ),
            Icon::ChevronDown,
            tokens.text_muted,
            send_fill,
        );
        let split = Rect::from_min_max(
            pos2(divider_x, send_rect.top()),
            pos2(send_rect.right(), send_rect.bottom()),
        );
        let split_response = ui.interact(
            split,
            ui.scope_id().with("comment-send-more"),
            Sense::click(),
        );
        if split_response.clicked() {
            toast.info("Send options aren't part of Maham yet");
        }
        let submit_keys =
            ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Enter));
        if send_response.on_hover_text("Send comment").clicked() || submit_keys {
            let body = self.comment_draft.trim().to_owned();
            if !body.is_empty() {
                match engine.execute(Command::AddComment {
                    key: key.to_owned(),
                    body,
                }) {
                    Ok(_) => {
                        self.comment_draft.clear();
                        if let Some(task) = engine.task(key) {
                            self.base = Some(task.clone());
                        }
                    }
                    Err(err) => toast.error(format!("Could not add comment: {err}")),
                }
            }
        }

        ui.add_space(16.0);
        let y = ui.cursor().min.y;
        ui.painter().hline(
            (ui.max_rect().left() - 10.0)..=(ui.max_rect().right() + 24.0),
            y,
            Stroke::new(1.0, tokens.border),
        );
    }

    fn show_tools_rail(&mut self, ui: &mut Ui, tokens: &Tokens, toast: &mut ToastState) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let tools = [
            (
                Icon::Sliders,
                "Properties",
                self.tab == EditorTab::Properties,
            ),
            (Icon::Comment, "Comments", self.tab == EditorTab::Comments),
            (Icon::Maximize, "Expand", false),
        ];
        for (icon, tip, active) in tools {
            let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, active, format!("{tip} tab"))
            });
            if active || response.hovered() {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(6),
                    if active {
                        tokens.pill
                    } else {
                        tokens.panel_hover
                    },
                );
            }
            let glyph = rect.shrink(7.0);
            widgets::paint_icon(
                ui.painter(),
                glyph,
                icon,
                if active {
                    tokens.text
                } else {
                    tokens.text_muted
                },
                Color32::TRANSPARENT,
            );
            if response.on_hover_text(tip).clicked() {
                match tip {
                    "Properties" => self.tab = EditorTab::Properties,
                    "Comments" => {
                        self.tab = EditorTab::Comments;
                    }
                    "Expand" => {
                        toast.info("The expanded task view isn't part of Maham yet");
                    }
                    _ => {}
                }
            }
            ui.add_space(2.0);
        }
    }

    fn show_header(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        task: &Task,
    ) {
        let list = task.list.clone();
        let list_display = match list.as_deref() {
            Some(key) => match (list_space(key), maham_engine::list_folder(key)) {
                (Some(space), Some(folder)) => {
                    format!("{space} / {folder} / {}", list_name(key))
                }
                (Some(space), None) => format!("{space} / {}", list_name(key)),
                _ => list_name(key).to_owned(),
            },
            None => "Inbox".to_owned(),
        };
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, tokens.border),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(12.0);
                if header_chevron(ui, tokens, Icon::ChevronUp, "Previous task") {
                    self.select_adjacent_task(engine, -1);
                }
                ui.add_space(9.0);
                if header_chevron(ui, tokens, Icon::ChevronDown, "Next task") {
                    self.select_adjacent_task(engine, 1);
                }
                ui.add_space(13.0);
                let (mark, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                ui.painter()
                    .rect_filled(mark, CornerRadius::same(3), tokens.accent);
                ui.painter().text(
                    mark.center(),
                    Align2::CENTER_CENTER,
                    "M",
                    fonts::semibold(9.5),
                    tokens.on_accent,
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new("/")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(7.0);
                let (list_icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                widgets::paint_icon(
                    ui.painter(),
                    list_icon,
                    Icon::List,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                ui.add_space(5.0);
                let mut chosen: Option<Option<String>> = None;
                let list_label = ui.add(
                    egui::Label::new(
                        RichText::new(&list_display)
                            .font(fonts::semibold(13.0))
                            .color(tokens.text),
                    )
                    .sense(Sense::click()),
                );
                list_label.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Change list")
                });
                let list_label = list_label.on_hover_cursor(egui::CursorIcon::PointingHand);
                egui::Popup::menu(&list_label).show(|ui| {
                    widgets::menu_ui(ui, tokens);
                    let in_inbox = task.list.is_none();
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Inbox,
                        "Inbox",
                        if in_inbox {
                            tokens.accent
                        } else {
                            tokens.text_muted
                        },
                        in_inbox,
                    )
                    .clicked()
                    {
                        chosen = Some(None);
                        ui.close();
                    }
                    for name in engine.lists().to_vec() {
                        let label = match (list_space(&name), maham_engine::list_folder(&name)) {
                            (Some(space), Some(folder)) => {
                                format!("{space} / {folder} / {}", list_name(&name))
                            }
                            (Some(space), None) => format!("{space} / {}", list_name(&name)),
                            _ => list_name(&name).to_owned(),
                        };
                        let selected = task.list.as_deref() == Some(name.as_str());
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::List,
                            &label,
                            if selected { tokens.accent } else { tokens.info },
                            selected,
                        )
                        .clicked()
                        {
                            chosen = Some(Some(name.clone()));
                            ui.close();
                        }
                    }
                });
                if let Some(list) = chosen {
                    self.move_to_list(engine, toast, list);
                }
                ui.add_space(6.0);
                if header_icon_button(ui, tokens, Icon::Plus, "New task", false).clicked() {
                    match engine.execute(Command::CreateTask {
                        title: "Untitled task".to_owned(),
                        list: task.list.clone(),
                    }) {
                        Ok(_) => toast.success("Task created"),
                        Err(err) => toast.error(format!("Could not create task: {err}")),
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    ui.add_space(3.5);
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close task panel", false)
                        .clicked()
                    {
                        let _ = engine.execute(Command::SelectTask { key: None });
                    }
                    if header_icon_button_sized(
                        ui,
                        tokens,
                        Icon::Panel,
                        "Expand task view",
                        false,
                        28.0,
                    )
                    .clicked()
                    {
                        toast.info("The expanded task view isn't part of Maham yet");
                    }
                    let more =
                        header_icon_button_sized(ui, tokens, Icon::Ellipsis, "More", false, 28.0);
                    egui::Popup::menu(&more).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        if widgets::menu_item(ui, tokens, Icon::Trash, "Delete task", tokens.danger)
                            .clicked()
                        {
                            self.request_delete();
                            ui.close();
                        }
                        if widgets::menu_item(ui, tokens, Icon::Close, "Close", tokens.text_muted)
                            .clicked()
                        {
                            let _ = engine.execute(Command::SelectTask { key: None });
                            ui.close();
                        }
                    });
                    if header_icon_button_sized(
                        ui,
                        tokens,
                        Icon::ExternalLink,
                        "Open task in a new window",
                        false,
                        28.0,
                    )
                    .clicked()
                    {
                        toast.info("Opening tasks in a separate window isn't part of Maham yet");
                    }
                });
            },
        );
    }

    fn select_adjacent_task(&mut self, engine: &mut Engine, delta: isize) {
        let keys: Vec<String> = engine
            .visible_tasks()
            .into_iter()
            .map(|task| task.key())
            .collect();
        let Some(current) = engine.selected_key().map(str::to_owned) else {
            return;
        };
        let Some(index) = keys.iter().position(|key| *key == current) else {
            return;
        };
        let next = (index as isize + delta).clamp(0, keys.len() as isize - 1) as usize;
        if next != index {
            let _ = engine.execute(Command::SelectTask {
                key: Some(keys[next].clone()),
            });
        }
    }

    fn show_task_meta(&mut self, ui: &mut Ui, tokens: &Tokens, task: &Task) {
        ui.horizontal(|ui| {
            let label =
                ui.painter()
                    .layout_no_wrap("Task".to_owned(), fonts::medium(12.0), tokens.text);
            let label_width = label.size().x;
            // Group the chevron with the label instead of pushing it to the
            // far edge of the pill, leaving a 7 px gap and 9 px right padding.
            let pill_width = label_width + 49.0;
            let (pill, response) = ui.allocate_exact_size(vec2(pill_width, 28.0), Sense::click());
            ui.painter().rect(
                pill,
                CornerRadius::same(6),
                tokens.bg,
                Stroke::new(1.0, tokens.border),
                StrokeKind::Inside,
            );
            let dot = pos2(pill.left() + 12.0, pill.center().y);
            ui.painter()
                .circle_stroke(dot, 4.0, Stroke::new(1.2, tokens.text_muted));
            ui.painter().circle_filled(dot, 1.5, tokens.text_muted);
            ui.painter().galley(
                pos2(pill.left() + 22.0, pill.center().y - label.size().y / 2.0),
                label,
                tokens.text,
            );
            let chevron = Rect::from_center_size(
                pos2(
                    pill.left() + 22.0 + label_width + 7.0 + 5.5,
                    pill.center().y,
                ),
                vec2(11.0, 11.0),
            );
            widgets::paint_icon(
                ui.painter(),
                chevron,
                Icon::ChevronDown,
                tokens.text_faint,
                Color32::TRANSPARENT,
            );
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Task type"));
            response.on_hover_text("Task type");

            ui.add_space(10.0);
            let (code_icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                code_icon,
                Icon::Tag,
                tokens.text_faint,
                Color32::TRANSPARENT,
            );
            ui.add_space(3.0);
            ui.add(
                egui::Label::new(
                    RichText::new(format!("MAHAM-{:04}", short_code(task.key().as_str())))
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                )
                .selectable(false),
            )
            .on_hover_text(task.relative_file_path());
        });
    }

    /// Opens the delete confirmation for the selected task. Used by the menu.
    pub fn request_delete(&mut self) {
        self.confirm_delete = true;
    }

    /// Switches the inspector to the comments tab (used by the list column).
    pub fn open_comments(&mut self) {
        self.tab = EditorTab::Comments;
    }

    fn show_title(&mut self, ui: &mut Ui, tokens: &Tokens) {
        Frame::NONE
            .inner_margin(Margin {
                left: 4,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let response = ui
                    .add(
                        TextEdit::singleline(&mut self.title)
                            .font(fonts::semibold(24.0))
                            .text_color(tokens.text)
                            .hint_text("Untitled task")
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_width(f32::INFINITY)
                            .id_salt("editor-title"),
                    )
                    .accessible_name("Task title");
                if response.changed() {
                    self.mark_edited();
                }
                if self.title_error {
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new("A task needs a title before it can be saved.")
                            .font(fonts::regular(11.0))
                            .color(tokens.danger),
                    );
                }
            });
    }

    fn show_status(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let current = self
            .base
            .as_ref()
            .map(|task| task.status)
            .unwrap_or(Status::Todo);
        let mut next = None;
        property_row(ui, tokens, Icon::Circle, "Status", |ui| {
            let response = status_value_pill(ui, tokens, current);
            egui::Popup::menu(&response).show(|ui| {
                widgets::menu_ui(ui, tokens);
                for status in Status::ALL {
                    let selected = status == current;
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Circle,
                        status.label(),
                        tokens.status_color(status),
                        selected,
                    )
                    .clicked()
                    {
                        next = Some(status);
                        ui.close();
                    }
                }
            });
            ui.add_space(4.0);
            if done_button(ui, tokens, current == Status::Done).clicked() {
                next = Some(if current == Status::Done {
                    Status::Todo
                } else {
                    Status::Done
                });
            }
        });
        if let Some(status) = next {
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    status: Some(status),
                    ..Default::default()
                },
            );
        }
    }

    fn show_priority(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let current = self
            .base
            .as_ref()
            .map(|task| task.priority)
            .unwrap_or(Priority::Medium);
        let mut next = None;
        property_row(ui, tokens, Icon::Flag, "Priority", |ui| {
            let response = priority_value(ui, tokens, current);
            egui::Popup::menu(&response).show(|ui| {
                widgets::menu_ui(ui, tokens);
                for priority in Priority::ALL {
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Flag,
                        priority.label(),
                        tokens.priority_color(priority),
                    )
                    .clicked()
                    {
                        next = Some(priority);
                        ui.close();
                    }
                }
            });
        });
        if let Some(priority) = next {
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    priority: Some(priority),
                    ..Default::default()
                },
            );
        }
    }

    fn show_assignees(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        property_row(ui, tokens, Icon::Users, "Assignees", |ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            let assignees = self.assignees.clone();
            let mut remove: Option<String> = None;
            for person in assignees {
                if assignee_chip(ui, tokens, &person) {
                    remove = Some(person);
                }
            }
            if let Some(person) = remove {
                let next: Vec<String> = self
                    .assignees
                    .iter()
                    .filter(|existing| **existing != person)
                    .cloned()
                    .collect();
                if self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        assignees: Some(next),
                        ..Default::default()
                    },
                ) {
                    self.assignees.retain(|existing| existing != &person);
                }
            }

            let response = ui
                .add(
                    TextEdit::singleline(&mut self.assignee_input)
                        .font(fonts::regular(12.0))
                        .text_color(tokens.text)
                        .hint_text("+ Assign")
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(90.0)
                        .id_salt("editor-assignee-input"),
                )
                .accessible_name("Assign a person");
            let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
            if enter && (response.has_focus() || response.lost_focus()) {
                self.add_assignee(engine, toast);
            }
        });
    }

    fn move_to_list(
        &mut self,
        engine: &mut Engine,
        toast: &mut ToastState,
        list: Option<String>,
    ) -> bool {
        let Some(key) = self.task_key.clone() else {
            return false;
        };
        match engine.execute(Command::MoveTaskToList { key, list }) {
            Ok(_) => {
                if let Some(task) = engine.selected_task().cloned() {
                    self.task_key = Some(task.key());
                    self.base = Some(task.clone());
                    self.tags = task.tags;
                }
                true
            }
            Err(err) => {
                toast.error(format!("Could not move task: {err}"));
                false
            }
        }
    }

    fn show_due_date(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let invalid = self.due_invalid;
        property_row(ui, tokens, Icon::Calendar, "Dates", |ui| {
            let due = self.base.as_ref().and_then(|task| task.due_date);
            let label = due
                .map(|date| date.format("%b %-d, %Y").to_string())
                .unwrap_or_else(|| "Start → Due".to_owned());
            let response = inline_value(
                ui,
                tokens,
                Icon::Calendar,
                &label,
                due.is_none(),
                if invalid {
                    tokens.danger
                } else {
                    tokens.text_faint
                },
            );
            egui::Popup::menu(&response)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_min_width(210.0);
                    ui.label(
                        RichText::new("Due date")
                            .font(fonts::medium(12.0))
                            .color(tokens.text_muted),
                    );
                    ui.add_space(4.0);
                    let field = ui
                        .add(
                            TextEdit::singleline(&mut self.due_text)
                                .font(fonts::regular(12.5))
                                .hint_text("YYYY-MM-DD")
                                .desired_width(180.0)
                                .id_salt("editor-due"),
                        )
                        .accessible_name("Due date");
                    field.request_focus();
                    if field.lost_focus() || ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        self.apply_due_text(engine, toast);
                        ui.close();
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Clear").clicked() {
                            self.due_text.clear();
                            self.due_invalid = false;
                            self.dispatch_meta_patch(
                                engine,
                                toast,
                                TaskPatch {
                                    due_date: Some(None),
                                    ..Default::default()
                                },
                            );
                            ui.close();
                        }
                    });
                });
        });
    }

    fn show_tags(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        property_row(ui, tokens, Icon::Tag, "Tags", |ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            let tags = self.tags.clone();
            let mut remove: Option<String> = None;
            for tag in tags {
                if removable_tag(ui, tokens, &tag) {
                    remove = Some(tag);
                }
            }
            if let Some(tag) = remove {
                let mut next: Vec<String> =
                    self.tags.iter().filter(|t| **t != tag).cloned().collect();
                next.retain(|t| t != &tag);
                if self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        tags: Some(next),
                        ..Default::default()
                    },
                ) {
                    self.tags.retain(|t| t != &tag);
                }
            }

            let response = ui
                .add(
                    TextEdit::singleline(&mut self.tag_input)
                        .font(fonts::regular(12.0))
                        .text_color(tokens.text)
                        .hint_text("+ Add tag")
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(90.0)
                        .id_salt("editor-tag-input"),
                )
                .accessible_name("Add a tag");
            let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
            if enter && (response.has_focus() || response.lost_focus()) {
                self.add_tag(engine, toast);
            }
        });
    }

    fn show_custom_fields(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let fields = engine.fields().to_vec();
        if fields.is_empty() {
            return;
        }

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (chevron, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                chevron,
                Icon::ChevronDown,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new("Fields")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
        });
        ui.add_space(SPACE_1);

        for field in fields {
            let icon = match field.kind {
                FieldKind::Text => Icon::List,
                FieldKind::Number => Icon::Grid,
                FieldKind::Date => Icon::Calendar,
                FieldKind::Select => Icon::Tag,
                FieldKind::Checkbox => Icon::CheckCircle,
            };
            property_row(ui, tokens, icon, &field.name, |ui| match field.kind {
                FieldKind::Text | FieldKind::Number | FieldKind::Date => {
                    let hint = match field.kind {
                        FieldKind::Number => "Number",
                        FieldKind::Date => "YYYY-MM-DD",
                        _ => "Value",
                    };
                    let response = {
                        let draft = self.field_drafts.entry(field.id.clone()).or_default();
                        ui.add(
                            TextEdit::singleline(draft)
                                .font(fonts::regular(12.5))
                                .hint_text(hint)
                                .desired_width(f32::INFINITY)
                                .id_salt(("editor-field", &field.id)),
                        )
                    };
                    let commit = response.lost_focus()
                        || (response.has_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                    if commit {
                        let raw = self
                            .field_drafts
                            .get(&field.id)
                            .cloned()
                            .unwrap_or_default();
                        match parse_field_input(&field, &raw) {
                            Ok(value) => {
                                self.dispatch_field(engine, toast, &field.id, value);
                            }
                            Err(message) => toast.error(message),
                        }
                    }
                }
                FieldKind::Select => {
                    let current = self
                        .base
                        .as_ref()
                        .and_then(|task| task.field(&field.id))
                        .and_then(FieldValue::as_text)
                        .map(str::to_owned);
                    let mut chosen: Option<Option<String>> = None;
                    let response = if let Some(text) = &current {
                        value_pill(ui, tokens, text, crate::table::option_color(text))
                    } else {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(90.0, 30.0), Sense::click());
                        ui.painter().text(
                            pos2(rect.left(), rect.center().y),
                            Align2::LEFT_CENTER,
                            "—",
                            fonts::regular(13.0),
                            tokens.text_faint,
                        );
                        response
                    };
                    egui::Popup::menu(&response).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        for option in &field.options {
                            let selected = current.as_deref() == Some(option.as_str());
                            if widgets::menu_item_selected(
                                ui,
                                tokens,
                                Icon::Circle,
                                option,
                                crate::table::option_color(option),
                                selected,
                            )
                            .clicked()
                            {
                                chosen = Some(Some(option.clone()));
                                ui.close();
                            }
                        }
                        if current.is_some() {
                            widgets::menu_separator(ui, tokens);
                            if widgets::menu_item(
                                ui,
                                tokens,
                                Icon::Close,
                                "Clear",
                                tokens.text_muted,
                            )
                            .clicked()
                            {
                                chosen = Some(None);
                                ui.close();
                            }
                        }
                    });
                    if let Some(value) = chosen {
                        self.dispatch_field(engine, toast, &field.id, value.map(FieldValue::Text));
                    }
                }
                FieldKind::Checkbox => {
                    let mut checked = self
                        .base
                        .as_ref()
                        .and_then(|task| task.field(&field.id))
                        .and_then(FieldValue::as_bool)
                        .unwrap_or(false);
                    if ui.checkbox(&mut checked, "Checked").changed() {
                        self.dispatch_field(
                            engine,
                            toast,
                            &field.id,
                            Some(FieldValue::Bool(checked)),
                        );
                    }
                }
            });
            ui.add_space(SPACE_3);
        }
    }

    fn dispatch_field(
        &mut self,
        engine: &mut Engine,
        toast: &mut ToastState,
        field_id: &str,
        value: Option<FieldValue>,
    ) -> bool {
        let Some(key) = self.task_key.clone() else {
            return false;
        };
        match engine.execute(Command::SetTaskField {
            key: key.clone(),
            field: field_id.to_owned(),
            value,
        }) {
            Ok(_) => {
                if let Some(task) = engine.task(&key) {
                    self.base = Some(task.clone());
                    self.field_drafts = task
                        .fields
                        .iter()
                        .map(|(id, value)| (id.clone(), field_value_text(value)))
                        .collect();
                }
                true
            }
            Err(err) => {
                toast.error(format!("Could not update field: {err}"));
                false
            }
        }
    }

    fn apply_due_text(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let raw = self.due_text.trim();
        if raw.is_empty() {
            self.due_invalid = false;
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    due_date: Some(None),
                    ..Default::default()
                },
            );
            return;
        }
        match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            Ok(date) => {
                self.due_invalid = false;
                self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        due_date: Some(Some(date)),
                        ..Default::default()
                    },
                );
            }
            Err(_) => {
                self.due_invalid = true;
            }
        }
    }

    fn add_assignee(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let person = self
            .assignee_input
            .trim()
            .trim_start_matches('@')
            .trim()
            .to_owned();
        if person.is_empty() {
            return;
        }
        let mut assignees = self.assignees.clone();
        assignees.push(person);
        if self.dispatch_meta_patch(
            engine,
            toast,
            TaskPatch {
                assignees: Some(assignees),
                ..Default::default()
            },
        ) {
            self.assignee_input.clear();
        }
    }

    fn add_tag(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let tag = self
            .tag_input
            .trim()
            .trim_start_matches('#')
            .trim()
            .to_owned();
        if tag.is_empty() {
            return;
        }
        let mut tags = self.tags.clone();
        tags.push(tag);
        if self.dispatch_meta_patch(
            engine,
            toast,
            TaskPatch {
                tags: Some(tags),
                ..Default::default()
            },
        ) {
            self.tag_input.clear();
        }
    }

    fn show_dependencies(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let Some(task) = engine.task(&key).cloned() else {
            return;
        };
        let waiting: Vec<(String, String)> = task
            .waiting_on
            .iter()
            .filter_map(|dependency| {
                engine
                    .task(dependency)
                    .map(|task| (dependency.clone(), task.title.clone()))
            })
            .collect();
        let blocking: Vec<(String, String)> = engine
            .blocking(&key)
            .into_iter()
            .map(|task| (task.key(), task.title.clone()))
            .collect();

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                icon,
                Icon::ArrowRight,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new("Dependencies")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
        });
        ui.add_space(SPACE_1);

        for (dependency_key, title) in &waiting {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new(format!("Waiting on · {title}"))
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
                if ui
                    .small_button("x")
                    .on_hover_text("Remove dependency")
                    .clicked()
                {
                    let mut next = task.waiting_on.clone();
                    next.retain(|existing| existing != dependency_key);
                    if engine
                        .execute(Command::SetDependencies {
                            key: key.clone(),
                            waiting_on: next,
                        })
                        .is_err()
                    {
                        toast.error("Could not remove dependency");
                    }
                }
            });
        }
        for (_, title) in &blocking {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new(format!("Blocking · {title}"))
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
            });
        }

        let candidates: Vec<(String, String)> = engine
            .tasks()
            .iter()
            .filter(|candidate| {
                candidate.key() != key
                    && !task.waiting_on.contains(&candidate.key())
                    && candidate.parent.is_none()
            })
            .map(|candidate| (candidate.key(), candidate.title.clone()))
            .collect();
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            let add = widgets::button(ui, tokens, "Add dependency", ButtonStyle::Ghost, false);
            egui::Popup::menu(&add).show(|ui| {
                widgets::menu_ui(ui, tokens);
                if candidates.is_empty() {
                    ui.label(
                        RichText::new("No other tasks")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                }
                for (candidate_key, title) in &candidates {
                    if widgets::menu_item(ui, tokens, Icon::ArrowRight, title, tokens.text_muted)
                        .clicked()
                    {
                        let mut next = task.waiting_on.clone();
                        next.push(candidate_key.clone());
                        if engine
                            .execute(Command::SetDependencies {
                                key: key.clone(),
                                waiting_on: next,
                            })
                            .is_err()
                        {
                            toast.error("Could not add dependency");
                        }
                        ui.close();
                    }
                }
            });
        });
        ui.add_space(SPACE_2);
    }

    fn show_subtasks(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        enum Action {
            Select(String),
            Toggle(String, bool),
            Add(String),
        }

        let Some(parent) = self.task_key.clone() else {
            return;
        };
        let subtasks: Vec<(String, String, bool)> = engine
            .subtasks(&parent)
            .into_iter()
            .map(|task| (task.key(), task.title.clone(), task.is_done()))
            .collect();

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                icon,
                Icon::CheckCheck,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new("Subtasks")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(subtasks.len().to_string())
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
        });
        ui.add_space(SPACE_1);

        let mut action: Option<Action> = None;
        for (key, title, done) in &subtasks {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let mut checked = *done;
                if ui.checkbox(&mut checked, "").changed() {
                    action = Some(Action::Toggle(key.clone(), checked));
                }
                let response = ui.label(RichText::new(title).font(fonts::regular(12.5)).color(
                    if *done {
                        tokens.text_muted
                    } else {
                        tokens.text
                    },
                ));
                if response.clicked() {
                    action = Some(Action::Select(key.clone()));
                }
            });
        }

        ui.horizontal(|ui| {
            ui.add_space(14.0);
            let response = ui
                .add(
                    TextEdit::singleline(&mut self.subtask_input)
                        .font(fonts::regular(12.0))
                        .text_color(tokens.text)
                        .hint_text("+ Add subtask")
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(180.0)
                        .id_salt("editor-subtask"),
                )
                .accessible_name("Add a subtask");
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                let title = self.subtask_input.trim().to_owned();
                if !title.is_empty() {
                    action = Some(Action::Add(title));
                }
            }
        });
        ui.add_space(SPACE_2);

        match action {
            Some(Action::Select(key)) => {
                let _ = engine.execute(Command::SelectTask { key: Some(key) });
            }
            Some(Action::Toggle(key, done)) => {
                let status = if done { Status::Done } else { Status::Todo };
                if engine
                    .execute(Command::UpdateTask {
                        key,
                        patch: TaskPatch {
                            status: Some(status),
                            ..Default::default()
                        },
                    })
                    .is_err()
                {
                    toast.error("Could not update subtask");
                }
            }
            Some(Action::Add(title)) => {
                match engine.execute(Command::CreateSubtask { parent, title }) {
                    Ok(_) => self.subtask_input.clear(),
                    Err(err) => toast.error(format!("Could not add subtask: {err}")),
                }
            }
            None => {}
        }
    }

    fn show_checklists(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        #[derive(Clone)]
        enum Action {
            Add,
            AddItem(usize, String),
            Toggle(usize, usize, bool),
            RemoveItem(usize, usize),
            Remove(usize),
        }

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                icon,
                Icon::CheckCheck,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new("Checklists")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
        });
        ui.add_space(SPACE_1);

        let mut action: Option<Action> = None;
        let checklists = self.checklists.clone();
        if checklists.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                if widgets::button(ui, tokens, "Create checklist", ButtonStyle::Ghost, false)
                    .clicked()
                {
                    action = Some(Action::Add);
                }
            });
        }

        for (checklist_index, checklist) in checklists.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(&checklist.name)
                        .font(fonts::medium(12.5))
                        .color(tokens.text),
                );
                ui.add_space(6.0);
                let done = checklist.items.iter().filter(|item| item.done).count();
                ui.label(
                    RichText::new(format!("{done}/{}", checklist.items.len()))
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Trash, "Delete checklist", false)
                        .clicked()
                    {
                        action = Some(Action::Remove(checklist_index));
                    }
                });
            });

            for (item_index, item) in checklist.items.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    let mut done = item.done;
                    let response = ui.checkbox(&mut done, "");
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, true, done, &item.text)
                    });
                    if response.changed() {
                        action = Some(Action::Toggle(checklist_index, item_index, done));
                    }
                    let text =
                        RichText::new(&item.text)
                            .font(fonts::regular(12.5))
                            .color(if item.done {
                                tokens.text_muted
                            } else {
                                tokens.text
                            });
                    if ui.label(text).clicked() {
                        action = Some(Action::Toggle(checklist_index, item_index, !item.done));
                    }
                    if ui.small_button("x").on_hover_text("Remove item").clicked() {
                        action = Some(Action::RemoveItem(checklist_index, item_index));
                    }
                });
            }

            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let input = self
                    .checklist_inputs
                    .entry(checklist.id.clone())
                    .or_default();
                let response = ui
                    .add(
                        TextEdit::singleline(input)
                            .font(fonts::regular(12.0))
                            .text_color(tokens.text)
                            .hint_text("+ Add item")
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_width(180.0)
                            .id_salt(("checklist-item", &checklist.id)),
                    )
                    .accessible_name(format!("Add item to {}", checklist.name));
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    let text = input.trim().to_owned();
                    if !text.is_empty() {
                        action = Some(Action::AddItem(checklist_index, text));
                    }
                }
            });
            ui.add_space(SPACE_2);
        }

        if let Some(action) = action {
            let mut next = self.checklists.clone();
            match action {
                Action::Add => next.push(Checklist::new("Checklist")),
                Action::AddItem(checklist, text) => {
                    if let Some(checklist) = next.get_mut(checklist) {
                        checklist.items.push(ChecklistItem::new(text));
                        self.checklist_inputs
                            .insert(checklist.id.clone(), String::new());
                    }
                }
                Action::Toggle(checklist, item, done) => {
                    if let Some(item) = next
                        .get_mut(checklist)
                        .and_then(|checklist| checklist.items.get_mut(item))
                    {
                        item.done = done;
                    }
                }
                Action::RemoveItem(checklist, item) => {
                    if let Some(checklist) = next.get_mut(checklist) {
                        if item < checklist.items.len() {
                            checklist.items.remove(item);
                        }
                    }
                }
                Action::Remove(checklist) => {
                    if checklist < next.len() {
                        next.remove(checklist);
                    }
                }
            }
            if self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    checklists: Some(next),
                    ..Default::default()
                },
            ) {
                self.dirty = false;
            }
        }
    }

    fn show_notes(&mut self, ui: &mut Ui, tokens: &Tokens) {
        Frame::NONE
            .inner_margin(Margin {
                left: 8,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let inner = Frame::NONE.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        TextEdit::multiline(&mut self.body)
                            .font(fonts::regular(13.5))
                            .text_color(tokens.text)
                            .hint_text("Add description…")
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_width(f32::INFINITY)
                            .desired_rows(5)
                            .id_salt("editor-body"),
                    )
                    .accessible_name("Description")
                });
                if inner.inner.changed() {
                    self.mark_edited();
                }
            });
    }

    fn show_delete_confirm(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Delete this task?")
                    .font(fonts::medium(12.0))
                    .color(tokens.danger),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, tokens, "Delete", ButtonStyle::Danger, false).clicked() {
                    if let Some(key) = self.task_key.clone() {
                        match engine.execute(Command::DeleteTask { key }) {
                            Ok(_) => {
                                toast.success("Task deleted");
                                self.clear();
                            }
                            Err(err) => toast.error(format!("Could not delete task: {err}")),
                        }
                    }
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    self.confirm_delete = false;
                }
            });
        });
    }
}

/// A row with a fixed label column and a control column, used by the inspector.
fn property_row(ui: &mut Ui, tokens: &Tokens, icon: Icon, label: &str, add: impl FnOnce(&mut Ui)) {
    const CONTROL_LEFT: f32 = 172.0;
    const ROW_HEIGHT: f32 = 35.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + 7.0, rect.center().y - 7.0),
        vec2(14.0, 14.0),
    );
    widgets::paint_icon(
        ui.painter(),
        icon_rect,
        icon,
        tokens.text_faint,
        tokens.panel,
    );
    ui.painter().text(
        pos2(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(13.0),
        tokens.text_faint,
    );
    let control = Rect::from_min_size(
        pos2(rect.left() + CONTROL_LEFT, rect.top()),
        vec2((width - CONTROL_LEFT).max(120.0), ROW_HEIGHT),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(control)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.set_width(control.width());
            add(ui);
        },
    );
}

fn comment_header_icon(
    ui: &mut Ui,
    tokens: &Tokens,
    center: egui::Pos2,
    icon: Icon,
    color: Color32,
    tooltip: &str,
) -> egui::Response {
    let button = Rect::from_center_size(center, vec2(28.0, 28.0));
    let response = ui.interact(button, ui.scope_id().with(tooltip), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    let hovered = response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(button, CornerRadius::same(6), tokens.panel_alt);
    }
    let glyph = match icon {
        Icon::Bell | Icon::Sliders => vec2(16.0, 16.0),
        Icon::Search => vec2(15.0, 15.0),
        _ => vec2(14.0, 14.0),
    };
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(center, glyph),
        icon,
        if hovered { tokens.text } else { color },
        tokens.bg,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

fn composer_icon(
    ui: &mut Ui,
    tokens: &Tokens,
    center: egui::Pos2,
    size: f32,
    icon: Icon,
    tooltip: &str,
) -> egui::Response {
    let glyph = Rect::from_center_size(center, vec2(size, size));
    let hit = glyph.expand(5.0);
    let response = ui.interact(hit, ui.scope_id().with(tooltip), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    let hovered = response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(hit, CornerRadius::same(4), tokens.panel_hover);
    }
    widgets::paint_icon(
        ui.painter(),
        glyph,
        icon,
        if hovered {
            tokens.text
        } else {
            tokens.text_muted
        },
        Color32::TRANSPARENT,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

fn gif_button(ui: &mut Ui, tokens: &Tokens, center: egui::Pos2) -> egui::Response {
    let pill = Rect::from_center_size(center, vec2(17.0, 11.0));
    let hit = pill.expand(6.0);
    let response = ui.interact(hit, ui.scope_id().with("comment-gif"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Add a GIF"));
    if response.hovered() {
        ui.painter()
            .rect_filled(hit, CornerRadius::same(4), tokens.panel_hover);
    }
    ui.painter().rect_stroke(
        pill,
        CornerRadius::same(3),
        Stroke::new(1.0, tokens.text_muted),
        StrokeKind::Inside,
    );
    ui.painter().text(
        pill.center(),
        Align2::CENTER_CENTER,
        "GIF",
        fonts::semibold(7.0),
        tokens.text_muted,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Add a GIF")
}

/// A ClickUp-style inline property value: icon and text with a hover pill,
/// no persistent border or box.
fn inline_value(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    muted: bool,
    icon_color: Color32,
) -> egui::Response {
    let color = if muted {
        tokens.text_faint.gamma_multiply(0.9)
    } else {
        tokens.text
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::regular(12.5), color);
    let width = galley.size().x + 34.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), tokens.panel_hover);
    }
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + 8.0, rect.center().y - 7.0),
        vec2(14.0, 14.0),
    );
    widgets::paint_icon(ui.painter(), icon_rect, icon, icon_color, tokens.panel);
    ui.painter().galley(
        pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn status_value_pill(ui: &mut Ui, tokens: &Tokens, status: Status) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        status.label().to_uppercase(),
        fonts::semibold(10.5),
        tokens.text,
    );
    let width = (galley.size().x + 50.0).max(78.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, status.label()));
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    ui.painter().circle_filled(
        pos2(rect.left() + 10.0, rect.center().y),
        3.5,
        tokens.status_color(status),
    );
    ui.painter().galley(
        pos2(rect.left() + 20.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    let chevron =
        Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(9.0, 9.0));
    widgets::paint_icon(
        ui.painter(),
        chevron,
        Icon::ChevronDown,
        tokens.text_faint,
        fill,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn done_button(ui: &mut Ui, tokens: &Tokens, done: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            done,
            if done { "Mark not done" } else { "Mark done" },
        )
    });
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    widgets::paint_icon(
        ui.painter(),
        rect.shrink(5.0),
        Icon::Check,
        if done {
            tokens.success
        } else {
            tokens.text_muted
        },
        fill,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn priority_value(ui: &mut Ui, tokens: &Tokens, priority: Priority) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        priority.label().to_owned(),
        fonts::regular(12.5),
        tokens.text,
    );
    let width = galley.size().x + 54.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, priority.label()));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), tokens.panel_hover);
    }
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + 8.0, rect.center().y - 7.0),
        vec2(14.0, 14.0),
    );
    widgets::paint_icon(
        ui.painter(),
        icon_rect,
        Icon::Flag,
        tokens.priority_color(priority),
        tokens.panel,
    );
    ui.painter().galley(
        pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    let chevron =
        Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(9.0, 9.0));
    widgets::paint_icon(
        ui.painter(),
        chevron,
        Icon::ChevronDown,
        tokens.text_faint,
        tokens.panel,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn header_chevron(ui: &mut Ui, tokens: &Tokens, icon: Icon, tooltip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(16.0, 22.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), tokens.panel_alt);
    }
    let glyph = Rect::from_center_size(rect.center(), vec2(12.0, 12.0));
    widgets::paint_icon(ui.painter(), glyph, icon, tokens.text_muted, tokens.panel);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
        .clicked()
}

fn header_icon_button(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tooltip: &str,
    active: bool,
) -> egui::Response {
    header_icon_button_sized(ui, tokens, icon, tooltip, active, 22.0)
}

fn header_icon_button_sized(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tooltip: &str,
    active: bool,
    size: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    let fill = if active {
        tokens.accent_soft
    } else if response.hovered() {
        tokens.panel_alt
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    widgets::paint_icon(
        ui.painter(),
        rect.shrink((size - 14.0) / 2.0),
        icon,
        if response.hovered() {
            tokens.text
        } else {
            tokens.text_muted
        },
        tokens.panel,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

fn value_pill(ui: &mut Ui, tokens: &Tokens, label: &str, color: Color32) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::medium(12.0), tokens.text);
    let width = (galley.size().x + 48.0).max(96.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().circle_stroke(
        pos2(rect.left() + 13.0, rect.center().y),
        4.5,
        Stroke::new(1.2, color),
    );
    ui.painter().galley(
        pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    let chevron =
        Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(10.0, 10.0));
    widgets::paint_icon(
        ui.painter(),
        chevron,
        Icon::ChevronDown,
        tokens.text_faint,
        Color32::TRANSPARENT,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn long_date(date: NaiveDate) -> String {
    let day = date.format("%-d").to_string();
    let suffix = match date.day() {
        11..=13 => "th",
        _ => match date.day() % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    };
    format!(
        "{}, {} {}{}, {}",
        date.format("%A"),
        date.format("%B"),
        day,
        suffix,
        date.format("%Y")
    )
}

fn relative_time(created: DateTime<Utc>) -> String {
    let delta = Utc::now().signed_duration_since(created);
    if delta.num_seconds() < 60 {
        "just now".to_owned()
    } else if delta.num_minutes() < 60 {
        format!("{}m ago", delta.num_minutes())
    } else if delta.num_hours() < 24 {
        format!("{}h ago", delta.num_hours())
    } else if delta.num_days() < 7 {
        format!("{}d ago", delta.num_days())
    } else {
        created.with_timezone(&Local).format("%b %-d").to_string()
    }
}

fn short_code(key: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for byte in key.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    hash % 10_000
}

/// A `#tag` pill with a separate remove affordance.
fn assignee_chip(ui: &mut Ui, tokens: &Tokens, name: &str) -> bool {
    let galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        fonts::medium(11.0),
        egui::Color32::PLACEHOLDER,
    );
    let size = egui::vec2(galley.size().x + 52.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(11),
        if hovered {
            tokens.danger_soft
        } else {
            tokens.panel_alt
        },
    );
    let avatar = egui::pos2(rect.left() + 11.0, rect.center().y);
    ui.painter()
        .circle_filled(avatar, 8.0, assignee_color(name));
    ui.painter().text(
        avatar,
        Align2::CENTER_CENTER,
        assignee_initials(name),
        fonts::semibold(8.0),
        Color32::WHITE,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 23.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if hovered {
            tokens.danger
        } else {
            tokens.text_muted
        },
    );
    ui.painter().text(
        egui::pos2(rect.right() - 9.0, rect.center().y),
        Align2::RIGHT_CENTER,
        "x",
        fonts::medium(10.0),
        if hovered {
            tokens.danger
        } else {
            tokens.text_faint
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Remove assignee")
        .clicked()
}

fn assignee_initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|word| word.chars().next());
    let second = words.next().and_then(|word| word.chars().next());
    match (first, second) {
        (Some(first), Some(second)) => {
            format!("{}{}", first.to_uppercase(), second.to_uppercase())
        }
        (Some(first), None) => first.to_uppercase().to_string(),
        _ => "?".to_owned(),
    }
}

fn assignee_color(name: &str) -> Color32 {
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

fn removable_tag(ui: &mut Ui, tokens: &Tokens, tag: &str) -> bool {
    let label = format!("#{tag}");
    let galley =
        ui.painter()
            .layout_no_wrap(label, fonts::medium(11.0), egui::Color32::PLACEHOLDER);
    let size = egui::vec2(galley.size().x + 32.0, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(RADIUS_SM),
        if hovered {
            tokens.danger_soft
        } else {
            tokens.panel_alt
        },
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if hovered {
            tokens.danger
        } else {
            tokens.text_muted
        },
    );
    ui.painter().text(
        egui::pos2(rect.right() - 9.0, rect.center().y),
        Align2::RIGHT_CENTER,
        "×",
        fonts::medium(11.0),
        if hovered {
            tokens.danger
        } else {
            tokens.text_faint
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Remove tag")
        .clicked()
}

fn field_value_text(value: &FieldValue) -> String {
    match value {
        FieldValue::Text(value) => value.clone(),
        FieldValue::Number(value) => {
            if value.fract() == 0.0 && value.abs() < 1e15 {
                format!("{}", *value as i64)
            } else {
                value.to_string()
            }
        }
        FieldValue::Bool(value) => value.to_string(),
    }
}

fn parse_field_input(field: &FieldDef, raw: &str) -> Result<Option<FieldValue>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    match field.kind {
        FieldKind::Text => Ok(Some(FieldValue::Text(raw.to_owned()))),
        FieldKind::Number => {
            let number = raw
                .parse::<f64>()
                .map_err(|_| format!("'{}' needs a number.", field.name))?;
            if !number.is_finite() {
                return Err(format!("'{}' needs a finite number.", field.name));
            }
            Ok(Some(FieldValue::Number(number)))
        }
        FieldKind::Date => {
            NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                .map_err(|_| format!("'{}' needs a date like 2026-12-01.", field.name))?;
            Ok(Some(FieldValue::Text(raw.to_owned())))
        }
        FieldKind::Select | FieldKind::Checkbox => Ok(None),
    }
}
