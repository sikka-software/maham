//! Docs page comments drawer.
//!
//! Comments live in the page's Markdown frontmatter and are edited only
//! through [`maham_engine::Command`]. This module renders the thread, inline
//! edit and delete confirmations, and the compose box.

use chrono::{DateTime, Local, Utc};
use egui::{
    vec2, Align, Align2, Color32, CornerRadius, Frame, Key, Layout, Margin, Modifiers, Response,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo,
};

use crate::app::truncate_text;
use crate::docs_format;
use crate::docs_slash::{self, Mention};
use crate::fonts;
use crate::people;
use crate::theme::{Tokens, CONTROL_HEIGHT, RADIUS_LG, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3};
use crate::widgets::{self, ButtonStyle, Icon};

/// Drawer width; the modal is anchored to the right edge of the window.
const DRAWER_WIDTH: f32 = 430.0;

#[derive(Debug, Default)]
pub struct DocCommentsState {
    open: bool,
    draft: String,
    compose_selection: Option<(usize, usize)>,
    compose_focus: bool,
    compose_cursor_dirty: bool,
    editing: Option<String>,
    edit_draft: String,
    edit_selection: Option<(usize, usize)>,
    edit_cursor_dirty: bool,
    focus_edit: bool,
    confirm_delete: Option<String>,
    hovered: Option<String>,
    pending_anchor: Option<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocCommentAction {
    Close,
    Add(String),
    Update { comment_id: String, body: String },
    Delete { comment_id: String },
}

struct CommentContext<'a> {
    tokens: &'a Tokens,
    people: &'a [Mention],
    current_author: &'a str,
}

impl DocCommentsState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.reset();
    }

    /// Opens the drawer with the next comment anchored to a doc selection.
    pub fn open_with_anchor(&mut self, anchor: (usize, usize)) {
        self.open();
        self.pending_anchor = Some(anchor);
    }

    pub fn take_pending_anchor(&mut self) -> Option<(usize, usize)> {
        self.pending_anchor.take()
    }

    pub fn has_pending_anchor(&self) -> bool {
        self.pending_anchor.is_some()
    }

    pub fn close(&mut self) {
        self.open = false;
        self.reset();
    }

    fn reset(&mut self) {
        self.draft.clear();
        self.compose_selection = None;
        self.compose_focus = false;
        self.compose_cursor_dirty = false;
        self.editing = None;
        self.edit_draft.clear();
        self.edit_selection = None;
        self.edit_cursor_dirty = false;
        self.focus_edit = false;
        self.confirm_delete = None;
        self.hovered = None;
        self.pending_anchor = None;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        doc: &maham_engine::Doc,
        people: &[Mention],
        current_author: &str,
    ) -> Option<DocCommentAction> {
        if !self.open {
            return None;
        }
        let mut action = None;
        let context = CommentContext {
            tokens,
            people,
            current_author,
        };
        let modal = egui::Modal::new(egui::Id::unique("doc-comments"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_LG))
                    .inner_margin(Margin::same(18))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                egui::Modal::default_area(egui::Id::unique("doc-comments"))
                    .anchor(Align2::RIGHT_CENTER, vec2(-12.0, 0.0)),
            );
        let response = modal.show(ctx, |ui| {
            ui.set_width(DRAWER_WIDTH);
            let height = (ctx.content_rect().height() - 40.0).max(440.0);
            ui.set_min_height(height);
            ui.set_max_height(height);
            self.drawer_ui(ui, doc, &context, &mut action);
        });
        if response.should_close() {
            action = Some(DocCommentAction::Close);
        }
        action
    }

    fn drawer_ui(
        &mut self,
        ui: &mut Ui,
        doc: &maham_engine::Doc,
        context: &CommentContext<'_>,
        action: &mut Option<DocCommentAction>,
    ) {
        self.header_ui(ui, context.tokens, doc.comments.len(), action);
        ui.label(
            RichText::new(if doc.comments.is_empty() {
                "No comments yet".to_owned()
            } else {
                format!(
                    "{} comment{} · oldest first",
                    doc.comments.len(),
                    if doc.comments.len() == 1 { "" } else { "s" }
                )
            })
            .font(fonts::regular(11.0))
            .color(context.tokens.text_muted),
        );
        ui.add_space(SPACE_3);

        if doc.comments.is_empty() {
            empty_state(ui, context.tokens);
        } else {
            let mut comments: Vec<&maham_engine::Comment> = doc.comments.iter().collect();
            comments.sort_by_key(|comment| comment.created_at);
            let list_height = (ui.available_height() - 218.0).max(160.0);
            ScrollArea::vertical()
                .id_salt("doc-comments-list")
                .auto_shrink([false, false])
                .max_height(list_height)
                .show(ui, |ui| {
                    for comment in comments {
                        self.comment_ui(ui, comment, &doc.body.clone(), context, action);
                        ui.add_space(SPACE_2);
                    }
                });
        }
        self.composer_ui(ui, context, action);
    }

    fn header_ui(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        count: usize,
        action: &mut Option<DocCommentAction>,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Comments")
                    .font(fonts::semibold(18.0))
                    .color(tokens.text),
            );
            if count > 0 {
                let (rect, _) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(9), tokens.accent_soft);
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    count.to_string(),
                    fonts::medium(10.5),
                    tokens.accent,
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, tokens, Icon::Close, "Close comments", false).clicked()
                {
                    *action = Some(DocCommentAction::Close);
                }
            });
        });
    }

    fn comment_ui(
        &mut self,
        ui: &mut Ui,
        comment: &maham_engine::Comment,
        doc_body: &str,
        context: &CommentContext<'_>,
        action: &mut Option<DocCommentAction>,
    ) {
        let tokens = context.tokens;
        let editing = self.editing.as_deref() == Some(comment.id.as_str());
        let confirming = self.confirm_delete.as_deref() == Some(comment.id.as_str());
        let show_actions =
            self.hovered.as_deref() == Some(comment.id.as_str()) || editing || confirming;
        let own = comment.author.eq_ignore_ascii_case(context.current_author);
        let card = Frame::NONE
            .fill(tokens.panel_alt)
            .stroke(Stroke::new(
                1.0,
                if confirming {
                    tokens.danger_border
                } else {
                    tokens.border
                },
            ))
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_2;
                    let color =
                        person_color(&comment.author, context.people).unwrap_or(tokens.accent);
                    let (avatar, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                    ui.painter().circle_filled(avatar.center(), 13.0, color);
                    ui.painter().text(
                        avatar.center(),
                        Align2::CENTER_CENTER,
                        people::person_initials(&comment.author),
                        fonts::semibold(9.0),
                        Color32::WHITE,
                    );
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = SPACE_2;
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
                            if comment.edited_at.is_some() {
                                ui.label(
                                    RichText::new("edited")
                                        .font(fonts::regular(10.0))
                                        .color(tokens.text_faint),
                                );
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if own && show_actions && !editing && !confirming {
                                    if widgets::icon_button_sized(
                                        ui,
                                        tokens,
                                        Icon::Trash,
                                        "Delete comment",
                                        false,
                                        22.0,
                                    )
                                    .clicked()
                                    {
                                        self.confirm_delete = Some(comment.id.clone());
                                    }
                                    if widgets::icon_button_sized(
                                        ui,
                                        tokens,
                                        Icon::Pencil,
                                        "Edit comment",
                                        false,
                                        22.0,
                                    )
                                    .clicked()
                                    {
                                        self.editing = Some(comment.id.clone());
                                        self.edit_draft = comment.body.clone();
                                        self.focus_edit = true;
                                        self.confirm_delete = None;
                                    }
                                }
                            });
                        });

                        ui.add_space(SPACE_1);
                        if editing {
                            self.edit_ui(ui, tokens, comment, action);
                        } else {
                            if let (Some(start), Some(end)) =
                                (comment.anchor_start, comment.anchor_end)
                            {
                                let chars: Vec<char> = doc_body.chars().collect();
                                if start < end && end <= chars.len() {
                                    let quote: String = chars[start..end].iter().collect();
                                    let trimmed = quote.trim();
                                    if !trimmed.is_empty() {
                                        ui.label(
                                            RichText::new(format!(
                                                "“{}”",
                                                truncate_text(trimmed, 120)
                                            ))
                                            .font(fonts::regular(11.0))
                                            .color(tokens.text_faint),
                                        );
                                        ui.add_space(SPACE_1);
                                    }
                                }
                            }
                            docs_format::render_inline(ui, tokens, &comment.body, context.people);
                        }

                        if confirming {
                            ui.add_space(SPACE_1);
                            ui.label(
                                RichText::new("Delete this comment? This cannot be undone.")
                                    .font(fonts::regular(11.5))
                                    .color(tokens.text_muted),
                            );
                            ui.add_space(SPACE_1);
                            ui.horizontal(|ui| {
                                if widgets::button(
                                    ui,
                                    tokens,
                                    "Delete comment",
                                    ButtonStyle::Danger,
                                    false,
                                )
                                .clicked()
                                {
                                    *action = Some(DocCommentAction::Delete {
                                        comment_id: comment.id.clone(),
                                    });
                                    self.confirm_delete = None;
                                }
                                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                                    .clicked()
                                {
                                    self.confirm_delete = None;
                                }
                            });
                        }
                    });
                });
            });
        if card.response.contains_pointer() {
            self.hovered = Some(comment.id.clone());
        } else if self.hovered.as_deref() == Some(comment.id.as_str()) {
            self.hovered = None;
        }
    }

    fn edit_ui(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        comment: &maham_engine::Comment,
        action: &mut Option<DocCommentAction>,
    ) {
        let width = ui.available_width() - 8.0;
        let mut output = None;
        Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(width);
                output = Some(
                    TextEdit::multiline(&mut self.edit_draft)
                        .font(fonts::regular(12.0))
                        .text_color(tokens.text)
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(width)
                        .desired_rows(2)
                        .id_salt(("doc-comment-edit", comment.id.as_str()))
                        .show(ui),
                );
            });
        let Some(output) = output else {
            return;
        };
        let response = output
            .response
            .response
            .clone()
            .accessible_name("Edit comment body");
        if let Some(range) = output.cursor_range {
            if !self.edit_cursor_dirty {
                self.edit_selection = Some((range.primary.index.0, range.secondary.index.0));
            }
        }
        if self.edit_cursor_dirty {
            if let (Some((start, end)), Some(mut state)) = (
                self.edit_selection,
                egui::TextEdit::load_state(ui.ctx(), response.id),
            ) {
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(start),
                        egui::text::CCursor::new(end),
                    )));
                state.store(ui.ctx(), response.id);
            }
            self.edit_cursor_dirty = false;
        }
        if let Some(range) = comment_markdown_selection(
            ui,
            &mut self.edit_draft,
            &mut self.edit_selection,
            response.changed(),
            response.has_focus(),
        ) {
            self.edit_selection = Some(range);
            self.edit_cursor_dirty = true;
        }
        if self.focus_edit {
            response.request_focus();
            self.focus_edit = false;
        }
        ui.horizontal(|ui| {
            if widgets::button(ui, tokens, "Save", ButtonStyle::Primary, false).clicked() {
                let body = self.edit_draft.trim().to_owned();
                if !body.is_empty() {
                    *action = Some(DocCommentAction::Update {
                        comment_id: comment.id.clone(),
                        body,
                    });
                    self.editing = None;
                    self.edit_draft.clear();
                }
            }
            if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                self.editing = None;
                self.edit_draft.clear();
            }
        });
    }

    fn composer_ui(
        &mut self,
        ui: &mut Ui,
        context: &CommentContext<'_>,
        action: &mut Option<DocCommentAction>,
    ) {
        let tokens = context.tokens;
        ui.add_space(SPACE_2);
        widgets::divider(ui, tokens);
        ui.add_space(SPACE_2);
        let width = ui.available_width();
        let hint = if self.has_pending_anchor() {
            "Write a comment on the selection…"
        } else {
            "Write a comment…"
        };
        let mut output = None;
        Frame::NONE
            .fill(tokens.panel_alt)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                output = Some(
                    TextEdit::multiline(&mut self.draft)
                        .font(fonts::regular(12.5))
                        .text_color(tokens.text)
                        .frame(Frame::NONE)
                        .desired_width(width - 20.0)
                        .desired_rows(3)
                        .hint_text(hint)
                        .id_salt("doc-comment-draft")
                        .show(ui),
                );
            });
        let Some(output) = output else {
            return;
        };
        let response = output.response.response.clone();
        if let Some(range) = output.cursor_range {
            if !self.compose_cursor_dirty {
                self.compose_selection = Some((range.primary.index.0, range.secondary.index.0));
            }
        }
        if self.compose_cursor_dirty {
            if let (Some((start, end)), Some(mut state)) = (
                self.compose_selection,
                egui::TextEdit::load_state(ui.ctx(), response.id),
            ) {
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(start),
                        egui::text::CCursor::new(end),
                    )));
                state.store(ui.ctx(), response.id);
            }
            self.compose_cursor_dirty = false;
        }
        if let Some(range) = comment_markdown_selection(
            ui,
            &mut self.draft,
            &mut self.compose_selection,
            response.changed(),
            response.has_focus(),
        ) {
            self.compose_selection = Some(range);
            self.compose_cursor_dirty = true;
        }
        if self.compose_focus {
            response.request_focus();
            self.compose_focus = false;
        }
        let response = response.accessible_name("Comment");
        let mut send = response.has_focus()
            && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Enter));

        ui.add_space(SPACE_1);
        ui.horizontal(|ui| {
            let mention = widgets::button_icon(
                ui,
                tokens,
                Icon::AtSign,
                "Mention",
                ButtonStyle::Ghost,
                false,
            );
            self.mention_popup(&mention, context);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_send = !self.draft.trim().is_empty();
                ui.add_enabled_ui(can_send, |ui| {
                    if widgets::button(ui, tokens, "Send", ButtonStyle::Primary, false).clicked() {
                        send = true;
                    }
                });
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    self.draft.clear();
                    self.compose_selection = None;
                }
            });
        });
        if send {
            let body = self.draft.trim().to_owned();
            if !body.is_empty() {
                *action = Some(DocCommentAction::Add(body));
                self.draft.clear();
                self.compose_selection = None;
                self.compose_cursor_dirty = false;
                self.compose_focus = true;
            }
        }
    }

    fn mention_popup(&mut self, anchor: &Response, context: &CommentContext<'_>) {
        egui::Popup::menu(anchor)
            .align(egui::RectAlign::TOP_START)
            .show(|ui| {
                ui.set_min_width(190.0);
                widgets::menu_ui(ui, context.tokens);
                ui.label(
                    RichText::new("Mention person")
                        .font(fonts::medium(10.5))
                        .color(context.tokens.text_faint),
                );
                ui.add_space(SPACE_1);
                if context.people.is_empty() {
                    ui.label(
                        RichText::new("No people yet. Add people in the People directory.")
                            .font(fonts::regular(10.5))
                            .color(context.tokens.text_faint),
                    );
                    return;
                }
                for person in context.people {
                    if widgets::menu_item(
                        ui,
                        context.tokens,
                        Icon::AtSign,
                        &person.name,
                        context.tokens.text,
                    )
                    .clicked()
                    {
                        let snippet = format!("@{}", person.name);
                        let (draft, selection) = docs_slash::insert_inline(
                            &self.draft,
                            self.compose_selection,
                            &snippet,
                        );
                        self.draft = draft;
                        self.compose_selection = Some(selection);
                        self.compose_cursor_dirty = true;
                        self.compose_focus = true;
                        ui.close();
                    }
                }
            });
    }
}

/// The Docs header button with its comment-count pill.
pub fn comments_button(ui: &mut Ui, tokens: &Tokens, count: usize) -> Response {
    let label = "Comments";
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(13.0), Color32::PLACEHOLDER);
    let badge =
        ui.painter()
            .layout_no_wrap(count.to_string(), fonts::medium(10.5), Color32::PLACEHOLDER);
    let badge_width = (badge.size().x + 12.0).max(22.0);
    let content_width = 16.0 + SPACE_2 + galley.size().x + 6.0 + badge_width;
    let (rect, response) =
        ui.allocate_exact_size(vec2(content_width + 24.0, CONTROL_HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, label));
    let hovered = response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
    }
    let icon_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 12.0, rect.center().y - 8.0),
        vec2(16.0, 16.0),
    );
    widgets::paint_icon(
        ui.painter(),
        icon_rect,
        Icon::Comment,
        if hovered {
            tokens.text
        } else {
            tokens.text_muted
        },
        Color32::TRANSPARENT,
    );
    let label_x = icon_rect.right() + SPACE_2;
    ui.painter().galley(
        egui::pos2(label_x, rect.center().y - galley.size().y / 2.0),
        galley.clone(),
        if hovered {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    let badge_rect = egui::Rect::from_min_size(
        egui::pos2(label_x + galley.size().x + 6.0, rect.center().y - 9.0),
        vec2(badge_width, 18.0),
    );
    let (fill, color) = if count > 0 {
        (tokens.accent_soft, tokens.accent)
    } else {
        (tokens.panel_alt, tokens.text_faint)
    };
    ui.painter()
        .rect_filled(badge_rect, CornerRadius::same(9), fill);
    ui.painter().text(
        badge_rect.center(),
        Align2::CENTER_CENTER,
        count.to_string(),
        fonts::medium(10.5),
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn empty_state(ui: &mut Ui, tokens: &Tokens) {
    let height = (ui.available_height() - 218.0).max(190.0);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        Layout::top_down(Align::Center),
        |ui| {
            ui.add_space(48.0);
            let (rect, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                rect,
                Icon::Comment,
                tokens.text_faint,
                Color32::TRANSPARENT,
            );
            ui.add_space(SPACE_2);
            ui.label(
                RichText::new("Start the conversation")
                    .font(fonts::medium(13.0))
                    .color(tokens.text_muted),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("Leave the first comment on this page below.")
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
            );
        },
    );
}

/// Markdown shortcuts for comment fields: line markers on space, a fenced
/// block on ```, and Ctrl/Cmd+B/I/U inline formatting. Returns the new
/// selection when the text changed so the caller can restore the caret.
fn comment_markdown_selection(
    ui: &Ui,
    text: &mut String,
    selection: &mut Option<(usize, usize)>,
    changed: bool,
    focused: bool,
) -> Option<(usize, usize)> {
    let (start, end) = (*selection)?;
    if focused {
        let format = if ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::B)) {
            Some(("**", "**", "bold text"))
        } else if ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::I)) {
            Some(("*", "*", "italic text"))
        } else if ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::U)) {
            Some(("<u>", "</u>", "underline"))
        } else {
            None
        };
        if let Some((prefix, suffix, placeholder)) = format {
            let range = if start != end && prefix == suffix {
                crate::markdown_format::toggle_inline_delimiters(text, start, end, prefix)
                    .unwrap_or((start, end))
            } else {
                crate::markdown_format::wrap_markdown(text, start, end, prefix, suffix, placeholder)
            };
            return Some(range);
        }
    }
    if !changed || start != end {
        return None;
    }
    let space_typed = ui.input(|input| {
        input
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::Text(text) if text.contains(' ')))
    });
    let backtick_typed = ui.input(|input| {
        input
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::Text(text) if text.contains('`')))
    });
    match docs_slash::apply_markdown_shortcut(text, start, space_typed, backtick_typed) {
        Some((next, range)) => {
            *text = next;
            Some(range)
        }
        None => None,
    }
}

fn person_color(name: &str, people: &[Mention]) -> Option<Color32> {
    people
        .iter()
        .find(|person| person.name.eq_ignore_ascii_case(name.trim()))
        .and_then(|person| crate::theme::parse_color(&person.color))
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
        at.with_timezone(&Local).format("%b %-d, %Y").to_string()
    }
}
