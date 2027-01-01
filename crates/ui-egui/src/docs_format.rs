//! Markdown editing helpers and a small preview renderer for Docs.
//!
//! The toolbar edits the plain Markdown source, so every Doc stays readable in
//! Obsidian and other Markdown tools. The preview is intentionally conservative:
//! headings, paragraphs, emphasis, code, links, lists, task lists, quotes,
//! rules, and simple tables.

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Frame, Margin, RichText, Stroke, Ui};

use crate::docs_media::{self, MediaHost, NoMediaHost, PreviewAction};
use crate::docs_slash::{self, CalloutKind, Mention};
use crate::fonts;
use crate::markdown_format::{
    number_markdown_lines, numbered_prefix, prefix_markdown_lines, wrap_markdown,
};
use crate::theme::{Tokens, RADIUS_SM, SPACE_2};
use crate::widgets::{self, Icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatAction {
    Heading(u8),
    Bold,
    Italic,
    Underline,
    Strike,
    InlineCode,
    Link,
    Bullet,
    Numbered,
    Checklist,
    Quote,
    CodeBlock,
    Divider,
}

/// Applies a Markdown formatting action to a char-indexed selection.
pub fn apply(
    body: &str,
    selection: Option<(usize, usize)>,
    action: FormatAction,
) -> (String, (usize, usize)) {
    let char_len = body.chars().count();
    let (start_char, end_char) = selection
        .map(|(start, end)| (start.min(end).min(char_len), end.max(start).min(char_len)))
        .unwrap_or((char_len, char_len));

    match action {
        FormatAction::Bold => wrapped(body, start_char, end_char, "**", "**", "bold text"),
        FormatAction::Italic => wrapped(body, start_char, end_char, "*", "*", "italic text"),
        FormatAction::Underline => wrapped(body, start_char, end_char, "<u>", "</u>", "underline"),
        FormatAction::Strike => wrapped(body, start_char, end_char, "~~", "~~", "struck text"),
        FormatAction::InlineCode => wrapped(body, start_char, end_char, "`", "`", "code"),
        FormatAction::Link => wrapped(body, start_char, end_char, "[", "](https://)", "label"),
        FormatAction::CodeBlock => wrapped(body, start_char, end_char, "```\n", "\n```", "code"),
        FormatAction::Heading(level) => {
            let prefix = format!("{} ", "#".repeat(level.clamp(1, 6) as usize));
            prefixed(body, start_char, end_char, &prefix)
        }
        FormatAction::Bullet => prefixed(body, start_char, end_char, "- "),
        FormatAction::Numbered => numbered(body, start_char, end_char),
        FormatAction::Quote => prefixed(body, start_char, end_char, "> "),
        FormatAction::Checklist => {
            let start = byte_index(body, start_char);
            let end = byte_index(body, end_char);
            let (block, block_start, block_end) = selected_block(body, start, end);
            let lines: Vec<&str> = block.split('\n').collect();
            let has_all = lines.iter().all(|line| {
                line.starts_with("- [ ] ")
                    || line.starts_with("- [x] ")
                    || line.starts_with("- [X] ")
            });
            let mut next: Vec<String> = Vec::new();
            for line in &lines {
                if has_all {
                    next.push(
                        line.strip_prefix("- [ ] ")
                            .or_else(|| line.strip_prefix("- [x] "))
                            .or_else(|| line.strip_prefix("- [X] "))
                            .unwrap_or(line)
                            .to_owned(),
                    );
                } else if line.starts_with("- [ ] ") || line.starts_with("- [x] ") {
                    next.push((*line).to_owned());
                } else {
                    next.push(format!("- [ ] {line}"));
                }
            }
            let replacement = next.join("\n");
            replace_block(body, block_start, block_end, replacement)
        }
        FormatAction::Divider => {
            let start = byte_index(body, start_char);
            let end = byte_index(body, end_char);
            let insert = if start > 0 && !body[..start].ends_with('\n') {
                "\n\n---\n\n"
            } else {
                "---\n\n"
            };
            let mut next = String::with_capacity(body.len() + insert.len());
            next.push_str(&body[..start]);
            next.push_str(insert);
            next.push_str(&body[end..]);
            let cursor = char_len + insert.chars().count();
            (next, (cursor, cursor))
        }
    }
}

fn wrapped(
    body: &str,
    start: usize,
    end: usize,
    prefix: &str,
    suffix: &str,
    placeholder: &str,
) -> (String, (usize, usize)) {
    let mut next = body.to_owned();
    let range = wrap_markdown(&mut next, start, end, prefix, suffix, placeholder);
    (next, range)
}

fn prefixed(body: &str, start: usize, end: usize, prefix: &str) -> (String, (usize, usize)) {
    let mut next = body.to_owned();
    let range = prefix_markdown_lines(&mut next, start, end, prefix);
    (next, range)
}

fn numbered(body: &str, start: usize, end: usize) -> (String, (usize, usize)) {
    let mut next = body.to_owned();
    let range = number_markdown_lines(&mut next, start, end);
    (next, range)
}

fn byte_index(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

fn selected_block(body: &str, start: usize, end: usize) -> (String, usize, usize) {
    let block_start = body[..start].rfind('\n').map_or(0, |index| index + 1);
    let block_end = body[end..]
        .find('\n')
        .map_or(body.len(), |index| end + index);
    (
        body[block_start..block_end].to_owned(),
        block_start,
        block_end,
    )
}

fn replace_block(
    body: &str,
    start: usize,
    end: usize,
    replacement: String,
) -> (String, (usize, usize)) {
    let mut next = String::with_capacity(body.len() + replacement.len());
    next.push_str(&body[..start]);
    next.push_str(&replacement);
    next.push_str(&body[end..]);
    let start_char = body[..start].chars().count();
    let end_char = start_char + replacement.chars().count();
    (next, (start_char, end_char))
}

/// Inserts a media reference on its own block and returns the new cursor.
///
/// Selecting media in the toolbar should not glue `![alt](path)` onto the end
/// of a sentence, where Markdown would treat it as inline text.
pub fn insert_block(
    body: &str,
    selection: Option<(usize, usize)>,
    snippet: &str,
) -> (String, (usize, usize)) {
    let char_len = body.chars().count();
    let (start_char, end_char) = selection
        .map(|(start, end)| (start.min(end).min(char_len), end.max(start).min(char_len)))
        .unwrap_or((char_len, char_len));
    let start = byte_index(body, start_char);
    let end = byte_index(body, end_char);
    let needs_before = start > 0 && !body[..start].ends_with('\n');
    let needs_after = end < body.len() && !body[end..].starts_with('\n');
    let mut insert = String::new();
    if needs_before {
        insert.push_str("\n\n");
    }
    insert.push_str(snippet.trim());
    if needs_after {
        insert.push_str("\n\n");
    }
    let mut next = String::with_capacity(body.len() + insert.len());
    next.push_str(&body[..start]);
    next.push_str(&insert);
    next.push_str(&body[end..]);
    let cursor = body[..start].chars().count() + insert.chars().count();
    (next, (cursor, cursor))
}

/// Renders the Markdown body used by the Doc editor preview.
pub fn render(ui: &mut Ui, tokens: &Tokens, body: &str) {
    let mut host = NoMediaHost;
    let mut actions = Vec::new();
    render_with_media(ui, tokens, body, &mut host, &mut actions, &[]);
}

/// Renders a short comment body as inline Markdown, keeping known `@Full Name`
/// mentions in their person colour.
pub fn render_inline(ui: &mut Ui, tokens: &Tokens, body: &str, mentions: &[Mention]) {
    for (index, line) in body.lines().enumerate() {
        if index > 0 {
            ui.add_space(1.0);
        }
        inline_label(ui, tokens, line, 12.5, tokens.text_muted, false, mentions);
    }
}

/// Renders the preview with workspace asset and media support.
///
/// Mentions carry the local People registry so a known `@Full Name` can be
/// painted in that person's avatar colour. Unknown `@text` stays plain.
pub fn render_with_media(
    ui: &mut Ui,
    tokens: &Tokens,
    body: &str,
    host: &mut dyn MediaHost,
    actions: &mut Vec<PreviewAction>,
    mentions: &[Mention],
) {
    // Synced blocks: `<!-- sync:<id> -->` defines the following paragraph;
    // `{{sync:<id>}}` renders it wherever it appears.
    let mut synced: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    {
        let mut scan = body.lines().peekable();
        while let Some(line) = scan.next() {
            let trimmed = line.trim();
            if trimmed.starts_with("<!-- sync:") && trimmed.ends_with("-->") {
                let id = trimmed
                    .trim_start_matches("<!-- sync:")
                    .trim_end_matches("-->")
                    .trim()
                    .to_owned();
                let mut content = String::new();
                while let Some(next) = scan.peek() {
                    if next.trim().is_empty() {
                        break;
                    }
                    content.push_str(next);
                    content.push('\n');
                    scan.next();
                }
                if !id.is_empty() {
                    synced.insert(id, content.trim().to_owned());
                }
            }
        }
    }
    let mut lines = body.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with("```") {
            let language = line.trim_start_matches('`').trim().to_owned();
            let mut code = String::new();
            for code_line in lines.by_ref() {
                if code_line.starts_with("```") {
                    break;
                }
                code.push_str(code_line);
                code.push('\n');
            }
            Frame::NONE
                .fill(tokens.panel_alt)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(CornerRadius::same(RADIUS_SM))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    if !language.is_empty() {
                        ui.label(
                            RichText::new(language)
                                .font(fonts::regular(9.5))
                                .color(tokens.text_faint),
                        );
                    }
                    ui.label(
                        RichText::new(code.trim_end())
                            .font(FontId::monospace(12.0))
                            .color(tokens.text_muted),
                    );
                });
            ui.add_space(SPACE_2);
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            ui.add_space(SPACE_2);
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            ui.add(egui::Separator::default());
            ui.add_space(SPACE_2);
            continue;
        }
        if let Some((kind, title)) = docs_slash::parse_callout(trimmed) {
            let mut body_lines = Vec::new();
            while let Some(next) = lines.peek() {
                let next = next.trim();
                if !next.starts_with('>') || docs_slash::parse_callout(next).is_some() {
                    break;
                }
                let next = lines.next().unwrap_or_default();
                body_lines.push(next.trim().trim_start_matches('>').trim_start().to_owned());
            }
            render_callout(ui, tokens, kind, title, &body_lines.join("\n"), mentions);
            continue;
        }
        if trimmed.starts_with("<!-- sync:") && trimmed.ends_with("-->") {
            // The definition paragraph itself renders as normal text below.
            continue;
        }
        if trimmed.starts_with("{{sync:") && trimmed.ends_with("}}") {
            let id = trimmed
                .trim_start_matches("{{sync:")
                .trim_end_matches("}}")
                .trim();
            match synced.get(id) {
                Some(text) => {
                    for sync_line in text.lines() {
                        inline_label(
                            ui,
                            tokens,
                            sync_line,
                            12.5,
                            tokens.text_muted,
                            false,
                            mentions,
                        );
                    }
                }
                None => {
                    ui.label(
                        RichText::new(format!("Synced block \"{id}\" was not found"))
                            .font(fonts::regular(11.5))
                            .color(tokens.text_faint),
                    );
                }
            }
            ui.add_space(SPACE_2);
            continue;
        }
        if trimmed.starts_with("|| ") && !trimmed.ends_with('|') {
            // Two-column block: `|| left || right`.
            let segments: Vec<&str> = trimmed[3..].split(" || ").collect();
            if segments.len() >= 2 {
                ui.horizontal_top(|ui| {
                    for segment in &segments {
                        ui.vertical(|ui| {
                            inline_label(
                                ui,
                                tokens,
                                segment.trim(),
                                12.5,
                                tokens.text_muted,
                                false,
                                mentions,
                            );
                        });
                        ui.add_space(16.0);
                    }
                });
                ui.add_space(SPACE_2);
                continue;
            }
        }
        if let Some(view_id) = trimmed
            .strip_prefix("{{view:")
            .and_then(|rest| rest.strip_suffix("}}"))
        {
            let view_id = view_id.trim();
            match host.view_embed(view_id) {
                Some(embed) => {
                    Frame::NONE
                        .fill(tokens.panel_alt)
                        .stroke(Stroke::new(1.0, tokens.border))
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&embed.title)
                                        .font(fonts::semibold(12.5))
                                        .color(tokens.text),
                                );
                                ui.label(
                                    RichText::new(&embed.kind_label)
                                        .font(fonts::regular(10.5))
                                        .color(tokens.text_faint),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("Open view")
                                            .accessible_name(format!(
                                                "Open embedded view {}",
                                                embed.title
                                            ))
                                            .clicked()
                                        {
                                            actions
                                                .push(PreviewAction::OpenView(view_id.to_owned()));
                                        }
                                    },
                                );
                            });
                            if !embed.board_columns.is_empty() {
                                ui.horizontal_top(|ui| {
                                    for (status, titles) in &embed.board_columns {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(status)
                                                    .font(fonts::semibold(11.0))
                                                    .color(tokens.text_muted),
                                            );
                                            for (entry_key, entry) in titles {
                                                ui.horizontal(|ui| {
                                                    if ui
                                                        .selectable_label(
                                                            false,
                                                            RichText::new(entry)
                                                                .font(fonts::regular(11.5))
                                                                .color(tokens.text),
                                                        )
                                                        .clicked()
                                                    {
                                                        actions.push(PreviewAction::OpenTask(
                                                            entry_key.clone(),
                                                        ));
                                                    }
                                                    if ui
                                                        .small_button("›")
                                                        .accessible_name(format!(
                                                            "Advance status of {entry}"
                                                        ))
                                                        .on_hover_text("Advance to next status")
                                                        .clicked()
                                                    {
                                                        actions.push(
                                                            PreviewAction::AdvanceTaskStatus(
                                                                entry_key.clone(),
                                                            ),
                                                        );
                                                    }
                                                });
                                            }
                                            ui.add_space(10.0);
                                        });
                                        ui.add_space(14.0);
                                    }
                                });
                            }
                            for (key, title, status, due) in &embed.rows {
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            false,
                                            RichText::new(format!("{title} · {status} · {due}"))
                                                .font(fonts::regular(11.5))
                                                .color(tokens.text_muted),
                                        )
                                        .clicked()
                                    {
                                        actions.push(PreviewAction::OpenTask(key.clone()));
                                    }
                                    if ui
                                        .small_button("›")
                                        .accessible_name(format!("Advance status of {title}"))
                                        .on_hover_text("Advance to next status")
                                        .clicked()
                                    {
                                        actions.push(PreviewAction::AdvanceTaskStatus(key.clone()));
                                    }
                                });
                            }
                            if embed.total > embed.rows.len() {
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(format!(
                                        "…and {} more",
                                        embed.total - embed.rows.len()
                                    ))
                                    .font(fonts::regular(10.5))
                                    .color(tokens.text_faint),
                                );
                            }
                        });
                }
                None => {
                    ui.label(
                        RichText::new(format!("Embedded view \"{view_id}\" was not found"))
                            .font(fonts::regular(11.5))
                            .color(tokens.text_faint),
                    );
                }
            }
            ui.add_space(SPACE_2);
            continue;
        }
        if let Some(image) = docs_media::standalone_image(trimmed) {
            let target =
                docs_media::classify_target(image.target, true, |path| host.has_asset(path));
            if !target.is_plain() {
                docs_media::render_target(ui, tokens, host, &target, image.label, actions);
                continue;
            }
        }
        if let Some(link) = docs_media::standalone_link(trimmed) {
            let target =
                docs_media::classify_target(link.target, false, |path| host.has_asset(path));
            if !target.is_plain() {
                docs_media::render_target(ui, tokens, host, &target, link.label, actions);
                continue;
            }
        }
        if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.matches('|').count() > 2 {
            let mut rows = vec![parse_table_row(trimmed)];
            while let Some(next) = lines.peek() {
                let next = next.trim();
                if !(next.starts_with('|') && next.ends_with('|')) {
                    break;
                }
                let next = lines.next().unwrap_or_default();
                if !next.trim().contains("---") {
                    rows.push(parse_table_row(next.trim()));
                }
            }
            if rows.len() > 1 {
                egui::Grid::new(ui.next_auto_id())
                    .striped(true)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        for (row_index, row) in rows.iter().enumerate() {
                            for cell in row {
                                ui.label(
                                    RichText::new(cell)
                                        .font(if row_index == 0 {
                                            fonts::semibold(12.0)
                                        } else {
                                            fonts::regular(12.0)
                                        })
                                        .color(if row_index == 0 {
                                            tokens.text
                                        } else {
                                            tokens.text_muted
                                        }),
                                );
                            }
                            ui.end_row();
                        }
                    });
                ui.add_space(SPACE_2);
                continue;
            }
        }
        if let Some((level, text)) = heading(trimmed) {
            let size = match level {
                1 => 24.0,
                2 => 20.0,
                3 => 17.0,
                _ => 15.0,
            };
            ui.label(
                RichText::new(inline_plain(text))
                    .font(fonts::semibold(size))
                    .color(tokens.text),
            );
            ui.add_space(4.0);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- [ ] ") {
            task_line(ui, tokens, false, rest, mentions);
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- [x] ")
            .or_else(|| trimmed.strip_prefix("- [X] "))
        {
            task_line(ui, tokens, true, rest, mentions);
            continue;
        }
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            let text = &trimmed[2..];
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("•")
                        .font(fonts::regular(13.0))
                        .color(tokens.accent),
                );
                inline_label(ui, tokens, text, 13.0, tokens.text_muted, false, mentions);
            });
            continue;
        }
        if let Some((_, rest)) = numbered_prefix(trimmed) {
            let prefix = trimmed
                .split_once('.')
                .map(|(number, _)| number)
                .unwrap_or("1");
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{prefix}."))
                        .font(fonts::regular(12.0))
                        .color(tokens.accent),
                );
                inline_label(ui, tokens, rest, 13.0, tokens.text_muted, false, mentions);
            });
            continue;
        }
        if let Some(text) = trimmed.strip_prefix("> ") {
            ui.horizontal(|ui| {
                let (bar, _) = ui.allocate_exact_size(egui::vec2(3.0, 18.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), tokens.accent);
                ui.add_space(8.0);
                inline_label(ui, tokens, text, 13.0, tokens.text_muted, true, mentions);
            });
            ui.add_space(4.0);
            continue;
        }
        if trimmed.starts_with('[') && trimmed.contains("](") {
            inline_label(
                ui,
                tokens,
                trimmed,
                13.0,
                tokens.text_muted,
                false,
                mentions,
            );
            ui.add_space(4.0);
            continue;
        }
        inline_label(
            ui,
            tokens,
            trimmed,
            13.5,
            tokens.text_muted,
            false,
            mentions,
        );
        ui.add_space(6.0);
    }
}

fn task_line(ui: &mut Ui, tokens: &Tokens, checked: bool, text: &str, mentions: &[Mention]) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(3),
            if checked {
                tokens.accent
            } else {
                Color32::TRANSPARENT
            },
            Stroke::new(
                1.0,
                if checked {
                    tokens.accent
                } else {
                    tokens.text_faint
                },
            ),
            egui::StrokeKind::Inside,
        );
        if checked {
            widgets::paint_icon(
                ui.painter(),
                rect.shrink(3.0),
                Icon::Check,
                tokens.on_accent,
                Color32::TRANSPARENT,
            );
        }
        let color = if checked {
            tokens.text_faint
        } else {
            tokens.text_muted
        };
        let job = inline_job(text, 13.0, color, tokens, mentions);
        let label = ui.add(egui::Label::new(job).wrap());
        if checked {
            let _ = label;
        }
    });
}

fn inline_label(
    ui: &mut Ui,
    tokens: &Tokens,
    text: &str,
    size: f32,
    color: Color32,
    quote: bool,
    mentions: &[Mention],
) {
    let mut job = inline_job(text, size, color, tokens, mentions);
    job.wrap.max_width = (ui.available_width() - if quote { 20.0 } else { 0.0 }).max(80.0);
    ui.add(egui::Label::new(job).wrap());
}

fn render_callout(
    ui: &mut Ui,
    tokens: &Tokens,
    kind: CalloutKind,
    title: &str,
    body: &str,
    mentions: &[Mention],
) {
    let color = match kind {
        CalloutKind::Note => tokens.info,
        CalloutKind::Tip => tokens.success,
        CalloutKind::Important => tokens.accent,
        CalloutKind::Warning => tokens.warning,
    };
    let tint = if tokens.dark { 34 } else { 22 };
    let border = if tokens.dark { 110 } else { 80 };
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), tint);
    let stroke = Stroke::new(
        1.0,
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), border),
    );
    Frame::NONE
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width().max(220.0));
            ui.horizontal_top(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 11.0, color);
                let icon_color = if matches!(kind, CalloutKind::Warning) {
                    tokens.bg
                } else {
                    tokens.on_accent
                };
                widgets::paint_icon(
                    ui.painter(),
                    rect.shrink(6.0),
                    kind.icon(),
                    icon_color,
                    Color32::TRANSPARENT,
                );
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(if title.is_empty() {
                            kind.label()
                        } else {
                            title
                        })
                        .font(fonts::semibold(12.0))
                        .color(color),
                    );
                    if !body.is_empty() {
                        inline_label(ui, tokens, body, 12.5, tokens.text_muted, false, mentions);
                    }
                });
            });
        });
    ui.add_space(SPACE_2);
}

fn inline_plain(text: &str) -> String {
    text.replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('`', "")
}

fn inline_job(
    text: &str,
    size: f32,
    color: Color32,
    tokens: &Tokens,
    mentions: &[Mention],
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut rest = text;
    let mut previous: Option<char> = None;
    while !rest.is_empty() {
        if rest.starts_with('@') && docs_slash::mention_boundary(previous) {
            if let Some(hit) = docs_slash::mention_at(rest, mentions) {
                let mention_color = crate::theme::parse_color(&hit.color).unwrap_or(tokens.accent);
                job.append(
                    &rest[..hit.byte_len],
                    0.0,
                    TextFormat {
                        font_id: fonts::semibold(size),
                        color: mention_color,
                        ..Default::default()
                    },
                );
                previous = rest[..hit.byte_len].chars().next_back();
                rest = &rest[hit.byte_len..];
                continue;
            }
        }
        let mut formatted = false;
        for (marker, bold, italic, strike, code) in [
            ("**", true, false, false, false),
            ("__", true, false, false, false),
            ("~~", false, false, true, false),
            ("`", false, false, false, true),
            ("*", false, true, false, false),
            ("_", false, true, false, false),
        ] {
            if let Some(stripped) = rest.strip_prefix(marker) {
                if let Some(end) = stripped.find(marker) {
                    if end > 0 {
                        let content = &stripped[..end];
                        let mut format = TextFormat {
                            font_id: if bold {
                                fonts::semibold(size)
                            } else {
                                fonts::regular(size)
                            },
                            color: if code { tokens.info } else { color },
                            italics: italic,
                            ..Default::default()
                        };
                        if strike {
                            format.strikethrough = Stroke::new(1.0, color);
                        }
                        if code {
                            format.background = tokens.panel_alt;
                        }
                        job.append(content, 0.0, format);
                        previous = content.chars().next_back();
                        rest = &stripped[end + marker.len()..];
                        formatted = true;
                        break;
                    }
                }
            }
        }
        if formatted {
            continue;
        }
        if let Some(stripped) = rest.strip_prefix('[') {
            if let Some(close) = stripped.find("](") {
                if let Some(url_end) = stripped[close + 2..].find(')') {
                    let label = &stripped[..close];
                    let format = TextFormat {
                        font_id: fonts::regular(size),
                        color: tokens.info,
                        underline: Stroke::new(1.0, tokens.info),
                        ..Default::default()
                    };
                    job.append(label, 0.0, format);
                    previous = label.chars().next_back();
                    rest = &stripped[close + 2 + url_end + 1..];
                    continue;
                }
            }
        }
        let take = rest.chars().next().map_or(1, char::len_utf8);
        let (plain, tail) = rest.split_at(take.max(1));
        let format = TextFormat {
            font_id: fonts::regular(size),
            color,
            ..Default::default()
        };
        job.append(plain, 0.0, format);
        previous = plain.chars().next_back();
        rest = tail;
    }
    job
}

fn heading(text: &str) -> Option<(u8, &str)> {
    let hashes = text.chars().take_while(|ch| *ch == '#').count() as u8;
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = text[hashes as usize..].strip_prefix(' ')?;
    Some((hashes, rest))
}

fn parse_table_row(row: &str) -> Vec<String> {
    row.trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn underline_wraps_the_selection_in_html() {
        let (body, selection) = apply("memo", Some((0, 4)), FormatAction::Underline);
        assert_eq!(body, "<u>memo</u>");
        assert_eq!(selection, (3, 7));
    }

    #[test]
    fn heading_buttons_replace_an_existing_level() {
        let (body, _) = apply("## Plan", Some((0, 0)), FormatAction::Heading(1));
        assert_eq!(body, "# Plan");
        let (body, _) = apply(&body, Some((0, 0)), FormatAction::Heading(2));
        assert_eq!(body, "## Plan");
    }

    #[test]
    fn formatting_keeps_multibyte_selections_intact() {
        let (body, selection) = apply("café", Some((3, 4)), FormatAction::Italic);
        assert_eq!(body, "caf*é*");
        assert_eq!(selection, (4, 5));
    }

    #[test]
    fn media_inserts_start_a_new_block() {
        let (body, cursor) = insert_block("Plan", Some((4, 4)), "![Cover](.maham/assets/a.png)");
        assert_eq!(body, "Plan\n\n![Cover](.maham/assets/a.png)");
        assert_eq!(cursor, (body.chars().count(), body.chars().count()));

        let (body, cursor) = insert_block("Intro\n", Some((6, 6)), "[Brief](.maham/assets/b.pdf)");
        assert_eq!(body, "Intro\n[Brief](.maham/assets/b.pdf)");
        assert_eq!(cursor, (body.chars().count(), body.chars().count()));
    }

    #[test]
    fn media_insert_replaces_a_selection() {
        let (body, cursor) = insert_block(
            "before REPLACE after",
            Some((7, 14)),
            "![Cover](.maham/assets/a.png)",
        );
        assert_eq!(body, "before \n\n![Cover](.maham/assets/a.png)\n\n after");
        assert!(cursor.0 > 0);
    }
}
