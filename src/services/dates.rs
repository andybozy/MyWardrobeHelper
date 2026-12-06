use time::{Date, Month};

use crate::domain::ItemPhotoAnalysisSuggestion;
use crate::error::{AppError, AppResult};

use super::{normalize_optional, normalize_string_list};

pub(crate) fn is_valid_iso_date(value: &str) -> bool {
    parse_iso_date(value).is_some()
}

pub(super) fn normalize_date_optional(
    field: &'static str,
    value: Option<String>,
) -> AppResult<Option<String>> {
    let value = normalize_optional(value);
    if value
        .as_deref()
        .is_some_and(|date| !is_valid_iso_date(date))
    {
        return Err(invalid_date(field));
    }
    Ok(value)
}

pub(super) fn normalize_recorded_use_dates(values: Vec<String>) -> AppResult<Vec<String>> {
    let mut dates = normalize_string_list(values);
    if dates.iter().any(|date| !is_valid_iso_date(date)) {
        return Err(invalid_date("recorded_use_dates"));
    }
    dates.sort_unstable();
    Ok(dates)
}

pub(super) fn normalize_production_date(value: Option<String>) -> AppResult<Option<String>> {
    let value = normalize_optional(value);
    if value
        .as_deref()
        .is_some_and(|date| parse_iso_year(date).is_none() && !is_valid_iso_date(date))
    {
        return Err(AppError::invalid_field(
            "production_date",
            "Production date must be a Gregorian date in YYYY-MM-DD or a year in YYYY format (0001–9999).",
        ));
    }
    Ok(value)
}

pub(super) fn validate_trip_date_order(start: Option<&str>, end: Option<&str>) -> AppResult<()> {
    // Provided values are already validated. An omitted legacy value may remain malformed
    // while the other endpoint is repaired or cleared.
    if let (Some(start), Some(end)) = (start.and_then(parse_iso_date), end.and_then(parse_iso_date))
        && end < start
    {
        return Err(AppError::invalid_field(
            "end_date",
            "End date must be on or after start date.",
        ));
    }
    Ok(())
}

pub(super) fn normalize_suggestion_dates(
    mut suggestion: ItemPhotoAnalysisSuggestion,
) -> AppResult<ItemPhotoAnalysisSuggestion> {
    suggestion.recorded_use_dates = normalize_recorded_use_dates(suggestion.recorded_use_dates)?;
    suggestion.production_date = normalize_production_date(suggestion.production_date)?;
    suggestion.acquired_on = normalize_date_optional("acquired_on", suggestion.acquired_on)?;
    suggestion.last_cleaned_on =
        normalize_date_optional("last_cleaned_on", suggestion.last_cleaned_on)?;
    suggestion.last_repaired_on =
        normalize_date_optional("last_repaired_on", suggestion.last_repaired_on)?;
    Ok(suggestion)
}

fn parse_iso_date(value: &str) -> Option<Date> {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return None;
    }
    let year = parse_iso_year(&value[..4])?;
    let month = Month::try_from(value[5..7].parse::<u8>().ok()?).ok()?;
    let day = value[8..].parse().ok()?;
    Date::from_calendar_date(year, month, day).ok()
}

fn parse_iso_year(value: &str) -> Option<i32> {
    if value.len() != 4 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let year = value.parse().ok()?;
    (year >= 1).then_some(year)
}

fn invalid_date(field: &str) -> AppError {
    AppError::invalid_field(
        field,
        format!(
            "{} must be a Gregorian date in YYYY-MM-DD format (years 0001–9999)",
            field.replace('_', " ")
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_gregorian_boundaries_are_checked_after_exact_ascii_shape() {
        for valid in [
            "0001-01-01",
            "1900-02-28",
            "2000-02-29",
            "2024-02-29",
            "2400-02-29",
            "9999-12-31",
        ] {
            assert!(is_valid_iso_date(valid), "{valid}");
        }
        for invalid in [
            "0000-01-01",
            "-0001-01-01",
            "10000-01-01",
            "1900-02-29",
            "2023-02-29",
            "2100-02-29",
            "2024-00-15",
            "2024-13-15",
            "2024-01-00",
            "2024-04-31",
            "2024-2-29",
            "2024-W09-4",
            "2024-02-29T00:00:00Z",
            "２０２４-02-29",
            "2024-02-29 ",
        ] {
            assert!(!is_valid_iso_date(invalid), "{invalid}");
        }
    }

    #[test]
    fn dates_normalize_optional_blanks_production_years_and_recorded_history() {
        for value in ["0001", "9999", "2024-02-29"] {
            assert_eq!(
                normalize_production_date(Some(format!(" {value} ")))
                    .unwrap()
                    .as_deref(),
                Some(value)
            );
        }
        for value in ["0000", "10000", "1899-02-29", "2024-02"] {
            assert!(matches!(
                normalize_production_date(Some(value.into())),
                Err(AppError::InvalidField { field, .. }) if field == "production_date"
            ));
        }
        assert_eq!(
            normalize_date_optional("acquired_on", Some(" ".into())).unwrap(),
            None
        );
        assert_eq!(
            normalize_recorded_use_dates(vec![
                "2024-02-29".into(),
                " 0001-01-01 ".into(),
                " 2024-02-29 ".into(),
                " ".into(),
            ])
            .unwrap(),
            ["0001-01-01", "2024-02-29"]
        );
    }
}
