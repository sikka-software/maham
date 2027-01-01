//! Parsing and formatting for Date range custom-field values.
//!
//! A range is stored as plain text in the canonical form
//! `"YYYY-MM-DD..YYYY-MM-DD"` so a hand-edited Markdown file stays readable
//! without Maham, and sorting by the stored text orders by start date.

use std::fmt;

use chrono::{Datelike, NaiveDate};

use crate::model::FieldValue;

/// One parsed date-range value. Both ends are inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateRangeValue {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

/// Why a Date range value could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateRangeError {
    Empty,
    Invalid,
    Reversed,
}

impl DateRangeError {
    /// A sentence-case message suitable for an inline editor hint.
    pub fn message(self) -> &'static str {
        match self {
            DateRangeError::Empty => "Enter a start and end date.",
            DateRangeError::Invalid => "Use YYYY-MM-DD dates, for example 2026-12-01..2026-12-05.",
            DateRangeError::Reversed => "The start date must be on or before the end date.",
        }
    }
}

impl fmt::Display for DateRangeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for DateRangeError {}

impl DateRangeValue {
    /// Parses `"YYYY-MM-DD..YYYY-MM-DD"`, the same with `/` as the separator,
    /// or a single date (a one-day range).
    pub fn parse(raw: &str) -> Result<Self, DateRangeError> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err(DateRangeError::Empty);
        }
        let (start, end) = if let Some((start, end)) = raw.split_once("..") {
            (start.trim(), end.trim())
        } else if let Some((start, end)) = raw.split_once('/') {
            (start.trim(), end.trim())
        } else {
            (raw, raw)
        };
        let start =
            NaiveDate::parse_from_str(start, "%Y-%m-%d").map_err(|_| DateRangeError::Invalid)?;
        let end =
            NaiveDate::parse_from_str(end, "%Y-%m-%d").map_err(|_| DateRangeError::Invalid)?;
        if end < start {
            return Err(DateRangeError::Reversed);
        }
        Ok(Self { start, end })
    }

    /// Builds a value from separate editor inputs.
    pub fn from_parts(start: &str, end: &str) -> Result<Self, DateRangeError> {
        Self::parse(&format!("{}..{}", start.trim(), end.trim()))
    }

    /// The canonical frontmatter text: `start..end` in ISO form.
    pub fn canonical(&self) -> String {
        format!(
            "{}..{}",
            self.start.format("%Y-%m-%d"),
            self.end.format("%Y-%m-%d")
        )
    }

    /// What tables and cards show: `Dec 1 – Dec 5, 2026`, collapsing the
    /// year or month when both ends share it.
    pub fn display(&self) -> String {
        if self.start == self.end {
            return self.start.format("%b %-d, %Y").to_string();
        }
        if self.start.year() == self.end.year() && self.start.month() == self.end.month() {
            return format!(
                "{} {}–{}, {}",
                self.start.format("%b"),
                self.start.day(),
                self.end.day(),
                self.start.year()
            );
        }
        if self.start.year() == self.end.year() {
            return format!(
                "{} – {}, {}",
                self.start.format("%b %-d"),
                self.end.format("%b %-d"),
                self.start.year()
            );
        }
        format!(
            "{} – {}",
            self.start.format("%b %-d, %Y"),
            self.end.format("%b %-d, %Y")
        )
    }

    /// Start date rendered for the editor input.
    pub fn start_text(&self) -> String {
        self.start.format("%Y-%m-%d").to_string()
    }

    /// End date rendered for the editor input.
    pub fn end_text(&self) -> String {
        self.end.format("%Y-%m-%d").to_string()
    }

    /// The value stored in a task field, when it parses.
    pub fn from_field(value: &FieldValue) -> Option<Self> {
        value.as_text().and_then(|text| Self::parse(text).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn parses_dotdot_and_slash_separators() {
        let dots = DateRangeValue::parse("2026-12-01..2026-12-05").expect("dotdot form");
        assert_eq!(dots.start, date("2026-12-01"));
        assert_eq!(dots.end, date("2026-12-05"));
        assert_eq!(dots.canonical(), "2026-12-01..2026-12-05");

        let slash = DateRangeValue::parse("2026-12-01 / 2026-12-05").expect("slash form");
        assert_eq!(slash, dots);
    }

    #[test]
    fn single_date_is_a_one_day_range() {
        let value = DateRangeValue::parse("2026-12-01").expect("single date");
        assert_eq!(value.start, value.end);
        assert_eq!(value.display(), "Dec 1, 2026");
    }

    #[test]
    fn display_collapses_shared_year_and_month() {
        let same_month = DateRangeValue::parse("2026-12-01..2026-12-05").unwrap();
        assert_eq!(same_month.display(), "Dec 1–5, 2026");
        let same_year = DateRangeValue::parse("2026-11-30..2026-12-05").unwrap();
        assert_eq!(same_year.display(), "Nov 30 – Dec 5, 2026");
        let across_years = DateRangeValue::parse("2026-12-30..2027-01-05").unwrap();
        assert_eq!(across_years.display(), "Dec 30, 2026 – Jan 5, 2027");
    }

    #[test]
    fn reversed_and_invalid_ranges_are_rejected() {
        assert_eq!(
            DateRangeValue::parse("2026-12-05..2026-12-01"),
            Err(DateRangeError::Reversed)
        );
        assert_eq!(
            DateRangeValue::parse("soon..later"),
            Err(DateRangeError::Invalid)
        );
        assert_eq!(DateRangeValue::parse(""), Err(DateRangeError::Empty));
        assert_eq!(
            DateRangeValue::parse("2026-13-01"),
            Err(DateRangeError::Invalid)
        );
    }
}
