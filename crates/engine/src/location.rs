//! Parsing and formatting for Location custom-field values.
//!
//! A location is stored as plain text in the canonical form
//! `"lat,lng,label"`; the label is optional. Keeping the value readable means
//! a hand-edited Markdown file still works without Maham, and no geocoding
//! service or map data is required.

use std::fmt;

use crate::model::FieldValue;

/// Coordinates are stored with at most this many decimal places.
pub const LOCATION_DECIMALS: u32 = 6;

const LOCATION_SCALE: f64 = 1_000_000.0;

/// One parsed location value.
#[derive(Debug, Clone, PartialEq)]
pub struct LocationValue {
    pub lat: f64,
    pub lng: f64,
    /// Optional human-readable place name.
    pub label: Option<String>,
}

/// Why a Location value could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationError {
    Empty,
    MissingLatitude,
    MissingLongitude,
    InvalidLatitude,
    InvalidLongitude,
    LatitudeRange,
    LongitudeRange,
}

impl LocationError {
    /// A sentence-case message suitable for an inline editor hint.
    pub fn message(self) -> &'static str {
        match self {
            LocationError::Empty => "Enter a latitude and longitude.",
            LocationError::MissingLatitude => "Latitude is required.",
            LocationError::MissingLongitude => "Longitude is required.",
            LocationError::InvalidLatitude => "Latitude must be a number.",
            LocationError::InvalidLongitude => "Longitude must be a number.",
            LocationError::LatitudeRange => "Latitude must be between -90 and 90.",
            LocationError::LongitudeRange => "Longitude must be between -180 and 180.",
        }
    }
}

impl fmt::Display for LocationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for LocationError {}

impl LocationValue {
    /// Parses `"lat,lng"`, `"lat,lng,label"`, or the same with spaces.
    pub fn parse(raw: &str) -> Result<Self, LocationError> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err(LocationError::Empty);
        }
        let (lat, lng, label) = split_parts(raw)?;
        Self::from_parts(&lat, &lng, &label)
    }

    /// Builds a value from separate latitude, longitude, and label inputs.
    pub fn from_parts(latitude: &str, longitude: &str, label: &str) -> Result<Self, LocationError> {
        let latitude = latitude.trim();
        let longitude = longitude.trim();
        if latitude.is_empty() {
            return Err(LocationError::MissingLatitude);
        }
        if longitude.is_empty() {
            return Err(LocationError::MissingLongitude);
        }
        let lat = latitude
            .parse::<f64>()
            .map_err(|_| LocationError::InvalidLatitude)?;
        let lng = longitude
            .parse::<f64>()
            .map_err(|_| LocationError::InvalidLongitude)?;
        if !lat.is_finite() {
            return Err(LocationError::InvalidLatitude);
        }
        if !lng.is_finite() {
            return Err(LocationError::InvalidLongitude);
        }
        if !(-90.0..=90.0).contains(&lat) {
            return Err(LocationError::LatitudeRange);
        }
        if !(-180.0..=180.0).contains(&lng) {
            return Err(LocationError::LongitudeRange);
        }
        let label = label.trim().trim_matches(',').trim();
        Ok(Self {
            lat: round_coord(lat),
            lng: round_coord(lng),
            label: (!label.is_empty()).then(|| label.to_owned()),
        })
    }

    /// The canonical frontmatter text: `lat,lng` or `lat,lng,label`.
    pub fn canonical(&self) -> String {
        let mut text = format!("{},{}", format_coord(self.lat), format_coord(self.lng));
        if let Some(label) = self.label.as_deref().filter(|label| !label.is_empty()) {
            text.push(',');
            text.push_str(label);
        }
        text
    }

    /// What tables and cards show: the label when present, otherwise the pair.
    pub fn display(&self) -> String {
        self.label
            .as_deref()
            .filter(|label| !label.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{}, {}", format_coord(self.lat), format_coord(self.lng)))
    }

    /// Latitude rendered for the editor input.
    pub fn latitude_text(&self) -> String {
        format_coord(self.lat)
    }

    /// Longitude rendered for the editor input.
    pub fn longitude_text(&self) -> String {
        format_coord(self.lng)
    }

    /// The value stored in a task field, when it parses.
    pub fn from_field(value: &FieldValue) -> Option<Self> {
        value.as_text().and_then(|text| Self::parse(text).ok())
    }

    /// Splits a pasted `lat,lng[,label]` string into the three editor inputs.
    ///
    /// Returns `None` for ordinary typing that is not yet a full location, so
    /// the latitude input keeps accepting a single number while the user types.
    pub fn split_pasted(raw: &str) -> Option<(String, String, Option<String>)> {
        let value = Self::parse(raw).ok()?;
        Some((value.latitude_text(), value.longitude_text(), value.label))
    }
}

/// Display text for a stored field value, falling back to the raw text when a
/// hand-edited file contains something that is not a valid location.
pub fn field_display(value: &FieldValue) -> String {
    match value {
        FieldValue::Text(text) => LocationValue::parse(text)
            .map(|location| location.display())
            .unwrap_or_else(|_| text.trim().to_owned()),
        other => other.display_text(),
    }
}

/// Splits a raw location string into latitude, longitude, and label parts.
fn split_parts(raw: &str) -> Result<(String, String, String), LocationError> {
    let comma_parts: Option<Vec<&str>> = raw
        .contains(',')
        .then(|| raw.split(',').map(str::trim).collect());
    if let Some(parts) = &comma_parts {
        if parts.len() >= 2 && parts[0].parse::<f64>().is_ok() && parts[1].parse::<f64>().is_ok() {
            return Ok((
                parts[0].to_owned(),
                parts[1].to_owned(),
                parts[2..].join(", ").trim().to_owned(),
            ));
        }
    }

    let mut tokens = raw.split_whitespace();
    if let (Some(latitude), Some(longitude)) = (tokens.next(), tokens.next()) {
        let latitude = latitude.trim_matches(',');
        let longitude = longitude.trim_matches(',');
        if !latitude.is_empty() && !longitude.is_empty() {
            let label = tokens.collect::<Vec<_>>().join(" ");
            return Ok((latitude.to_owned(), longitude.to_owned(), label));
        }
    }

    if let Some(parts) = comma_parts {
        if parts.len() >= 2 {
            return Ok((
                parts[0].to_owned(),
                parts[1].to_owned(),
                parts[2..].join(", ").trim().to_owned(),
            ));
        }
    }
    Err(LocationError::MissingLongitude)
}

fn round_coord(value: f64) -> f64 {
    (value * LOCATION_SCALE).round() / LOCATION_SCALE
}

/// Formats a coordinate without scientific notation or trailing zeroes.
fn format_coord(value: f64) -> String {
    let value = round_coord(value);
    let value = if value == 0.0 { 0.0 } else { value };
    let mut text = format!("{value:.width$}", width = LOCATION_DECIMALS as usize);
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        "0".to_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_comma_and_space_separators() {
        let comma = LocationValue::parse("37.7749,-122.4194,San Francisco").expect("comma form");
        assert_eq!(comma.lat, 37.7749);
        assert_eq!(comma.lng, -122.4194);
        assert_eq!(comma.label.as_deref(), Some("San Francisco"));

        let spaces = LocationValue::parse(" 51.5074  -0.1278  London, UK ").expect("space form");
        assert_eq!(spaces.lat, 51.5074);
        assert_eq!(spaces.lng, -0.1278);
        assert_eq!(spaces.label.as_deref(), Some("London, UK"));
    }

    #[test]
    fn label_is_optional_and_trimmed() {
        let bare = LocationValue::parse("12.5,-7.25").expect("bare pair");
        assert_eq!(bare.label, None);
        assert_eq!(bare.canonical(), "12.5,-7.25");
        assert_eq!(bare.display(), "12.5, -7.25");

        let labeled = LocationValue::parse("12.5, -7.25,   Timbuktu  ").expect("labeled pair");
        assert_eq!(labeled.label.as_deref(), Some("Timbuktu"));
        assert_eq!(labeled.canonical(), "12.5,-7.25,Timbuktu");
        assert_eq!(labeled.display(), "Timbuktu");
    }

    #[test]
    fn decimal_places_are_rounded_to_six() {
        let value =
            LocationValue::parse("37.7749291234,-122.4194159876,SF").expect("long decimals");
        assert_eq!(value.canonical(), "37.774929,-122.419416,SF");

        let negative_zero = LocationValue::parse("-0.0,-0.0000001").expect("negative zero");
        assert_eq!(negative_zero.canonical(), "0,0");
    }

    #[test]
    fn out_of_range_and_invalid_values_are_rejected() {
        assert_eq!(
            LocationValue::parse("90.1,0"),
            Err(LocationError::LatitudeRange)
        );
        assert_eq!(
            LocationValue::parse("-90.1,0"),
            Err(LocationError::LatitudeRange)
        );
        assert_eq!(
            LocationValue::parse("0,180.1"),
            Err(LocationError::LongitudeRange)
        );
        assert_eq!(
            LocationValue::parse("0,-180.1"),
            Err(LocationError::LongitudeRange)
        );
        assert_eq!(
            LocationValue::parse("north,0"),
            Err(LocationError::InvalidLatitude)
        );
        assert_eq!(
            LocationValue::parse("0,east"),
            Err(LocationError::InvalidLongitude)
        );
        assert_eq!(
            LocationValue::parse("12"),
            Err(LocationError::MissingLongitude)
        );
        assert_eq!(LocationValue::parse(""), Err(LocationError::Empty));
        assert!(LocationValue::parse("0,NaN").is_err());
    }

    #[test]
    fn boundaries_are_accepted() {
        assert_eq!(
            LocationValue::parse("-90,180")
                .expect("south-east corner")
                .canonical(),
            "-90,180"
        );
        assert_eq!(
            LocationValue::parse("90,-180")
                .expect("north-west corner")
                .canonical(),
            "90,-180"
        );
    }

    #[test]
    fn pasted_pairs_split_into_editor_values() {
        assert_eq!(
            LocationValue::split_pasted("48.8566, 2.3522"),
            Some(("48.8566".to_owned(), "2.3522".to_owned(), None))
        );
        assert_eq!(
            LocationValue::split_pasted("35.6762,139.6503,Tokyo"),
            Some((
                "35.6762".to_owned(),
                "139.6503".to_owned(),
                Some("Tokyo".to_owned())
            ))
        );
        assert_eq!(
            LocationValue::split_pasted("-33.8688 151.2093 Syd"),
            Some((
                "-33.8688".to_owned(),
                "151.2093".to_owned(),
                Some("Syd".to_owned())
            ))
        );
        assert_eq!(
            LocationValue::split_pasted("-33.8688,151.2093,Sydney")
                .expect("comma form")
                .0,
            "-33.8688"
        );
        assert_eq!(LocationValue::split_pasted("48.8"), None);
    }

    #[test]
    fn field_display_falls_back_to_raw_text() {
        assert_eq!(
            field_display(&FieldValue::Text("51.5,-0.12,London".to_owned())),
            "London"
        );
        assert_eq!(
            field_display(&FieldValue::Text("somewhere".to_owned())),
            "somewhere"
        );
    }
}
