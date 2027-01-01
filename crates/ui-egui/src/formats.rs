//! Shared presentation formatting for dates, clock times, time zones, and money.
//!
//! Stored values stay in UTC and ISO dates. These helpers are the single place
//! that turns them into the labels shown in the UI, so every surface follows the
//! same preferences.

use chrono::{DateTime, Datelike, FixedOffset, Local, NaiveDate, NaiveTime, Utc};

/// How an absolute date is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DateFormat {
    /// `Dec 8, 2026`.
    #[default]
    Mdy,
    /// `8 Dec 2026`.
    Dmy,
    /// `2026-12-08`.
    Iso,
}

impl DateFormat {
    pub const ALL: [Self; 3] = [Self::Mdy, Self::Dmy, Self::Iso];

    /// Reads the stored preference. Unknown values fall back to month-day-year.
    pub fn from_preference(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "dmy" => Self::Dmy,
            "iso" => Self::Iso,
            _ => Self::Mdy,
        }
    }

    /// The stable value stored in [`crate::settings::Preferences::date_format`].
    pub fn preference(self) -> &'static str {
        match self {
            Self::Mdy => "mdy",
            Self::Dmy => "dmy",
            Self::Iso => "iso",
        }
    }

    /// An example label, also used as the option text in Settings.
    pub fn example(self) -> &'static str {
        match self {
            Self::Mdy => "Dec 8, 2026",
            Self::Dmy => "8 Dec 2026",
            Self::Iso => "2026-12-08",
        }
    }

    /// A full date, always including the year.
    pub fn format(self, date: NaiveDate) -> String {
        match self {
            Self::Mdy => date.format("%b %-d, %Y").to_string(),
            Self::Dmy => date.format("%-d %b %Y").to_string(),
            Self::Iso => date.format("%Y-%m-%d").to_string(),
        }
    }

    /// A compact date without the year when the format has a separate one.
    pub fn format_compact(self, date: NaiveDate) -> String {
        match self {
            Self::Mdy => date.format("%b %-d").to_string(),
            Self::Dmy => date.format("%-d %b").to_string(),
            Self::Iso => date.format("%Y-%m-%d").to_string(),
        }
    }

    /// A date in the table and task panel. Formats that separate the year drop
    /// it when it matches `today`; ISO keeps the full date so it stays
    /// unambiguous.
    pub fn format_near(self, date: NaiveDate, today: NaiveDate) -> String {
        match self {
            Self::Iso => self.format(date),
            _ if date.year() == today.year() => self.format_compact(date),
            _ => self.format(date),
        }
    }

    /// Example text for a manual date input.
    pub fn input_hint(self) -> &'static str {
        self.example()
    }

    /// Parses the manual date input in this preference's form. ISO input is
    /// always accepted as a fallback so stored values can be pasted back.
    pub fn parse_date(self, raw: &str) -> Option<NaiveDate> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        let parse = |format: &str| NaiveDate::parse_from_str(raw, format).ok();
        let parsed = match self {
            Self::Mdy => parse("%b %d, %Y").or_else(|| parse("%B %d, %Y")),
            Self::Dmy => parse("%d %b %Y").or_else(|| parse("%d %B %Y")),
            Self::Iso => parse("%Y-%m-%d"),
        };
        parsed.or_else(|| parse("%Y-%m-%d"))
    }
}

/// How a clock time is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TimeFormat {
    /// `3:05 PM`.
    #[default]
    H12,
    /// `15:05`.
    H24,
}

impl TimeFormat {
    pub const ALL: [Self; 2] = [Self::H12, Self::H24];

    pub fn from_preference(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("24h") {
            Self::H24
        } else {
            Self::H12
        }
    }

    pub fn preference(self) -> &'static str {
        match self {
            Self::H12 => "12h",
            Self::H24 => "24h",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::H12 => "12-hour",
            Self::H24 => "24-hour",
        }
    }

    pub fn example(self) -> &'static str {
        match self {
            Self::H12 => "3:05 PM",
            Self::H24 => "15:05",
        }
    }

    /// Formats a zoned clock time. Midnight and noon use `12:00 AM` and
    /// `12:00 PM` in 12-hour mode.
    pub fn clock(self, value: DateTime<FixedOffset>) -> String {
        self.clock_naive(value.time())
    }

    pub fn clock_naive(self, value: NaiveTime) -> String {
        match self {
            Self::H12 => value.format("%-I:%M %p").to_string(),
            Self::H24 => value.format("%H:%M").to_string(),
        }
    }
}

/// A curated display zone. Every non-local zone has a fixed UTC offset and no
/// daylight saving, so showing a time never requires invented DST rules. Local
/// uses the operating system's zone rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TimeZone {
    #[default]
    Local,
    Utc,
    Dubai,
    Kolkata,
    Singapore,
    Tokyo,
    Brisbane,
}

impl TimeZone {
    pub const ALL: [Self; 7] = [
        Self::Local,
        Self::Utc,
        Self::Dubai,
        Self::Kolkata,
        Self::Singapore,
        Self::Tokyo,
        Self::Brisbane,
    ];

    /// Reads the stored preference. Empty, `Local`, or an unknown value means
    /// the system zone.
    pub fn from_preference(value: &str) -> Self {
        let value = value.trim();
        for zone in Self::ALL {
            if !zone.preference().is_empty() && value.eq_ignore_ascii_case(zone.preference()) {
                return zone;
            }
        }
        Self::Local
    }

    /// The stable value stored in [`crate::settings::Preferences::timezone`].
    pub fn preference(self) -> &'static str {
        match self {
            Self::Local => "",
            Self::Utc => "UTC",
            Self::Dubai => "Asia/Dubai",
            Self::Kolkata => "Asia/Kolkata",
            Self::Singapore => "Asia/Singapore",
            Self::Tokyo => "Asia/Tokyo",
            Self::Brisbane => "Australia/Brisbane",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::Utc => "UTC",
            Self::Dubai => "Asia/Dubai",
            Self::Kolkata => "Asia/Kolkata",
            Self::Singapore => "Asia/Singapore",
            Self::Tokyo => "Asia/Tokyo",
            Self::Brisbane => "Australia/Brisbane",
        }
    }

    /// The fixed offset for curated zones, or `None` for the system zone.
    pub fn offset(self) -> Option<FixedOffset> {
        match self {
            Self::Local => None,
            Self::Utc => FixedOffset::east_opt(0),
            Self::Dubai => FixedOffset::east_opt(4 * 3600),
            Self::Kolkata => FixedOffset::east_opt(5 * 3600 + 30 * 60),
            Self::Singapore => FixedOffset::east_opt(8 * 3600),
            Self::Tokyo => FixedOffset::east_opt(9 * 3600),
            Self::Brisbane => FixedOffset::east_opt(10 * 3600),
        }
    }

    /// Converts a stored UTC instant into this zone. Local follows the system's
    /// daylight-saving rules; curated zones use their fixed offset.
    pub fn datetime(self, utc: DateTime<Utc>) -> DateTime<FixedOffset> {
        match self.offset() {
            Some(offset) => utc.with_timezone(&offset),
            None => utc.with_timezone(&Local).fixed_offset(),
        }
    }

    /// The current UTC offset as `UTC+03:00`, useful for showing what Local
    /// means right now.
    pub fn offset_label(self) -> String {
        let offset = self.offset().unwrap_or(*Local::now().offset());
        format!("UTC{offset}")
    }
}

/// The effective local UTC offset as `UTC+03:00`.
pub fn local_zone_label() -> String {
    TimeZone::Local.offset_label()
}

/// A currency used for currency fields, goals, and billable time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Currency {
    #[default]
    Usd,
    Eur,
    Gbp,
    Jpy,
    Cad,
    Aud,
}

impl Currency {
    pub const ALL: [Self; 6] = [
        Self::Usd,
        Self::Eur,
        Self::Gbp,
        Self::Jpy,
        Self::Cad,
        Self::Aud,
    ];

    pub fn from_preference(value: &str) -> Self {
        match value.trim().to_ascii_uppercase().as_str() {
            "EUR" => Self::Eur,
            "GBP" => Self::Gbp,
            "JPY" => Self::Jpy,
            "CAD" => Self::Cad,
            "AUD" => Self::Aud,
            _ => Self::Usd,
        }
    }

    pub fn preference(self) -> &'static str {
        self.code()
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Usd => "USD",
            Self::Eur => "EUR",
            Self::Gbp => "GBP",
            Self::Jpy => "JPY",
            Self::Cad => "CAD",
            Self::Aud => "AUD",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Usd => "$",
            Self::Eur => "€",
            Self::Gbp => "£",
            Self::Jpy => "¥",
            Self::Cad => "CA$",
            Self::Aud => "A$",
        }
    }

    pub fn decimals(self) -> usize {
        match self {
            Self::Jpy => 0,
            _ => 2,
        }
    }

    /// Formats an amount with its symbol and thousands separators.
    pub fn format(self, amount: f64) -> String {
        self.format_with_decimals(amount, self.decimals())
    }

    /// A whole-unit amount, used by compact goal summaries.
    pub fn format_whole(self, amount: f64) -> String {
        self.format_with_decimals(amount, 0)
    }

    fn format_with_decimals(self, amount: f64, decimals: usize) -> String {
        if !amount.is_finite() {
            return "—".to_owned();
        }
        let factor = 10f64.powi(decimals as i32);
        let rounded = (amount * factor).round() / factor;
        let sign = if rounded < 0.0 { "-" } else { "" };
        let raw = format!("{:.prec$}", rounded.abs(), prec = decimals);
        let (whole, fraction) = raw.split_once('.').unwrap_or((raw.as_str(), ""));
        let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
        for (index, ch) in whole.chars().rev().enumerate() {
            if index > 0 && index % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(ch);
        }
        let grouped: String = grouped.chars().rev().collect();
        match raw.split_once('.') {
            Some(_) => format!("{sign}{}{grouped}.{fraction}", self.symbol()),
            None => format!("{sign}{}{grouped}", self.symbol()),
        }
    }
}

/// The presentation preferences threaded into list, board, and task surfaces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Formats {
    pub date_format: DateFormat,
    pub time_format: TimeFormat,
    pub time_zone: TimeZone,
    pub currency: Currency,
    /// Show absolute dates instead of Today, Tomorrow, and weekday names.
    pub absolute_dates: bool,
}

impl Formats {
    /// A full absolute date.
    pub fn date(self, date: NaiveDate) -> String {
        self.date_format.format(date)
    }

    /// A date label that may use relative words or a compact absolute form.
    pub fn relative_date(self, date: NaiveDate, today: NaiveDate) -> String {
        relative_date_label(date, today, self.absolute_dates, self.date_format)
    }

    /// A stored UTC instant as a clock label in the chosen zone.
    pub fn clock(self, utc: DateTime<Utc>) -> String {
        self.time_format.clock(self.time_zone.datetime(utc))
    }

    /// A stored UTC instant as a compact date and clock label in the chosen
    /// zone, e.g. `Dec 8 3:05 PM` or `2026-12-08 15:05`.
    pub fn compact_date_time(self, utc: DateTime<Utc>) -> String {
        let local = self.time_zone.datetime(utc);
        format!(
            "{} {}",
            self.date_format.format_compact(local.date_naive()),
            self.time_format.clock(local)
        )
    }

    /// The clock range shown in the Time tab. The zone label stays explicit so
    /// a converted time is never mistaken for the system's local time.
    pub fn time_range(self, start: DateTime<Utc>, end: Option<DateTime<Utc>>) -> String {
        let start = self.time_zone.datetime(start);
        let start_time = self.time_format.clock(start);
        let zone = self.time_zone.label();
        match end {
            Some(end) => {
                let end = self.time_zone.datetime(end);
                if end.date_naive() == start.date_naive() {
                    format!("{start_time} – {} · {zone}", self.time_format.clock(end))
                } else {
                    format!(
                        "{start_time} – {} {} · {zone}",
                        self.date_format.format(end.date_naive()),
                        self.time_format.clock(end)
                    )
                }
            }
            None => format!("{start_time} – now · {zone}"),
        }
    }
}

/// ClickUp-style date label for dates near `today`.
///
/// The current week is named ("Today", "Tomorrow", "Yesterday", "Mon") and
/// dates further away keep the compact absolute form. The year appears only
/// when it differs from `today`, so a label never loses information.
///
/// When `force_absolute` is set, every date uses the absolute form for the
/// chosen date format instead of the relative words.
pub fn relative_date_label(
    date: NaiveDate,
    today: NaiveDate,
    force_absolute: bool,
    date_format: DateFormat,
) -> String {
    if !force_absolute {
        match (date - today).num_days() {
            0 => return "Today".to_owned(),
            1 => return "Tomorrow".to_owned(),
            -1 => return "Yesterday".to_owned(),
            -6..=-2 | 2..=6 => return date.format("%a").to_string(),
            _ => {}
        }
    }
    date_format.format_near(date, today)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
    }

    fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        date(year, month, day)
            .and_hms_opt(hour, minute, 0)
            .expect("valid time")
            .and_utc()
    }

    #[test]
    fn date_formats_write_full_and_compact_dates() {
        let day = date(2026, 12, 8);
        assert_eq!(DateFormat::Mdy.format(day), "Dec 8, 2026");
        assert_eq!(DateFormat::Dmy.format(day), "8 Dec 2026");
        assert_eq!(DateFormat::Iso.format(day), "2026-12-08");

        assert_eq!(DateFormat::Mdy.format_compact(day), "Dec 8");
        assert_eq!(DateFormat::Dmy.format_compact(day), "8 Dec");
        assert_eq!(DateFormat::Iso.format_compact(day), "2026-12-08");
    }

    #[test]
    fn date_formats_keep_the_year_across_a_boundary() {
        let today = date(2026, 12, 31);
        let first = date(2027, 1, 1);
        assert_eq!(DateFormat::Mdy.format_near(first, today), "Jan 1, 2027");
        assert_eq!(DateFormat::Dmy.format_near(first, today), "1 Jan 2027");
        assert_eq!(DateFormat::Iso.format_near(first, today), "2027-01-01");

        let end_of_year = date(2026, 12, 31);
        assert_eq!(DateFormat::Mdy.format_near(end_of_year, today), "Dec 31");
        assert_eq!(DateFormat::Dmy.format_near(end_of_year, today), "31 Dec");
        assert_eq!(
            DateFormat::Iso.format_near(end_of_year, today),
            "2026-12-31"
        );
    }

    #[test]
    fn date_preferences_round_trip_and_normalize() {
        for format in DateFormat::ALL {
            assert_eq!(DateFormat::from_preference(format.preference()), format);
        }
        assert_eq!(DateFormat::from_preference(" DMY "), DateFormat::Dmy);
        assert_eq!(DateFormat::from_preference("iso"), DateFormat::Iso);
        assert_eq!(DateFormat::from_preference("unknown"), DateFormat::Mdy);
    }

    #[test]
    fn manual_date_hints_parse_in_their_own_format_and_iso() {
        let day = date(2026, 12, 8);
        for format in DateFormat::ALL {
            assert_eq!(format.parse_date(format.input_hint()), Some(day));
            assert_eq!(format.parse_date("2026-12-08"), Some(day));
        }
        assert_eq!(DateFormat::Mdy.parse_date("December 8, 2026"), Some(day));
        assert_eq!(DateFormat::Dmy.parse_date("8 December 2026"), Some(day));
        assert_eq!(DateFormat::Iso.parse_date("Dec 8, 2026"), None);
    }

    #[test]
    fn twelve_and_twenty_four_hour_clocks_handle_midnight_and_noon() {
        let midnight = TimeFormat::H12.clock(TimeZone::Utc.datetime(utc(2026, 12, 8, 0, 0)));
        let noon = TimeFormat::H12.clock(TimeZone::Utc.datetime(utc(2026, 12, 8, 12, 0)));
        let afternoon = TimeFormat::H12.clock(TimeZone::Utc.datetime(utc(2026, 12, 8, 15, 5)));
        assert_eq!(midnight, "12:00 AM");
        assert_eq!(noon, "12:00 PM");
        assert_eq!(afternoon, "3:05 PM");

        let midnight = TimeFormat::H24.clock(TimeZone::Utc.datetime(utc(2026, 12, 8, 0, 0)));
        let noon = TimeFormat::H24.clock(TimeZone::Utc.datetime(utc(2026, 12, 8, 12, 0)));
        let afternoon = TimeFormat::H24.clock(TimeZone::Utc.datetime(utc(2026, 12, 8, 15, 5)));
        assert_eq!(midnight, "00:00");
        assert_eq!(noon, "12:00");
        assert_eq!(afternoon, "15:05");
    }

    #[test]
    fn time_preferences_round_trip_and_normalize() {
        for format in TimeFormat::ALL {
            assert_eq!(TimeFormat::from_preference(format.preference()), format);
        }
        assert_eq!(TimeFormat::from_preference("24H"), TimeFormat::H24);
        assert_eq!(TimeFormat::from_preference("unknown"), TimeFormat::H12);
    }

    #[test]
    fn curated_zones_convert_with_fixed_offsets() {
        let instant = utc(2026, 12, 8, 0, 30);
        assert_eq!(
            TimeFormat::H24.clock(TimeZone::Tokyo.datetime(instant)),
            "09:30"
        );
        assert_eq!(
            TimeFormat::H24.clock(TimeZone::Kolkata.datetime(instant)),
            "06:00"
        );
        assert_eq!(
            TimeFormat::H24.clock(TimeZone::Brisbane.datetime(instant)),
            "10:30"
        );
        assert_eq!(TimeZone::Tokyo.offset_label(), "UTC+09:00");
        assert_eq!(TimeZone::Kolkata.offset_label(), "UTC+05:30");
    }

    #[test]
    fn time_zone_preferences_round_trip_and_normalize() {
        for zone in TimeZone::ALL {
            assert_eq!(TimeZone::from_preference(zone.preference()), zone);
        }
        assert_eq!(TimeZone::from_preference("asia/tokyo"), TimeZone::Tokyo);
        assert_eq!(TimeZone::from_preference(""), TimeZone::Local);
        assert_eq!(
            TimeZone::from_preference("America/New_York"),
            TimeZone::Local
        );
    }

    #[test]
    fn time_ranges_use_the_chosen_clock_and_zone() {
        let start = utc(2026, 12, 8, 9, 0);
        let end = utc(2026, 12, 8, 10, 30);
        let formats = Formats {
            time_zone: TimeZone::Utc,
            ..Default::default()
        };
        assert_eq!(
            formats.time_range(start, Some(end)),
            "9:00 AM – 10:30 AM · UTC"
        );

        let formats = Formats {
            time_format: TimeFormat::H24,
            time_zone: TimeZone::Tokyo,
            ..Default::default()
        };
        assert_eq!(
            formats.time_range(start, Some(end)),
            "18:00 – 19:30 · Asia/Tokyo"
        );
        assert_eq!(formats.time_range(start, None), "18:00 – now · Asia/Tokyo");
    }

    #[test]
    fn compact_date_time_joins_the_date_and_chosen_clock() {
        let instant = utc(2026, 12, 8, 15, 5);
        let formats = Formats {
            time_zone: TimeZone::Utc,
            ..Default::default()
        };
        assert_eq!(formats.compact_date_time(instant), "Dec 8 3:05 PM");

        let formats = Formats {
            date_format: DateFormat::Iso,
            time_format: TimeFormat::H24,
            time_zone: TimeZone::Tokyo,
            ..Default::default()
        };
        assert_eq!(formats.compact_date_time(instant), "2026-12-09 00:05");
    }

    #[test]
    fn currency_formats_use_symbols_and_grouping() {
        assert_eq!(Currency::Usd.format(1234.5), "$1,234.50");
        assert_eq!(Currency::Eur.format(1234.5), "€1,234.50");
        assert_eq!(Currency::Gbp.format(1234.5), "£1,234.50");
        assert_eq!(Currency::Jpy.format(1234.6), "¥1,235");
        assert_eq!(Currency::Cad.format(1234.5), "CA$1,234.50");
        assert_eq!(Currency::Aud.format(1234.5), "A$1,234.50");
        assert_eq!(Currency::Usd.format(-12.0), "-$12.00");
        assert_eq!(Currency::Usd.format(0.0), "$0.00");
        assert_eq!(Currency::Usd.format(f64::NAN), "—");
        assert_eq!(Currency::Gbp.format_whole(2500.0), "£2,500");
    }

    #[test]
    fn currency_preferences_round_trip_and_normalize() {
        for currency in Currency::ALL {
            assert_eq!(Currency::from_preference(currency.preference()), currency);
        }
        assert_eq!(Currency::from_preference(" eur "), Currency::Eur);
        assert_eq!(Currency::from_preference("unknown"), Currency::Usd);
    }

    #[test]
    fn relative_labels_honor_absolute_and_format_choices() {
        let today = date(2026, 12, 5);

        assert_eq!(
            relative_date_label(today, today, false, DateFormat::Mdy),
            "Today"
        );
        assert_eq!(
            relative_date_label(date(2026, 12, 7), today, false, DateFormat::Mdy),
            "Mon"
        );
        assert_eq!(
            relative_date_label(date(2026, 12, 7), today, true, DateFormat::Dmy),
            "7 Dec"
        );
        assert_eq!(
            relative_date_label(date(2026, 12, 7), today, true, DateFormat::Iso),
            "2026-12-07"
        );
    }
}
