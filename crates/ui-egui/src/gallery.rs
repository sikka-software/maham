//! Gallery view helpers and card painting.
//!
//! The gallery is a responsive grid of large task cards. The pure helpers in
//! this module choose a cover from the task description, lay out tags, and
//! compute the column count; [`gallery_card`] paints one card. The app builds
//! the cards from engine state so this module never reads the workspace.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    pos2, vec2, Color32, CornerRadius, CursorIcon, Id, Key, Painter, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo,
};
use maham_engine::SubtaskRollup;

use crate::fonts;
use crate::theme::{Tokens, RADIUS_MD, RADIUS_SM};
use crate::widgets::{self, Icon};

/// At most this many tags are painted before the `+N` overflow pill.
pub const GALLERY_MAX_TAGS: usize = 3;

/// Gallery card density, persisted per saved view as `gallery_size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GallerySize {
    Small,
    Medium,
    Large,
}

impl GallerySize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    /// Reads the stored view setting. Unknown values fall back to Medium.
    pub fn from_key(key: &str) -> Self {
        match key.trim() {
            "small" => Self::Small,
            "large" => Self::Large,
            _ => Self::Medium,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }

    /// Minimum comfortable card width before another column is added.
    fn min_card_width(self) -> f32 {
        match self {
            Self::Small => 166.0,
            Self::Medium => 230.0,
            Self::Large => 310.0,
        }
    }

    /// Horizontal and vertical gap between cards.
    pub fn gap(self) -> f32 {
        match self {
            Self::Small => 12.0,
            Self::Medium => 14.0,
            Self::Large => 16.0,
        }
    }

    fn max_columns(self) -> usize {
        match self {
            Self::Small => 8,
            Self::Medium => 6,
            Self::Large => 5,
        }
    }

    fn metrics(self) -> GalleryMetrics {
        match self {
            Self::Small => GalleryMetrics {
                padding: 10.0,
                cover_height: 86.0,
                card_height: 236.0,
                title_size: 12.5,
                avatar_size: 18.0,
                gap: 7.0,
            },
            Self::Medium => GalleryMetrics {
                padding: 12.0,
                cover_height: 126.0,
                card_height: 300.0,
                title_size: 14.0,
                avatar_size: 21.0,
                gap: 8.0,
            },
            Self::Large => GalleryMetrics {
                padding: 16.0,
                cover_height: 178.0,
                card_height: 386.0,
                title_size: 16.0,
                avatar_size: 26.0,
                gap: 10.0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct GalleryMetrics {
    padding: f32,
    cover_height: f32,
    card_height: f32,
    title_size: f32,
    avatar_size: f32,
    gap: f32,
}

/// Where a Gallery cover comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryCover<'a> {
    /// A Markdown image embed: `![alt](url)`.
    Markdown(&'a str),
    /// A bare http(s) URL that points at an image file.
    Url(&'a str),
    /// No image in the description; paint the status-tinted cover.
    Fallback,
}

impl<'a> GalleryCover<'a> {
    pub fn url(self) -> Option<&'a str> {
        match self {
            Self::Markdown(url) | Self::Url(url) => Some(url),
            Self::Fallback => None,
        }
    }
}

/// Picks the first Markdown image, then the first bare image URL, then fallback.
pub fn gallery_cover(description: &str) -> GalleryCover<'_> {
    if let Some(url) = markdown_image_url(description) {
        return GalleryCover::Markdown(url);
    }
    if let Some(url) = bare_image_url(description) {
        return GalleryCover::Url(url);
    }
    GalleryCover::Fallback
}

/// The target of the first `![alt](target)` embed in `text`.
pub fn markdown_image_url(text: &str) -> Option<&str> {
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        let after = &rest[start + 2..];
        let Some(close_bracket) = after.find("](") else {
            rest = after;
            continue;
        };
        let target = &after[close_bracket + 2..];
        let Some(end) = target.find(')') else {
            rest = target;
            continue;
        };
        let raw = target[..end].trim();
        if raw.is_empty() {
            rest = &target[end + 1..];
            continue;
        }
        let url = if let Some(inner) = raw.strip_prefix('<') {
            inner.split_once('>').map_or(inner, |(url, _)| url).trim()
        } else {
            raw.split_whitespace().next().unwrap_or(raw)
        };
        if !url.is_empty() {
            return Some(url);
        }
        rest = &target[end + 1..];
    }
    None
}

/// The first bare http(s) URL in `text` whose path looks like an image.
pub fn bare_image_url(text: &str) -> Option<&str> {
    for token in text.split_whitespace() {
        let url = token.trim_matches(|ch: char| {
            matches!(
                ch,
                '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'' | ',' | '.' | ';' | ':'
            )
        });
        if (url.starts_with("https://") || url.starts_with("http://")) && is_image_url(url) {
            return Some(url);
        }
    }
    None
}

/// Whether a URL path ends in a known image extension (query/fragment ignored).
pub fn is_image_url(url: &str) -> bool {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".bmp"]
        .iter()
        .any(|extension| path.ends_with(extension))
}

/// Whether a cover path points inside the workspace asset store.
pub fn is_local_asset(url: &str) -> bool {
    url.starts_with(".maham/assets/") && !url.contains("..")
}

/// The tags shown on a card plus the number hidden behind `+N`.
pub fn gallery_visible_tags(tags: &[String]) -> (&[String], usize) {
    let shown = tags.len().min(GALLERY_MAX_TAGS);
    (&tags[..shown], tags.len() - shown)
}

/// Responsive column count for the current width and card size.
pub fn gallery_column_count(available_width: f32, size: GallerySize) -> usize {
    if !available_width.is_finite() || available_width <= 0.0 {
        return 1;
    }
    let gap = size.gap();
    let columns = ((available_width + gap) / (size.min_card_width() + gap)).floor() as usize;
    columns.clamp(1, size.max_columns())
}

/// Mixes two opaque colours; `t = 0` returns `from`, `t = 1` returns `to`.
pub fn mix_color(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| {
        (a as f32 + (b as f32 - a as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(
        channel(from.r(), to.r()),
        channel(from.g(), to.g()),
        channel(from.b(), to.b()),
    )
}

/// Status-tinted cover colours for the current theme.
pub fn cover_gradient(tokens: &Tokens, tint: Color32, done: bool) -> (Color32, Color32) {
    let tint = if done { tokens.text_faint } else { tint };
    let strength = if tokens.dark { 0.62 } else { 0.42 };
    let top = mix_color(tokens.panel_alt, tint, strength * 0.45);
    let bottom = mix_color(tokens.card, tint, strength);
    (top, bottom)
}

/// Gives remote cover URLs a stable, URL-derived colour variation so two
/// tasks with different image covers do not look identical in the local
/// no-network build. The base stays status-tinted.
pub fn cover_gradient_for_url(
    tokens: &Tokens,
    top: Color32,
    bottom: Color32,
    url: &str,
) -> (Color32, Color32) {
    let mut hash = 0u32;
    for byte in url.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
    }
    let accent = if hash.is_multiple_of(2) {
        tokens.info
    } else {
        tokens.accent
    };
    let strength = 0.08 + (hash % 11) as f32 / 100.0;
    (
        mix_color(top, accent, strength),
        mix_color(bottom, accent, strength * 1.4),
    )
}

/// A 1 px-band vertical gradient whose corners follow `top_radius` and
/// `bottom_radius`. Using bands keeps the gradient inside the rounded card
/// edge without a shader or a texture.
pub fn paint_cover_gradient(
    painter: &Painter,
    rect: Rect,
    top_radius: f32,
    bottom_radius: f32,
    top: Color32,
    bottom: Color32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let top_radius = top_radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let bottom_radius = bottom_radius
        .min(rect.width() / 2.0)
        .min(rect.height() / 2.0);
    let steps = ((rect.height() / 2.0).ceil() as usize).max(1);
    for step in 0..steps {
        let t0 = step as f32 / steps as f32;
        let t1 = (step + 1) as f32 / steps as f32;
        let y0 = rect.top() + t0 * rect.height();
        let y1 = rect.top() + t1 * rect.height();
        let center = (y0 + y1) * 0.5;
        let radius = if center < rect.top() + top_radius {
            top_radius
        } else if center > rect.bottom() - bottom_radius {
            bottom_radius
        } else {
            0.0
        };
        let inset = if radius <= 0.0 {
            0.0
        } else {
            let d = if center < rect.top() + radius {
                center - rect.top()
            } else {
                rect.bottom() - center
            }
            .clamp(0.0, radius);
            radius
                - (radius * radius - (radius - d) * (radius - d))
                    .max(0.0)
                    .sqrt()
        };
        let color = mix_color(top, bottom, t0);
        painter.rect_filled(
            Rect::from_min_max(
                pos2(rect.left() + inset, y0),
                pos2(rect.right() - inset, (y1).max(y0 + 0.5)),
            ),
            CornerRadius::ZERO,
            color,
        );
    }
}

/// Cover bytes ready for painting. Local workspace assets are decoded once by
/// the app and cached; remote URLs go through egui's image loader.
pub enum GalleryCardCover {
    Texture(egui::TextureHandle),
    Remote {
        url: String,
        top: Color32,
        bottom: Color32,
    },
    Gradient {
        top: Color32,
        bottom: Color32,
    },
}

/// One fully resolved card. The app owns this snapshot so the painter never
/// needs to borrow the engine while it draws.
pub struct GalleryCard {
    pub key: String,
    pub title: String,
    pub status_id: String,
    pub status_name: String,
    pub status_color: Color32,
    pub type_icon: Icon,
    pub list_name: Option<String>,
    /// Label, colour.
    pub due: Option<(String, Color32)>,
    pub tags: Vec<String>,
    pub assignees: Vec<String>,
    pub subtask_rollup: SubtaskRollup,
    pub selected: bool,
    pub done: bool,
    pub cover: GalleryCardCover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryCardAction {
    Open,
    Toggle,
    CopyKey,
    Archive,
}

/// Paints one card and returns the action a click asked for.
pub fn gallery_card(
    ui: &mut Ui,
    tokens: &Tokens,
    card: &GalleryCard,
    size: GallerySize,
    width: f32,
) -> Option<GalleryCardAction> {
    let metrics = size.metrics();
    let (rect, response) = ui.allocate_exact_size(vec2(width, metrics.card_height), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(egui::Role::Button, true, card.selected, card.title.clone())
    });

    let radius = CornerRadius::same(RADIUS_MD);
    let fill = if card.selected {
        tokens.accent_soft
    } else {
        tokens.card
    };
    let stroke = if card.selected {
        Stroke::new(tokens.outline_width, tokens.accent_border)
    } else if ui.rect_contains_pointer(rect) {
        Stroke::new(1.0, tokens.border_strong)
    } else {
        Stroke::new(1.0, tokens.border)
    };
    ui.painter()
        .rect(rect, radius, fill, stroke, StrokeKind::Inside);

    let cover_rect = Rect::from_min_max(
        rect.min,
        pos2(rect.right(), rect.top() + metrics.cover_height),
    );
    paint_cover(ui, tokens, card, size, cover_rect);

    let content = ui.painter().with_clip_rect(rect.shrink(1.0));
    let body_left = rect.left() + metrics.padding;
    let body_right = rect.right() - metrics.padding;
    let body_width = (body_right - body_left).max(20.0);
    let mut y = cover_rect.bottom() + metrics.padding;

    let title_color = if card.done {
        tokens.text_faint
    } else {
        tokens.text
    };
    let mut title_job = LayoutJob::simple_singleline(
        card.title.clone(),
        fonts::semibold(metrics.title_size),
        title_color,
    );
    title_job.wrap = TextWrapping::truncate_at_width(body_width);
    let title = content.layout_job(title_job);
    let title_elided = title.elided;
    content.galley(pos2(body_left, y), title.clone(), title_color);
    y += title.size().y + metrics.gap;

    let status = paint_status_pill(
        &content,
        pos2(body_left, y),
        &card.status_name,
        card.status_color,
        tokens,
        (metrics.title_size - 2.0).max(10.0),
    );
    y += status.height() + metrics.gap;

    let meta_top = y;
    if let Some((label, color)) = &card.due {
        let icon = Rect::from_min_size(
            pos2(body_left, meta_top + (metrics.avatar_size - 12.0) * 0.5),
            vec2(12.0, 12.0),
        );
        widgets::paint_icon(&content, icon, Icon::Calendar, *color, Color32::TRANSPARENT);
        let galley = content.layout_no_wrap(label.clone(), fonts::regular(11.0), *color);
        content.galley(
            pos2(
                body_left + 16.0,
                meta_top + (metrics.avatar_size - galley.size().y) * 0.5,
            ),
            galley,
            *color,
        );
    }
    paint_assignees(&content, tokens, card, size, meta_top, body_right);
    y += metrics.avatar_size + metrics.gap;

    let (visible_tags, mut overflow) = gallery_visible_tags(&card.tags);
    let mut x = body_left;
    let tag_font = (metrics.title_size - 2.5).max(9.5);
    for (index, tag) in visible_tags.iter().enumerate() {
        let width = tag_pill_width(&content, tag, tag_font);
        if x + width > body_right {
            overflow += visible_tags.len() - index;
            break;
        }
        paint_tag_pill(&content, pos2(x, y), tag, tokens, tag_font);
        x += width + 4.0;
    }
    if overflow > 0 {
        paint_text_pill(
            &content,
            pos2(x, y),
            &format!("+{overflow}"),
            tokens,
            (metrics.title_size - 2.5).max(9.5),
        );
    }

    if !card.subtask_rollup.is_empty() {
        let bottom = rect.bottom() - metrics.padding - 12.0;
        let icon = Rect::from_min_size(pos2(body_left, bottom + 1.0), vec2(10.0, 10.0));
        widgets::paint_icon(
            &content,
            icon,
            Icon::Layers,
            tokens.text_faint,
            Color32::TRANSPARENT,
        );
        let color = widgets::subtask_progress_color(tokens, card.subtask_rollup);
        let galley = content.layout_no_wrap(
            widgets::subtask_progress_label(card.subtask_rollup),
            fonts::medium(10.5),
            color,
        );
        let bar_left = body_left + 15.0;
        let bar_right = (body_right - galley.size().x - 6.0).max(bar_left);
        let bar = Rect::from_min_max(pos2(bar_left, bottom + 3.0), pos2(bar_right, bottom + 7.0));
        widgets::paint_progress_bar(
            &content,
            bar,
            card.subtask_rollup.percent() as f32 / 100.0,
            tokens.border,
            color,
        );
        content.galley(pos2(body_right - galley.size().x, bottom), galley, color);
    }

    let mut action = None;
    let mut click_consumed = false;
    let more_id = ui.make_persistent_id(("gallery-more", card.key.as_str()));
    let more_open = egui::Popup::is_id_open(ui.ctx(), more_id);
    let show_actions = ui.rect_contains_pointer(rect) || more_open || response.has_focus();
    let mut more_response = None;
    if show_actions {
        let button = if size == GallerySize::Small {
            24.0
        } else {
            28.0
        };
        let y = rect.top() + 8.0;
        let mut x = rect.right() - 8.0 - button;
        let more = paint_card_action(
            ui,
            tokens,
            Rect::from_min_size(pos2(x, y), vec2(button, button)),
            more_id,
            Icon::Ellipsis,
            "More actions",
        );
        if more.clicked() {
            click_consumed = true;
        }
        more_response = Some(more);
        x -= button + 4.0;

        let (icon, label) = if card.done {
            (Icon::CheckCircle, "Mark as not done")
        } else {
            (Icon::Circle, "Mark as done")
        };
        let complete = paint_card_action(
            ui,
            tokens,
            Rect::from_min_size(pos2(x, y), vec2(button, button)),
            ui.make_persistent_id(("gallery-complete", card.key.as_str())),
            icon,
            label,
        );
        if complete.clicked() {
            click_consumed = true;
            action = Some(GalleryCardAction::Toggle);
        }
        x -= button + 4.0;

        let open = paint_card_action(
            ui,
            tokens,
            Rect::from_min_size(pos2(x, y), vec2(button, button)),
            ui.make_persistent_id(("gallery-open", card.key.as_str())),
            Icon::Panel,
            "Open task",
        );
        if open.clicked() {
            click_consumed = true;
            action = Some(GalleryCardAction::Open);
        }
    }

    if let Some(more) = more_response {
        egui::Popup::menu(&more).show(|ui| {
            widgets::menu_ui(ui, tokens);
            if widgets::menu_item(ui, tokens, Icon::Panel, "Open task", tokens.text_muted).clicked()
            {
                action = Some(GalleryCardAction::Open);
                ui.close();
            }
            let (toggle, icon, tint) = if card.done {
                ("Mark as not done", Icon::Circle, tokens.text_muted)
            } else {
                ("Mark as done", Icon::CheckCircle, tokens.success)
            };
            if widgets::menu_item(ui, tokens, icon, toggle, tint).clicked() {
                action = Some(GalleryCardAction::Toggle);
                ui.close();
            }
            widgets::menu_separator(ui, tokens);
            if widgets::menu_item(ui, tokens, Icon::Doc, "Copy task key", tokens.text_muted)
                .clicked()
            {
                ui.ctx().copy_text(card.key.clone());
                action = Some(GalleryCardAction::CopyKey);
                ui.close();
            }
            if widgets::menu_item(ui, tokens, Icon::Archive, "Archive", tokens.text_muted).clicked()
            {
                action = Some(GalleryCardAction::Archive);
                ui.close();
            }
        });
    }

    if !click_consumed && (response.clicked() || response.double_clicked()) {
        response.request_focus();
        action = Some(GalleryCardAction::Open);
    }
    if !click_consumed
        && response.has_focus()
        && ui.input(|input| input.key_pressed(Key::Enter))
        && !egui::Popup::is_any_open(ui.ctx())
    {
        action = Some(GalleryCardAction::Open);
    }

    ui.painter()
        .rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    if title_elided {
        response.on_hover_text(card.title.clone());
    }
    if ui.rect_contains_pointer(rect) {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    action
}

fn paint_cover(ui: &Ui, tokens: &Tokens, card: &GalleryCard, size: GallerySize, rect: Rect) {
    let radius = CornerRadius {
        nw: RADIUS_MD,
        ne: RADIUS_MD,
        sw: 0,
        se: 0,
    };
    let (top, bottom, remote) = match &card.cover {
        GalleryCardCover::Gradient { top, bottom } => (*top, *bottom, false),
        GalleryCardCover::Remote { url, top, bottom } => {
            let (top, bottom) = cover_gradient_for_url(tokens, *top, *bottom, url);
            (top, bottom, true)
        }
        GalleryCardCover::Texture(texture) => {
            egui::Image::new((texture.id(), texture.size_vec2()))
                .corner_radius(radius)
                .paint_at(ui, rect);
            paint_cover_list(ui, card, rect);
            return;
        }
    };

    paint_cover_gradient(ui.painter(), rect, RADIUS_MD as f32, 0.0, top, bottom);
    let icon_size = match size {
        GallerySize::Small => 26.0,
        GallerySize::Medium => 36.0,
        GallerySize::Large => 48.0,
    };
    let tint = if tokens.dark {
        Color32::from_white_alpha(190)
    } else {
        Color32::from_black_alpha(110)
    };
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), vec2(icon_size, icon_size)),
        card.type_icon,
        tint,
        Color32::TRANSPARENT,
    );
    if remote {
        // The local build never fetches external images. The tint and this
        // badge still make the detected cover visible without a network call.
        let badge = Rect::from_min_size(rect.right_bottom() - vec2(24.0, 24.0), vec2(16.0, 16.0));
        widgets::paint_icon(
            ui.painter(),
            badge,
            Icon::ExternalLink,
            Color32::from_white_alpha(200),
            Color32::TRANSPARENT,
        );
    }
    paint_cover_list(ui, card, rect);
}

fn paint_cover_list(ui: &Ui, card: &GalleryCard, rect: Rect) {
    if let Some(list) = &card.list_name {
        let painter = ui.painter().with_clip_rect(rect.shrink(1.0));
        let galley = painter.layout_no_wrap(list.clone(), fonts::medium(10.0), Color32::WHITE);
        let badge = Rect::from_min_size(
            rect.min + vec2(8.0, 8.0),
            vec2(galley.size().x + 14.0, 20.0),
        );
        painter.rect_filled(badge, CornerRadius::same(5), Color32::from_black_alpha(110));
        painter.galley(
            pos2(badge.left() + 7.0, badge.center().y - galley.size().y * 0.5),
            galley,
            Color32::WHITE,
        );
    }
}

fn paint_status_pill(
    painter: &Painter,
    pos: egui::Pos2,
    label: &str,
    color: Color32,
    tokens: &Tokens,
    font_size: f32,
) -> Rect {
    let galley = painter.layout_no_wrap(label.to_owned(), fonts::medium(font_size), tokens.text);
    let height = font_size + 9.0;
    let rect = Rect::from_min_size(pos, vec2(galley.size().x + 22.0, height));
    painter.rect_filled(
        rect,
        CornerRadius::same((height / 2.0).round() as u8),
        Tokens::with_alpha(color, if tokens.dark { 38 } else { 28 }),
    );
    painter.circle_filled(pos2(rect.left() + 8.0, rect.center().y), 2.5, color);
    painter.galley(
        pos2(rect.left() + 14.0, rect.center().y - galley.size().y * 0.5),
        galley,
        tokens.text,
    );
    rect
}

fn tag_pill_width(painter: &Painter, tag: &str, font_size: f32) -> f32 {
    painter
        .layout_no_wrap(
            format!("#{tag}"),
            fonts::medium(font_size),
            Color32::PLACEHOLDER,
        )
        .size()
        .x
        + 14.0
}

fn paint_tag_pill(painter: &Painter, pos: egui::Pos2, tag: &str, tokens: &Tokens, font_size: f32) {
    let text = format!("#{tag}");
    let galley = painter.layout_no_wrap(text, fonts::medium(font_size), tokens.text_muted);
    let height = font_size + 9.0;
    let rect = Rect::from_min_size(pos, vec2(galley.size().x + 14.0, height));
    painter.rect(
        rect,
        CornerRadius::same(RADIUS_SM),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(rect.left() + 7.0, rect.center().y - galley.size().y * 0.5),
        galley,
        tokens.text_muted,
    );
}

fn paint_text_pill(
    painter: &Painter,
    pos: egui::Pos2,
    text: &str,
    tokens: &Tokens,
    font_size: f32,
) {
    let galley =
        painter.layout_no_wrap(text.to_owned(), fonts::medium(font_size), tokens.text_faint);
    let height = font_size + 9.0;
    let rect = Rect::from_min_size(pos, vec2(galley.size().x + 14.0, height));
    painter.rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
    painter.galley(
        pos2(rect.left() + 7.0, rect.center().y - galley.size().y * 0.5),
        galley,
        tokens.text_faint,
    );
}

fn paint_assignees(
    painter: &Painter,
    tokens: &Tokens,
    card: &GalleryCard,
    size: GallerySize,
    top: f32,
    right: f32,
) {
    if card.assignees.is_empty() {
        return;
    }
    let avatar = size.metrics().avatar_size;
    let mut x = right - avatar;
    let mut shown = 0;
    for person in card.assignees.iter().rev().take(3) {
        let rect = Rect::from_min_size(pos2(x, top), vec2(avatar, avatar));
        widgets::paint_person_avatar(painter, rect, person);
        painter.circle_stroke(rect.center(), avatar / 2.0, Stroke::new(1.5, tokens.card));
        x -= avatar + 2.0;
        shown += 1;
    }
    let hidden = card.assignees.len().saturating_sub(shown);
    if hidden > 0 {
        let label = format!("+{hidden}");
        let galley = painter.layout_no_wrap(label, fonts::medium(10.0), tokens.text_muted);
        painter.galley(
            pos2(x + 2.0, top + (avatar - galley.size().y) * 0.5),
            galley,
            tokens.text_muted,
        );
    }
}

fn paint_card_action(
    ui: &mut Ui,
    tokens: &Tokens,
    rect: Rect,
    id: Id,
    icon: Icon,
    tooltip: &str,
) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        Tokens::with_alpha(tokens.card, 235),
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    let glyph = if icon == Icon::Ellipsis {
        rect.shrink(6.0)
    } else {
        rect.shrink(7.0)
    };
    widgets::paint_icon(
        ui.painter(),
        glyph,
        icon,
        if response.hovered() {
            tokens.text
        } else {
            tokens.text_muted
        },
        tokens.card,
    );
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_image_wins_over_a_bare_url() {
        assert_eq!(
            gallery_cover("Cover: ![Blue dunes](https://example.com/dunes.png)"),
            GalleryCover::Markdown("https://example.com/dunes.png")
        );
        assert_eq!(
            gallery_cover("![Local cover](.maham/assets/42-cover.webp)"),
            GalleryCover::Markdown(".maham/assets/42-cover.webp")
        );
    }

    #[test]
    fn markdown_image_accepts_titles_and_angle_targets() {
        assert_eq!(
            markdown_image_url("![alt](https://example.com/a.jpg \"A title\")"),
            Some("https://example.com/a.jpg")
        );
        assert_eq!(
            markdown_image_url("![alt](<https://example.com/a.jpg>)"),
            Some("https://example.com/a.jpg")
        );
        assert_eq!(markdown_image_url("plain text"), None);
    }

    #[test]
    fn bare_https_image_url_is_detected() {
        assert_eq!(
            gallery_cover("Reference: https://example.com/pics/cover.JPEG"),
            GalleryCover::Url("https://example.com/pics/cover.JPEG")
        );
        assert_eq!(
            bare_image_url("(https://example.com/cover.png?size=2)"),
            Some("https://example.com/cover.png?size=2")
        );
    }

    #[test]
    fn non_image_urls_fall_back() {
        assert_eq!(
            gallery_cover("Read https://example.com/design-notes"),
            GalleryCover::Fallback
        );
        assert_eq!(gallery_cover(""), GalleryCover::Fallback);
        assert_eq!(gallery_cover("No images here"), GalleryCover::Fallback);
    }

    #[test]
    fn tag_overflow_caps_at_three() {
        let tags = |count: usize| -> Vec<String> {
            (0..count).map(|index| format!("tag-{index}")).collect()
        };
        assert_eq!(gallery_visible_tags(&tags(0)), (&[][..], 0));
        assert_eq!(gallery_visible_tags(&tags(2)).1, 0);
        let five = tags(5);
        let (visible, overflow) = gallery_visible_tags(&five);
        assert_eq!(visible.len(), GALLERY_MAX_TAGS);
        assert_eq!(overflow, 2);
        assert_eq!(visible[0], "tag-0");
    }

    #[test]
    fn column_count_is_responsive_and_bounded() {
        assert_eq!(gallery_column_count(0.0, GallerySize::Medium), 1);
        assert_eq!(gallery_column_count(-100.0, GallerySize::Large), 1);
        assert_eq!(gallery_column_count(f32::NAN, GallerySize::Small), 1);

        let narrow = gallery_column_count(420.0, GallerySize::Medium);
        let wide = gallery_column_count(1680.0, GallerySize::Medium);
        assert!(narrow >= 1);
        assert!(wide > narrow);
        assert_eq!(wide, GallerySize::Medium.max_columns());

        for width in [320.0, 640.0, 960.0, 1280.0, 1920.0] {
            assert!(gallery_column_count(width, GallerySize::Small) >= 1);
            assert!(gallery_column_count(width, GallerySize::Medium) >= 1);
            assert!(gallery_column_count(width, GallerySize::Large) >= 1);
        }
        assert!(
            gallery_column_count(1920.0, GallerySize::Small)
                >= gallery_column_count(1920.0, GallerySize::Large)
        );
    }

    #[test]
    fn size_keys_normalize() {
        assert_eq!(GallerySize::from_key(" small "), GallerySize::Small);
        assert_eq!(GallerySize::from_key("LARGE"), GallerySize::Medium);
        assert_eq!(GallerySize::from_key("large"), GallerySize::Large);
        assert_eq!(GallerySize::from_key("huge"), GallerySize::Medium);
    }

    #[test]
    fn local_asset_paths_stay_inside_the_store() {
        assert!(is_local_asset(".maham/assets/42-cover.png"));
        assert!(!is_local_asset("../outside.png"));
        assert!(!is_local_asset(".maham/assets/../outside.png"));
        assert!(!is_local_asset("https://example.com/cover.png"));
    }
}
