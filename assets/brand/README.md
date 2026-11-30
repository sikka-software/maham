# Brand assets

- `maham-symbol.svg` — the Maham "M" mark. Source for the desktop app icons and
  the web favicon.
- `maham-logo.svg` — the Maham wordmark for light backgrounds.
- `maham-logo-white.svg` — the wordmark for dark backgrounds (used by the
  README's `prefers-color-scheme` picture).

`scripts/make-icon.ps1` reads the symbol and regenerates everything under
`apps/desktop/assets/icons/` plus `apps/web/favicon.svg`. The in-app brand mark
in `crates/ui-egui/src/widgets.rs` traces the same path; its test fails if the
symbol's geometry changes.
