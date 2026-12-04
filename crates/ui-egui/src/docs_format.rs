//! Markdown editing helpers and a small preview renderer for Docs.
//!
//! The toolbar edits the plain Markdown source, so every Doc stays readable in
//! Obsidian and other Markdown tools. The preview is intentionally conservative:
//! headings, paragraphs, emphasis, code, links, lists, task lists, quotes,
//! rules, and simple tables.

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Frame, Margin, RichText, Stroke, Ui};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_SM, SPACE_2};
use crate::widgets::{self, Icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatAction {
    Heading(u8),
    Bold,
    Italic,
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
    let start = byte_index(body, start_char);
    let end = byte_index(body, end_char);

    match action {
        FormatAction::Bold => wrap(body, start, end, "**", "**", "bold text"),
        FormatAction::Italic => wrap(body, start, end, "*", "*", "italic text"),
        FormatAction::Strike => wrap(body, start, end, "~~", "~~", "struck text"),
        FormatAction::InlineCode => wrap(body, start, end, "`", "`", "code"),
        FormatAction::Link => wrap(body, start, end, "[", "](https://)", "label"),
        FormatAction::CodeBlock => wrap(body, start, end, "```\n", "\n```", "code"),
        FormatAction::Heading(level) => {
            let prefix = format!("{} ", "#".repeat(level.clamp(1, 6) as usize));
            prefix_selected_lines(body, start, end, &prefix, true)
        }
        FormatAction::Bullet => prefix_selected_lines(body, start, end, "- ", true),
        FormatAction::Quote => prefix_selected_lines(body, start, end, "> ", true),
        FormatAction::Checklist => {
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
        FormatAction::Numbered => {
            let (block, block_start, block_end) = selected_block(body, start, end);
            let lines: Vec<&str> = block.split('\n').collect();
            let has_all = lines.iter().all(|line| numbered_prefix(line).is_some());
            let mut next: Vec<String> = Vec::new();
            for (index, line) in lines.iter().enumerate() {
                let content = if has_all {
                    numbered_prefix(line).map(|(_, rest)| rest).unwrap_or(line)
                } else {
                    line
                };
                if has_all {
                    next.push(content.to_owned());
                } else {
                    next.push(format!("{}. {content}", index + 1));
                }
            }
            let replacement = next.join("\n");
            replace_block(body, block_start, block_end, replacement)
        }
        FormatAction::Divider => {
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

fn byte_index(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

fn wrap(
    body: &str,
    start: usize,
    end: usize,
    prefix: &str,
    suffix: &str,
    placeholder: &str,
) -> (String, (usize, usize)) {
    let selected = &body[start..end];
    let content = if selected.is_empty() {
        placeholder
    } else {
        selected
    };
    let mut next = String::with_capacity(body.len() + prefix.len() + suffix.len() + content.len());
    next.push_str(&body[..start]);
    next.push_str(prefix);
    next.push_str(content);
    next.push_str(suffix);
    next.push_str(&body[end..]);
    let start_char = body[..start].chars().count() + prefix.chars().count();
    let end_char = start_char + content.chars().count();
    (next, (start_char, end_char))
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

fn prefix_selected_lines(
    body: &str,
    start: usize,
    end: usize,
    prefix: &str,
    toggle: bool,
) -> (String, (usize, usize)) {
    let (block, block_start, block_end) = selected_block(body, start, end);
    let lines: Vec<&str> = block.split('\n').collect();
    let has_all = lines
        .iter()
        .all(|line| line.trim().is_empty() || line.starts_with(prefix));
    let mut next: Vec<String> = Vec::new();
    for line in &lines {
        if line.trim().is_empty() {
            next.push((*line).to_owned());
        } else if toggle && has_all {
            next.push(line.strip_prefix(prefix).unwrap_or(line).to_owned());
        } else {
            let line = if prefix.starts_with('#') {
                strip_heading(line)
            } else {
                line
            };
            next.push(format!("{prefix}{line}"));
        }
    }
    let replacement = next.join("\n");
    replace_block(body, block_start, block_end, replacement)
}

fn strip_heading(line: &str) -> &str {
    let hashes = line.chars().take_while(|ch| *ch == '#').count();
    if hashes > 0 && line.chars().nth(hashes) == Some(' ') {
        &line[hashes + 1..]
    } else {
        line
    }
}

fn numbered_prefix(line: &str) -> Option<(usize, &str)> {
    let text = line.trim_start();
    let digits = text.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits == 0 || text.chars().nth(digits) != Some('.') {
        return None;
    }
    let rest = text[digits + 1..].strip_prefix(' ').unwrap_or("");
    Some((digits, rest))
}

/// Renders the Markdown body used by the Doc editor preview.
pub fn render(ui: &mut Ui, tokens: &Tokens, body: &str) {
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
            task_line(ui, tokens, false, rest);
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- [x] ")
            .or_else(|| trimmed.strip_prefix("- [X] "))
        {
            task_line(ui, tokens, true, rest);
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
                inline_label(ui, tokens, text, 13.0, tokens.text_muted, false);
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
                inline_label(ui, tokens, rest, 13.0, tokens.text_muted, false);
            });
            continue;
        }
        if let Some(text) = trimmed.strip_prefix("> ") {
            ui.horizontal(|ui| {
                let (bar, _) = ui.allocate_exact_size(egui::vec2(3.0, 18.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), tokens.accent);
                ui.add_space(8.0);
                inline_label(ui, tokens, text, 13.0, tokens.text_muted, true);
            });
            ui.add_space(4.0);
            continue;
        }
        if trimmed.starts_with('[') && trimmed.contains("](") {
            inline_label(ui, tokens, trimmed, 13.0, tokens.text_muted, false);
            ui.add_space(4.0);
            continue;
        }
        inline_label(ui, tokens, trimmed, 13.5, tokens.text_muted, false);
        ui.add_space(6.0);
    }
}

fn task_line(ui: &mut Ui, tokens: &Tokens, checked: bool, text: &str) {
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
        let job = inline_job(text, 13.0, color, tokens);
        let label = ui.add(egui::Label::new(job).wrap());
        if checked {
            let _ = label;
        }
    });
}

fn inline_label(ui: &mut Ui, tokens: &Tokens, text: &str, size: f32, color: Color32, quote: bool) {
    let mut job = inline_job(text, size, color, tokens);
    job.wrap.max_width = (ui.available_width() - if quote { 20.0 } else { 0.0 }).max(80.0);
    ui.add(egui::Label::new(job).wrap());
}

fn inline_plain(text: &str) -> String {
    text.replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('`', "")
}

fn inline_job(text: &str, size: f32, color: Color32, tokens: &Tokens) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut rest = text;
    while !rest.is_empty() {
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
