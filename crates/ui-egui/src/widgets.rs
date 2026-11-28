//! Small custom-painted widgets that give Maham its own visual language.

use chrono::NaiveDate;
use egui::{
    epaint::Shape, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Layout, Painter,
    Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use maham_engine::{Priority, Status, Task};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_MD, RADIUS_SM};

// ---------------------------------------------------------------------------
// Buttons

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

pub fn button(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    style: ButtonStyle,
    full_width: bool,
) -> Response {
    let font = fonts::medium(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let enabled = ui.is_enabled();
    let (height, pad_x) = (34.0, 30.0);
    let width = if full_width {
        ui.available_width()
    } else {
        galley.size().x + pad_x
    };
    let (rect, response) = ui.allocate_exact_size(
        vec2(width.max(galley.size().x + pad_x), height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && ui.rect_contains_pointer(rect);

    let (fill, stroke, text) = match style {
        ButtonStyle::Primary => (
            if hovered {
                tokens.accent_hover
            } else {
                tokens.accent
            },
            Stroke::NONE,
            tokens.on_accent,
        ),
        ButtonStyle::Secondary => (
            if hovered {
                tokens.panel_hover
            } else {
                tokens.panel_alt
            },
            Stroke::new(1.0, tokens.border),
            tokens.text,
        ),
        ButtonStyle::Ghost => (
            if hovered {
                tokens.panel_hover
            } else {
                Color32::TRANSPARENT
            },
            Stroke::NONE,
            if hovered {
                tokens.text
            } else {
                tokens.text_muted
            },
        ),
        ButtonStyle::Danger => (
            if hovered {
                tokens.danger
            } else {
                tokens.danger_soft
            },
            Stroke::new(1.0, tokens.danger_border),
            if hovered {
                if tokens.dark {
                    Color32::from_rgb(30, 9, 13)
                } else {
                    Color32::WHITE
                }
            } else {
                tokens.danger
            },
        ),
    };

    let (fill, stroke, text) = if enabled {
        (fill, stroke, text)
    } else {
        (
            tokens.panel_alt,
            Stroke::new(1.0, tokens.border),
            tokens.text_faint,
        )
    };

    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(RADIUS_MD),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    let pos = pos2(
        rect.center().x - galley.size().x / 2.0,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(pos, galley, text);

    if enabled && hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Search,
    Close,
    Refresh,
    Sun,
    Moon,
    Folder,
    Plus,
    Check,
    Calendar,
    List,
}

pub fn icon_button(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tooltip: &str,
    active: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let hovered = response.hovered();
    let enabled = ui.is_enabled();
    let base = tokens.panel;
    let bg = if active {
        tokens.accent_soft
    } else if hovered && enabled {
        tokens.panel_hover
    } else {
        base
    };
    if bg != base {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), bg);
    }
    let color = if !enabled {
        tokens.text_faint
    } else if active {
        tokens.accent
    } else if hovered {
        tokens.text
    } else {
        tokens.text_muted
    };
    paint_icon(ui.painter(), rect.shrink(9.0), icon, color, bg);
    if enabled {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.on_hover_text(tooltip)
}

/// Compact full-width control used in the filter and tag sidebars.
pub fn sidebar_row(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    count: usize,
    dot: Option<Color32>,
    selected: bool,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);

    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.accent_soft);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_hover);
    }

    let text_left = if dot.is_some() {
        if let Some(color) = dot {
            ui.painter()
                .circle_filled(pos2(rect.left() + 13.0, rect.center().y), 3.0, color);
        }
        rect.left() + 25.0
    } else {
        rect.left() + 10.0
    };
    let text_color = if selected {
        tokens.accent
    } else if hovered {
        tokens.text
    } else {
        tokens.text_muted
    };
    ui.painter().text(
        pos2(text_left, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::medium(12.5),
        text_color,
    );
    if count > 0 {
        ui.painter().text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            fonts::medium(10.5),
            if selected {
                tokens.accent
            } else {
                tokens.text_faint
            },
        );
    }
    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    response
}

/// A sidebar row for a list folder, with a folder glyph instead of a dot.
pub fn sidebar_list_row(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    count: usize,
    selected: bool,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if selected {
        tokens.accent_soft
    } else if hovered {
        tokens.panel_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), fill);
    }

    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 15.0, rect.center().y), vec2(13.0, 13.0));
    paint_icon(
        ui.painter(),
        icon_rect,
        Icon::Folder,
        if selected {
            tokens.accent
        } else {
            tokens.text_faint
        },
        if hovered {
            tokens.panel_hover
        } else {
            tokens.panel
        },
    );

    let text_color = if selected {
        tokens.accent
    } else if hovered {
        tokens.text
    } else {
        tokens.text_muted
    };
    let text_left = rect.left() + 29.0;
    let text_right = rect.right() - if count > 0 { 34.0 } else { 10.0 };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::medium(12.5), text_color);
    let clip = Rect::from_min_max(
        pos2(text_left, rect.top() + 4.0),
        pos2(text_right, rect.bottom() - 4.0),
    );
    ui.painter().with_clip_rect(clip).galley(
        pos2(text_left, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );

    if count > 0 {
        ui.painter().text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            fonts::medium(10.5),
            if selected {
                tokens.accent
            } else {
                tokens.text_faint
            },
        );
    }
    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    response
}

/// A compact folder + name chip shown on task rows inside a list.
pub fn list_pill(ui: &mut Ui, tokens: &Tokens, list: &str) {
    let galley =
        ui.painter()
            .layout_no_wrap(list.to_owned(), fonts::medium(10.0), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 27.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(9.0, 9.0));
    paint_icon(
        ui.painter(),
        icon_rect,
        Icon::Folder,
        tokens.text_faint,
        tokens.panel_alt,
    );
    ui.painter().galley(
        pos2(rect.left() + 18.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text_faint,
    );
}

pub fn section_label(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(fonts::medium(10.0))
            .color(tokens.text_faint),
    );
}

/// Compact bordered pill used for quick filters.
pub fn chip_button(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    selected: bool,
    enabled: bool,
) -> Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(11.5), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 20.0, 27.0);
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = ui.rect_contains_pointer(rect);
    let (fill, stroke, text) = if selected {
        (
            tokens.accent_soft,
            Stroke::new(1.0, tokens.accent_border),
            tokens.accent,
        )
    } else if hovered && enabled {
        (tokens.panel_hover, Stroke::NONE, tokens.text)
    } else {
        (Color32::TRANSPARENT, Stroke::NONE, tokens.text_muted)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(7),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        if enabled { text } else { tokens.text_faint },
    );
    if enabled {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn keycap(ui: &mut Ui, tokens: &Tokens, text: &str) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), fonts::medium(9.5), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 10.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        tokens.text_faint,
    );
}

pub fn divider(ui: &mut Ui, tokens: &Tokens) {
    ui.add_space(12.0);
    let rect = ui.available_rect_before_wrap();
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1.0, tokens.border));
    ui.add_space(13.0);
}

pub fn progress_bar(ui: &mut Ui, tokens: &Tokens, fraction: f32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 5.0), Sense::hover());
    let radius = CornerRadius::same(3);
    ui.painter().rect_filled(rect, radius, tokens.border);
    if fraction > 0.0 {
        let filled = Rect::from_min_size(
            rect.min,
            vec2(
                (rect.width() * fraction.clamp(0.0, 1.0)).max(5.0),
                rect.height(),
            ),
        );
        ui.painter().rect_filled(filled, radius, tokens.accent);
    }
}

#[derive(Debug, Default)]
pub struct TaskRowResponse {
    pub select: bool,
    pub toggle: bool,
}

pub fn task_row(
    ui: &mut Ui,
    tokens: &Tokens,
    task: &Task,
    today: NaiveDate,
    selected: bool,
) -> TaskRowResponse {
    let width = ui.available_width();
    let (rect, row_response) = ui.allocate_exact_size(vec2(width, 62.0), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);

    let fill = if selected {
        tokens.accent_soft
    } else if hovered {
        tokens.panel_hover
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected {
        Stroke::new(1.0, tokens.accent_border)
    } else {
        Stroke::NONE
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_MD),
        fill,
        stroke,
        StrokeKind::Inside,
    );

    // Checkbox interaction is separate from row selection.
    let check_rect =
        Rect::from_center_size(pos2(rect.left() + 27.0, rect.center().y), vec2(24.0, 24.0));
    let check_response = ui
        .interact(
            check_rect,
            ui.scope_id().with(("task-check", task.key())),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if task.is_done() {
            "Mark as to do"
        } else {
            "Mark as done"
        });
    paint_checkbox(
        ui.painter(),
        tokens,
        check_rect.shrink(3.0),
        task.status,
        check_response.hovered(),
    );

    let due = task.due_label(today);
    let due_width = if due.is_some() { 84.0 } else { 0.0 };
    let content_rect = Rect::from_min_max(
        pos2(rect.left() + 49.0, rect.top() + 10.0),
        pos2(rect.right() - 14.0, rect.bottom() - 9.0),
    );

    ui.scope_builder(
        UiBuilder::new()
            .max_rect(content_rect)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            ui.horizontal(|ui| {
                let title_width = (ui.available_width() - due_width).max(40.0);
                let mut title =
                    RichText::new(&task.title)
                        .font(fonts::medium(14.0))
                        .color(if task.is_done() {
                            tokens.text_faint
                        } else {
                            tokens.text
                        });
                if task.is_done() {
                    title = title.strikethrough();
                }
                ui.allocate_ui_with_layout(
                    vec2(title_width, 20.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.add(egui::Label::new(title).truncate().selectable(false));
                    },
                );
                if let Some(label) = &due {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let color = if task
                            .due_date
                            .is_some_and(|date| date < today && !task.is_done())
                        {
                            tokens.danger
                        } else if task.due_date == Some(today) {
                            tokens.warning
                        } else {
                            tokens.text_faint
                        };
                        due_chip(ui, label, color);
                    });
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if let Some(list) = &task.list {
                    list_pill(ui, tokens, list);
                    ui.add_space(2.0);
                }
                priority_badge(ui, tokens, task.priority);
                ui.add_space(2.0);
                let shown = task.tags.iter().take(2);
                for tag in shown {
                    tag_pill(ui, tokens, tag);
                }
                if task.tags.len() > 2 {
                    ui.label(
                        RichText::new(format!("+{}", task.tags.len() - 2))
                            .font(fonts::medium(10.0))
                            .color(tokens.text_faint),
                    );
                }
                if task.status == Status::InProgress {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("In progress")
                                .font(fonts::medium(10.0))
                                .color(tokens.warning),
                        );
                        ui.painter().circle_filled(
                            pos2(ui.cursor().right() - 2.0, ui.cursor().center().y),
                            2.5,
                            tokens.warning,
                        );
                    });
                }
            });
        },
    );

    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let pointer_over_check = ui
        .input(|input| input.pointer.interact_pos())
        .is_some_and(|pos| check_rect.contains(pos));

    TaskRowResponse {
        select: row_response.clicked() && !pointer_over_check,
        toggle: check_response.clicked(),
    }
}

fn paint_checkbox(painter: &Painter, tokens: &Tokens, rect: Rect, status: Status, hovered: bool) {
    let radius = CornerRadius::same(5);
    match status {
        Status::Done => {
            painter.rect(
                rect,
                radius,
                tokens.success,
                Stroke::new(1.0, tokens.success),
                StrokeKind::Inside,
            );
            let c = rect.center();
            let size = rect.width();
            let points = vec![
                pos2(c.x - size * 0.22, c.y + size * 0.01),
                pos2(c.x - size * 0.05, c.y + size * 0.18),
                pos2(c.x + size * 0.24, c.y - size * 0.17),
            ];
            painter.add(Shape::line(points, Stroke::new(1.7, tokens.on_success)));
        }
        Status::InProgress => {
            painter.rect(
                rect,
                radius,
                tokens.warning_soft,
                Stroke::new(1.2, tokens.warning),
                StrokeKind::Inside,
            );
            let y = rect.center().y;
            painter.line_segment(
                [
                    pos2(rect.center().x - rect.width() * 0.22, y),
                    pos2(rect.center().x + rect.width() * 0.22, y),
                ],
                Stroke::new(1.8, tokens.warning),
            );
        }
        Status::Todo => {
            painter.rect(
                rect,
                radius,
                if hovered {
                    tokens.panel_alt
                } else {
                    Color32::TRANSPARENT
                },
                Stroke::new(
                    1.4,
                    if hovered {
                        tokens.accent_border
                    } else {
                        tokens.text_faint
                    },
                ),
                StrokeKind::Inside,
            );
        }
    }
}

pub fn priority_badge(ui: &mut Ui, tokens: &Tokens, priority: Priority) {
    let color = tokens.priority_color(priority);
    let text = priority.label();
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), fonts::medium(10.0), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 22.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), tokens.priority_soft(priority));
    ui.painter()
        .circle_filled(pos2(rect.left() + 8.0, rect.center().y), 2.5, color);
    ui.painter().galley(
        pos2(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

pub fn tag_pill(ui: &mut Ui, tokens: &Tokens, tag: &str) {
    let text = format!("#{tag}");
    let galley = ui
        .painter()
        .layout_no_wrap(text, fonts::medium(10.0), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 14.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        tokens.text_muted,
    );
}

pub fn due_chip(ui: &mut Ui, label: &str, color: Color32) {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(10.5), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 12.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .circle_filled(pos2(rect.left() + 3.0, rect.center().y), 2.5, color);
    ui.painter().galley(
        pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

/// A pill used for status/priority selection in the inspector.
pub fn selectable_pill(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    selected: bool,
    color: Color32,
) -> Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(11.0), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 22.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        Tokens::with_alpha(color, if tokens.dark { 34 } else { 26 })
    } else if hovered {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    let stroke = if selected {
        Stroke::new(1.0, Tokens::with_alpha(color, 90))
    } else {
        Stroke::new(1.0, tokens.border)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_SM),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    let text_color = if selected { color } else { tokens.text_muted };
    ui.painter().circle_filled(
        pos2(rect.left() + 9.0, rect.center().y),
        2.5,
        if selected { color } else { tokens.text_faint },
    );
    ui.painter().galley(
        pos2(rect.left() + 15.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    response
}

// ---------------------------------------------------------------------------
// Brand

pub fn brand_mark(ui: &mut Ui, tokens: &Tokens, size: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same((size * 0.28) as u8), tokens.accent);
    let font = fonts::semibold(size * 0.52);
    ui.painter().text(
        rect.center() + vec2(0.0, -0.5),
        Align2::CENTER_CENTER,
        "M",
        font,
        tokens.on_accent,
    );
    rect
}

// ---------------------------------------------------------------------------
// Vector icons (no dependency on emoji fonts)

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32, bg: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new(1.6, color);

    match icon {
        Icon::Search => {
            let center = c + vec2(-s * 0.06, -s * 0.06);
            painter.circle_stroke(center, s * 0.29, stroke);
            painter.line_segment(
                [
                    center + vec2(s * 0.21, s * 0.21),
                    center + vec2(s * 0.42, s * 0.42),
                ],
                stroke,
            );
        }
        Icon::Close => {
            painter.line_segment(
                [c + vec2(-s * 0.24, -s * 0.24), c + vec2(s * 0.24, s * 0.24)],
                stroke,
            );
            painter.line_segment(
                [c + vec2(s * 0.24, -s * 0.24), c + vec2(-s * 0.24, s * 0.24)],
                stroke,
            );
        }
        Icon::Refresh => {
            let mut points = Vec::new();
            let radius = s * 0.33;
            for i in 0..=20 {
                let angle = 0.55 + (5.3 * i as f32 / 20.0);
                points.push(c + Vec2::angled(angle) * radius);
            }
            painter.add(Shape::line(points, stroke));
            let tip = c + Vec2::angled(5.85) * radius;
            painter.line_segment([tip, tip + vec2(-s * 0.18, -s * 0.04)], stroke);
            painter.line_segment([tip, tip + vec2(-s * 0.02, -s * 0.19)], stroke);
        }
        Icon::Sun => {
            painter.circle_filled(c, s * 0.2, color);
            for i in 0..8 {
                let angle = std::f32::consts::TAU * i as f32 / 8.0;
                let dir = Vec2::angled(angle);
                painter.line_segment([c + dir * (s * 0.3), c + dir * (s * 0.45)], stroke);
            }
        }
        Icon::Moon => {
            painter.circle_filled(c, s * 0.34, color);
            painter.circle_filled(c + vec2(s * 0.17, -s * 0.19), s * 0.29, bg);
        }
        Icon::Folder => {
            let l = rect.left();
            let r = rect.right();
            let t = rect.top();
            let b = rect.bottom();
            let points = vec![
                pos2(l, t + s * 0.14),
                pos2(l + s * 0.36, t + s * 0.14),
                pos2(l + s * 0.46, t + s * 0.25),
                pos2(r, t + s * 0.25),
                pos2(r, b - s * 0.12),
                pos2(l, b - s * 0.12),
            ];
            painter.add(Shape::closed_line(points, stroke));
        }
        Icon::Plus => {
            painter.line_segment([c + vec2(-s * 0.28, 0.0), c + vec2(s * 0.28, 0.0)], stroke);
            painter.line_segment([c + vec2(0.0, -s * 0.28), c + vec2(0.0, s * 0.28)], stroke);
        }
        Icon::Check => {
            painter.add(Shape::line(
                vec![
                    c + vec2(-s * 0.28, 0.0),
                    c + vec2(-s * 0.07, s * 0.22),
                    c + vec2(s * 0.3, -s * 0.22),
                ],
                Stroke::new(1.8, color),
            ));
        }
        Icon::Calendar => {
            let box_rect = Rect::from_center_size(c, vec2(s * 0.74, s * 0.66));
            painter.rect_stroke(box_rect, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let y = box_rect.top() + box_rect.height() * 0.32;
            painter.line_segment(
                [pos2(box_rect.left(), y), pos2(box_rect.right(), y)],
                stroke,
            );
            let t = box_rect.top();
            painter.line_segment(
                [
                    pos2(box_rect.left() + box_rect.width() * 0.28, t - s * 0.06),
                    pos2(box_rect.left() + box_rect.width() * 0.28, t + s * 0.08),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(box_rect.left() + box_rect.width() * 0.72, t - s * 0.06),
                    pos2(box_rect.left() + box_rect.width() * 0.72, t + s * 0.08),
                ],
                stroke,
            );
        }
        Icon::List => {
            let left = c.x - s * 0.28;
            let right = c.x + s * 0.28;
            for (index, factor) in [0.75_f32, 1.0, 0.6].into_iter().enumerate() {
                let y = c.y + (index as f32 - 1.0) * s * 0.22;
                painter.line_segment(
                    [pos2(left, y), pos2(left + (right - left) * factor, y)],
                    stroke,
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Toasts

fn paint_copy_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.2, color);
    let back = Rect::from_min_size(
        rect.left_top() + vec2(2.0, 1.0),
        vec2(rect.width() * 0.68, rect.height() * 0.72),
    );
    let front = Rect::from_min_size(
        rect.left_top() + vec2(0.0, 3.0),
        vec2(rect.width() * 0.68, rect.height() * 0.72),
    );
    painter.rect_stroke(back, CornerRadius::same(1), stroke, StrokeKind::Inside);
    painter.rect_stroke(front, CornerRadius::same(1), stroke, StrokeKind::Inside);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct Toast {
    message: String,
    kind: ToastKind,
    born: std::time::Instant,
    copied_at: Option<std::time::Instant>,
}

#[derive(Debug, Default)]
pub struct ToastState {
    toast: Option<Toast>,
}

impl ToastState {
    pub fn info(&mut self, message: impl Into<String>) {
        self.push(message.into(), ToastKind::Info);
    }

    pub fn success(&mut self, message: impl Into<String>) {
        self.push(message.into(), ToastKind::Success);
    }

    pub fn error(&mut self, message: impl Into<String>) {
        self.push(message.into(), ToastKind::Error);
    }

    fn push(&mut self, message: String, kind: ToastKind) {
        self.toast = Some(Toast {
            message,
            kind,
            born: std::time::Instant::now(),
            copied_at: None,
        });
    }

    pub fn is_active(&self) -> bool {
        self.toast.is_some()
    }

    pub fn show(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        let Some((message, kind, born, copied_at)) = self.toast.as_ref().map(|toast| {
            (
                toast.message.clone(),
                toast.kind,
                toast.born,
                toast.copied_at,
            )
        }) else {
            return;
        };

        // Errors stay around long enough to read and copy.
        let lifetime = match kind {
            ToastKind::Error => std::time::Duration::from_secs(60),
            _ => std::time::Duration::from_millis(4200),
        };
        if born.elapsed() > lifetime {
            self.toast = None;
            return;
        }

        let accent = match kind {
            ToastKind::Info => tokens.accent,
            ToastKind::Success => tokens.success,
            ToastKind::Error => tokens.danger,
        };
        let copied = copied_at.is_some_and(|instant| instant.elapsed().as_secs_f32() < 1.5);

        egui::Area::new(egui::Id::unique("maham-toast"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -22.0))
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                let galley =
                    ui.painter()
                        .layout(message.clone(), fonts::regular(12.5), tokens.text, 420.0);
                let button_size = vec2(58.0, 24.0);
                let horizontal_padding = 30.0 + 12.0 + button_size.x + 14.0;
                let size = vec2(
                    galley.size().x + horizontal_padding,
                    (galley.size().y + 22.0).max(40.0),
                );
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                ui.painter().rect(
                    rect,
                    CornerRadius::same(RADIUS_MD),
                    tokens.panel,
                    Stroke::new(1.0, Tokens::with_alpha(accent, 90)),
                    StrokeKind::Inside,
                );
                ui.painter()
                    .circle_filled(pos2(rect.left() + 17.0, rect.center().y), 3.5, accent);
                ui.painter().galley(
                    pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0),
                    galley,
                    tokens.text,
                );

                let copy_rect = Rect::from_center_size(
                    pos2(rect.right() - 14.0 - button_size.x / 2.0, rect.center().y),
                    button_size,
                );
                let copy_response = ui
                    .interact(copy_rect, ui.scope_id().with("toast-copy"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Copy message to clipboard");
                let copy_hovered = copy_response.hovered();
                ui.painter().rect(
                    copy_rect,
                    CornerRadius::same(RADIUS_SM),
                    if copy_hovered {
                        tokens.panel_hover
                    } else {
                        tokens.panel_alt
                    },
                    Stroke::new(1.0, tokens.border),
                    StrokeKind::Inside,
                );
                let copy_icon_rect = Rect::from_center_size(
                    pos2(copy_rect.left() + 12.0, copy_rect.center().y),
                    vec2(10.0, 10.0),
                );
                paint_copy_icon(ui.painter(), copy_icon_rect, tokens.text_muted);
                ui.painter().text(
                    pos2(copy_rect.left() + 20.0, copy_rect.center().y),
                    Align2::LEFT_CENTER,
                    if copied { "Copied" } else { "Copy" },
                    fonts::medium(10.5),
                    if copied {
                        tokens.success
                    } else {
                        tokens.text_muted
                    },
                );

                if copy_response.clicked() {
                    ctx.copy_text(message.clone());
                    if let Some(toast) = self.toast.as_mut() {
                        toast.copied_at = Some(std::time::Instant::now());
                    }
                }
            });
    }
}

// ---------------------------------------------------------------------------
// Misc

pub fn field_label(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.label(
        RichText::new(text)
            .font(fonts::medium(10.5))
            .color(tokens.text_faint),
    );
}

pub fn empty_inspector(ui: &mut Ui, tokens: &Tokens) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.28);
        let (rect, _) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(12),
            tokens.panel_alt,
            Stroke::new(1.0, tokens.border),
            StrokeKind::Inside,
        );
        paint_icon(
            ui.painter(),
            rect.shrink(12.0),
            Icon::Check,
            tokens.text_faint,
            tokens.panel_alt,
        );
        ui.add_space(14.0);
        ui.label(
            RichText::new("Select a task")
                .font(fonts::semibold(14.0))
                .color(tokens.text),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new("Pick a task from the list to edit its Markdown, tags, and due date.")
                .font(fonts::regular(11.5))
                .color(tokens.text_faint),
        );
    });
}

/// Renders one result row in the command palette.
pub fn palette_row(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    hint: &str,
    selected: bool,
    enabled: bool,
    dot: Option<Color32>,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.accent_soft);
    } else if hovered && enabled {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_hover);
    }
    let text_left = if let Some(color) = dot {
        ui.painter()
            .circle_filled(pos2(rect.left() + 13.0, rect.center().y), 3.0, color);
        rect.left() + 25.0
    } else {
        rect.left() + 11.0
    };
    let text_color = if !enabled {
        tokens.text_faint
    } else if selected {
        tokens.text
    } else {
        tokens.text_muted
    };
    ui.painter().text(
        pos2(text_left, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::medium(12.5),
        text_color,
    );
    if !hint.is_empty() {
        ui.painter().text(
            pos2(rect.right() - 11.0, rect.center().y),
            Align2::RIGHT_CENTER,
            hint,
            fonts::regular(10.5),
            tokens.text_faint,
        );
    }
    if enabled {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}
