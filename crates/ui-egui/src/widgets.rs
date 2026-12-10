//! Small custom-painted widgets that give Maham its visual language.
//!
//! Everything here is presentational: widgets read [`Tokens`] and render, but
//! never touch engine state. Sizes deliberately follow the token scale in
//! [`crate::theme`] so panels line up across the app.

use chrono::{Local, NaiveDate};
use egui::{
    epaint::{Shadow, Shape},
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Painter,
    Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui, UiBuilder,
    WidgetInfo,
};
use maham_engine::{list_name, Priority, SubtaskRollup, Task};

use crate::fonts;
use crate::formats::{self, DateFormat, Formats};
use crate::theme::{
    Tokens, CONTROL_HEIGHT, ICON_BUTTON_SIZE, RADIUS_MD, RADIUS_SM, SPACE_1, SPACE_4,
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
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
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
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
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
    Folder,
    FolderSymlink,
    Plus,
    Minus,
    SquarePen,
    Sparkles,
    Check,
    Calendar,
    List,
    Inbox,
    Circle,
    Clock,
    Play,
    Pause,
    CheckCheck,
    UserCheck,
    CheckCircle,
    Tag,
    Flag,
    Home,
    Grid,
    Board,
    ChevronUp,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Sliders,
    Settings,
    Layers,
    SortAsc,
    SortDesc,
    Planet,
    Map,
    MapPin,
    Users,
    UserPlus,
    Doc,
    Chart,
    Trophy,
    More,
    Flask,
    Download,
    CalendarDays,
    ArrowLeft,
    ArrowRight,
    Comment,
    Bell,
    Send,
    Panel,
    Ellipsis,
    ExternalLink,
    Pencil,
    Trash,
    Smile,
    SmilePlus,
    Paperclip,
    Mic,
    AtSign,
    Star,
    Maximize,
    Cursor,
    Hand,
    Sticky,
    Square,
    Connector,
    Undo,
    Redo,
    Repeat,
    Eye,
    Archive,
    ArchiveRestore,
    Lock,
    Bug,
    Lightbulb,
}

pub fn icon_button(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tooltip: &str,
    active: bool,
) -> Response {
    icon_button_sized(ui, tokens, icon, tooltip, active, ICON_BUTTON_SIZE)
}

/// An icon button with an explicit hit-box size.
///
/// ClickUp's sidebar header uses 24 px controls while its toolbars use 28 px.
/// Keeping the glyph optically centered matters more than the box size.
pub fn icon_button_sized(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tooltip: &str,
    active: bool,
    size: f32,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, tooltip));
    let hovered = response.hovered();
    let bg = if active {
        tokens.accent_soft
    } else if hovered && enabled {
        tokens.panel_hover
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
    // Keep a 14 px optical glyph at the 24 px header size and the existing
    // 16 px glyph at the 28 px toolbar size.
    let inset = if size <= 24.0 { 5.0 } else { 6.0 };
    // The X glyph has more internal padding than the other Lucide icons, so
    // it needs a larger rectangle to read at the same optical size.
    let glyph = if icon == Icon::Close {
        rect.shrink(inset - 2.0)
    } else {
        rect.shrink(inset)
    };
    paint_icon(ui.painter(), glyph, icon, color, backdrop);
    if enabled {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    response.on_hover_text(tooltip)
}

// ---------------------------------------------------------------------------
// Navigation rows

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
    /// Draw an accent outline while the field has keyboard focus. Turn this
    /// off when the field lives inside a larger outlined container.
    pub focus_ring: bool,
    /// Fill behind the field. `None` uses the shared input colour; pass
    /// [`Color32::TRANSPARENT`] for fields drawn inside their own outline.
    pub background: Option<Color32>,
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
    let fill = opts.background.unwrap_or(if tokens.dark {
        tokens.input
    } else {
        tokens.card
    });
    let radius = CornerRadius::same(RADIUS_MD);
    ui.painter()
        .rect(outer, radius, fill, Stroke::NONE, StrokeKind::Inside);

    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(outer)
            .layout(Layout::top_down(Align::Min)),
    );
    child.spacing_mut().interact_size.y = 20.0;

    let pad = 9.0;
    let hint_width = 20.0;
    let icon_gap = 10.0;
    let edit_left = outer.left() + pad + opts.icon_size + icon_gap;
    let edit_right = outer.right()
        - if opts.hint.is_some() {
            hint_width + 12.0
        } else {
            10.0
        };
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

    let text_response = child
        .put(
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
        )
        .accessible_name(opts.placeholder);

    let placeholder_rect = if text.is_empty() {
        let offset = if text_response.has_focus() { 2.0 } else { 0.0 };
        let galley = child.painter().layout_no_wrap(
            opts.placeholder.to_owned(),
            fonts::regular(opts.text_size),
            tokens.text_muted,
        );
        let rect = Rect::from_min_size(
            pos2(
                edit_rect.left() + offset,
                edit_rect.center().y - galley.size().y / 2.0,
            ),
            galley.size(),
        );
        child.painter().galley(rect.min, galley, tokens.text_muted);
        Some(rect)
    } else {
        None
    };

    let mut hint_clicked = false;
    if let Some(hint) = opts.hint {
        let (hint_rect, boxed) = match placeholder_rect {
            Some(placeholder) => (
                Rect::from_min_size(
                    pos2(placeholder.right() + 6.0, edit_rect.center().y - 10.0),
                    vec2(hint_width.max(28.0), 20.0),
                ),
                false,
            ),
            None => (
                Rect::from_center_size(
                    pos2(outer.right() - 16.0, edit_rect.center().y),
                    vec2(hint_width, 20.0),
                ),
                true,
            ),
        };
        let hint_response = child
            .interact(
                hint_rect,
                child.scope_id().with("search-hint"),
                Sense::click(),
            )
            .on_hover_text(opts.hint_tooltip.unwrap_or_default());
        let hovered = hint_response.hovered();
        if boxed {
            child.painter().rect(
                hint_rect,
                CornerRadius::same(5),
                tokens.panel_alt,
                Stroke::new(1.0, tokens.border),
                StrokeKind::Inside,
            );
        }
        child.painter().text(
            pos2(hint_rect.left(), hint_rect.center().y),
            Align2::LEFT_CENTER,
            hint,
            fonts::regular(opts.text_size),
            if hovered {
                tokens.text_muted
            } else {
                tokens.text_faint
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
    if text_response.has_focus() && opts.focus_ring {
        child.painter().rect_stroke(
            outer,
            radius,
            Stroke::new(tokens.outline_width, tokens.accent),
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
    ui.add_space(13.0);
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
        response.widget_info(|| {
            WidgetInfo::selected(Role::Button, ui.is_enabled(), is_selected, *label)
        });
        let hovered = response.hovered();

        if is_selected {
            ui.painter().rect(
                segment,
                CornerRadius::same(4),
                tokens.card,
                Stroke::new(tokens.outline_width, tokens.border_strong),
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
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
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
        Stroke::new(tokens.outline_width, tokens.accent),
        StrokeKind::Inside,
    );
}

/// A small on/off switch used by the settings page.
pub fn switch(ui: &mut Ui, tokens: &Tokens, label: &str, value: &mut bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    let enabled = ui.is_enabled();
    let checked = *value;
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, label));
    let hovered = enabled && response.hovered();
    if response.clicked() && enabled {
        *value = !*value;
    }

    let (track, border, knob) = if !enabled {
        (tokens.panel_alt, tokens.border, tokens.text_faint)
    } else if *value {
        let track = if hovered {
            tokens.accent_hover
        } else {
            tokens.accent
        };
        (track, track, tokens.on_accent)
    } else if hovered {
        (tokens.panel_hover, tokens.border_strong, tokens.text_faint)
    } else {
        (tokens.panel_alt, tokens.border_strong, tokens.text_faint)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(11),
        track,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let knob_x = if *value {
        rect.right() - 11.0
    } else {
        rect.left() + 11.0
    };
    ui.painter()
        .circle_filled(pos2(knob_x, rect.center().y), 7.0, knob);

    if hovered {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// ClickUp-style checkbox: a 16 px rounded square with an accent fill and
/// check mark when selected, followed by a 12 px label. The whole row is the
/// hit target so the label is as easy to click as the box.
pub fn checkbox(ui: &mut Ui, tokens: &Tokens, label: &str, value: &mut bool) -> Response {
    checkbox_enabled(ui, tokens, label, value, true)
}

/// [`checkbox`] with a disabled state for options this build cannot offer.
pub fn checkbox_enabled(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    value: &mut bool,
    enabled: bool,
) -> Response {
    let box_size = 16.0;
    let gap = 8.0;
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), fonts::regular(12.0), tokens.text_muted);
    let (rect, response) = ui.allocate_exact_size(
        vec2(box_size + gap + galley.size().x, 24.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let checked = *value;
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, label));
    let hovered = enabled && ui.rect_contains_pointer(rect);
    if enabled && response.clicked() {
        *value = !*value;
    }

    let box_rect = Rect::from_center_size(
        pos2(rect.left() + box_size / 2.0, rect.center().y),
        vec2(box_size, box_size),
    );
    let fill = if *value {
        if !enabled {
            tokens.panel_alt
        } else if hovered {
            tokens.accent_hover
        } else {
            tokens.accent
        }
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if *value {
        Stroke::new(1.0, fill)
    } else if !enabled {
        Stroke::new(1.0, tokens.border)
    } else if hovered {
        Stroke::new(1.0, tokens.text_muted)
    } else {
        Stroke::new(1.0, tokens.border_strong)
    };
    ui.painter().rect(
        box_rect,
        CornerRadius::same(RADIUS_SM),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    if *value {
        let check = Stroke::new(
            1.7,
            if enabled {
                tokens.on_accent
            } else {
                tokens.text_faint
            },
        );
        let start = pos2(box_rect.left() + 4.0, box_rect.center().y + 0.5);
        let elbow = pos2(box_rect.left() + 6.8, box_rect.bottom() - 4.5);
        let end = pos2(box_rect.right() - 3.8, box_rect.top() + 4.2);
        ui.painter().line_segment([start, elbow], check);
        ui.painter().line_segment([elbow, end], check);
    }
    ui.painter().galley(
        pos2(
            box_rect.right() + gap,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        if !enabled {
            tokens.text_faint
        } else if hovered || *value {
            tokens.text
        } else {
            tokens.text_muted
        },
    );

    if hovered {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

// ---------------------------------------------------------------------------
// Board cards

#[derive(Debug)]
pub struct TaskRowResponse {
    pub select: bool,
    pub toggle: bool,
    pub response: Response,
}

/// Payload carried between columns while a board card is being dragged.
#[derive(Debug, Clone)]
pub struct BoardDrag {
    pub key: String,
}

/// Payload carried while a sidebar list is dragged onto a space or folder.
#[derive(Debug, Clone)]
pub struct ListDrag {
    pub key: String,
}

/// Payload carried while a sidebar folder is dragged onto another space.
#[derive(Debug, Clone)]
pub struct FolderDrag {
    pub key: String,
}

/// Payload carried while a sidebar space is dragged to reorder spaces.
#[derive(Debug, Clone)]
pub struct SpaceDrag {
    pub key: String,
}

pub fn board_add_card(ui: &mut Ui, tokens: &Tokens, highlight: bool) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add task"));
    if response.hovered() || highlight {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(RADIUS_SM),
            if highlight {
                tokens.accent_soft
            } else {
                tokens.panel_hover
            },
        );
    }
    paint_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(12.0, 12.0)),
        Icon::Plus,
        if response.hovered() {
            tokens.text
        } else {
            tokens.text_faint
        },
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        pos2(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Add task",
        fonts::regular(12.0),
        if response.hovered() {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn board_person_avatar(ui: &mut Ui, tokens: &Tokens, name: &str, size: f32) {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_person_avatar(ui.painter(), rect, name);
    response
        .on_hover_text(name)
        .on_hover_cursor(CursorIcon::PointingHand);
    let _ = tokens;
}

/// Paints a round initial avatar at `rect` without allocating a widget.
pub fn paint_person_avatar(painter: &Painter, rect: Rect, name: &str) {
    painter.circle_filled(rect.center(), rect.width() / 2.0, board_person_color(name));
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        board_person_initials(name),
        fonts::medium(rect.width() * 0.4),
        Color32::WHITE,
    );
}

fn board_person_initials(name: &str) -> String {
    let mut parts = name.split_whitespace();
    let first = parts.next().unwrap_or("?");
    let second = parts.next();
    let mut initials = first
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    if let Some(second) = second {
        if let Some(ch) = second.chars().next() {
            initials.push(ch.to_uppercase().next().unwrap_or(ch));
        }
    }
    initials
}

/// Compact `complete/total` label for a subtask rollup.
pub fn subtask_progress_label(rollup: SubtaskRollup) -> String {
    format!("{}/{}", rollup.completed, rollup.total)
}

/// Accent used by subtask progress: muted before work starts, success when the
/// parent is complete, and the accent colour in between.
pub fn subtask_progress_color(tokens: &Tokens, rollup: SubtaskRollup) -> Color32 {
    if rollup.is_complete() {
        tokens.success
    } else if rollup.completed == 0 {
        tokens.text_faint
    } else {
        tokens.accent
    }
}

/// Paints a rounded mini progress bar. A zero `ratio` leaves the track visible.
pub fn paint_progress_bar(
    painter: &Painter,
    rect: Rect,
    ratio: f32,
    track: Color32,
    fill: Color32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let radius = CornerRadius::same((rect.height() * 0.5).round().max(1.0) as u8);
    painter.rect_filled(rect, radius, track);
    let ratio = ratio.clamp(0.0, 1.0);
    if ratio <= 0.0 {
        return;
    }
    let filled = Rect::from_min_size(rect.min, vec2(rect.width() * ratio, rect.height()));
    painter.rect_filled(filled, radius, fill);
}

fn board_person_color(name: &str) -> Color32 {
    const COLORS: [Color32; 6] = [
        Color32::from_rgb(124, 77, 255),
        Color32::from_rgb(41, 148, 255),
        Color32::from_rgb(26, 168, 110),
        Color32::from_rgb(255, 143, 61),
        Color32::from_rgb(229, 72, 77),
        Color32::from_rgb(0, 169, 190),
    ];
    let mut hash = 0u32;
    for byte in name.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
    }
    COLORS[hash as usize % COLORS.len()]
}

/// Presentational task-type metadata for a board card.
///
/// The caller resolves the workspace type, so this widget stays independent of
/// engine config while still matching ClickUp's coloured type glyph.
#[derive(Debug, Clone, Copy)]
pub struct BoardCardType<'a> {
    pub icon: Icon,
    pub name: &'a str,
    pub color: Color32,
}

/// Board card density, persisted per saved view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardCardSize {
    Compact,
    Medium,
    Large,
}

impl BoardCardSize {
    pub fn from_key(key: &str) -> Self {
        match key.trim() {
            "compact" => Self::Compact,
            "large" => Self::Large,
            _ => Self::Medium,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct BoardCardMetrics {
    padding: f32,
    title_size: f32,
    icon_size: f32,
    avatar_size: f32,
    avatar_gap: f32,
    section_gap: f32,
    meta_gap: f32,
    footer_gap: f32,
}

impl BoardCardSize {
    fn metrics(self) -> BoardCardMetrics {
        match self {
            Self::Compact => BoardCardMetrics {
                padding: 8.0,
                title_size: 12.0,
                icon_size: 11.0,
                avatar_size: 18.0,
                avatar_gap: 1.5,
                section_gap: 4.0,
                meta_gap: 6.0,
                footer_gap: 5.0,
            },
            Self::Medium => BoardCardMetrics {
                padding: 12.0,
                title_size: 13.5,
                icon_size: 12.0,
                avatar_size: 20.0,
                avatar_gap: 2.0,
                section_gap: 6.0,
                meta_gap: 10.0,
                footer_gap: 7.0,
            },
            Self::Large => BoardCardMetrics {
                padding: 16.0,
                title_size: 14.0,
                icon_size: 14.0,
                avatar_size: 24.0,
                avatar_gap: 3.0,
                section_gap: 8.0,
                meta_gap: 12.0,
                footer_gap: 9.0,
            },
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn board_card(
    ui: &mut Ui,
    tokens: &Tokens,
    task: &Task,
    rollup: SubtaskRollup,
    task_type: BoardCardType<'_>,
    size: BoardCardSize,
    formats: Formats,
    selected: bool,
) -> TaskRowResponse {
    let metrics = size.metrics();
    let today = Local::now().date_naive();
    let width = ui.available_width();
    let frame = Frame::NONE
        .fill(if selected {
            tokens.accent_soft
        } else {
            tokens.card
        })
        .stroke(Stroke::new(
            if selected { tokens.outline_width } else { 1.0 },
            if selected {
                tokens.accent_border
            } else {
                tokens.border
            },
        ))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(metrics.padding as i8));
    let inner = frame.show(ui, |ui| {
        ui.set_width((width - metrics.padding * 2.0).max(80.0));
        ui.vertical(|ui| {
            let mut title = RichText::new(if task.milestone {
                format!("◆ {}", task.title)
            } else {
                task.title.clone()
            })
            .font(fonts::medium(metrics.title_size))
            .color(if task.is_done() {
                tokens.text_faint
            } else {
                tokens.text
            });
            if task.is_done() {
                title = title.strikethrough();
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (icon_rect, icon_response) = ui.allocate_exact_size(
                    vec2(metrics.icon_size, metrics.title_size + 3.0),
                    Sense::hover(),
                );
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        icon_rect.center(),
                        vec2(metrics.icon_size, metrics.icon_size),
                    ),
                    task_type.icon,
                    task_type.color,
                    Color32::TRANSPARENT,
                );
                icon_response.on_hover_text(task_type.name);
                ui.add(egui::Label::new(title).wrap().selectable(false));
            });

            if task.list.is_some() || !task.tags.is_empty() {
                ui.add_space(metrics.section_gap);
                ui.horizontal_wrapped(|ui| {
                    if let Some(list) = &task.list {
                        list_pill(ui, tokens, list_name(list));
                    }
                    for tag in task.tags.iter().take(2) {
                        tag_pill(ui, tokens, tag);
                    }
                });
            }

            ui.add_space(metrics.meta_gap);
            ui.horizontal(|ui| {
                priority_badge(ui, tokens, task.priority);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(due) = task.due_date {
                        let color = if due < today && !task.is_done() {
                            tokens.danger
                        } else if due == today {
                            tokens.warning
                        } else {
                            tokens.text_faint
                        };
                        due_chip(ui, &formats.relative_date(due, today), color);
                    }
                });
            });

            if !task.comments.is_empty()
                || !task.attachments.is_empty()
                || !task.assignees.is_empty()
            {
                ui.add_space(metrics.footer_gap);
                ui.horizontal(|ui| {
                    if !task.comments.is_empty() {
                        paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                pos2(ui.cursor().left() + 6.0, ui.cursor().top() + 7.0),
                                vec2(11.0, 11.0),
                            ),
                            Icon::Comment,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(task.comments.len().to_string())
                                .font(fonts::regular(10.0))
                                .color(tokens.text_faint),
                        );
                        ui.add_space(6.0);
                    }
                    if !task.attachments.is_empty() {
                        paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                pos2(ui.cursor().left() + 6.0, ui.cursor().top() + 7.0),
                                vec2(11.0, 11.0),
                            ),
                            Icon::Paperclip,
                            tokens.text_faint,
                            Color32::TRANSPARENT,
                        );
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(task.attachments.len().to_string())
                                .font(fonts::regular(10.0))
                                .color(tokens.text_faint),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for person in task.assignees.iter().rev().take(3) {
                            board_person_avatar(ui, tokens, person, metrics.avatar_size);
                            ui.add_space(metrics.avatar_gap);
                        }
                    });
                });
            }

            if !rollup.is_empty() {
                ui.add_space(metrics.footer_gap);
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
                let color = subtask_progress_color(tokens, rollup);
                let galley = ui.painter().layout_no_wrap(
                    subtask_progress_label(rollup),
                    fonts::medium(10.0),
                    color,
                );
                let bar_right = (row.right() - galley.size().x - 6.0).max(row.left());
                let bar = Rect::from_min_max(
                    pos2(row.left(), row.center().y - 2.0),
                    pos2(bar_right, row.center().y + 2.0),
                );
                paint_progress_bar(
                    ui.painter(),
                    bar,
                    rollup.percent() as f32 / 100.0,
                    tokens.border,
                    color,
                );
                ui.painter().galley(
                    pos2(
                        row.right() - galley.size().x,
                        row.center().y - galley.size().y / 2.0,
                    ),
                    galley,
                    color,
                );
            }
        });
    });

    let response = ui.interact(
        inner.response.rect,
        ui.scope_id().with(("board-card", task.key())),
        Sense::click_and_drag(),
    );
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &task.title));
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
        task.status_label(),
        fonts::regular(10.5),
        tokens.task_status_color(task),
    );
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

/// ClickUp-style date label for dates near `today`.
///
/// The current week is named ("Today", "Tomorrow", "Yesterday", "Mon") and
/// dates further away keep the compact absolute form for the chosen date
/// format. The year appears only when it differs from `today`, so a label never
/// loses information.
///
/// When `force_absolute` is set, every date uses the absolute form instead of
/// the relative words.
pub fn relative_date_label_with(
    date: NaiveDate,
    today: NaiveDate,
    force_absolute: bool,
    date_format: DateFormat,
) -> String {
    formats::relative_date_label(date, today, force_absolute, date_format)
}

/// A compact tag filter chip for the sidebar.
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

/// Paints a filled diamond, used for milestone markers.
pub fn diamond(painter: &Painter, center: egui::Pos2, radius: f32, fill: Color32) {
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(center.x, center.y - radius),
            egui::pos2(center.x + radius, center.y),
            egui::pos2(center.x, center.y + radius),
            egui::pos2(center.x - radius, center.y),
        ],
        fill,
        egui::Stroke::NONE,
    ));
}

pub fn task_type_icon(icon: &str) -> Icon {
    match icon {
        "bug" => Icon::Bug,
        "sparkles" => Icon::Sparkles,
        "lightbulb" => Icon::Lightbulb,
        "flag" => Icon::Flag,
        "star" => Icon::Star,
        "check-circle" => Icon::CheckCircle,
        "flask" => Icon::Flask,
        "trophy" => Icon::Trophy,
        "calendar" => Icon::Calendar,
        "clock" => Icon::Clock,
        "tag" => Icon::Tag,
        "folder" => Icon::Folder,
        "doc" => Icon::Doc,
        "chart" => Icon::Chart,
        "users" => Icon::Users,
        _ => Icon::List,
    }
}

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32, _bg: Color32) {
    let size = rect.width().min(rect.height());
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        char::from(icon.lucide()),
        crate::fonts::icon(size),
        color,
    );
}

// ---------------------------------------------------------------------------
// Menus

/// ClickUp's menu metrics: comfortable rows, flat fills, rounded hover.
///
/// `egui`'s built-in menu style strips buttons down to two pixels of padding,
/// which makes popups look like dense text lists. Call this first in every
/// menu closure, then add items with [`menu_item`] or a regular button.
pub fn menu_ui(ui: &mut Ui, tokens: &Tokens) {
    // ClickUp: 220 px menu, 28 px rows, 8 px item padding, 6 px item radius.
    ui.set_width(220.0);
    let hover = if tokens.dark {
        // rgba(255, 255, 255, 0.0706) over the #191919 menu surface.
        Color32::from_white_alpha(18)
    } else {
        Color32::from_black_alpha(15)
    };
    let pressed = if tokens.dark {
        Color32::from_rgb(49, 49, 49)
    } else {
        Color32::from_rgb(224, 224, 224)
    };
    let style = ui.style_mut();
    style.spacing.button_padding = vec2(8.0, 5.0);
    style.spacing.item_spacing = vec2(0.0, 2.0);
    // Let menu rows size from their text instead of the 32 px control height.
    style.spacing.interact_size.y = 0.0;
    style
        .text_styles
        .insert(TextStyle::Button, fonts::regular(14.0));
    style.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    style.visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    style.visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    style.visuals.widgets.hovered.weak_bg_fill = hover;
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    style.visuals.widgets.active.bg_stroke = Stroke::NONE;
    style.visuals.widgets.active.weak_bg_fill = pressed;
    style.visuals.widgets.active.corner_radius = CornerRadius::same(6);
    style.visuals.widgets.open = style.visuals.widgets.hovered;
}

/// A full-width menu row with a leading icon, matching ClickUp's popup items.
pub fn menu_item(ui: &mut Ui, tokens: &Tokens, icon: Icon, label: &str, tint: Color32) -> Response {
    let padding = ui.spacing().button_padding;
    ui.spacing_mut().button_padding.x = 32.0;
    let response = ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(fonts::regular(14.0))
                .color(tokens.text),
        )
        .corner_radius(6)
        .truncate(),
    );
    ui.spacing_mut().button_padding = padding;
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            pos2(response.rect.left() + 16.0, response.rect.center().y),
            vec2(16.0, 16.0),
        ),
        icon,
        tint,
        Color32::TRANSPARENT,
    );
    response
}

/// Like [`menu_item`], but keeps the leading icon and shows a trailing check
/// for the selected option, the way ClickUp marks the current value.
pub fn menu_item_selected(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    tint: Color32,
    selected: bool,
) -> Response {
    let response = menu_item(ui, tokens, icon, label, tint);
    if selected {
        paint_icon(
            ui.painter(),
            Rect::from_center_size(
                pos2(response.rect.right() - 18.0, response.rect.center().y),
                vec2(14.0, 14.0),
            ),
            Icon::Check,
            tokens.text,
            Color32::TRANSPARENT,
        );
    }
    response
}

/// A quiet section label at the top of a menu, e.g. "Create in Work".
pub fn menu_header(ui: &mut Ui, tokens: &Tokens, label: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), Sense::hover());
    ui.painter().text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(11.0),
        tokens.text_faint,
    );
}

/// A short inset rule between menu groups.
pub fn menu_separator(ui: &mut Ui, tokens: &Tokens) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(
        (rect.left() + 8.0)..=(rect.right() - 8.0),
        rect.center().y,
        Stroke::new(1.0, tokens.border),
    );
}

impl Icon {
    /// Maps Maham's semantic icon names onto the Lucide catalogue.
    pub fn lucide(self) -> lucide_icons::Icon {
        use lucide_icons::Icon as L;
        match self {
            Icon::Search => L::Search,
            Icon::Close => L::X,
            Icon::Folder => L::Folder,
            Icon::FolderSymlink => L::FolderSymlink,
            Icon::Plus => L::Plus,
            Icon::Minus => L::Minus,
            Icon::SquarePen => L::SquarePen,
            Icon::Sparkles => L::Sparkles,
            Icon::Check => L::Check,
            Icon::Calendar => L::Calendar,
            Icon::List => L::List,
            Icon::Inbox => L::Inbox,
            Icon::Circle => L::Circle,
            Icon::Clock => L::Clock,
            Icon::Play => L::Play,
            Icon::Pause => L::Pause,
            Icon::CheckCheck => L::CheckCheck,
            Icon::UserCheck => L::UserCheck,

            Icon::CheckCircle => L::CircleCheck,
            Icon::Tag => L::Tag,
            Icon::Flag => L::Flag,
            Icon::Home => L::House,
            Icon::Grid => L::LayoutGrid,
            Icon::Board => L::SquareKanban,
            Icon::ChevronUp => L::ChevronUp,
            Icon::ChevronDown => L::ChevronDown,
            Icon::ChevronRight => L::ChevronRight,
            Icon::ChevronLeft => L::ChevronLeft,
            Icon::Sliders => L::SlidersHorizontal,
            Icon::Settings => L::Settings,
            Icon::Layers => L::Layers,
            Icon::SortAsc => L::ArrowUpNarrowWide,
            Icon::SortDesc => L::ArrowDownWideNarrow,
            Icon::Planet => L::Orbit,
            Icon::Map => L::Map,
            Icon::MapPin => L::MapPin,
            Icon::Users => L::Users,
            Icon::UserPlus => L::UserPlus,
            Icon::Doc => L::FileText,
            Icon::Chart => L::ChartColumn,
            Icon::Trophy => L::Trophy,
            Icon::More => L::Grip,
            Icon::Flask => L::FlaskConical,
            Icon::Download => L::Download,
            Icon::CalendarDays => L::CalendarDays,
            Icon::ArrowLeft => L::ArrowLeft,
            Icon::ArrowRight => L::ArrowRight,
            Icon::Comment => L::MessageSquare,
            Icon::Bell => L::Bell,
            Icon::Send => L::Send,
            Icon::Panel => L::PanelRight,
            Icon::Ellipsis => L::Ellipsis,
            Icon::ExternalLink => L::SquareArrowOutUpRight,
            Icon::Pencil => L::Pencil,
            Icon::Trash => L::Trash2,
            Icon::Smile => L::Smile,
            Icon::SmilePlus => L::SmilePlus,
            Icon::Paperclip => L::Paperclip,
            Icon::Mic => L::Mic,
            Icon::AtSign => L::AtSign,
            Icon::Star => L::Star,
            Icon::Maximize => L::Maximize2,
            Icon::Cursor => L::MousePointer2,
            Icon::Hand => L::Hand,
            Icon::Sticky => L::StickyNote,
            Icon::Square => L::Square,
            Icon::Connector => L::ArrowUpRight,
            Icon::Undo => L::Undo2,
            Icon::Redo => L::Redo2,
            Icon::Repeat => L::Repeat,
            Icon::Eye => L::Eye,
            Icon::Archive => L::Archive,
            Icon::ArchiveRestore => L::ArchiveRestore,
            Icon::Lock => L::Lock,
            Icon::Bug => L::Bug,
            Icon::Lightbulb => L::Lightbulb,
        }
    }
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
    born: web_time::Instant,
    copied_at: Option<web_time::Instant>,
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
            born: web_time::Instant::now(),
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
                    close.widget_info(|| {
                        WidgetInfo::labeled(Role::Button, true, "Dismiss notification")
                    });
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
                toast.copied_at = Some(web_time::Instant::now());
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

/// The small mark before a palette row's label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteLeading {
    /// A command glyph.
    Icon(Icon),
    /// A task status dot.
    Dot(Color32),
}

/// Renders one result row in the command palette.
pub fn palette_row(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    hint: &str,
    selected: bool,
    enabled: bool,
    leading: Option<PaletteLeading>,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, label));
    let hovered = ui.rect_contains_pointer(rect);
    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
    } else if hovered && enabled {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_hover);
    }
    let text_color = if !enabled {
        tokens.text_faint
    } else if selected {
        tokens.text
    } else {
        tokens.text_muted
    };
    let text_left = match leading {
        Some(PaletteLeading::Icon(icon)) => {
            paint_icon(
                ui.painter(),
                Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(13.0, 13.0)),
                icon,
                if enabled {
                    tokens.text_muted
                } else {
                    tokens.text_faint
                },
                Color32::TRANSPARENT,
            );
            rect.left() + 31.0
        }
        Some(PaletteLeading::Dot(color)) => {
            ui.painter()
                .circle_filled(pos2(rect.left() + 13.0, rect.center().y), 3.0, color);
            rect.left() + 25.0
        }
        None => rect.left() + 11.0,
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
    use chrono::NaiveDate;

    use super::relative_date_label_with;
    use crate::formats::DateFormat;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    /// The default relative mode, used by the near-week tests.
    fn relative(date: NaiveDate, today: NaiveDate) -> String {
        relative_date_label_with(date, today, false, DateFormat::Mdy)
    }

    #[test]
    fn relative_date_label_names_the_near_week() {
        // Saturday, 5 December 2026.
        let today = date(2026, 12, 5);

        assert_eq!(relative(today, today), "Today");
        assert_eq!(relative(date(2026, 12, 6), today), "Tomorrow");
        assert_eq!(relative(date(2026, 12, 4), today), "Yesterday");
        assert_eq!(relative(date(2026, 12, 7), today), "Mon");
        assert_eq!(relative(date(2026, 12, 11), today), "Fri");
        assert_eq!(relative(date(2026, 12, 3), today), "Thu");
        assert_eq!(relative(date(2026, 11, 29), today), "Sun");
    }

    #[test]
    fn relative_date_label_falls_back_to_absolute_dates() {
        // Saturday, 5 December 2026.
        let today = date(2026, 12, 5);

        assert_eq!(relative(date(2026, 12, 12), today), "Dec 12");
        assert_eq!(relative(date(2026, 11, 28), today), "Nov 28");
        assert_eq!(relative(date(2026, 1, 20), today), "Jan 20");
        assert_eq!(relative(date(2027, 1, 15), today), "Jan 15, 2027");
        assert_eq!(relative(date(2025, 12, 20), today), "Dec 20, 2025");
    }

    #[test]
    fn forced_absolute_dates_ignore_relative_words() {
        // Saturday, 5 December 2026.
        let today = date(2026, 12, 5);

        assert_eq!(
            relative_date_label_with(today, today, true, DateFormat::Mdy),
            "Dec 5",
            "today should be absolute"
        );
        assert_eq!(
            relative_date_label_with(date(2026, 12, 6), today, true, DateFormat::Mdy),
            "Dec 6",
            "tomorrow should be absolute"
        );
        assert_eq!(
            relative_date_label_with(date(2026, 12, 4), today, true, DateFormat::Mdy),
            "Dec 4",
            "yesterday should be absolute"
        );
        assert_eq!(
            relative_date_label_with(date(2026, 12, 7), today, true, DateFormat::Mdy),
            "Dec 7",
            "weekdays should be absolute"
        );
        assert_eq!(
            relative_date_label_with(date(2026, 12, 12), today, true, DateFormat::Mdy),
            "Dec 12",
            "far dates should keep the compact form"
        );
    }

    #[test]
    fn forced_absolute_dates_show_a_different_year() {
        // Saturday, 5 December 2026.
        let today = date(2026, 12, 5);

        assert_eq!(
            relative_date_label_with(date(2027, 1, 15), today, true, DateFormat::Mdy),
            "Jan 15, 2027"
        );
        assert_eq!(
            relative_date_label_with(date(2025, 12, 20), today, true, DateFormat::Mdy),
            "Dec 20, 2025"
        );
        assert_eq!(
            relative_date_label_with(date(2027, 1, 1), today, false, DateFormat::Mdy),
            "Jan 1, 2027"
        );
    }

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
