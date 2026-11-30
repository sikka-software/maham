//! Small custom-painted widgets that give Maham its visual language.
//!
//! Everything here is presentational: widgets read [`Tokens`] and render, but
//! never touch engine state. Sizes deliberately follow the token scale in
//! [`crate::theme`] so panels line up across the app.

use chrono::NaiveDate;
use egui::{
    epaint::{Shadow, Shape},
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Painter,
    Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
};
use maham_engine::{Priority, Status, Task};

use crate::fonts;
use crate::theme::{
    Tokens, CONTROL_HEIGHT, ICON_BUTTON_SIZE, RADIUS_MD, RADIUS_SM, ROW_HEIGHT, SPACE_1, SPACE_4,
};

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
    let font = fonts::medium(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let enabled = ui.is_enabled();
    let pad_x = 24.0;
    let width = if full_width {
        ui.available_width()
    } else {
        galley.size().x + pad_x
    };
    let (rect, response) = ui.allocate_exact_size(
        vec2(width.max(galley.size().x + pad_x), CONTROL_HEIGHT),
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
                tokens.panel_alt
            } else {
                tokens.card
            },
            Stroke::new(1.0, tokens.border),
            tokens.text,
        ),
        ButtonStyle::Ghost => (
            if hovered {
                tokens.panel_alt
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
            Stroke::new(
                1.0,
                if hovered {
                    tokens.danger
                } else {
                    tokens.danger_border
                },
            ),
            if hovered {
                tokens.on_accent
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
        CornerRadius::same(RADIUS_SM),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text,
    );

    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A button with a leading icon. Used for primary task-creation actions.
pub fn button_icon(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    style: ButtonStyle,
    full_width: bool,
) -> Response {
    let font = fonts::medium(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let content_width = 16.0 + 8.0 + galley.size().x;
    let width = if full_width {
        ui.available_width()
    } else {
        content_width + 24.0
    };
    let (rect, response) = ui.allocate_exact_size(
        vec2(width.max(content_width + 24.0), CONTROL_HEIGHT),
        Sense::click(),
    );
    let hovered = ui.rect_contains_pointer(rect);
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
                tokens.panel_alt
            } else {
                tokens.card
            },
            Stroke::new(1.0, tokens.border),
            tokens.text,
        ),
        ButtonStyle::Ghost => (
            if hovered {
                tokens.panel_alt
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
                tokens.on_accent
            } else {
                tokens.danger
            },
        ),
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_SM),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    let start_x = rect.center().x - content_width / 2.0;
    let icon_rect = Rect::from_center_size(pos2(start_x + 8.0, rect.center().y), vec2(16.0, 16.0));
    let icon_bg = if fill == Color32::TRANSPARENT {
        tokens.panel
    } else {
        fill
    };
    paint_icon(ui.painter(), icon_rect, icon, text, icon_bg);
    ui.painter().galley(
        pos2(start_x + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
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
    Inbox,
    Circle,
    Clock,
    CheckCircle,
    Tag,
    Flag,
    Settings,
}

pub fn icon_button(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tooltip: &str,
    active: bool,
) -> Response {
    let (rect, mut response) =
        ui.allocate_exact_size(vec2(ICON_BUTTON_SIZE, ICON_BUTTON_SIZE), Sense::click());
    let hovered = response.hovered();
    let enabled = ui.is_enabled();
    let bg = if active {
        tokens.accent_soft
    } else if hovered && enabled {
        tokens.panel_alt
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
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
    // The moon glyph is a cut-out, so it needs the colour underneath it.
    let backdrop = if bg == Color32::TRANSPARENT {
        tokens.panel
    } else {
        bg
    };
    paint_icon(ui.painter(), rect.shrink(8.0), icon, color, backdrop);
    if enabled {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    response.on_hover_text(tooltip)
}

// ---------------------------------------------------------------------------
// Navigation rows

/// Compact full-width navigation row used in the sidebar.
pub fn sidebar_row(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    count: usize,
    selected: bool,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);

    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
        ui.painter().rect_filled(
            Rect::from_center_size(pos2(rect.left() + 4.0, rect.center().y), vec2(2.0, 16.0)),
            CornerRadius::same(1),
            tokens.accent,
        );
    } else if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_hover);
    }

    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0));
    paint_icon(
        ui.painter(),
        icon_rect,
        icon,
        if selected {
            tokens.accent
        } else if hovered {
            tokens.text
        } else {
            tokens.text_faint
        },
        if hovered {
            tokens.panel_hover
        } else {
            tokens.panel
        },
    );

    let text_color = if selected || hovered {
        tokens.text
    } else {
        tokens.text_muted
    };
    ui.painter().text(
        pos2(rect.left() + 34.0, rect.center().y),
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
            fonts::medium(11.0),
            if selected {
                tokens.text_muted
            } else {
                tokens.text_faint
            },
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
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
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if selected {
        tokens.panel_alt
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
        Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), vec2(14.0, 14.0));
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

    let text_color = if selected || hovered {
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
            fonts::medium(11.0),
            if selected {
                tokens.text_muted
            } else {
                tokens.text_faint
            },
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A compact folder + name chip shown on task rows inside a list.
pub fn list_pill(ui: &mut Ui, tokens: &Tokens, list: &str) {
    let galley =
        ui.painter()
            .layout_no_wrap(list.to_owned(), fonts::medium(10.5), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 27.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_SM),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(10.0, 10.0));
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
        tokens.text_muted,
    );
}

pub fn section_label(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(fonts::medium(11.0))
            .color(tokens.text_faint),
    );
}

pub fn keycap(ui: &mut Ui, tokens: &Tokens, text: &str) -> Rect {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), fonts::medium(10.0), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 12.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_SM),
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
    rect
}

/// Configuration for the shared search field.
pub struct SearchInput<'a> {
    pub width: f32,
    pub height: f32,
    pub text_size: f32,
    pub icon_size: f32,
    pub placeholder: &'a str,
    pub hint: Option<&'a str>,
    pub hint_tooltip: Option<&'a str>,
    pub id_salt: &'a str,
}

pub struct SearchInputResponse {
    pub text: Response,
    pub hint_clicked: bool,
}

/// A search field with an icon, placeholder, text edit, and optional shortcut
/// badge. Everything is positioned against the same text row so the icon,
/// placeholder, typed text, and badge always share one centre line.
pub fn search_input(
    ui: &mut Ui,
    tokens: &Tokens,
    text: &mut String,
    opts: SearchInput<'_>,
) -> SearchInputResponse {
    let (outer, field_response) =
        ui.allocate_exact_size(vec2(opts.width, opts.height), Sense::click());
    let fill = if tokens.dark {
        tokens.panel_alt
    } else {
        tokens.card
    };
    let radius = CornerRadius::same(RADIUS_MD);
    ui.painter().rect(
        outer,
        radius,
        fill,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );

    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(outer)
            .layout(Layout::top_down(Align::Min)),
    );
    child.spacing_mut().interact_size.y = 20.0;

    let pad = 12.0;
    let hint_width = if opts.hint.is_some() { 20.0 } else { 0.0 };
    let hint_gap = if opts.hint.is_some() { 8.0 } else { 0.0 };
    let icon_gap = 10.0;
    let edit_left = outer.left() + pad + opts.icon_size + icon_gap;
    let edit_right = outer.right() - pad - hint_width - hint_gap;
    let edit_rect = Rect::from_min_max(
        pos2(edit_left, outer.center().y - 10.0),
        pos2(edit_right, outer.center().y + 10.0),
    );

    let icon_rect = Rect::from_center_size(
        pos2(
            outer.left() + pad + opts.icon_size / 2.0,
            edit_rect.center().y,
        ),
        vec2(opts.icon_size, opts.icon_size),
    );
    paint_icon(
        child.painter(),
        icon_rect,
        Icon::Search,
        tokens.text_faint,
        fill,
    );

    let text_response = child.put(
        edit_rect,
        TextEdit::singleline(text)
            .font(fonts::regular(opts.text_size))
            .text_color(tokens.text)
            .hint_text("")
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .desired_width(edit_rect.width())
            .align(Align2::LEFT_CENTER)
            .id_salt(opts.id_salt),
    );

    if text.is_empty() {
        let offset = if text_response.has_focus() { 2.0 } else { 0.0 };
        child.painter().text(
            pos2(edit_rect.left() + offset, edit_rect.center().y),
            Align2::LEFT_CENTER,
            opts.placeholder,
            fonts::regular(opts.text_size),
            tokens.text_faint,
        );
    }

    let mut hint_clicked = false;
    if let Some(hint) = opts.hint {
        let hint_rect = Rect::from_center_size(
            pos2(outer.right() - pad - hint_width / 2.0, edit_rect.center().y),
            vec2(hint_width, 20.0),
        );
        let hint_response = child
            .interact(
                hint_rect,
                child.scope_id().with("search-hint"),
                Sense::click(),
            )
            .on_hover_text(opts.hint_tooltip.unwrap_or_default());
        let hovered = hint_response.hovered();
        child.painter().rect(
            hint_rect,
            CornerRadius::same(5),
            tokens.panel_alt,
            Stroke::new(1.0, tokens.border),
            StrokeKind::Inside,
        );
        child.painter().text(
            hint_rect.center() + vec2(0.0, -0.5),
            Align2::CENTER_CENTER,
            hint,
            fonts::medium(10.5),
            if hovered {
                tokens.text
            } else {
                tokens.text_muted
            },
        );
        if hovered {
            child.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        hint_clicked = hint_response.clicked();
    }

    if field_response.clicked() && !text_response.has_focus() {
        text_response.request_focus();
    }
    if text_response.has_focus() {
        child.painter().rect_stroke(
            outer,
            radius,
            Stroke::new(1.0, tokens.accent),
            StrokeKind::Inside,
        );
    }

    SearchInputResponse {
        text: text_response,
        hint_clicked,
    }
}

pub fn divider(ui: &mut Ui, tokens: &Tokens) {
    ui.add_space(SPACE_4);
    let rect = ui.available_rect_before_wrap();
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1.0, tokens.border));
    ui.add_space(SPACE_4);
}

// ---------------------------------------------------------------------------
// Selection controls

/// A shadcn-style toggle group. Returns the newly selected index.
pub fn segmented(
    ui: &mut Ui,
    tokens: &Tokens,
    salt: &str,
    options: &[(&str, Option<Color32>)],
    selected: Option<usize>,
) -> Option<usize> {
    if options.is_empty() {
        return None;
    }
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_SM),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );

    let inner = rect.shrink(3.0);
    let segment_width = inner.width() / options.len() as f32;
    let mut clicked = None;

    for (index, (label, dot)) in options.iter().enumerate() {
        let segment = Rect::from_min_size(
            pos2(inner.left() + segment_width * index as f32, inner.top()),
            vec2(segment_width, inner.height()),
        );
        let response = ui.interact(
            segment,
            ui.scope_id().with(("segment", salt, index)),
            Sense::click(),
        );
        let is_selected = selected == Some(index);
        let hovered = response.hovered();

        if is_selected {
            ui.painter().rect(
                segment,
                CornerRadius::same(4),
                tokens.card,
                Stroke::new(1.0, tokens.border_strong),
                StrokeKind::Inside,
            );
        } else if hovered {
            ui.painter()
                .rect_filled(segment, CornerRadius::same(4), tokens.panel_hover);
        }

        let text_color = if !ui.is_enabled() {
            tokens.text_faint
        } else if is_selected {
            tokens.text
        } else {
            tokens.text_muted
        };
        let galley =
            ui.painter()
                .layout_no_wrap((*label).to_owned(), fonts::medium(11.5), text_color);
        let mut text_center = segment.center();
        if let Some(color) = dot {
            let dot_offset = if galley.size().x > 0.0 {
                galley.size().x / 2.0 + 6.0
            } else {
                0.0
            };
            ui.painter().circle_filled(
                pos2(segment.center().x - dot_offset, segment.center().y),
                2.5,
                if is_selected {
                    *color
                } else {
                    tokens.text_faint
                },
            );
            text_center.x += 5.0;
        }
        ui.painter().galley(
            pos2(
                text_center.x - galley.size().x / 2.0,
                text_center.y - galley.size().y / 2.0,
            ),
            galley,
            text_color,
        );
        if response.clicked() && ui.is_enabled() {
            clicked = Some(index);
        }
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    clicked
}

/// A pill used for list selection and similar compact choices.
pub fn selectable_pill(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    selected: bool,
    color: Color32,
) -> Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(11.5), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 24.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        Tokens::with_alpha(color, if tokens.dark { 30 } else { 22 })
    } else if hovered {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    let stroke = if selected {
        Stroke::new(1.0, Tokens::with_alpha(color, 86))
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
        pos2(rect.left() + 10.0, rect.center().y),
        2.5,
        if selected { color } else { tokens.text_faint },
    );
    ui.painter().galley(
        pos2(rect.left() + 17.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The bordered container used for text inputs in the inspector.
pub fn input_frame(tokens: &Tokens) -> Frame {
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::symmetric(10, 6))
}

pub fn paint_focus_ring(ui: &Ui, tokens: &Tokens, rect: Rect) {
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_SM),
        Stroke::new(1.0, tokens.accent),
        StrokeKind::Inside,
    );
}

/// A small on/off switch used by the settings page.
pub fn switch(ui: &mut Ui, tokens: &Tokens, value: &mut bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    let hovered = response.hovered();
    if response.clicked() {
        *value = !*value;
    }

    let track = if *value {
        if hovered {
            tokens.accent_hover
        } else {
            tokens.accent
        }
    } else if hovered {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(11),
        track,
        Stroke::new(1.0, if *value { track } else { tokens.border_strong }),
        StrokeKind::Inside,
    );
    let knob_x = if *value {
        rect.right() - 11.0
    } else {
        rect.left() + 11.0
    };
    ui.painter().circle_filled(
        pos2(knob_x, rect.center().y),
        7.0,
        if *value {
            tokens.on_accent
        } else {
            tokens.text_faint
        },
    );

    if hovered {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

// ---------------------------------------------------------------------------
// Task rows

#[derive(Debug)]
pub struct TaskRowResponse {
    pub select: bool,
    pub toggle: bool,
    pub response: Response,
}

const TABLE_HEADER_HEIGHT: f32 = 32.0;
const TABLE_ROW_HEIGHT: f32 = 52.0;
const TABLE_PAD: f32 = 12.0;
const COL_PRIORITY: f32 = 76.0;
const COL_DUE: f32 = 86.0;
const COL_STATUS: f32 = 94.0;
const COL_GAP: f32 = 8.0;

fn table_columns(rect: Rect) -> (Rect, Rect, Rect, Rect) {
    let right = rect.right() - TABLE_PAD;
    let status = Rect::from_min_max(
        pos2(right - COL_STATUS, rect.top()),
        pos2(right, rect.bottom()),
    );
    let due_right = status.left() - COL_GAP;
    let due = Rect::from_min_max(
        pos2(due_right - COL_DUE, rect.top()),
        pos2(due_right, rect.bottom()),
    );
    let priority_right = due.left() - COL_GAP;
    let priority = Rect::from_min_max(
        pos2(priority_right - COL_PRIORITY, rect.top()),
        pos2(priority_right, rect.bottom()),
    );
    let task = Rect::from_min_max(
        pos2(rect.left() + 44.0, rect.top()),
        pos2(priority.left() - 12.0, rect.bottom()),
    );
    (task, priority, due, status)
}

pub fn table_header(ui: &mut Ui, tokens: &Tokens) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, TABLE_HEADER_HEIGHT), Sense::hover());
    let (task, priority, due, status) = table_columns(rect);

    ui.painter().rect_filled(
        Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.bottom() - 1.0)),
        CornerRadius {
            nw: RADIUS_MD,
            ne: RADIUS_MD,
            sw: 0,
            se: 0,
        },
        tokens.panel_alt,
    );
    ui.painter().hline(
        egui::Rangef::new(rect.left(), rect.right()),
        rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.border),
    );

    let font = fonts::medium(10.5);
    let color = tokens.text_faint;
    let y = rect.center().y;
    ui.painter().text(
        pos2(task.left(), y),
        Align2::LEFT_CENTER,
        "TASK",
        font.clone(),
        color,
    );
    ui.painter().text(
        pos2(priority.left(), y),
        Align2::LEFT_CENTER,
        "PRIORITY",
        font.clone(),
        color,
    );
    ui.painter().text(
        pos2(due.left(), y),
        Align2::LEFT_CENTER,
        "DUE DATE",
        font.clone(),
        color,
    );
    ui.painter().text(
        pos2(status.right(), y),
        Align2::RIGHT_CENTER,
        "STATUS",
        font,
        color,
    );
}

pub fn task_table_row(
    ui: &mut Ui,
    tokens: &Tokens,
    task: &Task,
    today: NaiveDate,
    selected: bool,
    is_last: bool,
) -> TaskRowResponse {
    let (rect, row_response) =
        ui.allocate_exact_size(vec2(ui.available_width(), TABLE_ROW_HEIGHT), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let (task_col, priority_col, due_col, status_col) = table_columns(rect);

    if selected || hovered {
        let inset = Rect::from_min_max(
            rect.left_top() + vec2(4.0, 1.0),
            rect.right_bottom() - vec2(4.0, 1.0),
        );
        ui.painter().rect_filled(
            inset,
            CornerRadius::same(RADIUS_SM),
            if selected {
                tokens.accent_soft
            } else {
                tokens.panel_alt
            },
        );
    }
    if selected {
        ui.painter().rect_filled(
            Rect::from_center_size(pos2(rect.left() + 4.0, rect.center().y), vec2(2.0, 18.0)),
            CornerRadius::same(1),
            tokens.accent,
        );
    }
    if !is_last {
        ui.painter().hline(
            egui::Rangef::new(rect.left() + 12.0, rect.right() - 12.0),
            rect.bottom() - 0.5,
            Stroke::new(1.0, tokens.border),
        );
    }

    let check_rect =
        Rect::from_center_size(pos2(rect.left() + 23.0, rect.center().y), vec2(18.0, 18.0));
    let check_response = ui
        .interact(
            check_rect,
            ui.scope_id().with(("table-check", task.key())),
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
        check_rect,
        task.status,
        check_response.hovered(),
    );

    // Titles sit above the list/tag line when a task has metadata; without any
    // metadata they are centred in the whole row instead of leaving an empty
    // gap underneath.
    let has_meta = task.list.is_some() || !task.tags.is_empty();
    let title_rect = if has_meta {
        Rect::from_min_max(
            pos2(task_col.left(), rect.top() + 8.0),
            pos2(task_col.right(), rect.top() + 28.0),
        )
    } else {
        Rect::from_min_max(
            pos2(task_col.left(), rect.top()),
            pos2(task_col.right(), rect.bottom()),
        )
    };
    let title_color = if task.is_done() {
        tokens.text_faint
    } else {
        tokens.text
    };
    let title_painter = ui.painter().with_clip_rect(title_rect);
    let title_galley =
        title_painter.layout_no_wrap(task.title.clone(), fonts::medium(14.0), title_color);
    let title_width = title_galley.size().x.min(title_rect.width());
    title_painter.galley(
        pos2(
            title_rect.left(),
            title_rect.center().y - title_galley.size().y / 2.0,
        ),
        title_galley,
        title_color,
    );
    if task.is_done() {
        title_painter.hline(
            egui::Rangef::new(title_rect.left(), title_rect.left() + title_width),
            title_rect.center().y,
            Stroke::new(1.0, title_color),
        );
    }

    let meta_y = rect.top() + 38.0;
    let clip = Rect::from_min_max(
        pos2(task_col.left(), meta_y - 8.0),
        pos2(task_col.right(), meta_y + 8.0),
    );
    let painter = ui.painter().with_clip_rect(clip);
    let mut x = task_col.left();
    if let Some(list) = &task.list {
        let icon_rect = Rect::from_center_size(pos2(x + 5.0, meta_y), vec2(10.0, 10.0));
        paint_icon(
            &painter,
            icon_rect,
            Icon::Folder,
            tokens.text_faint,
            tokens.card,
        );
        x += 14.0;
        let galley = painter.layout_no_wrap(list.clone(), fonts::regular(11.0), tokens.text_muted);
        let width = galley.size().x;
        painter.galley(
            pos2(x, meta_y - galley.size().y / 2.0),
            galley,
            tokens.text_muted,
        );
        x += width + 10.0;
    }
    for tag in task.tags.iter().take(3) {
        let text = format!("#{tag}");
        let galley = painter.layout_no_wrap(text, fonts::regular(11.0), tokens.text_faint);
        let width = galley.size().x;
        painter.galley(
            pos2(x, meta_y - galley.size().y / 2.0),
            galley,
            tokens.text_faint,
        );
        x += width + 8.0;
    }

    let priority_color = tokens.priority_color(task.priority);
    let flag_rect = Rect::from_center_size(
        pos2(priority_col.left() + 6.0, rect.center().y),
        vec2(12.0, 12.0),
    );
    paint_icon(
        ui.painter(),
        flag_rect,
        Icon::Flag,
        priority_color,
        if selected {
            tokens.accent_soft
        } else {
            tokens.card
        },
    );
    ui.painter().text(
        pos2(priority_col.left() + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        task.priority.label(),
        fonts::medium(11.5),
        priority_color,
    );

    if let Some(label) = task.due_label(today) {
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
        let icon_rect = Rect::from_center_size(
            pos2(due_col.left() + 6.0, rect.center().y),
            vec2(12.0, 12.0),
        );
        paint_icon(
            ui.painter(),
            icon_rect,
            Icon::Calendar,
            color,
            if selected {
                tokens.accent_soft
            } else {
                tokens.card
            },
        );
        ui.painter().text(
            pos2(due_col.left() + 18.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            fonts::medium(11.5),
            color,
        );
    }

    let status = task.status;
    let color = tokens.status_color(status);
    let galley = ui
        .painter()
        .layout_no_wrap(status.label().to_owned(), fonts::medium(11.0), color);
    let pill_width = (galley.size().x + 24.0).min(status_col.width());
    let pill_rect = Rect::from_min_max(
        pos2(status_col.right() - pill_width, rect.center().y - 11.0),
        pos2(status_col.right(), rect.center().y + 11.0),
    );
    let fill = match status {
        Status::Todo => tokens.panel_alt,
        Status::InProgress => tokens.warning_soft,
        Status::Done => Tokens::with_alpha(tokens.success, 26),
    };
    ui.painter().rect(
        pill_rect,
        CornerRadius::same(RADIUS_SM),
        fill,
        Stroke::new(1.0, Tokens::with_alpha(color, 64)),
        StrokeKind::Inside,
    );
    ui.painter().circle_filled(
        pos2(pill_rect.left() + 10.0, pill_rect.center().y),
        2.5,
        color,
    );
    ui.painter().galley(
        pos2(
            pill_rect.left() + 17.0,
            pill_rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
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
        response: row_response,
    }
}

/// Payload carried between columns while a board card is being dragged.
#[derive(Debug, Clone)]
pub struct BoardDrag {
    pub key: String,
}

pub fn board_card(
    ui: &mut Ui,
    tokens: &Tokens,
    task: &Task,
    today: NaiveDate,
    selected: bool,
) -> TaskRowResponse {
    let width = ui.available_width();
    let frame = Frame::NONE
        .fill(if selected {
            tokens.accent_soft
        } else {
            tokens.card
        })
        .stroke(Stroke::new(
            1.0,
            if selected {
                tokens.accent_border
            } else {
                tokens.border
            },
        ))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(12));
    let inner = frame.show(ui, |ui| {
        ui.set_width((width - 24.0).max(80.0));
        ui.vertical(|ui| {
            let mut title =
                RichText::new(&task.title)
                    .font(fonts::medium(13.5))
                    .color(if task.is_done() {
                        tokens.text_faint
                    } else {
                        tokens.text
                    });
            if task.is_done() {
                title = title.strikethrough();
            }
            ui.add(egui::Label::new(title).wrap().selectable(false));

            if task.list.is_some() || !task.tags.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if let Some(list) = &task.list {
                        list_pill(ui, tokens, list);
                    }
                    for tag in task.tags.iter().take(2) {
                        tag_pill(ui, tokens, tag);
                    }
                });
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                priority_badge(ui, tokens, task.priority);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(label) = task.due_label(today) {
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
                        due_chip(ui, &label, color);
                    }
                });
            });
        });
    });

    let response = ui.interact(
        inner.response.rect,
        ui.scope_id().with(("board-card", task.key())),
        Sense::click_and_drag(),
    );
    if response.drag_started_by(egui::PointerButton::Primary) {
        egui::DragAndDrop::set_payload(ui.ctx(), BoardDrag { key: task.key() });
    }
    let dragging = response.dragged_by(egui::PointerButton::Primary);

    if response.hovered() && !dragging {
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0, tokens.border_strong),
            StrokeKind::Inside,
        );
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }

    if dragging {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        // Dim the card in its column while the drag ghost follows the pointer.
        ui.painter().rect_filled(
            inner.response.rect,
            CornerRadius::same(RADIUS_MD),
            Tokens::with_alpha(tokens.bg, 168),
        );
        paint_board_drag_ghost(ui, tokens, task, &response);
    }

    TaskRowResponse {
        select: response.clicked(),
        toggle: false,
        response,
    }
}

fn paint_board_drag_ghost(ui: &Ui, tokens: &Tokens, task: &Task, response: &Response) {
    let Some(pointer) = ui.ctx().pointer_interact_pos() else {
        return;
    };
    let width = response.rect.width().clamp(160.0, 280.0);
    let rect = Rect::from_min_size(pointer + vec2(14.0, 14.0), vec2(width, 48.0));
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        ui.scope_id().with("board-drag-ghost"),
    ));

    painter.rect(
        rect,
        CornerRadius::same(RADIUS_MD),
        tokens.card,
        Stroke::new(1.0, tokens.accent_border),
        StrokeKind::Inside,
    );

    let content = painter.with_clip_rect(rect.shrink(10.0));
    let title = content.layout_no_wrap(task.title.clone(), fonts::medium(13.0), tokens.text);
    content.galley(
        pos2(rect.left() + 12.0, rect.top() + 9.0),
        title,
        tokens.text,
    );
    content.text(
        pos2(rect.left() + 12.0, rect.bottom() - 9.0),
        Align2::LEFT_BOTTOM,
        task.status.label(),
        fonts::regular(10.5),
        tokens.status_color(task.status),
    );
}

fn paint_checkbox(painter: &Painter, tokens: &Tokens, rect: Rect, status: Status, hovered: bool) {
    let radius = CornerRadius::same(5);
    match status {
        Status::Done => {
            painter.rect(
                rect,
                radius,
                tokens.accent,
                Stroke::new(1.0, tokens.accent),
                StrokeKind::Inside,
            );
            let c = rect.center();
            let size = rect.width();
            let points = vec![
                pos2(c.x - size * 0.22, c.y + size * 0.01),
                pos2(c.x - size * 0.05, c.y + size * 0.18),
                pos2(c.x + size * 0.24, c.y - size * 0.17),
            ];
            painter.add(Shape::line(points, Stroke::new(1.7, tokens.on_accent)));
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
                    pos2(rect.center().x - rect.width() * 0.20, y),
                    pos2(rect.center().x + rect.width() * 0.20, y),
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
                        tokens.accent
                    } else {
                        tokens.border_strong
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
            .layout_no_wrap(text.to_owned(), fonts::medium(10.5), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 22.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(RADIUS_SM),
        tokens.priority_soft(priority),
    );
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
        .layout_no_wrap(text, fonts::medium(10.5), Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 14.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_SM),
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

/// A compact tag filter chip for the sidebar.
pub fn tag_chip(ui: &mut Ui, tokens: &Tokens, tag: &str, count: usize, selected: bool) -> Response {
    let label = format!("#{tag}");
    let label_galley =
        ui.painter()
            .layout_no_wrap(label, fonts::medium(11.0), Color32::PLACEHOLDER);
    let count_galley = ui.painter().layout_no_wrap(
        count.to_string(),
        fonts::regular(10.0),
        Color32::PLACEHOLDER,
    );
    let width = label_galley.size().x + 8.0 + count_galley.size().x + 16.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    let hovered = response.hovered();
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_SM),
        if selected {
            tokens.accent_soft
        } else if hovered {
            tokens.panel_hover
        } else {
            tokens.panel_alt
        },
        Stroke::new(
            1.0,
            if selected {
                tokens.accent_border
            } else {
                tokens.border
            },
        ),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(
            rect.left() + 8.0,
            rect.center().y - label_galley.size().y / 2.0,
        ),
        label_galley,
        if selected {
            tokens.accent
        } else {
            tokens.text_muted
        },
    );
    ui.painter().galley(
        pos2(
            rect.right() - 8.0 - count_galley.size().x,
            rect.center().y - count_galley.size().y / 2.0,
        ),
        count_galley,
        tokens.text_faint,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn due_chip(ui: &mut Ui, label: &str, color: Color32) {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::medium(11.0), Color32::PLACEHOLDER);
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

// ---------------------------------------------------------------------------
// Brand

/// The Maham symbol from `assets/brand/maham-symbol.svg`.
///
/// egui fills only convex paths, so the mark is split into its body below the
/// V notch and the two upper arms. Keep these anchors in sync with the SVG;
/// `brand_symbol_matches_the_svg_asset` guards the values.
const BRAND_SYMBOL_WIDTH: f32 = 95.703;
const BRAND_SYMBOL_HEIGHT: f32 = 95.807;

fn paint_brand_symbol(painter: &Painter, rect: Rect, color: Color32) {
    let scale = rect.width().min(rect.height()) / BRAND_SYMBOL_HEIGHT;
    let origin = rect.center()
        - vec2(
            BRAND_SYMBOL_WIDTH * scale / 2.0,
            BRAND_SYMBOL_HEIGHT * scale / 2.0,
        );
    let point = |x: f32, y: f32| origin + vec2(x * scale, y * scale);
    let parts = [
        vec![
            point(0.0, 31.153),
            point(BRAND_SYMBOL_WIDTH, 31.153),
            point(BRAND_SYMBOL_WIDTH, BRAND_SYMBOL_HEIGHT),
            point(0.0, BRAND_SYMBOL_HEIGHT),
        ],
        vec![
            point(0.0, 0.652),
            point(0.731, 0.104),
            point(47.121, 31.153),
            point(0.0, 32.0),
        ],
        vec![
            point(48.582, 31.153),
            point(94.972, 0.104),
            point(BRAND_SYMBOL_WIDTH, 0.652),
            point(BRAND_SYMBOL_WIDTH, 32.0),
        ],
    ];
    for points in parts {
        painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    }
}

pub fn brand_mark(ui: &mut Ui, tokens: &Tokens, size: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same((size * 0.26) as u8), tokens.accent);
    paint_brand_symbol(ui.painter(), rect.shrink(size * 0.23), tokens.on_accent);
    rect
}

// ---------------------------------------------------------------------------
// Vector icons (no dependency on emoji fonts)

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32, bg: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new(1.5, color);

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
        Icon::Inbox => {
            let l = rect.left();
            let r = rect.right();
            let t = rect.top();
            let b = rect.bottom();
            painter.rect_stroke(
                Rect::from_min_max(pos2(l, t + s * 0.14), pos2(r, b - s * 0.12)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Inside,
            );
            painter.add(Shape::line(
                vec![
                    pos2(l, t + s * 0.48),
                    pos2(l + s * 0.24, t + s * 0.48),
                    pos2(l + s * 0.32, b - s * 0.24),
                    pos2(r - s * 0.32, b - s * 0.24),
                    pos2(r - s * 0.24, t + s * 0.48),
                    pos2(r, t + s * 0.48),
                ],
                stroke,
            ));
        }
        Icon::Circle => {
            painter.circle_stroke(c, s * 0.34, stroke);
        }
        Icon::Clock => {
            painter.circle_stroke(c, s * 0.34, stroke);
            painter.line_segment([c, c + vec2(0.0, -s * 0.2)], stroke);
            painter.line_segment([c, c + vec2(s * 0.15, s * 0.04)], stroke);
        }
        Icon::CheckCircle => {
            painter.circle_stroke(c, s * 0.34, stroke);
            painter.add(Shape::line(
                vec![
                    c + vec2(-s * 0.16, 0.0),
                    c + vec2(-s * 0.03, s * 0.13),
                    c + vec2(s * 0.18, -s * 0.14),
                ],
                stroke,
            ));
        }
        Icon::Tag => {
            let l = rect.left();
            let r = rect.right();
            let t = rect.top();
            let b = rect.bottom();
            painter.add(Shape::closed_line(
                vec![
                    pos2(l + s * 0.14, t + s * 0.18),
                    pos2(l + s * 0.52, t + s * 0.18),
                    pos2(r - s * 0.12, c.y),
                    pos2(l + s * 0.52, b - s * 0.18),
                    pos2(l + s * 0.14, b - s * 0.18),
                ],
                stroke,
            ));
            painter.circle_filled(pos2(l + s * 0.26, t + s * 0.3), s * 0.05, color);
        }
        Icon::Flag => {
            let pole_x = rect.left() + s * 0.24;
            painter.line_segment(
                [
                    pos2(pole_x, rect.top() + s * 0.1),
                    pos2(pole_x, rect.bottom() - s * 0.08),
                ],
                stroke,
            );
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(pole_x, rect.top() + s * 0.1),
                    pos2(rect.right() - s * 0.12, rect.top() + s * 0.2),
                    pos2(pole_x, rect.top() + s * 0.4),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Settings => {
            painter.circle_stroke(c, s * 0.2, stroke);
            painter.circle_filled(c, s * 0.06, color);
            for i in 0..8 {
                let angle = std::f32::consts::TAU * i as f32 / 8.0;
                let dir = Vec2::angled(angle);
                painter.line_segment([c + dir * (s * 0.3), c + dir * (s * 0.4)], stroke);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Toasts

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
        let is_error = kind == ToastKind::Error;

        // Lay the toast out by hand so the accent dot, message, and controls
        // always share clean gaps and the message can wrap without colliding
        // with the dot or the close button.
        let message_galley = ctx.fonts_mut(|fonts| {
            fonts.layout(message.clone(), fonts::regular(12.5), tokens.text, 420.0)
        });
        let dot_width = 14.0;
        let gap = 10.0;
        let copy_width = 52.0;
        let close_width = 22.0;
        let content_width = dot_width
            + gap
            + message_galley.size().x
            + if is_error { gap + copy_width } else { 0.0 }
            + gap
            + close_width;
        let content_height = message_galley.size().y.max(22.0);

        let frame = Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(Margin::symmetric(14, 10))
            .shadow(Shadow {
                offset: [0, 8],
                blur: 24,
                spread: 0,
                color: tokens.shadow,
            });

        let mut dismissed = false;
        let mut copied_now = false;

        egui::Area::new(egui::Id::unique("maham-toast"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(content_width, content_height), Sense::hover());
                    let painter = ui.painter();

                    painter.circle_filled(
                        pos2(rect.left() + dot_width / 2.0, rect.center().y),
                        3.5,
                        accent,
                    );
                    painter.galley(
                        pos2(
                            rect.left() + dot_width + gap,
                            rect.center().y - message_galley.size().y / 2.0,
                        ),
                        message_galley.clone(),
                        tokens.text,
                    );

                    if is_error {
                        let copy_rect = Rect::from_center_size(
                            pos2(
                                rect.left()
                                    + dot_width
                                    + gap
                                    + message_galley.size().x
                                    + gap
                                    + copy_width / 2.0,
                                rect.center().y,
                            ),
                            vec2(copy_width, 24.0),
                        );
                        let copy = ui.interact(
                            copy_rect,
                            ui.scope_id().with("toast-copy"),
                            Sense::click(),
                        );
                        let hovered = copy.hovered();
                        if hovered {
                            painter.rect_filled(
                                copy_rect,
                                CornerRadius::same(RADIUS_SM),
                                tokens.panel_alt,
                            );
                        }
                        painter.text(
                            copy_rect.center(),
                            Align2::CENTER_CENTER,
                            if copied { "Copied" } else { "Copy" },
                            fonts::medium(11.0),
                            if copied {
                                tokens.success
                            } else if hovered {
                                tokens.text
                            } else {
                                tokens.text_muted
                            },
                        );
                        let copy = if hovered {
                            copy.on_hover_cursor(CursorIcon::PointingHand)
                        } else {
                            copy
                        };
                        if copy.clicked() {
                            ctx.copy_text(message.clone());
                            copied_now = true;
                        }
                    }

                    let close_rect = Rect::from_center_size(
                        pos2(rect.right() - close_width / 2.0, rect.center().y),
                        vec2(close_width, 22.0),
                    );
                    let close = ui.interact(
                        close_rect,
                        ui.scope_id().with("toast-close"),
                        Sense::click(),
                    );
                    let hovered = close.hovered();
                    if hovered {
                        painter.rect_filled(
                            close_rect,
                            CornerRadius::same(RADIUS_SM),
                            tokens.panel_alt,
                        );
                    }
                    paint_icon(
                        painter,
                        close_rect.shrink(5.0),
                        Icon::Close,
                        if hovered {
                            tokens.text
                        } else {
                            tokens.text_faint
                        },
                        tokens.card,
                    );
                    let close = if hovered {
                        close.on_hover_cursor(CursorIcon::PointingHand)
                    } else {
                        close
                    };
                    if close.clicked() {
                        dismissed = true;
                    }
                });
            });

        if copied_now {
            if let Some(toast) = self.toast.as_mut() {
                toast.copied_at = Some(std::time::Instant::now());
            }
        }
        if dismissed {
            self.toast = None;
        }
    }
}

// ---------------------------------------------------------------------------
// Misc

pub fn field_label(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.label(
        RichText::new(text)
            .font(fonts::medium(11.5))
            .color(tokens.text_muted),
    );
}

pub fn empty_inspector(ui: &mut Ui, tokens: &Tokens) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.28);
        let (rect, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_MD),
            tokens.panel_alt,
            Stroke::new(1.0, tokens.border),
            StrokeKind::Inside,
        );
        paint_icon(
            ui.painter(),
            rect.shrink(13.0),
            Icon::Check,
            tokens.text_faint,
            tokens.panel_alt,
        );
        ui.add_space(SPACE_4);
        ui.label(
            RichText::new("Select a task")
                .font(fonts::semibold(14.0))
                .color(tokens.text),
        );
        ui.add_space(SPACE_1);
        ui.label(
            RichText::new("Pick a task from the list to edit its Markdown, tags, and due date.")
                .font(fonts::regular(12.0))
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
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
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
            fonts::regular(11.0),
            tokens.text_faint,
        );
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn brand_symbol_matches_the_svg_asset() {
        let svg = include_str!("../../../assets/brand/maham-symbol.svg");

        assert!(svg.contains("viewBox=\"0 0 95.703 95.807\""));
        for anchor in [
            "M0 94.894",
            "L0 0.652",
            "C0 0.043 0.244 -0.139 0.731 0.104",
            "L47.121 31.153",
            "L94.972 0.104",
            "C95.459 -0.139 95.703 0.043 95.703 0.652",
            "L95.703 94.894",
        ] {
            assert!(
                svg.contains(anchor),
                "brand symbol changed: missing `{anchor}`"
            );
        }
    }
}
