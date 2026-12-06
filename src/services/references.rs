use sqlx::SqliteConnection;

use crate::error::{
    AppError, AppResult, ITEM_MISSING, LOCATION_MISSING, TRIP_ITEM_MISSING, TRIP_MISSING,
};
use crate::repositories::SqliteWardrobeRepository;

#[derive(Clone, Copy)]
pub(super) enum ReferenceKind {
    Item,
    Location,
}

pub(super) fn reference_field<'a>(field: &str, value: &'a str) -> AppResult<&'a str> {
    let trimmed = value.trim();
    if trimmed.is_empty() || value.chars().any(char::is_control) {
        return Err(AppError::invalid_field(
            field,
            "The identifier must be nonempty and contain no control characters.",
        ));
    }
    Ok(trimmed)
}

pub(super) fn optional_reference(field: &str, value: Option<String>) -> AppResult<Option<String>> {
    value
        .map(|value| reference_field(field, &value).map(str::to_owned))
        .transpose()
}

pub(super) async fn validate_reference(
    connection: &mut SqliteConnection,
    kind: ReferenceKind,
    id: &str,
) -> AppResult<()> {
    let (item, location, trip, other) =
        SqliteWardrobeRepository::reference_presence_on(connection, id).await?;
    let (found, missing) = match kind {
        ReferenceKind::Item => (item, ITEM_MISSING),
        ReferenceKind::Location => (location, LOCATION_MISSING),
    };
    if found {
        return Ok(());
    }
    if item || location || trip || other {
        return Err(AppError::Conflict {
            message: "The referenced record is incompatible with this operation.",
        });
    }
    Err(missing)
}

pub(super) async fn validate_binding(
    connection: &mut SqliteConnection,
    kind: &str,
    id: &str,
) -> AppResult<()> {
    let expected = match kind {
        "item" => ReferenceKind::Item,
        "location" => ReferenceKind::Location,
        _ => {
            return Err(AppError::Conflict {
                message: "The tag has an unsupported binding type.",
            });
        }
    };
    validate_reference(connection, expected, id).await
}

pub(super) async fn missing_trip_item(
    connection: &mut SqliteConnection,
    trip_id: &str,
) -> AppResult<AppError> {
    if SqliteWardrobeRepository::get_trip_on(connection, trip_id)
        .await?
        .is_some()
    {
        Ok(TRIP_ITEM_MISSING)
    } else {
        Ok(TRIP_MISSING)
    }
}
