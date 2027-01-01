//! Safe media and embed cards for the Docs preview.
//!
//! Everything here stays local: workspace asset references resolve under
//! `tasks/.maham/assets/`, remote links render as cards, and nothing is fetched
//! or embedded. Video and audio never play inline; the native shell can hand a
//! file to the operating system instead.

use std::path::{Path, PathBuf};

use egui::{
    Align, Color32, CornerRadius, Frame, Label, Layout, Margin, RichText, Sense, Stroke, Ui,
    WidgetInfo,
};

use crate::fonts;
use crate::theme::{Tokens, SPACE_2};
use crate::widgets::{self, ButtonStyle, Icon};

// ---------------------------------------------------------------------------
// Pure helpers

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    Pdf,
    Office,
    Other,
}

impl MediaKind {
    pub fn is_image(self) -> bool {
        matches!(self, Self::Image)
    }

    pub fn is_playable(self) -> bool {
        matches!(self, Self::Video | Self::Audio)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "Image",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Pdf => "PDF",
            Self::Office => "Document",
            Self::Other => "File",
        }
    }
}

/// Lower-case extension without the dot. Empty when the name has none.
pub fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, extension)| extension.trim().to_ascii_lowercase())
        .filter(|extension| !extension.is_empty() && extension.len() <= 8)
        .unwrap_or_default()
}

/// Images recognised by the preview. The decoder ships PNG, JPEG, GIF, and
/// WebP; the other extensions render a safe "preview unavailable" card.
pub fn media_kind(name: &str) -> MediaKind {
    match extension(name).as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "svg" => MediaKind::Image,
        "mp4" | "m4v" | "mov" | "webm" | "ogv" | "avi" | "mkv" => MediaKind::Video,
        "mp3" | "wav" | "m4a" | "aac" | "ogg" | "oga" | "flac" | "opus" => MediaKind::Audio,
        "pdf" => MediaKind::Pdf,
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf" => {
            MediaKind::Office
        }
        _ => MediaKind::Other,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetReferenceError {
    Empty,
    Remote,
    Absolute,
    Traversal,
    OutsideAssets,
}

impl AssetReferenceError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Empty => "Enter a path to a workspace asset.",
            Self::Remote => "Remote addresses cannot be linked as local workspace files.",
            Self::Absolute => "Use a path relative to the workspace, not an absolute path.",
            Self::Traversal => "Paths cannot climb outside the workspace asset store.",
            Self::OutsideAssets => "Only files under tasks/.maham/assets can be linked.",
        }
    }
}

/// Normalises a Markdown destination to `.maham/assets/<file>`.
///
/// Accepts the forms people paste and write by hand: `.maham/assets/x.png`,
/// `./.maham/assets/x.png`, `tasks/.maham/assets/x.png`, backslashes, and
/// percent-encoded spaces. Absolute paths, `..` segments, remote URLs, and
/// files outside the asset store are rejected.
pub fn normalize_asset_reference(raw: &str) -> Result<String, AssetReferenceError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AssetReferenceError::Empty);
    }
    let decoded = percent_decode(trimmed);
    let slash = decoded.replace('\\', "/");
    let lower = slash.to_ascii_lowercase();
    if lower.starts_with("file:") || slash.starts_with("//") {
        return Err(AssetReferenceError::Absolute);
    }
    if lower.contains("://") {
        return Err(AssetReferenceError::Remote);
    }
    if is_absolute_path(&slash) {
        return Err(AssetReferenceError::Absolute);
    }

    let mut parts: Vec<&str> = Vec::new();
    for part in slash.split('/') {
        match part {
            "" | "." => continue,
            ".." => return Err(AssetReferenceError::Traversal),
            other => parts.push(other),
        }
    }
    if parts
        .first()
        .is_some_and(|part| part.eq_ignore_ascii_case("tasks"))
    {
        parts.remove(0);
    }
    if parts.len() < 3
        || !parts[0].eq_ignore_ascii_case(".maham")
        || !parts[1].eq_ignore_ascii_case("assets")
    {
        return Err(AssetReferenceError::OutsideAssets);
    }
    Ok(parts.join("/"))
}

fn is_absolute_path(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with('~') {
        return true;
    }
    let bytes = path.as_bytes();
    bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
}

/// Percent-encodes characters that would break a Markdown destination.
pub fn encode_reference(path: &str) -> String {
    let mut encoded = String::with_capacity(path.len());
    for byte in path.bytes() {
        let keep =
            byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'-' | b'_' | b'~' | b'+');
        if keep {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
            {
                decoded.push(high * 16 + low);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A friendly alt text: the file stem without the millisecond prefix that
/// `save_asset` adds, with underscores turned into spaces.
pub fn alt_text(path: &str) -> String {
    let name = file_name(path);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let stem = stem
        .split_once('-')
        .filter(|(prefix, _)| {
            prefix.len() >= 10 && prefix.bytes().all(|byte| byte.is_ascii_digit())
        })
        .map_or(stem, |(_, rest)| rest);
    let text = stem.replace('_', " ").trim().to_owned();
    if text.is_empty() {
        "Image".to_owned()
    } else {
        text
    }
}

/// Builds the Markdown inserted by the Image and File toolbar actions.
pub fn media_markdown(path: &str, image: bool) -> String {
    let encoded = encode_reference(path);
    if image {
        let alt = alt_text(path).replace(['[', ']'], "");
        format!("![{alt}]({encoded})")
    } else {
        let label = file_name(path).replace(['[', ']'], "");
        format!("[{label}]({encoded})")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkdownLink<'a> {
    pub label: &'a str,
    pub target: &'a str,
}

/// Returns the link when a paragraph contains nothing else.
///
/// `![alt](path)` is not a link, and a paragraph with any text before or after
/// the link keeps normal inline link rendering. Autolinks such as
/// `<https://example.com>` count when they fill the paragraph.
pub fn standalone_link(paragraph: &str) -> Option<MarkdownLink<'_>> {
    let text = paragraph.trim();
    if text.is_empty() || text.starts_with('!') || text.contains('\n') || text.contains('\r') {
        return None;
    }
    if let Some(inner) = text
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
    {
        let inner = inner.trim();
        return is_http_url(inner).then_some(MarkdownLink {
            label: inner,
            target: inner,
        });
    }
    let rest = text.strip_prefix('[')?;
    let close = rest.find("](")?;
    let label = &rest[..close];
    if label.contains(['[', ']']) {
        return None;
    }
    let (target, tail) = parse_destination(&rest[close + 2..])?;
    if !tail.trim().is_empty() {
        return None;
    }
    let target = target.trim();
    if target.is_empty() {
        return None;
    }
    Some(MarkdownLink { label, target })
}

/// Returns the image when a paragraph contains nothing else.
pub fn standalone_image(paragraph: &str) -> Option<MarkdownLink<'_>> {
    let text = paragraph.trim();
    standalone_link(text.strip_prefix('!')?)
}

fn parse_destination(after: &str) -> Option<(&str, &str)> {
    if let Some(rest) = after.strip_prefix('<') {
        let end = rest.find('>')?;
        return Some((&rest[..end], &rest[end + 1..]));
    }
    let mut depth = 0usize;
    for (index, ch) in after.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return Some((&after[..index], &after[index + 1..])),
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
}

fn is_http_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UrlParts<'a> {
    pub host: &'a str,
    pub path: &'a str,
}

/// Minimal http(s) parser: scheme, authority, host, and path. Anything with
/// another scheme returns `None`, so `javascript:` and `data:` can never become
/// clickable cards.
pub fn parse_http_url(url: &str) -> Option<UrlParts<'_>> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    let scheme_len = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return None;
    };
    let rest = &url[scheme_len..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        host_port
            .find(']')
            .map_or(host_port, |end| &host_port[..=end])
    } else {
        host_port.split(':').next().unwrap_or(host_port)
    };
    let host = host.trim_end_matches('.');
    if host.is_empty() {
        return None;
    }
    let tail = &rest[authority_end..];
    let path_end = tail.find(['?', '#']).unwrap_or(tail.len());
    let path = if tail.starts_with('/') {
        &tail[..path_end]
    } else {
        "/"
    };
    Some(UrlParts { host, path })
}

pub fn display_domain(url: &str) -> Option<String> {
    let host = parse_http_url(url)?.host.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}

pub fn display_path(url: &str) -> String {
    let Some(parts) = parse_http_url(url) else {
        return String::new();
    };
    if parts.path == "/" {
        return "/".to_owned();
    }
    truncate(parts.path, 72)
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    YouTube,
    Vimeo,
    Figma,
    GoogleDocs,
    GoogleSheets,
    GoogleSlides,
    Loom,
    Miro,
    Airtable,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::Vimeo => "Vimeo",
            Self::Figma => "Figma",
            Self::GoogleDocs => "Google Docs",
            Self::GoogleSheets => "Google Sheets",
            Self::GoogleSlides => "Google Slides",
            Self::Loom => "Loom",
            Self::Miro => "Miro",
            Self::Airtable => "Airtable",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::YouTube => "YT",
            Self::Vimeo => "VM",
            Self::Figma => "FG",
            Self::GoogleDocs => "GD",
            Self::GoogleSheets => "GS",
            Self::GoogleSlides => "GP",
            Self::Loom => "LO",
            Self::Miro => "MI",
            Self::Airtable => "AT",
        }
    }
}

pub fn provider_for_url(url: &str) -> Option<Provider> {
    let parts = parse_http_url(url)?;
    let host = parts.host.trim_end_matches('.').to_ascii_lowercase();
    if host_matches(&host, "youtube.com") || host_matches(&host, "youtu.be") {
        return Some(Provider::YouTube);
    }
    if host_matches(&host, "vimeo.com") {
        return Some(Provider::Vimeo);
    }
    if host_matches(&host, "figma.com") {
        return Some(Provider::Figma);
    }
    if host == "docs.google.com" {
        let path = parts.path.to_ascii_lowercase();
        if path.starts_with("/spreadsheets") {
            return Some(Provider::GoogleSheets);
        }
        if path.starts_with("/presentation") {
            return Some(Provider::GoogleSlides);
        }
        return Some(Provider::GoogleDocs);
    }
    if host_matches(&host, "loom.com") {
        return Some(Provider::Loom);
    }
    if host_matches(&host, "miro.com") {
        return Some(Provider::Miro);
    }
    if host_matches(&host, "airtable.com") {
        return Some(Provider::Airtable);
    }
    None
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaTarget {
    LocalAsset {
        path: String,
        kind: MediaKind,
        missing: bool,
    },
    RemoteUrl {
        url: String,
        image: bool,
        provider: Option<Provider>,
    },
    PlainText,
}

impl MediaTarget {
    pub fn is_plain(&self) -> bool {
        matches!(self, Self::PlainText)
    }
}

pub fn classify_target(
    reference: &str,
    image: bool,
    has_asset: impl Fn(&str) -> bool,
) -> MediaTarget {
    let reference = reference.trim();
    if is_http_url(reference) {
        return MediaTarget::RemoteUrl {
            url: reference.to_owned(),
            image,
            provider: provider_for_url(reference),
        };
    }
    match normalize_asset_reference(reference) {
        Ok(path) => {
            let missing = !has_asset(&path);
            MediaTarget::LocalAsset {
                path,
                kind: media_kind(reference),
                missing,
            }
        }
        Err(_) => MediaTarget::PlainText,
    }
}

/// True for text that looks like a filesystem path rather than prose.
pub fn looks_like_local_path(text: &str) -> bool {
    let text = text.trim().trim_matches('"').trim_matches('\'');
    if text.is_empty() || text.contains('\n') || text.contains('\r') {
        return false;
    }
    if text.to_ascii_lowercase().starts_with("file:") {
        return true;
    }
    if text.starts_with('/') || text.starts_with("\\\\") || text.starts_with('~') {
        return true;
    }
    let bytes = text.as_bytes();
    bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
}

/// Converts an absolute pasted path inside the workspace asset store to its
/// normalised workspace-relative reference.
pub fn asset_from_absolute_path(raw: &str, workspace_root: Option<&Path>) -> Option<String> {
    let text = raw.trim().trim_matches('"').trim_matches('\'').trim();
    if !looks_like_local_path(text) {
        return None;
    }
    let root = workspace_root?;
    let candidate = path_from_pasted_text(text);
    if !candidate.is_absolute() {
        return None;
    }
    let tasks = root.join("tasks");
    let relative = candidate.strip_prefix(&tasks).ok()?;
    let normalized = relative.to_string_lossy().replace('\\', "/");
    normalize_asset_reference(&normalized).ok()
}

fn path_from_pasted_text(text: &str) -> PathBuf {
    if let Some(rest) = text.strip_prefix("file://") {
        let rest = rest.trim_start_matches('/');
        // `file:///C:/...` loses the drive slash on Windows; `file:///home/...`
        // keeps the leading slash because the platform treats it as absolute.
        if rest.as_bytes().get(1) == Some(&b':') {
            return PathBuf::from(rest);
        }
        return PathBuf::from(format!("/{rest}"));
    }
    PathBuf::from(text)
}

pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub fn kind_subtitle(kind: MediaKind, path: &str, size: Option<u64>) -> String {
    let size = size.map_or_else(|| "Size unavailable".to_owned(), format_size);
    let detail = match kind {
        MediaKind::Office | MediaKind::Other => {
            let extension = extension(path).to_ascii_uppercase();
            if extension.is_empty() {
                kind.label().to_owned()
            } else {
                extension
            }
        }
        other => other.label().to_owned(),
    };
    format!("{detail} · {size}")
}

// ---------------------------------------------------------------------------
// Rendering

/// Supplies workspace assets to the preview without letting the renderer do
/// any file I/O itself.
pub trait MediaHost {
    fn has_asset(&self, path: &str) -> bool;
    fn asset_size(&mut self, path: &str) -> Option<u64>;
    fn texture(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle>;
    /// Live preview rows for an embedded saved view (`{{view:id}}` blocks).
    fn view_embed(&self, _view_id: &str) -> Option<ViewEmbed> {
        None
    }
}

/// A saved view rendered live inside a Doc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewEmbed {
    pub title: String,
    pub kind_label: String,
    /// `(task key, title, status, due label)` rows, already limited.
    pub rows: Vec<(String, String, String, String)>,
    /// For Board views: `(status name, [(task key, title)])` columns.
    pub board_columns: Vec<(String, Vec<(String, String)>)>,
    pub total: usize,
}

/// A host for contexts without an asset store, such as version history.
pub struct NoMediaHost;

impl MediaHost for NoMediaHost {
    fn has_asset(&self, _path: &str) -> bool {
        // Version history has no engine handle. Treat references as present so
        // the preview says "Preview unavailable" instead of falsely claiming a
        // file was deleted.
        true
    }

    fn asset_size(&mut self, _path: &str) -> Option<u64> {
        None
    }

    fn texture(&mut self, _ctx: &egui::Context, _path: &str) -> Option<egui::TextureHandle> {
        None
    }
}

pub enum PreviewAction {
    OpenUrl(String),
    OpenAsset(String),
    OpenView(String),
    OpenTask(String),
    /// Advances the task to the next status in the workspace catalogue
    /// (inline Board/Table embed interaction).
    AdvanceTaskStatus(String),
}

pub fn render_target(
    ui: &mut Ui,
    tokens: &Tokens,
    host: &mut dyn MediaHost,
    target: &MediaTarget,
    title: &str,
    actions: &mut Vec<PreviewAction>,
) {
    match target {
        MediaTarget::LocalAsset {
            path,
            kind,
            missing,
        } => {
            if *missing {
                missing_card(ui, tokens, path, *kind, title);
            } else if kind.is_image() {
                image_card(ui, tokens, host, path, title);
            } else {
                asset_card(ui, tokens, host, path, *kind, actions);
            }
        }
        MediaTarget::RemoteUrl {
            url,
            image,
            provider,
        } => {
            if *image {
                remote_image_card(ui, tokens, url, title, actions);
            } else {
                bookmark_card(ui, tokens, url, title, *provider, actions);
            }
        }
        MediaTarget::PlainText => {}
    }
    ui.add_space(SPACE_2);
}

fn image_card(ui: &mut Ui, tokens: &Tokens, host: &mut dyn MediaHost, path: &str, title: &str) {
    let Some(texture) = host.texture(ui.ctx(), path) else {
        unavailable_card(ui, tokens, path, title);
        return;
    };
    let texture_size = texture.size_vec2();
    if texture_size.x <= 0.0 || texture_size.y <= 0.0 {
        unavailable_card(ui, tokens, path, title);
        return;
    }
    let max_width = (ui.available_width() - 4.0).clamp(160.0, 560.0);
    let max_height = 360.0;
    let mut scale = (max_width / texture_size.x).min(1.0);
    if texture_size.y * scale > max_height {
        scale = max_height / texture_size.y;
    }
    let size = (texture_size * scale).max(egui::vec2(1.0, 1.0));
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            ui.add(
                egui::Image::new((texture.id(), size))
                    .corner_radius(CornerRadius::same(6))
                    .max_width(max_width),
            );
        });
    let caption = if title.trim().is_empty() {
        file_name(path)
    } else {
        title.trim()
    };
    ui.add_space(4.0);
    ui.add(Label::new(
        RichText::new(caption)
            .font(fonts::regular(11.0))
            .color(tokens.text_faint),
    ));
}

fn unavailable_card(ui: &mut Ui, tokens: &Tokens, path: &str, title: &str) {
    let heading = if title.trim().is_empty() {
        file_name(path)
    } else {
        title.trim()
    };
    placeholder_frame(ui, tokens, |ui| {
        ui.horizontal(|ui| {
            kind_glyph(ui, tokens, MediaKind::Image, path);
            ui.vertical(|ui| {
                ui.add(Label::new(
                    RichText::new(heading)
                        .font(fonts::medium(12.0))
                        .color(tokens.text),
                ));
                ui.add(Label::new(
                    RichText::new(path)
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                ));
                ui.label(
                    RichText::new("Preview unavailable")
                        .font(fonts::regular(10.5))
                        .color(tokens.warning),
                );
            });
        });
    });
}

fn missing_card(ui: &mut Ui, tokens: &Tokens, path: &str, kind: MediaKind, title: &str) {
    let heading = if title.trim().is_empty() {
        file_name(path)
    } else {
        title.trim()
    };
    placeholder_frame(ui, tokens, |ui| {
        ui.horizontal(|ui| {
            kind_glyph(ui, tokens, kind, path);
            ui.vertical(|ui| {
                ui.add(Label::new(
                    RichText::new(heading)
                        .font(fonts::medium(12.0))
                        .color(tokens.text),
                ));
                ui.add(Label::new(
                    RichText::new(path)
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                ));
                ui.label(
                    RichText::new("File not found")
                        .font(fonts::regular(10.5))
                        .color(tokens.warning),
                );
            });
        });
    });
}

fn placeholder_frame(ui: &mut Ui, tokens: &Tokens, content: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width().max(220.0));
            content(ui);
        });
}

fn asset_card(
    ui: &mut Ui,
    tokens: &Tokens,
    host: &mut dyn MediaHost,
    path: &str,
    kind: MediaKind,
    actions: &mut Vec<PreviewAction>,
) {
    let size = host.asset_size(path);
    let name = file_name(path);
    let subtitle = kind_subtitle(kind, path, size);
    let id = ui.next_auto_id();
    let inner = Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width().max(220.0));
            ui.horizontal(|ui| {
                kind_glyph(ui, tokens, kind, path);
                ui.vertical(|ui| {
                    ui.add(Label::new(
                        RichText::new(name)
                            .font(fonts::medium(12.0))
                            .color(tokens.text),
                    ));
                    ui.add(Label::new(
                        RichText::new(subtitle)
                            .font(fonts::regular(10.5))
                            .color(tokens.text_muted),
                    ));
                    ui.add(Label::new(
                        RichText::new(path)
                            .font(fonts::regular(10.0))
                            .color(tokens.text_faint),
                    ));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    external_affordance(
                        ui,
                        tokens,
                        "Open externally",
                        "Opening files is only available in the desktop app.",
                    );
                });
            });
            if kind.is_playable() {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("This media stays in place. No inline playback.")
                        .font(fonts::regular(10.0))
                        .color(tokens.text_faint),
                );
            }
        });
    let response = ui.interact(inner.response.rect, id, Sense::click());
    response.widget_info(|| {
        WidgetInfo::labeled(egui::Role::Button, true, format!("Open {name} externally"))
    });
    if response.hovered() {
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(8),
            Stroke::new(1.0, tokens.border_strong),
            egui::StrokeKind::Inside,
        );
    }
    if response.clicked() {
        actions.push(PreviewAction::OpenAsset(path.to_owned()));
    }
}

fn remote_image_card(
    ui: &mut Ui,
    tokens: &Tokens,
    url: &str,
    title: &str,
    actions: &mut Vec<PreviewAction>,
) {
    let domain = display_domain(url).unwrap_or_else(|| url.to_owned());
    let id = ui.next_auto_id();
    let inner = Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width().max(220.0));
            ui.horizontal(|ui| {
                external_glyph(ui, tokens, Icon::ExternalLink);
                ui.vertical(|ui| {
                    let heading = if title.trim().is_empty() {
                        "Remote image"
                    } else {
                        title.trim()
                    };
                    ui.add(Label::new(
                        RichText::new(heading)
                            .font(fonts::medium(12.0))
                            .color(tokens.text),
                    ));
                    ui.add(Label::new(
                        RichText::new(&domain)
                            .font(fonts::regular(10.5))
                            .color(tokens.text_muted),
                    ));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    external_badge(ui, tokens);
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Remote images are not loaded. Open the address to view it.")
                    .font(fonts::regular(10.0))
                    .color(tokens.text_faint),
            );
        });
    let response = ui.interact(inner.response.rect, id, Sense::click());
    response.widget_info(|| {
        WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("Open remote image from {domain}"),
        )
    });
    if response.hovered() {
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(8),
            Stroke::new(1.0, tokens.border_strong),
            egui::StrokeKind::Inside,
        );
    }
    if response.clicked() {
        actions.push(PreviewAction::OpenUrl(url.to_owned()));
    }
}

fn bookmark_card(
    ui: &mut Ui,
    tokens: &Tokens,
    url: &str,
    title: &str,
    provider: Option<Provider>,
    actions: &mut Vec<PreviewAction>,
) {
    let domain = display_domain(url).unwrap_or_else(|| url.to_owned());
    let path = display_path(url);
    let heading = title.trim();
    let show_heading = !heading.is_empty() && heading != domain && heading != url;
    let id = ui.next_auto_id();
    let inner = Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width().max(220.0));
            ui.horizontal(|ui| {
                provider_glyph(ui, tokens, provider);
                ui.vertical(|ui| {
                    if show_heading {
                        ui.add(Label::new(
                            RichText::new(heading)
                                .font(fonts::medium(12.0))
                                .color(tokens.text),
                        ));
                    }
                    ui.add(Label::new(
                        RichText::new(&domain)
                            .font(fonts::medium(12.0))
                            .color(tokens.text),
                    ));
                    if path != "/" {
                        ui.add(
                            Label::new(
                                RichText::new(&path)
                                    .font(fonts::regular(10.5))
                                    .color(tokens.text_faint),
                            )
                            .truncate(),
                        );
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    external_badge(ui, tokens);
                });
            });
            if let Some(provider) = provider {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("{} embed · not loaded in Maham", provider.label()))
                        .font(fonts::regular(10.0))
                        .color(tokens.text_faint),
                );
            }
            ui.add_space(4.0);
            external_affordance(
                ui,
                tokens,
                "Open externally",
                "Opening links is only available in the desktop app.",
            );
        });
    let response = ui.interact(inner.response.rect, id, Sense::click());
    response.widget_info(|| {
        WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("Open {domain} externally"),
        )
    });
    if response.hovered() {
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(8),
            Stroke::new(1.0, tokens.border_strong),
            egui::StrokeKind::Inside,
        );
    }
    if response.clicked() {
        actions.push(PreviewAction::OpenUrl(url.to_owned()));
    }
}

fn external_affordance(ui: &mut Ui, tokens: &Tokens, label: &str, web_note: &str) {
    if cfg!(target_arch = "wasm32") {
        ui.label(
            RichText::new(web_note)
                .font(fonts::regular(10.0))
                .color(tokens.text_faint),
        );
    } else {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(11.0, 11.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                rect,
                Icon::ExternalLink,
                tokens.info,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new(label)
                    .font(fonts::medium(10.5))
                    .color(tokens.info),
            );
        });
    }
}

fn kind_glyph(ui: &mut Ui, tokens: &Tokens, kind: MediaKind, path: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(7), tokens.card);
    match kind {
        MediaKind::Video => widgets::paint_icon(
            ui.painter(),
            rect.shrink(9.0),
            Icon::Play,
            tokens.text_muted,
            tokens.card,
        ),
        MediaKind::Audio => widgets::paint_icon(
            ui.painter(),
            rect.shrink(9.0),
            Icon::Mic,
            tokens.text_muted,
            tokens.card,
        ),
        MediaKind::Image => widgets::paint_icon(
            ui.painter(),
            rect.shrink(9.0),
            Icon::Doc,
            tokens.text_muted,
            tokens.card,
        ),
        _ => {
            let extension = extension(path).to_ascii_uppercase();
            let label = if extension.is_empty() {
                "FILE".to_owned()
            } else {
                extension.chars().take(3).collect()
            };
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                fonts::semibold(8.5),
                tokens.text_muted,
            );
        }
    }
}

fn provider_glyph(ui: &mut Ui, tokens: &Tokens, provider: Option<Provider>) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(7), tokens.accent_soft);
    match provider {
        Some(provider) => {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                provider.glyph(),
                fonts::semibold(9.0),
                tokens.accent,
            );
        }
        None => widgets::paint_icon(
            ui.painter(),
            rect.shrink(9.0),
            Icon::ExternalLink,
            tokens.accent,
            tokens.accent_soft,
        ),
    }
}

fn external_glyph(ui: &mut Ui, tokens: &Tokens, icon: Icon) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(7), tokens.panel_alt);
    widgets::paint_icon(
        ui.painter(),
        rect.shrink(9.0),
        icon,
        tokens.text_muted,
        tokens.panel_alt,
    );
}

fn external_badge(ui: &mut Ui, tokens: &Tokens) {
    let galley =
        ui.painter()
            .layout_no_wrap("External".to_owned(), fonts::medium(9.0), tokens.text_faint);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(galley.size().x + 12.0, 18.0), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        tokens.panel_alt,
        Stroke::new(1.0, tokens.border),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        tokens.text_faint,
    );
}

// ---------------------------------------------------------------------------
// Asset picker

#[derive(Debug, Clone)]
pub struct AssetEntry {
    pub path: String,
    pub name: String,
    pub size: Option<u64>,
}

impl AssetEntry {
    pub fn new(path: String, size: Option<u64>) -> Self {
        let name = file_name(&path).to_owned();
        Self { path, name, size }
    }
}

#[derive(Debug, Clone)]
pub struct AssetPickerState {
    pub images_only: bool,
    pub search: String,
    pub path_input: String,
    pub error: Option<String>,
    pub assets: Vec<AssetEntry>,
}

pub enum AssetPickerAction {
    Insert { path: String, image: bool },
    Close,
}

/// Picker content shown inside the Docs toolbar popup.
pub fn asset_picker(
    ui: &mut Ui,
    tokens: &Tokens,
    state: &mut AssetPickerState,
) -> Option<AssetPickerAction> {
    let mut action = None;
    ui.set_width(360.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if state.images_only {
                "Insert image"
            } else {
                "Insert file"
            })
            .font(fonts::semibold(13.0))
            .color(tokens.text),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                action = Some(AssetPickerAction::Close);
            }
        });
    });
    ui.add_space(7.0);
    ui.add(
        egui::TextEdit::singleline(&mut state.search)
            .hint_text(if state.images_only {
                "Search images"
            } else {
                "Search files"
            })
            .font(fonts::regular(11.5))
            .desired_width(f32::INFINITY)
            .id_salt("doc-asset-search"),
    )
    .accessible_name("Search assets");
    ui.add_space(5.0);

    let query = state.search.trim().to_lowercase();
    let mut shown = 0usize;
    egui::ScrollArea::vertical()
        .id_salt("doc-asset-list")
        .max_height(210.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for entry in &state.assets {
                if !query.is_empty()
                    && !entry.name.to_lowercase().contains(&query)
                    && !entry.path.to_lowercase().contains(&query)
                {
                    continue;
                }
                shown += 1;
                if asset_row(ui, tokens, entry) {
                    action = Some(AssetPickerAction::Insert {
                        path: entry.path.clone(),
                        image: state.images_only,
                    });
                }
            }
        });
    if shown == 0 {
        ui.label(
            RichText::new(if !query.is_empty() {
                "No assets match the search."
            } else if state.images_only {
                "No images in tasks/.maham/assets yet."
            } else {
                "No files in tasks/.maham/assets yet."
            })
            .font(fonts::regular(10.5))
            .color(tokens.text_faint),
        );
    }

    ui.add_space(6.0);
    widgets::divider(ui, tokens);
    ui.add_space(6.0);
    ui.label(
        RichText::new("From path…")
            .font(fonts::medium(10.5))
            .color(tokens.text_muted),
    );
    ui.add_space(3.0);
    let path_response = ui
        .add(
            egui::TextEdit::singleline(&mut state.path_input)
                .hint_text(".maham/assets/photo.png")
                .font(fonts::regular(11.5))
                .desired_width(f32::INFINITY)
                .id_salt("doc-asset-path"),
        )
        .accessible_name("Asset path");
    let submitted =
        path_response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    ui.add_space(4.0);
    let button = widgets::button(ui, tokens, "Insert", ButtonStyle::Secondary, false);
    button.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, "Insert from path"));
    if button.clicked() || submitted {
        match normalize_asset_reference(&state.path_input) {
            Ok(path) => {
                if state.images_only && !media_kind(&path).is_image() {
                    state.error = Some("Choose an image file for an image block.".to_owned());
                } else if !state.assets.iter().any(|entry| entry.path == path) {
                    state.error = Some("That file is not in the workspace assets.".to_owned());
                } else {
                    state.error = None;
                    action = Some(AssetPickerAction::Insert {
                        path,
                        image: state.images_only,
                    });
                }
            }
            Err(error) => state.error = Some(error.message().to_owned()),
        }
    }
    if let Some(error) = &state.error {
        ui.add_space(4.0);
        ui.label(
            RichText::new(error)
                .font(fonts::regular(10.5))
                .color(tokens.danger),
        );
    }

    action
}

fn asset_row(ui: &mut Ui, tokens: &Tokens, entry: &AssetEntry) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
    response.widget_info(|| {
        WidgetInfo::labeled(egui::Role::Button, true, format!("Insert {}", entry.name))
    });
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), tokens.panel_hover);
    }
    let name = truncate(&entry.name, 34);
    ui.painter().text(
        egui::pos2(rect.left() + 7.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        fonts::regular(11.5),
        tokens.text,
    );
    let size = entry
        .size
        .map_or_else(|| "Size unavailable".to_owned(), format_size);
    ui.painter().text(
        egui::pos2(rect.right() - 7.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        size,
        fonts::regular(10.0),
        tokens.text_faint,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_references_stay_inside_the_asset_store() {
        assert_eq!(
            normalize_asset_reference(".maham/assets/launch.png"),
            Ok(".maham/assets/launch.png".to_owned())
        );
        assert_eq!(
            normalize_asset_reference("./tasks/.maham/assets/launch.png"),
            Ok(".maham/assets/launch.png".to_owned())
        );
        assert_eq!(
            normalize_asset_reference(r"tasks\.maham\assets\launch.png"),
            Ok(".maham/assets/launch.png".to_owned())
        );
        assert_eq!(
            normalize_asset_reference(".maham/assets/launch%20cover.png"),
            Ok(".maham/assets/launch cover.png".to_owned())
        );
        assert_eq!(
            normalize_asset_reference("../.maham/assets/launch.png"),
            Err(AssetReferenceError::Traversal)
        );
        assert_eq!(
            normalize_asset_reference(".maham/assets/../../outside.png"),
            Err(AssetReferenceError::Traversal)
        );
        assert_eq!(
            normalize_asset_reference("/tmp/launch.png"),
            Err(AssetReferenceError::Absolute)
        );
        assert_eq!(
            normalize_asset_reference(r"C:\Users\Alex\launch.png"),
            Err(AssetReferenceError::Absolute)
        );
        assert_eq!(
            normalize_asset_reference(r"\\server\share\launch.png"),
            Err(AssetReferenceError::Absolute)
        );
        assert_eq!(
            normalize_asset_reference("https://example.com/launch.png"),
            Err(AssetReferenceError::Remote)
        );
        assert_eq!(
            normalize_asset_reference("tasks/.maham-docs/page.md"),
            Err(AssetReferenceError::OutsideAssets)
        );
        assert_eq!(
            normalize_asset_reference("   "),
            Err(AssetReferenceError::Empty)
        );
    }

    #[test]
    fn existing_relative_assets_resolve_for_cards() {
        let assets = [".maham/assets/launch.png".to_owned()];
        let exists = |path: &str| assets.iter().any(|asset| asset == path);
        assert!(matches!(
            classify_target(".maham/assets/launch.png", true, exists),
            MediaTarget::LocalAsset {
                kind: MediaKind::Image,
                missing: false,
                ..
            }
        ));
        assert_eq!(
            encode_reference(".maham/assets/launch cover.png"),
            ".maham/assets/launch%20cover.png"
        );
    }

    #[test]
    fn media_kind_uses_the_extension() {
        assert_eq!(media_kind("launch.PNG"), MediaKind::Image);
        assert_eq!(media_kind("clip.webm"), MediaKind::Video);
        assert_eq!(media_kind("voice.m4a"), MediaKind::Audio);
        assert_eq!(media_kind("brief.pdf"), MediaKind::Pdf);
        assert_eq!(media_kind("budget.XLSX"), MediaKind::Office);
        assert_eq!(media_kind("archive.zip"), MediaKind::Other);
        assert_eq!(media_kind("README"), MediaKind::Other);
        assert!(MediaKind::Video.is_playable());
        assert!(MediaKind::Audio.is_playable());
        assert!(!MediaKind::Pdf.is_playable());
    }

    #[test]
    fn providers_are_detected_by_host() {
        assert_eq!(
            provider_for_url("https://www.youtube.com/watch?v=abc"),
            Some(Provider::YouTube)
        );
        assert_eq!(
            provider_for_url("https://youtu.be/abc"),
            Some(Provider::YouTube)
        );
        assert_eq!(
            provider_for_url("https://vimeo.com/123"),
            Some(Provider::Vimeo)
        );
        assert_eq!(
            provider_for_url("https://www.figma.com/file/abc/Launch"),
            Some(Provider::Figma)
        );
        assert_eq!(
            provider_for_url("https://docs.google.com/document/d/abc"),
            Some(Provider::GoogleDocs)
        );
        assert_eq!(
            provider_for_url("https://docs.google.com/spreadsheets/d/abc"),
            Some(Provider::GoogleSheets)
        );
        assert_eq!(
            provider_for_url("https://docs.google.com/presentation/d/abc"),
            Some(Provider::GoogleSlides)
        );
        assert_eq!(
            provider_for_url("https://www.loom.com/share/abc"),
            Some(Provider::Loom)
        );
        assert_eq!(
            provider_for_url("https://miro.com/app/board/abc"),
            Some(Provider::Miro)
        );
        assert_eq!(
            provider_for_url("https://airtable.com/app/abc"),
            Some(Provider::Airtable)
        );
        assert_eq!(provider_for_url("https://example.com/watch?v=abc"), None);
        assert_eq!(provider_for_url("https://notyoutube.com/abc"), None);
        assert_eq!(provider_for_url("javascript:alert(1)"), None);
        assert_eq!(
            display_domain("https://www.Example.com/a"),
            Some("example.com".to_owned())
        );
    }

    #[test]
    fn standalone_links_fill_the_whole_paragraph() {
        assert_eq!(
            standalone_link("[Launch](https://example.com/path)"),
            Some(MarkdownLink {
                label: "Launch",
                target: "https://example.com/path"
            })
        );
        assert_eq!(
            standalone_link("  <https://example.com>  "),
            Some(MarkdownLink {
                label: "https://example.com",
                target: "https://example.com"
            })
        );
        assert_eq!(
            standalone_link("[Wiki](https://en.wikipedia.org/wiki/Foo_(bar))")
                .map(|link| link.target),
            Some("https://en.wikipedia.org/wiki/Foo_(bar)")
        );
        assert!(standalone_link("Read [Launch](https://example.com)").is_none());
        assert!(standalone_link("[One](https://a.example) and [Two](https://b.example)").is_none());
        assert!(standalone_link("[Launch](https://example.com).").is_none());
        assert!(standalone_link("[unclosed](https://example.com").is_none());
        assert!(standalone_link("![alt](.maham/assets/launch.png)").is_none());
        assert_eq!(
            standalone_image("![Launch cover](.maham/assets/launch.png)"),
            Some(MarkdownLink {
                label: "Launch cover",
                target: ".maham/assets/launch.png"
            })
        );
        assert!(standalone_image("Cover ![alt](.maham/assets/launch.png)").is_none());
    }

    #[test]
    fn malformed_markdown_is_ignored_instead_of_panicking() {
        for text in [
            "[",
            "![",
            "[label](",
            "[label](<",
            "[label](a(b",
            "![](   )",
            "[label](https://",
            "[label](%ZZ)",
            "![alt](.maham/assets/../../x.png)",
        ] {
            let _ = standalone_link(text);
            let _ = standalone_image(text);
            let _ = classify_target(text, true, |_| false);
        }
    }

    #[test]
    fn missing_assets_fall_back_to_placeholders() {
        assert_eq!(
            classify_target(".maham/assets/missing.png", true, |_| false),
            MediaTarget::LocalAsset {
                path: ".maham/assets/missing.png".to_owned(),
                kind: MediaKind::Image,
                missing: true
            }
        );
        assert_eq!(
            classify_target(".maham/assets/brief.pdf", false, |_| false),
            MediaTarget::LocalAsset {
                path: ".maham/assets/brief.pdf".to_owned(),
                kind: MediaKind::Pdf,
                missing: true
            }
        );
        assert_eq!(
            classify_target("https://example.com/photo.png", true, |_| false),
            MediaTarget::RemoteUrl {
                url: "https://example.com/photo.png".to_owned(),
                image: true,
                provider: None
            }
        );
        assert_eq!(
            classify_target("javascript:alert(1)", true, |_| false),
            MediaTarget::PlainText
        );
        assert_eq!(
            classify_target(".maham-docs/other.md", false, |_| true),
            MediaTarget::PlainText
        );
    }

    #[cfg(windows)]
    #[test]
    fn absolute_paste_inside_the_asset_store_becomes_relative() {
        let root = Path::new(r"C:\Work\Maham");
        assert_eq!(
            asset_from_absolute_path(r"C:\Work\Maham\tasks\.maham\assets\launch.png", Some(root)),
            Some(".maham/assets/launch.png".to_owned())
        );
        assert_eq!(
            asset_from_absolute_path(
                "file:///C:/Work/Maham/tasks/.maham/assets/launch.png",
                Some(root)
            ),
            Some(".maham/assets/launch.png".to_owned())
        );
        assert_eq!(
            asset_from_absolute_path(r"C:\Work\Maham\notes.md", Some(root)),
            None
        );
        assert_eq!(
            asset_from_absolute_path(r"C:\Other\tasks\.maham\assets\launch.png", Some(root)),
            None
        );
    }

    #[test]
    fn path_paste_detection_is_conservative() {
        assert!(looks_like_local_path(
            r"C:\workspace\tasks\.maham\assets\a.png"
        ));
        assert!(looks_like_local_path("/home/alex/a.png"));
        assert!(looks_like_local_path("file:///home/alex/a.png"));
        assert!(!looks_like_local_path("https://example.com/a.png"));
        assert!(!looks_like_local_path("ordinary pasted prose"));
        assert_eq!(
            alt_text(".maham/assets/1780000000000-launch_cover.png"),
            "launch cover"
        );
        assert_eq!(
            media_markdown(".maham/assets/launch cover.png", true),
            "![launch cover](.maham/assets/launch%20cover.png)"
        );
    }
}
