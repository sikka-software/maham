# Maham's epaint fork (0.37.0)

This directory is an unmodified copy of `epaint` 0.37.0 from crates.io
(MIT OR Apache-2.0) plus a focused patch that adds Unicode bidirectional
(UAX #9) support to text layout. Upstream 0.37 shapes with HarfBuzz
(`harfrust`) but guesses one direction per font run and never reorders runs,
so mixed Latin/Arabic text (for example `Aqariat | عقاريات`) shapes the Arabic
run left-to-right and appears reversed.

## What changed

- `src/text/text_layout.rs`
  - Each newline-delimited paragraph segment is resolved with
    `unicode_bidi::ParagraphBidiInfo`; its level runs are processed in visual
    order, and every run is shaped with an explicit `harfrust::Direction`
    (`shape_text` now takes the bidi direction instead of guessing it from the
    first strong character).
  - Shaped glyphs record their logical character index, cluster length and
    bidi level. RTL cluster continuation glyphs are emitted using logical
    cluster boundaries (HarfBuzz returns RTL clusters in descending order).
  - Paragraphs containing any non-zero bidi level are wrapped in **logical**
    order and each wrapped line is reordered into visual order using the
    resolved levels (`push_bidi_rows`), so wrapped Arabic paragraphs keep
    correct line and word order. Pure-LTR paragraphs keep the original fast
    path.
- `src/text/text_layout_types.rs`
  - `Glyph` carries `logical_index`, `logical_len`, `is_rtl`, `bidi_level` and
    `is_continuation`.
  - `Row::char_at`, `Row::x_offset` and `Row::x_range_for_logical` map between
    visual x coordinates and logical columns for RTL/mixed rows; plain LTR
    rows use the original code path.
- `Cargo.toml` adds the `unicode-bidi` dependency.

`vendor/unicode-bidi` is the unmodified 0.3.18 crate (MIT OR Apache-2.0) from
crates.io, wired through `[patch.crates-io]` so the build is reproducible.

## Upgrading epaint

When bumping egui/epaint:

1. Replace this directory with the new `epaint` release.
2. Re-apply the bidi changes above (or drop the fork if upstream has full
   bidi/shaping support).
3. Run `cargo test -p maham-ui --lib text_bidi_tests`, the full
   `cargo test -p maham-ui --lib`, both workspace checks, and re-check the
   Arabic task list/Docs screenshots in the UI lab.
