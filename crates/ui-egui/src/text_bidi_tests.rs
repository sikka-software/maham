//! Regression tests for bidirectional text ordering and Arabic contextual shaping.
//!
//! The layout path is the same one every Maham view uses (`fonts::install` +
//! `epaint` layout), so these cover task lists, task detail, Docs, search and
//! inputs at once.

use std::sync::Arc;

use egui::{Color32, Context, Galley};

use crate::fonts;

fn layout(text: &str) -> Arc<Galley> {
    let ctx = Context::default();
    fonts::install(&ctx);
    let mut result = None;
    let mut output = ctx.run_ui(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            result = Some(ui.fonts_mut(|fonts| {
                fonts.layout_no_wrap(text.to_owned(), fonts::semibold(14.0), Color32::WHITE)
            }));
        });
    });
    output.textures_delta.clear();
    result.expect("galley was laid out")
}

fn visual_text(galley: &Galley) -> String {
    galley.rows[0]
        .row
        .glyphs
        .iter()
        .map(|glyph| glyph.chr)
        .collect()
}

#[test]
fn mixed_arabic_title_follows_bidi_and_keeps_rtl_run_joined() {
    let title = "Aqariat | عقاريات";
    let galley = layout(title);
    let row = &galley.rows[0].row;
    let logical: Vec<char> = title.chars().collect();

    assert_eq!(row.glyphs.len(), logical.len());
    // The Latin prefix stays at the left in logical order.
    let prefix: String = row.glyphs[..10].iter().map(|glyph| glyph.chr).collect();
    assert_eq!(prefix, "Aqariat | ");
    assert!(row.glyphs[..10].iter().all(|glyph| !glyph.is_rtl));

    // The Arabic run follows it and is laid out right-to-left: the visual glyph
    // order is the reverse of the logical order (عقاريات read from the right).
    let arabic = &row.glyphs[10..];
    let logical_order: Vec<u32> = arabic.iter().map(|glyph| glyph.logical_index).collect();
    assert_eq!(logical_order, vec![16, 15, 14, 13, 12, 11, 10]);
    assert!(arabic.iter().all(|glyph| glyph.is_rtl));
    assert_eq!(visual_text(&galley), "Aqariat | تايراقع");
    for glyph in &row.glyphs {
        assert_eq!(glyph.chr, logical[glyph.logical_index as usize]);
    }
}

#[test]
fn arabic_letters_use_contextual_shaped_forms() {
    let word = layout("عقاريات");
    let row = &word.rows[0].row;
    // Initial ع, medial ق and final ت must differ from their isolated glyphs:
    // that only happens when the Arabic joining shaper ran on the RTL run.
    for (ch, logical_index) in [('ع', 0u32), ('ق', 1u32), ('ي', 4u32)] {
        let isolated = layout(&ch.to_string());
        let isolated_glyph = isolated.rows[0].row.glyphs[0];
        let shaped_glyph = row
            .glyphs
            .iter()
            .find(|glyph| glyph.logical_index == logical_index)
            .copied()
            .unwrap_or_else(|| panic!("{ch} is on the row"));
        assert_eq!(shaped_glyph.chr, ch);
        assert_ne!(
            shaped_glyph.uv_rect, isolated_glyph.uv_rect,
            "{ch} should use its contextual form in عقاريات"
        );
    }
}

#[test]
fn rtl_paragraph_keeps_embedded_english_left_to_right() {
    let text = "مرحبا بالعالم! This is a mixed Arabic and English description.";
    let galley = layout(text);
    let visual = visual_text(&galley);
    // The English sentence stays in reading order inside the RTL paragraph and
    // sits to the left of the Arabic text.
    let english = "This is a mixed Arabic and English description";
    let english_at = visual
        .find(english)
        .unwrap_or_else(|| panic!("English run missing or reordered: {visual:?}"));
    let arabic_at = visual
        .find("ملاعلاب ابحرم")
        .unwrap_or_else(|| panic!("Arabic run missing or not RTL-reordered: {visual:?}"));
    assert!(
        english_at < arabic_at,
        "English should be left of Arabic in an RTL paragraph: {visual:?}"
    );
}
