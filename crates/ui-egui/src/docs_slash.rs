//! Docs slash commands and Markdown typing shortcuts.
//!
//! The Doc and task-description editors edit plain Markdown source, so slash
//! commands and shortcuts only ever transform text. The floating slash menu,
//! mention picker, and line shortcuts are shared by both editors.
//!
//! Typing `/` opens the menu only at the start of a line or after whitespace.
//! Fenced code, inline code, URLs, and mid-word slashes never trigger it.

use chrono::NaiveDate;
use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Ui, WidgetInfo,
};

use crate::fonts;
use crate::formats::DateFormat;
use crate::theme::{self, Tokens, RADIUS_SM, SPACE_1};
use crate::widgets::{self, Icon};

/// One entry in the Docs slash menu. The order matches the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlashCommand {
    Heading1,
    Heading2,
    Heading3,
    BulletedList,
    NumberedList,
    Checklist,
    Quote,
    CodeBlock,
    Divider,
    Table,
    Callout,
    Image,
    File,
    Link,
    Mention,
    Today,
    SyncBlock,
}

impl SlashCommand {
    pub const ALL: [Self; 17] = [
        Self::Heading1,
        Self::Heading2,
        Self::Heading3,
        Self::BulletedList,
        Self::NumberedList,
        Self::Checklist,
        Self::Quote,
        Self::CodeBlock,
        Self::Divider,
        Self::Table,
        Self::Callout,
        Self::Image,
        Self::File,
        Self::Link,
        Self::Mention,
        Self::Today,
        Self::SyncBlock,
    ];

    /// Sentence-case label used in the menu and in tests.
    pub fn label(self) -> &'static str {
        match self {
            Self::Heading1 => "Heading 1",
            Self::Heading2 => "Heading 2",
            Self::Heading3 => "Heading 3",
            Self::BulletedList => "Bulleted list",
            Self::NumberedList => "Numbered list",
            Self::Checklist => "Checklist",
            Self::Quote => "Quote",
            Self::CodeBlock => "Code block",
            Self::Divider => "Divider",
            Self::Table => "Table (3×3)",
            Self::Callout => "Callout",
            Self::Image => "Image…",
            Self::File => "File…",
            Self::Link => "Link",
            Self::Mention => "Mention person",
            Self::Today => "Today's date",
            Self::SyncBlock => "Synced block",
        }
    }

    /// Extra search words beyond the label.
    pub fn keywords(self) -> &'static str {
        match self {
            Self::Heading1 => "h1 title section",
            Self::Heading2 => "h2 title section",
            Self::Heading3 => "h3 title section",
            Self::BulletedList => "bullet unordered list",
            Self::NumberedList => "ordered list numbered",
            Self::Checklist => "todo task check",
            Self::Quote => "blockquote quote",
            Self::CodeBlock => "pre fence snippet",
            Self::Divider => "rule separator horizontal",
            Self::Table => "grid columns rows",
            Self::Callout => "note tip warning important",
            Self::Image => "picture photo media asset",
            Self::File => "attachment media asset",
            Self::Link => "url hyperlink",
            Self::Mention => "person people assign",
            Self::Today => "date now current",
            Self::SyncBlock => "sync reuse repeat same text everywhere",
        }
    }

    /// The glyph shown at the left of a menu row.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Heading1 => "H1",
            Self::Heading2 => "H2",
            Self::Heading3 => "H3",
            Self::BulletedList => "•",
            Self::NumberedList => "1.",
            Self::Checklist => "☑",
            Self::Quote => "❝",
            Self::CodeBlock => "{}",
            Self::Divider => "—",
            Self::Table => "▦",
            Self::Callout => "!",
            Self::Image => "◫",
            Self::File => "⌑",
            Self::Link => "↗",
            Self::Mention => "@",
            Self::Today => "◷",
            Self::SyncBlock => "S",
        }
    }

    fn is_block(self) -> bool {
        matches!(
            self,
            Self::Heading1
                | Self::Heading2
                | Self::Heading3
                | Self::BulletedList
                | Self::NumberedList
                | Self::Checklist
                | Self::Quote
                | Self::CodeBlock
                | Self::Divider
                | Self::Table
                | Self::Callout
        )
    }

    fn snippet(self, today: NaiveDate, date_format: DateFormat) -> Option<Snippet> {
        let plain = |markdown: String, caret: usize| {
            Some(Snippet {
                markdown,
                select: (caret, caret),
            })
        };
        match self {
            Self::Heading1 => plain("# ".to_owned(), 2),
            Self::Heading2 => plain("## ".to_owned(), 3),
            Self::Heading3 => plain("### ".to_owned(), 4),
            Self::BulletedList => plain("- ".to_owned(), 2),
            Self::NumberedList => plain("1. ".to_owned(), 3),
            Self::Checklist => plain("- [ ] ".to_owned(), 6),
            Self::Quote => plain("> ".to_owned(), 2),
            Self::CodeBlock => plain("```\n\n```".to_owned(), 4),
            Self::Divider => plain("---\n".to_owned(), 4),
            Self::Table => Some(Snippet {
                markdown: concat!(
                    "| Column 1 | Column 2 | Column 3 |\n",
                    "| --- | --- | --- |\n",
                    "|  |  |  |\n",
                    "|  |  |  |",
                )
                .to_owned(),
                select: (2, 2),
            }),
            Self::Callout => plain("> [!NOTE]\n> ".to_owned(), 12),
            Self::Link => Some(Snippet {
                markdown: "[label](https://)".to_owned(),
                select: (1, 6),
            }),
            Self::Today => {
                let date = date_format.format(today);
                let caret = date.chars().count();
                Some(Snippet {
                    markdown: date,
                    select: (caret, caret),
                })
            }
            Self::SyncBlock => plain(
                "<!-- sync:summary -->\nWrite the synced text once.\n\n{{sync:summary}}".to_owned(),
                23,
            ),
            Self::Image | Self::File | Self::Mention => None,
        }
    }
}

/// Everything a slash menu command can do when it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashResult {
    /// Replace the typed `/query` with Markdown and move the caret.
    Insert {
        body: String,
        selection: (usize, usize),
    },
    /// Remove the typed `/query`; the caller opens the image picker.
    Image {
        body: String,
        selection: (usize, usize),
    },
    /// Remove the typed `/query`; the caller opens the file picker.
    File {
        body: String,
        selection: (usize, usize),
    },
    /// Remove the typed `/query`; the caller opens the people picker.
    Mention {
        body: String,
        selection: (usize, usize),
    },
}

/// Filters the command list as the user types after the slash.
///
/// Label matches keep the menu order. Empty or whitespace-only queries return
/// every command.
pub fn filtered(query: &str) -> Vec<SlashCommand> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return SlashCommand::ALL.to_vec();
    }
    SlashCommand::ALL
        .into_iter()
        .filter(|command| {
            command.label().to_lowercase().contains(&query) || command.keywords().contains(&query)
        })
        .collect()
}

/// A slash query found at the caret: the `/` position and the typed filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashQuery {
    /// Char index of the `/`.
    pub start: usize,
    /// Text between `/` and the caret.
    pub query: String,
}

/// Detects an open slash menu at `cursor` (a char index).
///
/// The slash must follow the start of a line or whitespace. Queries are short
/// and contain no sentence punctuation, so a slash typed in prose or a URL does
/// not trap the menu open. Code fences and inline code are ignored.
pub fn slash_query(text: &str, cursor: usize) -> Option<SlashQuery> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let line_start = chars[..cursor]
        .iter()
        .rposition(|ch| *ch == '\n')
        .map_or(0, |index| index + 1);
    let slash = chars[line_start..cursor]
        .iter()
        .rposition(|ch| *ch == '/')?
        + line_start;

    let before = chars[..slash].last().copied();
    if before.is_some_and(|ch| !ch.is_whitespace()) {
        return None;
    }
    if before == Some(':') || before == Some('/') {
        return None;
    }

    let query: String = chars[slash + 1..cursor].iter().collect();
    if query.chars().count() > 24 {
        return None;
    }
    if !query
        .chars()
        .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | '-' | '_'))
    {
        return None;
    }

    let line_before: String = chars[line_start..slash].iter().collect();
    if line_before.trim_start().starts_with("```") {
        return None;
    }
    if line_before.chars().filter(|ch| *ch == '`').count() % 2 == 1 {
        return None;
    }
    let mut in_code_fence = false;
    for line in chars[..line_start].split(|ch| *ch == '\n') {
        let line: String = line.iter().collect();
        if line.trim_start().starts_with("```") {
            in_code_fence = !in_code_fence;
        }
    }
    if in_code_fence {
        return None;
    }

    Some(SlashQuery {
        start: slash,
        query,
    })
}

/// A Markdown block recognised at the start of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineShortcut {
    Heading(u8),
    Bullet,
    Numbered,
    Quote,
    Checklist,
    CodeFence,
}

/// Recognises the marker that starts a Markdown block once the user has typed
/// the trailing space (or the third backtick).
pub fn line_shortcut(line: &str) -> Option<LineShortcut> {
    match line {
        "# " => Some(LineShortcut::Heading(1)),
        "## " => Some(LineShortcut::Heading(2)),
        "### " => Some(LineShortcut::Heading(3)),
        "- " | "* " => Some(LineShortcut::Bullet),
        "1. " => Some(LineShortcut::Numbered),
        "> " => Some(LineShortcut::Quote),
        "[] " | "[ ] " => Some(LineShortcut::Checklist),
        "```" => Some(LineShortcut::CodeFence),
        _ => None,
    }
}

/// Applies the line shortcuts that need a source transformation.
///
/// Headings, bullets, numbering, and quotes are already valid Markdown, so
/// `# `, `- `, `1. `, and `> ` are recognised but left alone. `* ` becomes the
/// canonical `- ` bullet, `[] ` and `[ ] ` become `- [ ] `, and a typed triple
/// backtick opens a fenced block with the caret on the empty line inside.
pub fn apply_markdown_shortcut(
    text: &str,
    cursor: usize,
    typed_space: bool,
    typed_backtick: bool,
) -> Option<(String, (usize, usize))> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let line_start = chars[..cursor]
        .iter()
        .rposition(|ch| *ch == '\n')
        .map_or(0, |index| index + 1);
    let line_end = chars[cursor..]
        .iter()
        .position(|ch| *ch == '\n')
        .map_or(chars.len(), |index| cursor + index);
    if cursor != line_end {
        return None;
    }
    let line: String = chars[line_start..cursor].iter().collect();

    if typed_backtick && line == "```" {
        let insert = "\n\n```";
        let mut next = String::with_capacity(text.len() + insert.len());
        let cursor_byte = char_to_byte(text, cursor);
        next.push_str(&text[..cursor_byte]);
        next.push_str(insert);
        next.push_str(&text[cursor_byte..]);
        let caret = line_start + "```\n".chars().count();
        return Some((next, (caret, caret)));
    }

    if !typed_space {
        return None;
    }
    let replacement = match line_shortcut(&line)? {
        LineShortcut::Bullet if line == "* " => Some("- "),
        LineShortcut::Checklist if line == "[] " || line == "[ ] " => Some("- [ ] "),
        _ => None,
    }?;
    let start_byte = char_to_byte(text, line_start);
    let end_byte = char_to_byte(text, cursor);
    let mut next = String::with_capacity(text.len() + replacement.len());
    next.push_str(&text[..start_byte]);
    next.push_str(replacement);
    next.push_str(&text[end_byte..]);
    let caret = line_start + replacement.chars().count();
    Some((next, (caret, caret)))
}

/// Inserts `snippet` over a char-indexed selection. Used by the mention picker.
pub fn insert_inline(
    text: &str,
    selection: Option<(usize, usize)>,
    snippet: &str,
) -> (String, (usize, usize)) {
    let char_len = text.chars().count();
    let (start, end) = selection
        .map(|(start, end)| (start.min(end).min(char_len), end.max(start).min(char_len)))
        .unwrap_or((char_len, char_len));
    let start_byte = char_to_byte(text, start);
    let end_byte = char_to_byte(text, end);
    let mut next = String::with_capacity(text.len() + snippet.len());
    next.push_str(&text[..start_byte]);
    next.push_str(snippet);
    next.push_str(&text[end_byte..]);
    let caret = start + snippet.chars().count();
    (next, (caret, caret))
}

/// Runs a slash command over `body[start..end]` (char indices).
pub fn apply_slash_command(
    body: &str,
    start: usize,
    end: usize,
    command: SlashCommand,
    today: NaiveDate,
    date_format: DateFormat,
) -> SlashResult {
    let char_len = body.chars().count();
    let start = start.min(char_len);
    let end = end.max(start).min(char_len);
    let snippet = command.snippet(today, date_format);
    let Some(snippet) = snippet else {
        let (body, selection) = insert_inline(body, Some((start, end)), "");
        return match command {
            SlashCommand::Image => SlashResult::Image { body, selection },
            SlashCommand::File => SlashResult::File { body, selection },
            SlashCommand::Mention => SlashResult::Mention { body, selection },
            _ => SlashResult::Insert { body, selection },
        };
    };

    let start_byte = char_to_byte(body, start);
    let end_byte = char_to_byte(body, end);
    let at_line_start = start_byte == 0 || body[..start_byte].ends_with('\n');
    let at_line_end = end_byte == body.len() || body[end_byte..].starts_with('\n');
    let prefix = if command.is_block() && !at_line_start {
        "\n\n"
    } else {
        ""
    };
    let suffix = if command.is_block() && !at_line_end {
        if snippet.markdown.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        }
    } else {
        ""
    };

    let replacement_start = start;
    let prefix_chars = prefix.chars().count();
    let selection = (
        replacement_start + prefix_chars + snippet.select.0,
        replacement_start + prefix_chars + snippet.select.1,
    );
    let mut next = String::with_capacity(body.len() + snippet.markdown.len() + prefix.len());
    next.push_str(&body[..start_byte]);
    next.push_str(prefix);
    next.push_str(&snippet.markdown);
    next.push_str(suffix);
    next.push_str(&body[end_byte..]);
    SlashResult::Insert {
        body: next,
        selection,
    }
}

struct Snippet {
    markdown: String,
    /// Char offsets inside `markdown` that should be selected.
    select: (usize, usize),
}

/// The four callout kinds Obsidian and GitHub understand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalloutKind {
    Note,
    Tip,
    Important,
    Warning,
}

impl CalloutKind {
    #[cfg(test)]
    pub const ALL: [Self; 4] = [Self::Note, Self::Tip, Self::Important, Self::Warning];

    pub fn label(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Tip => "Tip",
            Self::Important => "Important",
            Self::Warning => "Warning",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Note => Icon::Comment,
            Self::Tip => Icon::Lightbulb,
            Self::Important => Icon::Star,
            Self::Warning => Icon::Bell,
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "NOTE" => Some(Self::Note),
            "TIP" => Some(Self::Tip),
            "IMPORTANT" => Some(Self::Important),
            "WARNING" => Some(Self::Warning),
            _ => None,
        }
    }
}

/// Parses `> [!NOTE] Optional title` into its kind and title.
pub fn parse_callout(line: &str) -> Option<(CalloutKind, &str)> {
    let rest = line.trim().strip_prefix('>')?.trim_start();
    let inner = rest.strip_prefix("[!")?;
    let close = inner.find(']')?;
    let kind = CalloutKind::parse(&inner[..close])?;
    Some((kind, inner[close + 1..].trim()))
}

/// A person, task, Doc, or list that can be mentioned and the colour shown
/// in the preview. `insert` overrides the default `@Name` snippet (used for
/// `maham://` Markdown links to tasks, Docs, and lists).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub name: String,
    pub color: String,
    pub insert: Option<String>,
}

impl Mention {
    /// The text inserted into the document when this mention is chosen.
    pub fn snippet(&self) -> String {
        self.insert
            .clone()
            .unwrap_or_else(|| format!("@{}", self.name))
    }
}

/// One matched `@Full Name` in a line of Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionHit {
    pub name: String,
    pub color: String,
    /// Byte length of the match, including the `@`.
    pub byte_len: usize,
}

/// True when an `@` at this position can start a mention.
pub fn mention_boundary(previous: Option<char>) -> bool {
    previous.is_none_or(|ch| !(ch.is_alphanumeric() || matches!(ch, '_' | '@')))
}

/// Matches the longest known person at the start of `rest`, which must begin
/// with `@`. A following letter, digit, or underscore keeps the match from
/// swallowing part of a longer word.
pub fn mention_at(rest: &str, people: &[Mention]) -> Option<MentionHit> {
    if !rest.starts_with('@') {
        return None;
    }
    let mut best: Option<(usize, &Mention)> = None;
    for person in people {
        let candidate = format!("@{}", person.name);
        let Some(head) = rest.get(..candidate.len()) else {
            continue;
        };
        if !head.to_lowercase().eq(&candidate.to_lowercase()) {
            continue;
        }
        let boundary = rest[candidate.len()..]
            .chars()
            .next()
            .is_none_or(|ch| !(ch.is_alphanumeric() || ch == '_'));
        if !boundary {
            continue;
        }
        if best.is_none_or(|(length, _)| candidate.len() > length) {
            best = Some((candidate.len(), person));
        }
    }
    best.map(|(byte_len, person)| MentionHit {
        name: person.name.clone(),
        color: person.color.clone(),
        byte_len,
    })
}

/// Every known-person mention in `text`, in order. Unknown `@text` is skipped.
#[cfg(test)]
pub fn mentions_in(text: &str, people: &[Mention]) -> Vec<MentionHit> {
    let mut hits = Vec::new();
    let mut index = 0;
    let mut previous = None;
    while index < text.len() {
        let Some(ch) = text[index..].chars().next() else {
            break;
        };
        if ch == '@' && mention_boundary(previous) {
            if let Some(hit) = mention_at(&text[index..], people) {
                index += hit.byte_len;
                previous = text[..index].chars().next_back();
                hits.push(hit);
                continue;
            }
        }
        index += ch.len_utf8();
        previous = Some(ch);
    }
    hits
}

fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

// ---------------------------------------------------------------------------
// Rendering

/// Draws the floating slash menu near the caret. Returns the clicked command.
pub fn show_slash_menu(
    ctx: &egui::Context,
    tokens: &Tokens,
    anchor: Option<egui::Pos2>,
    query: &str,
    selected: usize,
) -> (Option<SlashCommand>, Vec<(egui::Rect, SlashCommand)>) {
    let matches = filtered(query);
    let mut chosen = None;
    let mut rows = Vec::new();
    let screen = ctx.content_rect();
    let mut pos = anchor.unwrap_or_else(|| screen.center()) + egui::vec2(4.0, 6.0);
    let width = 248.0;
    let list_height = 220.0;
    let total_height = list_height + 76.0;
    if pos.y + total_height > screen.bottom() {
        pos.y = (pos.y - 12.0 - total_height).max(screen.top() + 8.0);
    }
    pos.x = pos
        .x
        .min(screen.right() - width - 8.0)
        .max(screen.left() + 8.0);
    egui::Area::new(egui::Id::unique("doc-slash-menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(tokens.card)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(8))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: tokens.shadow,
                })
                .show(ui, |ui| {
                    ui.set_width(width - 16.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Insert block")
                                .font(fonts::semibold(11.0))
                                .color(tokens.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let trimmed = query.trim();
                            if !trimmed.is_empty() {
                                ui.label(
                                    RichText::new(format!("/{trimmed}"))
                                        .font(fonts::regular(10.0))
                                        .color(tokens.text_faint),
                                );
                            }
                        });
                    });
                    ui.add_space(SPACE_1);
                    egui::ScrollArea::vertical()
                        .id_salt("doc-slash-list")
                        .max_height(list_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if matches.is_empty() {
                                ui.label(
                                    RichText::new("No commands match")
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_faint),
                                );
                            }
                            for (index, command) in matches.iter().enumerate() {
                                let (rect, clicked) =
                                    command_row(ui, tokens, *command, index == selected);
                                rows.push((rect, *command));
                                if clicked {
                                    chosen = Some(*command);
                                }
                            }
                        });
                    ui.add_space(SPACE_1);
                    widgets::divider(ui, tokens);
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new("Arrow keys to navigate · Enter to insert · Esc to close")
                            .font(fonts::regular(9.5))
                            .color(tokens.text_faint),
                    );
                });
        });
    (chosen, rows)
}

fn command_row(
    ui: &mut Ui,
    tokens: &Tokens,
    command: SlashCommand,
    selected: bool,
) -> (egui::Rect, bool) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, command.label()));
    let hovered = response.hovered();
    if selected || hovered {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(RADIUS_SM),
            if selected {
                tokens.accent_soft
            } else {
                tokens.panel_hover
            },
        );
    }
    let glyph_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        egui::vec2(20.0, 20.0),
    );
    ui.painter()
        .rect_filled(glyph_rect, CornerRadius::same(5), tokens.panel_alt);
    ui.painter().text(
        glyph_rect.center(),
        egui::Align2::CENTER_CENTER,
        command.glyph(),
        fonts::semibold(9.0),
        if selected {
            tokens.accent
        } else {
            tokens.text_muted
        },
    );
    ui.painter().text(
        egui::pos2(rect.left() + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        command.label(),
        fonts::regular(11.5),
        if selected {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    (
        rect,
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked(),
    )
}

/// Draws the small people picker for the Mention command.
pub fn show_mention_menu(
    ctx: &egui::Context,
    tokens: &Tokens,
    anchor: Option<egui::Pos2>,
    people: &[Mention],
    selected: usize,
) -> (Option<String>, Vec<(egui::Rect, String)>) {
    let mut chosen = None;
    let mut rows = Vec::new();
    let screen = ctx.content_rect();
    let mut pos = anchor.unwrap_or_else(|| screen.center()) + egui::vec2(4.0, 6.0);
    let width = 250.0;
    let list_height = 200.0;
    let total_height = list_height + 76.0;
    if pos.y + total_height > screen.bottom() {
        pos.y = (pos.y - 12.0 - total_height).max(screen.top() + 8.0);
    }
    pos.x = pos
        .x
        .min(screen.right() - width - 8.0)
        .max(screen.left() + 8.0);
    egui::Area::new(egui::Id::unique("doc-mention-menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(tokens.card)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(8))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: tokens.shadow,
                })
                .show(ui, |ui| {
                    ui.set_width(width - 16.0);
                    ui.label(
                        RichText::new("Mention")
                            .font(fonts::semibold(11.0))
                            .color(tokens.text_muted),
                    );
                    ui.add_space(SPACE_1);
                    egui::ScrollArea::vertical()
                        .id_salt("doc-mention-list")
                        .max_height(list_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if people.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "No people, tasks, Docs, or lists to mention yet.",
                                    )
                                    .font(fonts::regular(10.5))
                                    .color(tokens.text_faint),
                                );
                            }
                            for (index, person) in people.iter().enumerate() {
                                let (rect, clicked) =
                                    mention_row(ui, tokens, person, index == selected);
                                rows.push((rect, person.snippet()));
                                if clicked {
                                    chosen = Some(person.snippet());
                                }
                            }
                        });
                    ui.add_space(SPACE_1);
                    widgets::divider(ui, tokens);
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new("Enter to mention · Esc to close")
                            .font(fonts::regular(9.5))
                            .color(tokens.text_faint),
                    );
                });
        });
    (chosen, rows)
}

fn mention_row(
    ui: &mut Ui,
    tokens: &Tokens,
    person: &Mention,
    selected: bool,
) -> (egui::Rect, bool) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(
            egui::Role::Button,
            true,
            selected,
            format!("Mention {}", person.name),
        )
    });
    let hovered = response.hovered();
    if selected || hovered {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(RADIUS_SM),
            if selected {
                tokens.accent_soft
            } else {
                tokens.panel_hover
            },
        );
    }
    let color = theme::parse_color(&person.color).unwrap_or(tokens.accent);
    let avatar = egui::pos2(rect.left() + 14.0, rect.center().y);
    ui.painter().circle_filled(avatar, 10.0, color);
    ui.painter().text(
        avatar,
        egui::Align2::CENTER_CENTER,
        crate::people::person_initials(&person.name),
        fonts::semibold(8.0),
        Color32::WHITE,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 30.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &person.name,
        fonts::regular(11.5),
        if selected {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    (
        rect,
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
    }

    fn people() -> Vec<Mention> {
        vec![
            Mention {
                name: "Layla Haddad".to_owned(),
                color: "#7B68EE".to_owned(),
                insert: None,
            },
            Mention {
                name: "Omar".to_owned(),
                color: "#4A9EFF".to_owned(),
                insert: None,
            },
        ]
    }

    #[test]
    fn slash_triggers_at_line_start_and_after_whitespace() {
        assert_eq!(
            slash_query("/", 1),
            Some(SlashQuery {
                start: 0,
                query: String::new()
            })
        );
        assert_eq!(
            slash_query("Plan /tab", 9),
            Some(SlashQuery {
                start: 5,
                query: "tab".to_owned()
            })
        );
        assert_eq!(
            slash_query("café /ta", 8),
            Some(SlashQuery {
                start: 5,
                query: "ta".to_owned()
            })
        );
        assert_eq!(
            slash_query("line one\n  /head", 16),
            Some(SlashQuery {
                start: 11,
                query: "head".to_owned()
            })
        );
    }

    #[test]
    fn slash_ignores_urls_mid_word_code_and_prose_marks() {
        assert_eq!(slash_query("https://example.com", 8), None);
        assert_eq!(slash_query("and/or", 4), None);
        assert_eq!(slash_query("note(/x", 7), None);
        assert_eq!(slash_query("`/table`", 7), None);
        assert_eq!(
            slash_query("a `code` /tab", 13),
            Some(SlashQuery {
                start: 9,
                query: "tab".to_owned()
            })
        );
        assert_eq!(slash_query("```\n/table", 10), None);
        assert_eq!(
            slash_query("```\ncode\n```\n/table", 19),
            Some(SlashQuery {
                start: 13,
                query: "table".to_owned()
            })
        );
        assert_eq!(slash_query("/tab.", 5), None);
    }

    #[test]
    fn slash_filters_in_menu_order() {
        assert_eq!(filtered("").len(), SlashCommand::ALL.len());
        assert_eq!(filtered("  ").len(), SlashCommand::ALL.len());
        assert_eq!(
            filtered("head"),
            vec![
                SlashCommand::Heading1,
                SlashCommand::Heading2,
                SlashCommand::Heading3
            ]
        );
        assert_eq!(filtered("h2"), vec![SlashCommand::Heading2]);
        assert_eq!(filtered("table"), vec![SlashCommand::Table]);
        assert_eq!(filtered("date"), vec![SlashCommand::Today]);
        assert!(filtered("zzz").is_empty());
    }

    fn run(body: &str, query: &str, command: SlashCommand) -> SlashResult {
        let start = body.rfind('/').expect("slash");
        let start = body[..start].chars().count();
        let end = start + 1 + query.chars().count();
        apply_slash_command(
            body,
            start,
            end,
            command,
            date(2026, 12, 6),
            DateFormat::Mdy,
        )
    }

    fn inserted(body: &str, query: &str, command: SlashCommand) -> (String, (usize, usize)) {
        match run(body, query, command) {
            SlashResult::Insert { body, selection } => (body, selection),
            other => panic!("expected an insert, got {other:?}"),
        }
    }

    #[test]
    fn every_block_command_inserts_exact_markdown() {
        assert_eq!(
            inserted("/", "", SlashCommand::Heading1),
            ("# ".to_owned(), (2, 2))
        );
        assert_eq!(
            inserted("/", "", SlashCommand::Heading2),
            ("## ".to_owned(), (3, 3))
        );
        assert_eq!(
            inserted("/", "", SlashCommand::Heading3),
            ("### ".to_owned(), (4, 4))
        );
        assert_eq!(
            inserted("/", "", SlashCommand::BulletedList),
            ("- ".to_owned(), (2, 2))
        );
        assert_eq!(
            inserted("/", "", SlashCommand::NumberedList),
            ("1. ".to_owned(), (3, 3))
        );
        assert_eq!(
            inserted("/", "", SlashCommand::Checklist),
            ("- [ ] ".to_owned(), (6, 6))
        );
        assert_eq!(
            inserted("/", "", SlashCommand::Quote),
            ("> ".to_owned(), (2, 2))
        );
        assert_eq!(
            inserted("/", "", SlashCommand::CodeBlock),
            ("```\n\n```".to_owned(), (4, 4))
        );
        assert_eq!(
            inserted("/", "", SlashCommand::Divider),
            ("---\n".to_owned(), (4, 4))
        );
        assert_eq!(
            inserted("/", "", SlashCommand::Callout),
            ("> [!NOTE]\n> ".to_owned(), (12, 12))
        );
    }

    #[test]
    fn table_inserts_three_columns_and_places_the_caret_in_the_header() {
        let (body, selection) = inserted("/", "", SlashCommand::Table);
        assert_eq!(
            body,
            "| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |"
        );
        assert_eq!(selection, (2, 2));
        assert!(body[..2].ends_with("| "));
    }

    #[test]
    fn media_and_mention_commands_open_pickers_after_removing_the_query() {
        for (command, expected) in [
            (SlashCommand::Image, "Image"),
            (SlashCommand::File, "File"),
            (SlashCommand::Mention, "Mention"),
        ] {
            match run("Plan /asset", "asset", command) {
                SlashResult::Image { body, selection }
                | SlashResult::File { body, selection }
                | SlashResult::Mention { body, selection } => {
                    assert_eq!(body, "Plan ");
                    assert_eq!(selection, (5, 5));
                }
                other => panic!("expected {expected} picker, got {other:?}"),
            }
        }
    }

    #[test]
    fn link_and_today_insert_inline_markdown() {
        let (body, selection) = inserted("See /li", "li", SlashCommand::Link);
        assert_eq!(body, "See [label](https://)");
        assert_eq!(selection, (5, 10));

        let (body, selection) = inserted("Due /today", "today", SlashCommand::Today);
        assert_eq!(body, "Due Dec 6, 2026");
        assert_eq!(selection, (15, 15));
        match apply_slash_command(
            "Due /today",
            4,
            10,
            SlashCommand::Today,
            date(2026, 12, 6),
            DateFormat::Dmy,
        ) {
            SlashResult::Insert { body, .. } => assert_eq!(body, "Due 6 Dec 2026"),
            other => panic!("expected insert, got {other:?}"),
        }
        match apply_slash_command(
            "Due /today",
            4,
            10,
            SlashCommand::Today,
            date(2026, 12, 6),
            DateFormat::Iso,
        ) {
            SlashResult::Insert { body, .. } => assert_eq!(body, "Due 2026-12-06"),
            other => panic!("expected insert, got {other:?}"),
        }
    }

    #[test]
    fn a_block_typed_mid_line_starts_on_its_own_paragraph() {
        let (body, selection) = inserted("Note /quote", "quote", SlashCommand::Quote);
        assert_eq!(body, "Note \n\n> ");
        assert_eq!(selection, (9, 9));
    }

    #[test]
    fn line_shortcuts_are_recognised() {
        assert_eq!(line_shortcut("# "), Some(LineShortcut::Heading(1)));
        assert_eq!(line_shortcut("## "), Some(LineShortcut::Heading(2)));
        assert_eq!(line_shortcut("### "), Some(LineShortcut::Heading(3)));
        assert_eq!(line_shortcut("- "), Some(LineShortcut::Bullet));
        assert_eq!(line_shortcut("* "), Some(LineShortcut::Bullet));
        assert_eq!(line_shortcut("1. "), Some(LineShortcut::Numbered));
        assert_eq!(line_shortcut("> "), Some(LineShortcut::Quote));
        assert_eq!(line_shortcut("[] "), Some(LineShortcut::Checklist));
        assert_eq!(line_shortcut("[ ] "), Some(LineShortcut::Checklist));
        assert_eq!(line_shortcut("```"), Some(LineShortcut::CodeFence));
        assert_eq!(line_shortcut("text # "), None);
    }

    #[test]
    fn typing_space_normalises_checklist_and_star_bullets() {
        assert_eq!(
            apply_markdown_shortcut("[] ", 3, true, false),
            Some(("- [ ] ".to_owned(), (6, 6)))
        );
        assert_eq!(
            apply_markdown_shortcut("[ ] ", 4, true, false),
            Some(("- [ ] ".to_owned(), (6, 6)))
        );
        assert_eq!(
            apply_markdown_shortcut("* ", 2, true, false),
            Some(("- ".to_owned(), (2, 2)))
        );
        assert_eq!(apply_markdown_shortcut("# ", 2, true, false), None);
        assert_eq!(apply_markdown_shortcut("1. ", 3, true, false), None);
        assert_eq!(apply_markdown_shortcut("> ", 2, true, false), None);
        assert_eq!(
            apply_markdown_shortcut("café\n[] ", 8, true, false),
            Some(("café\n- [ ] ".to_owned(), (11, 11)))
        );
    }

    #[test]
    fn triple_backtick_opens_a_fenced_block() {
        assert_eq!(
            apply_markdown_shortcut("```", 3, false, true),
            Some(("```\n\n```".to_owned(), (4, 4)))
        );
        assert_eq!(
            apply_markdown_shortcut("Intro\n```", 9, false, true),
            Some(("Intro\n```\n\n```".to_owned(), (10, 10)))
        );
        assert_eq!(
            apply_markdown_shortcut("```\nAfter", 3, false, true),
            Some(("```\n\n```\nAfter".to_owned(), (4, 4)))
        );
        assert_eq!(apply_markdown_shortcut("``", 2, false, true), None);
    }

    #[test]
    fn callouts_parse_kinds_and_optional_titles() {
        for (line, kind) in [
            ("> [!NOTE]", CalloutKind::Note),
            ("> [!TIP]", CalloutKind::Tip),
            ("> [!IMPORTANT]", CalloutKind::Important),
            ("> [!WARNING]", CalloutKind::Warning),
        ] {
            assert_eq!(parse_callout(line), Some((kind, "")));
        }
        assert_eq!(
            parse_callout("> [!NOTE] Read this"),
            Some((CalloutKind::Note, "Read this"))
        );
        assert_eq!(parse_callout("> plain quote"), None);
        assert_eq!(parse_callout("[!NOTE]"), None);
        for kind in CalloutKind::ALL {
            assert!(!kind.label().is_empty());
        }
    }

    #[test]
    fn mentions_match_known_people_and_leave_unknown_text_plain() {
        let hits = mentions_in(
            "Thanks @Layla Haddad and @Omar. @Ghost wrote nothing.",
            &people(),
        );
        let names: Vec<&str> = hits.iter().map(|hit| hit.name.as_str()).collect();
        assert_eq!(names, vec!["Layla Haddad", "Omar"]);
        assert!(mentions_in("mail@Layla Haddad", &people()).is_empty());
        assert!(mentions_in("@Layla Haddadson", &people()).is_empty());
        assert!(mentions_in("@unknown", &people()).is_empty());
    }

    #[test]
    fn mention_insertion_keeps_multibyte_offsets() {
        let (body, selection) = insert_inline("café ", Some((5, 5)), "@Omar");
        assert_eq!(body, "café @Omar");
        assert_eq!(selection, (10, 10));
    }

    #[test]
    fn multibyte_queries_keep_char_offsets() {
        let body = "café\n/ta";
        assert_eq!(
            apply_slash_command(
                body,
                5,
                8,
                SlashCommand::Heading1,
                date(2026, 12, 6),
                DateFormat::Mdy
            ),
            SlashResult::Insert {
                body: "café\n# ".to_owned(),
                selection: (7, 7)
            }
        );
    }
}
