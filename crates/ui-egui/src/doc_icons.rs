//! Curated emoji icons for Docs.
//!
//! Docs store the icon as a single grapheme in frontmatter. The picker offers a
//! small, searchable catalogue plus a free-text field so any emoji the platform
//! can render is still available.

use egui::{Align2, CornerRadius, FontId, Role, ScrollArea, Sense, TextEdit, Ui, WidgetInfo};
use unicode_segmentation::UnicodeSegmentation;

use crate::fonts;
use crate::theme::Tokens;
use crate::widgets;

pub struct EmojiEntry {
    pub glyph: &'static str,
    pub name: &'static str,
}

pub struct EmojiGroup {
    pub label: &'static str,
    pub entries: &'static [EmojiEntry],
}

macro_rules! emoji {
    ($glyph:literal, $name:literal) => {
        EmojiEntry {
            glyph: $glyph,
            name: $name,
        }
    };
}

/// Common, objects, and symbols cover the icons people reach for most often in
/// Docs. Names are search keywords, not translations.
pub const DOC_EMOJI_GROUPS: [EmojiGroup; 3] = [
    EmojiGroup {
        label: "Common",
        entries: &[
            emoji!("😀", "Grinning face"),
            emoji!("😃", "Smiley face"),
            emoji!("😄", "Happy face"),
            emoji!("😁", "Beaming face"),
            emoji!("😂", "Tears of joy"),
            emoji!("🙂", "Slight smile"),
            emoji!("😉", "Wink"),
            emoji!("😍", "Heart eyes"),
            emoji!("🤔", "Thinking"),
            emoji!("😐", "Neutral face"),
            emoji!("😎", "Cool sunglasses"),
            emoji!("😅", "Nervous sweat"),
            emoji!("😇", "Innocent halo"),
            emoji!("🤩", "Star struck"),
            emoji!("🥳", "Party face"),
            emoji!("😴", "Sleeping"),
            emoji!("🤯", "Mind blown"),
            emoji!("🙌", "Raised hands"),
            emoji!("👏", "Clapping hands"),
            emoji!("👍", "Thumbs up"),
        ],
    },
    EmojiGroup {
        label: "Objects",
        entries: &[
            emoji!("📄", "Page"),
            emoji!("📝", "Memo"),
            emoji!("📌", "Pin"),
            emoji!("📎", "Paperclip"),
            emoji!("📁", "Folder"),
            emoji!("📂", "Open folder"),
            emoji!("📊", "Bar chart"),
            emoji!("📈", "Trending up"),
            emoji!("📉", "Trending down"),
            emoji!("💡", "Lightbulb"),
            emoji!("🔖", "Bookmark"),
            emoji!("🗂️", "Card index"),
            emoji!("📅", "Calendar"),
            emoji!("📆", "Tear-off calendar"),
            emoji!("⏰", "Alarm clock"),
            emoji!("⌛", "Hourglass"),
            emoji!("🎯", "Target"),
            emoji!("🚀", "Rocket"),
            emoji!("🛠️", "Tools"),
            emoji!("🔧", "Wrench"),
        ],
    },
    EmojiGroup {
        label: "Symbols",
        entries: &[
            emoji!("⭐", "Star"),
            emoji!("🌟", "Glowing star"),
            emoji!("✅", "Check mark"),
            emoji!("☑️", "Check box"),
            emoji!("❌", "Cross mark"),
            emoji!("⚠️", "Warning"),
            emoji!("❓", "Question mark"),
            emoji!("❗", "Exclamation mark"),
            emoji!("➡️", "Right arrow"),
            emoji!("⬆️", "Up arrow"),
            emoji!("⬇️", "Down arrow"),
            emoji!("🔥", "Fire"),
            emoji!("💜", "Purple heart"),
            emoji!("💙", "Blue heart"),
            emoji!("💚", "Green heart"),
            emoji!("💛", "Yellow heart"),
            emoji!("🧡", "Orange heart"),
            emoji!("❤️", "Red heart"),
            emoji!("✨", "Sparkles"),
            emoji!("🎉", "Party popper"),
        ],
    },
];

/// Accepts exactly one grapheme and rejects blank or control-only input.
pub fn normalize_doc_icon(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut graphemes = trimmed.graphemes(true);
    let first = graphemes.next()?;
    if graphemes.next().is_some() {
        return None;
    }
    if first
        .chars()
        .all(|ch| ch.is_whitespace() || ch.is_control())
    {
        return None;
    }
    Some(first.to_owned())
}

/// Groups in catalogue order whose entries match the search text.
pub fn search_emoji(query: &str) -> Vec<(&'static str, Vec<&'static EmojiEntry>)> {
    let query = query.trim().to_lowercase();
    DOC_EMOJI_GROUPS
        .iter()
        .filter_map(|group| {
            let entries: Vec<&EmojiEntry> = group
                .entries
                .iter()
                .filter(|entry| {
                    query.is_empty()
                        || entry.name.to_lowercase().contains(&query)
                        || entry.glyph.contains(&query)
                })
                .collect();
            (!entries.is_empty()).then_some((group.label, entries))
        })
        .collect()
}

pub enum IconPickerAction {
    Set(String),
    Remove,
}

/// Draws the picker contents. The caller owns the popup frame and applies the
/// returned action through the engine.
pub fn icon_picker(
    ui: &mut Ui,
    tokens: &Tokens,
    search: &mut String,
    custom: &mut String,
) -> Option<IconPickerAction> {
    let mut action = None;
    ui.set_width(332.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Doc icon")
                .font(fonts::semibold(13.0))
                .color(tokens.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::icon_button(ui, tokens, widgets::Icon::Close, "Close", false).clicked() {
                ui.close();
            }
        });
    });
    ui.add_space(6.0);

    let search_response = ui.add(
        TextEdit::singleline(search)
            .hint_text("Search icons")
            .font(fonts::regular(12.0))
            .desired_width(f32::INFINITY)
            .id_salt("doc-icon-search"),
    );
    search_response.accessible_name("Search Doc icons");
    ui.add_space(4.0);

    ScrollArea::vertical()
        .id_salt("doc-icon-results")
        .max_height(238.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (group, entries) in search_emoji(search) {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(group.to_uppercase())
                        .font(fonts::medium(9.5))
                        .color(tokens.text_faint),
                );
                ui.add_space(2.0);
                for row in entries.chunks(8) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for entry in row {
                            if emoji_cell(ui, tokens, entry) {
                                action = Some(IconPickerAction::Set(entry.glyph.to_owned()));
                            }
                        }
                    });
                }
            }
            if search_emoji(search).is_empty() {
                ui.label(
                    egui::RichText::new("No icons match that search")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
            }
        });

    ui.add_space(6.0);
    widgets::divider(ui, tokens);
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new("Any emoji")
            .font(fonts::medium(10.5))
            .color(tokens.text_muted),
    );
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        let response = ui.add(
            TextEdit::singleline(custom)
                .hint_text("Paste one emoji")
                .font(fonts::regular(13.0))
                .desired_width(210.0)
                .id_salt("doc-custom-icon"),
        );
        response.accessible_name("Custom Doc icon");
        let valid = normalize_doc_icon(custom);
        if ui
            .add_enabled(
                valid.is_some(),
                egui::Button::new(
                    egui::RichText::new("Use icon")
                        .font(fonts::medium(11.5))
                        .color(if valid.is_some() {
                            tokens.on_accent
                        } else {
                            tokens.text_faint
                        }),
                )
                .fill(if valid.is_some() {
                    tokens.accent
                } else {
                    tokens.panel_alt
                })
                .corner_radius(CornerRadius::same(5)),
            )
            .clicked()
        {
            if let Some(icon) = valid {
                action = Some(IconPickerAction::Set(icon));
            }
        }
    });
    if !custom.trim().is_empty() && normalize_doc_icon(custom).is_none() {
        ui.label(
            egui::RichText::new("Use exactly one emoji")
                .font(fonts::regular(10.5))
                .color(tokens.danger),
        );
    }
    ui.add_space(8.0);
    if widgets::button(ui, tokens, "Remove icon", widgets::ButtonStyle::Ghost, true).clicked() {
        action = Some(IconPickerAction::Remove);
    }

    action
}

fn emoji_cell(ui: &mut Ui, tokens: &Tokens, entry: &EmojiEntry) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(38.0, 34.0), Sense::click());
    let label = format!("{} emoji", entry.name);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), tokens.panel_alt);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        entry.glyph,
        FontId::proportional(19.0),
        tokens.text,
    );
    response.on_hover_text(entry.name).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_icon_accepts_exactly_one_grapheme() {
        assert_eq!(normalize_doc_icon("🚀"), Some("🚀".to_owned()));
        assert_eq!(normalize_doc_icon(" 👩‍💻 "), Some("👩‍💻".to_owned()));
        assert_eq!(normalize_doc_icon("🇵🇸"), Some("🇵🇸".to_owned()));
        assert_eq!(normalize_doc_icon("👍🏽"), Some("👍🏽".to_owned()));
        assert_eq!(normalize_doc_icon("🚀✨"), None);
        assert_eq!(normalize_doc_icon(""), None);
        assert_eq!(normalize_doc_icon("   "), None);
    }

    #[test]
    fn curated_emoji_set_is_grouped_and_searchable() {
        let total: usize = DOC_EMOJI_GROUPS
            .iter()
            .map(|group| group.entries.len())
            .sum();
        assert_eq!(total, 60);
        assert_eq!(DOC_EMOJI_GROUPS.len(), 3);

        let rocket = search_emoji("rocket");
        assert_eq!(rocket.len(), 1);
        assert_eq!(rocket[0].0, "Objects");
        assert_eq!(rocket[0].1[0].glyph, "🚀");

        let heart = search_emoji("HEART");
        let heart_count: usize = heart.iter().map(|(_, entries)| entries.len()).sum();
        assert!(heart_count >= 5);

        let emoji = search_emoji("🎯");
        assert_eq!(emoji[0].1[0].name, "Target");

        assert_eq!(search_emoji("").len(), 3);
        assert!(search_emoji("no such icon").is_empty());
    }
}
