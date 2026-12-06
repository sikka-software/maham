//! Docs page history drawer.
//!
//! The drawer lists locally saved versions, previews their rendered Markdown,
//! compares them with the live page, and restores one after an inline
//! confirmation. All writes still go through [`maham_engine::Command`]; this
//! module only renders the state the engine exposes.

use chrono::{DateTime, Local, Utc};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Label, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, TextWrapMode, Ui,
};
use maham_engine::{DocVersion, DocVersionContent};

use crate::docs_format;
use crate::fonts;
use crate::theme::{Tokens, RADIUS_LG, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3};
use crate::widgets::{self, ButtonStyle, Icon};

/// Drawer width; the modal is anchored to the right edge of the window.
const DRAWER_WIDTH: f32 = 430.0;

#[derive(Debug, Default)]
pub struct DocHistoryState {
    open: bool,
    versions: Vec<DocVersion>,
    view: HistoryView,
    restore_confirm: Option<String>,
    clear_confirm: bool,
}

#[derive(Debug, Default, Clone)]
enum HistoryView {
    #[default]
    List,
    Preview(HistoryPage),
    Compare(HistoryPage),
}

#[derive(Debug, Clone)]
struct HistoryPage {
    version_id: String,
    title: String,
    body: String,
    created_at: DateTime<Utc>,
    word_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocHistoryAction {
    Close,
    Back,
    Preview(String),
    Compare(String),
    Restore(String),
    ClearHistory,
}

impl DocHistoryState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, versions: Vec<DocVersion>) {
        self.open = true;
        self.versions = versions;
        self.view = HistoryView::List;
        self.restore_confirm = None;
        self.clear_confirm = false;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.view = HistoryView::List;
        self.restore_confirm = None;
        self.clear_confirm = false;
    }

    pub fn set_versions(&mut self, versions: Vec<DocVersion>) {
        self.versions = versions;
        let missing = match &self.view {
            HistoryView::List => false,
            HistoryView::Preview(page) | HistoryView::Compare(page) => self
                .versions
                .iter()
                .all(|version| version.id != page.version_id),
        };
        if missing {
            self.view = HistoryView::List;
        }
    }

    pub fn back(&mut self) {
        self.view = HistoryView::List;
        self.clear_confirmations();
    }

    pub fn version(&self, version_id: &str) -> Option<&DocVersion> {
        self.versions
            .iter()
            .find(|version| version.id == version_id)
    }

    pub fn preview(&mut self, version: DocVersion, content: DocVersionContent) {
        self.view = HistoryView::Preview(HistoryPage {
            version_id: version.id,
            title: content.title,
            body: content.body,
            created_at: version.created_at,
            word_count: version.word_count,
        });
        self.restore_confirm = None;
    }

    pub fn compare(&mut self, version: DocVersion, content: DocVersionContent) {
        self.view = HistoryView::Compare(HistoryPage {
            version_id: version.id,
            title: content.title,
            body: content.body,
            created_at: version.created_at,
            word_count: version.word_count,
        });
        self.restore_confirm = None;
    }

    pub fn clear_confirmations(&mut self) {
        self.restore_confirm = None;
        self.clear_confirm = false;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        doc_title: &str,
        doc_body: &str,
    ) -> Option<DocHistoryAction> {
        if !self.open {
            return None;
        }
        let mut action = None;
        let modal = egui::Modal::new(egui::Id::unique("doc-history"))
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
                egui::Modal::default_area(egui::Id::unique("doc-history"))
                    .anchor(Align2::RIGHT_CENTER, egui::vec2(-12.0, 0.0)),
            );
        let response = modal.show(ctx, |ui| {
            ui.set_width(DRAWER_WIDTH);
            let height = (ctx.content_rect().height() - 40.0).max(440.0);
            ui.set_min_height(height);
            ui.set_max_height(height);
            match self.view.clone() {
                HistoryView::List => self.list_ui(ui, tokens, &mut action),
                HistoryView::Preview(page) => preview_ui(ui, tokens, &page, &mut action),
                HistoryView::Compare(page) => {
                    compare_ui(ui, tokens, &page, doc_title, doc_body, &mut action)
                }
            }
        });
        if response.should_close() {
            action = Some(DocHistoryAction::Close);
        }
        action
    }

    fn list_ui(&mut self, ui: &mut Ui, tokens: &Tokens, action: &mut Option<DocHistoryAction>) {
        header(ui, tokens, "Page history", false, action);
        ui.label(
            RichText::new(if self.versions.is_empty() {
                "No saved versions".to_owned()
            } else {
                format!(
                    "{} saved version{} · newest first",
                    self.versions.len(),
                    if self.versions.len() == 1 { "" } else { "s" }
                )
            })
            .font(fonts::regular(11.0))
            .color(tokens.text_muted),
        );
        ui.add_space(SPACE_3);

        if self.versions.is_empty() {
            empty_state(ui, tokens);
            return;
        }

        let versions = self.versions.clone();
        let list_height = (ui.available_height() - 62.0).max(220.0);
        ScrollArea::vertical()
            .id_salt("doc-history-list")
            .auto_shrink([false, false])
            .max_height(list_height)
            .show(ui, |ui| {
                for (index, version) in versions.iter().enumerate() {
                    version_row(
                        ui,
                        tokens,
                        version,
                        index == 0,
                        &mut self.restore_confirm,
                        action,
                    );
                    ui.add_space(SPACE_2);
                }
            });

        ui.add_space(SPACE_1);
        widgets::divider(ui, tokens);
        ui.add_space(SPACE_2);
        if self.clear_confirm {
            ui.label(
                RichText::new("Delete every saved version of this page? This cannot be undone.")
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
            );
            ui.add_space(SPACE_1);
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "Clear history", ButtonStyle::Danger, false)
                    .clicked()
                {
                    *action = Some(DocHistoryAction::ClearHistory);
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    self.clear_confirm = false;
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Up to 20 versions are kept per page")
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, tokens, "Clear history", ButtonStyle::Ghost, false)
                        .clicked()
                    {
                        self.clear_confirm = true;
                    }
                });
            });
        }
    }
}

fn header(
    ui: &mut Ui,
    tokens: &Tokens,
    title: &str,
    back: bool,
    action: &mut Option<DocHistoryAction>,
) {
    ui.horizontal(|ui| {
        if back
            && widgets::button_icon(
                ui,
                tokens,
                Icon::ArrowLeft,
                "Back to versions",
                ButtonStyle::Ghost,
                false,
            )
            .clicked()
        {
            *action = Some(DocHistoryAction::Back);
        }
        ui.label(
            RichText::new(title)
                .font(fonts::semibold(18.0))
                .color(tokens.text),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::icon_button(ui, tokens, Icon::Close, "Close history", false).clicked() {
                *action = Some(DocHistoryAction::Close);
            }
        });
    });
}

fn version_row(
    ui: &mut Ui,
    tokens: &Tokens,
    version: &DocVersion,
    latest: bool,
    restore_confirm: &mut Option<String>,
    action: &mut Option<DocHistoryAction>,
) {
    let confirming = restore_confirm.as_deref() == Some(version.id.as_str());
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(
            1.0,
            if confirming {
                tokens.accent_border
            } else {
                tokens.border
            },
        ))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(relative_time(version.created_at))
                                .font(fonts::medium(11.0))
                                .color(tokens.text_muted),
                        );
                        if latest {
                            ui.label(
                                RichText::new("Latest")
                                    .font(fonts::medium(9.5))
                                    .color(tokens.accent),
                            );
                        }
                    });
                    ui.label(
                        RichText::new(&version.title)
                            .font(fonts::medium(12.5))
                            .color(tokens.text),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {} words",
                            size_label(version.size_bytes),
                            version.word_count
                        ))
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                    );
                });
            });
            if confirming {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(
                        "The current page is saved as a new version before this one is restored.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
                );
                ui.add_space(SPACE_1);
                ui.horizontal(|ui| {
                    if widgets::button(
                        ui,
                        tokens,
                        "Restore this version",
                        ButtonStyle::Primary,
                        false,
                    )
                    .clicked()
                    {
                        *action = Some(DocHistoryAction::Restore(version.id.clone()));
                    }
                    if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        *restore_confirm = None;
                    }
                });
            } else {
                ui.add_space(SPACE_1);
                ui.horizontal(|ui| {
                    let preview = widgets::button(ui, tokens, "Preview", ButtonStyle::Ghost, false);
                    preview.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, "Preview version")
                    });
                    if preview.clicked() {
                        *action = Some(DocHistoryAction::Preview(version.id.clone()));
                    }
                    let compare = widgets::button(ui, tokens, "Compare", ButtonStyle::Ghost, false);
                    compare.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, "Compare version")
                    });
                    if compare.clicked() {
                        *action = Some(DocHistoryAction::Compare(version.id.clone()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let restore =
                            widgets::button(ui, tokens, "Restore", ButtonStyle::Ghost, false);
                        restore.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, "Restore version")
                        });
                        if restore.clicked() {
                            *restore_confirm = Some(version.id.clone());
                        }
                    });
                });
            }
        });
}

fn empty_state(ui: &mut Ui, tokens: &Tokens) {
    let height = (ui.available_height() - 20.0).max(220.0);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), height),
        Layout::top_down(Align::Center),
        |ui| {
            ui.add_space(48.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                rect,
                Icon::Clock,
                tokens.text_faint,
                Color32::TRANSPARENT,
            );
            ui.add_space(SPACE_2);
            ui.label(
                RichText::new("No versions yet")
                    .font(fonts::medium(13.0))
                    .color(tokens.text_muted),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("Versions appear after you change and save this page")
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
            );
        },
    );
}

fn preview_ui(
    ui: &mut Ui,
    tokens: &Tokens,
    page: &HistoryPage,
    action: &mut Option<DocHistoryAction>,
) {
    header(ui, tokens, "Version preview", true, action);
    ui.label(
        RichText::new(&page.title)
            .font(fonts::semibold(20.0))
            .color(tokens.text),
    );
    ui.label(
        RichText::new(format!(
            "Saved {} · {} words",
            relative_time(page.created_at),
            page.word_count
        ))
        .font(fonts::regular(11.0))
        .color(tokens.text_muted),
    );
    ui.add_space(SPACE_2);
    widgets::divider(ui, tokens);
    ui.add_space(SPACE_2);
    ScrollArea::vertical()
        .id_salt("doc-history-preview")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            docs_format::render(ui, tokens, &page.body);
        });
}

fn compare_ui(
    ui: &mut Ui,
    tokens: &Tokens,
    page: &HistoryPage,
    current_title: &str,
    current_body: &str,
    action: &mut Option<DocHistoryAction>,
) {
    header(ui, tokens, "Compare with current", true, action);
    let current_title = if current_title.trim().is_empty() {
        "Untitled Doc"
    } else {
        current_title.trim()
    };
    let heading = if page.title == current_title {
        page.title.clone()
    } else {
        format!("{} → {}", page.title, current_title)
    };
    ui.label(
        RichText::new(heading)
            .font(fonts::medium(12.5))
            .color(tokens.text),
    );
    ui.label(
        RichText::new(format!("Version saved {}", relative_time(page.created_at)))
            .font(fonts::regular(11.0))
            .color(tokens.text_muted),
    );
    let old = format!("# {}\n{}", page.title, page.body);
    let new = format!("# {current_title}\n{current_body}");
    let diff = line_diff(&old, &new);
    let added = diff
        .iter()
        .filter(|line| line.kind == DiffKind::Added)
        .count();
    let removed = diff
        .iter()
        .filter(|line| line.kind == DiffKind::Removed)
        .count();
    ui.add_space(SPACE_1);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{removed} removed"))
                .font(fonts::medium(10.5))
                .color(tokens.danger),
        );
        ui.label(
            RichText::new(format!("{added} added"))
                .font(fonts::medium(10.5))
                .color(tokens.success),
        );
    });
    ui.add_space(SPACE_2);
    widgets::divider(ui, tokens);
    ui.add_space(SPACE_1);
    ScrollArea::both()
        .id_salt("doc-history-compare")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if added == 0 && removed == 0 {
                ui.label(
                    RichText::new("This version matches the current page")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
                return;
            }
            for line in diff {
                let (sign, color, fill) = match line.kind {
                    DiffKind::Same => (" ", tokens.text_muted, Color32::TRANSPARENT),
                    DiffKind::Removed => (
                        "-",
                        tokens.danger,
                        Color32::from_rgba_unmultiplied(
                            tokens.danger.r(),
                            tokens.danger.g(),
                            tokens.danger.b(),
                            28,
                        ),
                    ),
                    DiffKind::Added => (
                        "+",
                        tokens.success,
                        Color32::from_rgba_unmultiplied(
                            tokens.success.r(),
                            tokens.success.g(),
                            tokens.success.b(),
                            28,
                        ),
                    ),
                };
                let text = format!("{sign} {}", line.text);
                ui.add(
                    Label::new(
                        RichText::new(text)
                            .font(FontId::monospace(11.0))
                            .color(color)
                            .background_color(fill),
                    )
                    .wrap_mode(TextWrapMode::Extend),
                );
            }
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffKind {
    Same,
    Removed,
    Added,
}

#[derive(Debug)]
struct DiffLine {
    kind: DiffKind,
    text: String,
}

fn line_diff(old: &str, new: &str) -> Vec<DiffLine> {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > prefix && new_end > prefix && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let mut lines = Vec::with_capacity(old_lines.len() + new_lines.len());
    for text in &old_lines[..prefix] {
        lines.push(DiffLine {
            kind: DiffKind::Same,
            text: (*text).to_owned(),
        });
    }

    let old_middle = &old_lines[prefix..old_end];
    let new_middle = &new_lines[prefix..new_end];
    if old_middle.len().saturating_mul(new_middle.len()) > 4_000_000 {
        // A huge rewrite is cheaper and just as readable as one block each.
        for text in old_middle {
            lines.push(DiffLine {
                kind: DiffKind::Removed,
                text: (*text).to_owned(),
            });
        }
        for text in new_middle {
            lines.push(DiffLine {
                kind: DiffKind::Added,
                text: (*text).to_owned(),
            });
        }
    } else {
        let rows = old_middle.len() + 1;
        let columns = new_middle.len() + 1;
        let mut lengths = vec![0u32; rows * columns];
        for i in (0..old_middle.len()).rev() {
            for j in (0..new_middle.len()).rev() {
                lengths[i * columns + j] = if old_middle[i] == new_middle[j] {
                    lengths[(i + 1) * columns + j + 1] + 1
                } else {
                    lengths[(i + 1) * columns + j].max(lengths[i * columns + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < old_middle.len() && j < new_middle.len() {
            if old_middle[i] == new_middle[j] {
                lines.push(DiffLine {
                    kind: DiffKind::Same,
                    text: old_middle[i].to_owned(),
                });
                i += 1;
                j += 1;
            } else if lengths[(i + 1) * columns + j] >= lengths[i * columns + j + 1] {
                lines.push(DiffLine {
                    kind: DiffKind::Removed,
                    text: old_middle[i].to_owned(),
                });
                i += 1;
            } else {
                lines.push(DiffLine {
                    kind: DiffKind::Added,
                    text: new_middle[j].to_owned(),
                });
                j += 1;
            }
        }
        while i < old_middle.len() {
            lines.push(DiffLine {
                kind: DiffKind::Removed,
                text: old_middle[i].to_owned(),
            });
            i += 1;
        }
        while j < new_middle.len() {
            lines.push(DiffLine {
                kind: DiffKind::Added,
                text: new_middle[j].to_owned(),
            });
            j += 1;
        }
    }

    for text in &old_lines[old_end..] {
        lines.push(DiffLine {
            kind: DiffKind::Same,
            text: (*text).to_owned(),
        });
    }
    lines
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

fn size_label(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(diff: &[DiffLine]) -> Vec<DiffKind> {
        diff.iter().map(|line| line.kind).collect()
    }

    #[test]
    fn line_diff_marks_removed_and_added_lines() {
        let diff = line_diff("alpha\nbeta\ngamma", "alpha\ndelta\ngamma");
        assert_eq!(
            kinds(&diff),
            [
                DiffKind::Same,
                DiffKind::Removed,
                DiffKind::Added,
                DiffKind::Same
            ]
        );
        assert_eq!(diff[1].text, "beta");
        assert_eq!(diff[2].text, "delta");
    }

    #[test]
    fn line_diff_is_empty_of_changes_for_identical_pages() {
        let diff = line_diff("one\ntwo\n", "one\ntwo\n");
        assert!(diff.iter().all(|line| line.kind == DiffKind::Same));
        assert_eq!(diff.len(), 2);
    }

    #[test]
    fn line_diff_keeps_appended_lines_as_additions() {
        let diff = line_diff("title\n", "title\nnew line");
        assert_eq!(kinds(&diff), [DiffKind::Same, DiffKind::Added]);
        assert_eq!(diff[1].text, "new line");
    }
}
