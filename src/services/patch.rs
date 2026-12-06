use crate::domain::patch::{
    Change, PatchItemRequest, PatchPhysicalTagRequest, PatchTripItemRequest, PatchTripRequest,
};
use crate::domain::{
    Item, PhysicalTag, Trip, TripItem, UpdateItemInput, UpdatePhysicalTagInput, UpdateTripInput,
    UpdateTripItemInput,
};
use crate::error::{AppError, AppResult};
use crate::repositories::SqliteWardrobeRepository as Repository;

use super::{
    SEASONS, WardrobeService, audit, derive_primary_season, normalize_bound_entity_type,
    normalize_condition_level, normalize_date_optional, normalize_lifecycle_state,
    normalize_optional, normalize_price_optional, normalize_production_date,
    normalize_provenance_type, normalize_recorded_use_dates, normalize_string_list,
    normalize_tag_type, normalize_usage_contexts, require_identifier, require_name,
};

const ITEM_MISSING: AppError = AppError::NotFound {
    code: "ITEM_NOT_FOUND",
    message: "The item does not exist.",
};
const LOCATION_MISSING: AppError = AppError::NotFound {
    code: "LOCATION_NOT_FOUND",
    message: "The location does not exist.",
};
const TRIP_MISSING: AppError = AppError::NotFound {
    code: "TRIP_NOT_FOUND",
    message: "The trip does not exist.",
};
const TRIP_ITEM_MISSING: AppError = AppError::NotFound {
    code: "TRIP_ITEM_NOT_FOUND",
    message: "The trip item does not exist in this trip.",
};
const TAG_MISSING: AppError = AppError::NotFound {
    code: "TAG_NOT_FOUND",
    message: "The physical tag does not exist.",
};

impl WardrobeService {
    pub async fn patch_item(&self, id: &str, patch: PatchItemRequest) -> AppResult<Item> {
        let id = require_identifier("item id", id)?;
        if !patch.current_location_id.is_missing() {
            return Err(AppError::UseMoveEndpoint);
        }
        let mut connection = self.repository.connect().await?;
        let mut transaction = Repository::begin_patch(&mut connection).await?;
        let previous = Repository::get_item_on(&mut transaction, id)
            .await?
            .ok_or(ITEM_MISSING)?;
        let before = editable_item(&previous);
        let mut updated = before.clone();
        merge_item(&mut updated, patch)?;
        if updated == before {
            Repository::commit_patch(transaction).await?;
            return Ok(previous);
        }
        let item = Repository::update_item_on(&mut transaction, id, &updated, Some(&before))
            .await?
            .ok_or(ITEM_MISSING)?;
        Repository::commit_patch(transaction).await?;
        audit("item.update", serde_json::json!({ "item_id": item.id }));
        Ok(item)
    }

    pub async fn patch_trip(&self, id: &str, patch: PatchTripRequest) -> AppResult<Trip> {
        let id = require_identifier("trip id", id)?;
        let mut connection = self.repository.connect().await?;
        let mut transaction = Repository::begin_patch(&mut connection).await?;
        let previous = Repository::get_trip_on(&mut transaction, id)
            .await?
            .ok_or(TRIP_MISSING)?;
        let before = UpdateTripInput {
            name: previous.name.clone(),
            destination: previous.destination.clone(),
            start_date: previous.start_date.clone(),
            end_date: previous.end_date.clone(),
            trip_type: previous.trip_type.clone(),
            luggage_type: previous.luggage_type.clone(),
            notes: previous.notes.clone(),
        };
        let mut updated = before.clone();
        if let Some(name) = patch.name {
            updated.name = require_name("name", "trip name", name)?;
        }
        apply_text(patch.destination, &mut updated.destination);
        apply_text(patch.start_date, &mut updated.start_date);
        apply_text(patch.end_date, &mut updated.end_date);
        apply_text(patch.trip_type, &mut updated.trip_type);
        apply_text(patch.luggage_type, &mut updated.luggage_type);
        apply_text(patch.notes, &mut updated.notes);
        if updated == before {
            Repository::commit_patch(transaction).await?;
            return Ok(previous);
        }
        let trip = Repository::update_trip_on(&mut transaction, id, &updated)
            .await?
            .ok_or(TRIP_MISSING)?;
        Repository::commit_patch(transaction).await?;
        audit("trip.update", serde_json::json!({ "trip_id": trip.id }));
        Ok(trip)
    }

    pub async fn patch_trip_item(
        &self,
        trip_id: &str,
        trip_item_id: &str,
        patch: PatchTripItemRequest,
    ) -> AppResult<TripItem> {
        let trip_id = require_identifier("trip id", trip_id)?;
        let trip_item_id = require_identifier("trip item id", trip_item_id)?;
        let mut connection = self.repository.connect().await?;
        let mut transaction = Repository::begin_patch(&mut connection).await?;
        let previous =
            match Repository::get_trip_item_on(&mut transaction, trip_id, trip_item_id).await? {
                Some(item) => item,
                None if Repository::get_trip_on(&mut transaction, trip_id)
                    .await?
                    .is_none() =>
                {
                    return Err(TRIP_MISSING);
                }
                None => return Err(TRIP_ITEM_MISSING),
            };
        let before = UpdateTripItemInput {
            planned_day: previous.planned_day.clone(),
            status: previous.status.clone(),
            notes: previous.notes.clone(),
        };
        let mut updated = before.clone();
        apply_text(patch.planned_day, &mut updated.planned_day);
        apply_text(patch.status, &mut updated.status);
        apply_text(patch.notes, &mut updated.notes);
        if updated == before {
            Repository::commit_patch(transaction).await?;
            return Ok(previous);
        }
        let item =
            Repository::update_trip_item_on(&mut transaction, trip_id, trip_item_id, &updated)
                .await?
                .ok_or(TRIP_ITEM_MISSING)?;
        Repository::commit_patch(transaction).await?;
        audit(
            "trip_item.update",
            serde_json::json!({ "trip_id": item.trip_id, "trip_item_id": item.id }),
        );
        Ok(item)
    }

    pub async fn patch_physical_tag(
        &self,
        id: &str,
        patch: PatchPhysicalTagRequest,
    ) -> AppResult<PhysicalTag> {
        let id = require_identifier("tag id", id)?;
        let mut connection = self.repository.connect().await?;
        let mut transaction = Repository::begin_patch(&mut connection).await?;
        let previous = Repository::get_physical_tag_on(&mut transaction, id)
            .await?
            .ok_or(TAG_MISSING)?;
        let before = UpdatePhysicalTagInput {
            tag_type: previous.tag_type.clone(),
            external_identifier: previous.external_identifier.clone(),
            label: previous.label.clone(),
            bound_entity_type: previous.bound_entity_type.clone(),
            bound_entity_id: previous.bound_entity_id.clone(),
            notes: previous.notes.clone(),
        };
        let mut updated = before.clone();
        apply_text(patch.label, &mut updated.label);
        apply_text(patch.notes, &mut updated.notes);
        if let Some(kind) = patch.tag_type {
            updated.tag_type = tag_field(normalize_tag_type(&kind), "tag_type")?;
        }
        if let Some(identifier) = patch.external_identifier {
            updated.external_identifier =
                require_name("external_identifier", "external identifier", identifier)?;
        }
        if let Some(kind) = patch.bound_entity_type {
            updated.bound_entity_type =
                tag_field(normalize_bound_entity_type(&kind), "bound_entity_type")?;
        }
        if let Some(id) = patch.bound_entity_id {
            updated.bound_entity_id = require_name("bound_entity_id", "bound entity id", id)?;
        }
        if updated == before {
            Repository::commit_patch(transaction).await?;
            return Ok(previous);
        }

        if before.bound_entity_type != updated.bound_entity_type
            || before.bound_entity_id != updated.bound_entity_id
        {
            match updated.bound_entity_type.as_str() {
                "item" => Repository::get_item_on(&mut transaction, &updated.bound_entity_id)
                    .await?
                    .map(|_| ())
                    .ok_or(ITEM_MISSING)?,
                "location" => {
                    Repository::get_location_on(&mut transaction, &updated.bound_entity_id)
                        .await?
                        .map(|_| ())
                        .ok_or(LOCATION_MISSING)?
                }
                _ => {
                    return Err(AppError::invalid_field(
                        "bound_entity_type",
                        "Choose item or location.",
                    ));
                }
            };
        }
        if (before.tag_type != updated.tag_type
            || before.external_identifier != updated.external_identifier)
            && Repository::physical_tag_identifier_in_use(
                &mut transaction,
                id,
                &updated.tag_type,
                &updated.external_identifier,
            )
            .await?
        {
            return Err(AppError::Conflict {
                message: "A tag with this type and identifier already exists.",
            });
        }

        let tag = Repository::update_physical_tag_on(&mut transaction, id, &updated)
            .await?
            .ok_or(TAG_MISSING)?;
        Repository::commit_patch(transaction).await?;
        audit("tag.update", serde_json::json!({ "tag_id": tag.id }));
        Ok(tag)
    }
}

fn tag_field(result: AppResult<String>, field: &str) -> AppResult<String> {
    result.map_err(|error| match error {
        AppError::InvalidArgument(message) => AppError::invalid_field(field, message),
        other => other,
    })
}

fn apply_text(change: Change<String>, destination: &mut Option<String>) {
    if !change.is_missing() {
        *destination = normalize_optional(change.apply(None));
    }
}

fn apply_checked<T>(
    change: Change<T>,
    destination: &mut Option<T>,
    validate: impl FnOnce(Option<T>) -> AppResult<Option<T>>,
) -> AppResult<()> {
    if !change.is_missing() {
        *destination = validate(change.apply(None))?;
    }
    Ok(())
}

fn merge_item(item: &mut UpdateItemInput, patch: PatchItemRequest) -> AppResult<()> {
    if let Some(name) = patch.name {
        item.name = require_name("name", "item name", name)?;
    }
    apply_usage_contexts(item, patch.usage_contexts, patch.season)?;
    apply_text(patch.category, &mut item.category);
    apply_text(patch.subcategory, &mut item.subcategory);
    apply_text(patch.brand, &mut item.brand);
    apply_text(patch.size, &mut item.size);
    apply_text(patch.color_primary, &mut item.color_primary);
    apply_text(patch.color_secondary, &mut item.color_secondary);
    apply_text(patch.material, &mut item.material);
    apply_text(patch.formality, &mut item.formality);
    apply_text(patch.status, &mut item.status);
    apply_checked(
        patch.lifecycle_state,
        &mut item.lifecycle_state,
        normalize_lifecycle_state,
    )?;
    apply_text(patch.remembered_last_used, &mut item.remembered_last_used);
    if let Some(dates) = patch.recorded_use_dates {
        item.recorded_use_dates = normalize_recorded_use_dates(dates)?;
    }
    apply_checked(
        patch.production_date,
        &mut item.production_date,
        normalize_production_date,
    )?;
    apply_checked(patch.acquired_on, &mut item.acquired_on, |value| {
        normalize_date_optional("acquired_on", value)
    })?;
    apply_checked(
        patch.purchase_price,
        &mut item.purchase_price,
        normalize_price_optional,
    )?;
    apply_text(patch.acquisition_source, &mut item.acquisition_source);
    apply_checked(
        patch.provenance_type,
        &mut item.provenance_type,
        normalize_provenance_type,
    )?;
    apply_text(patch.care_instructions, &mut item.care_instructions);
    apply_checked(patch.last_cleaned_on, &mut item.last_cleaned_on, |value| {
        normalize_date_optional("last_cleaned_on", value)
    })?;
    apply_checked(
        patch.last_repaired_on,
        &mut item.last_repaired_on,
        |value| normalize_date_optional("last_repaired_on", value),
    )?;
    if let Some(needs_repair) = patch.needs_repair {
        item.needs_repair = needs_repair;
    }
    apply_checked(
        patch.condition_level,
        &mut item.condition_level,
        normalize_condition_level,
    )?;
    if let Some(issues) = patch.condition_issues {
        item.condition_issues = normalize_string_list(issues);
    }
    apply_text(patch.fit_notes, &mut item.fit_notes);
    apply_text(patch.alteration_notes, &mut item.alteration_notes);
    apply_text(patch.notes, &mut item.notes);
    Ok(())
}

fn apply_usage_contexts(
    item: &mut UpdateItemInput,
    usage_contexts: Option<Vec<String>>,
    season: Change<String>,
) -> AppResult<()> {
    if let Some(usage_contexts) = usage_contexts {
        item.usage_contexts = normalize_usage_contexts(usage_contexts, None)?;
    } else if !season.is_missing() {
        item.usage_contexts.retain(|context| {
            !SEASONS
                .iter()
                .any(|season| context.trim().eq_ignore_ascii_case(season))
        });
        if let Some(season) = normalize_optional(season.apply(None)) {
            let season = season.to_lowercase();
            if !SEASONS.contains(&season.as_str()) {
                return Err(AppError::invalid_field(
                    "season",
                    "Choose spring, summer, autumn, fall or winter.",
                ));
            }
            item.usage_contexts.push(season);
        }
        super::validate_usage_context_count(&item.usage_contexts)?;
    } else {
        return Ok(());
    }
    item.season = derive_primary_season(&item.usage_contexts);
    Ok(())
}

fn editable_item(item: &Item) -> UpdateItemInput {
    UpdateItemInput {
        name: item.name.clone(),
        category: item.category.clone(),
        subcategory: item.subcategory.clone(),
        brand: item.brand.clone(),
        size: item.size.clone(),
        color_primary: item.color_primary.clone(),
        color_secondary: item.color_secondary.clone(),
        material: item.material.clone(),
        season: item.season.clone(),
        usage_contexts: item.usage_contexts.clone(),
        formality: item.formality.clone(),
        status: item.status.clone(),
        lifecycle_state: item.lifecycle_state.clone(),
        current_location_id: item.current_location_id.clone(),
        remembered_last_used: item.remembered_last_used.clone(),
        recorded_use_dates: item.recorded_use_dates.clone(),
        production_date: item.production_date.clone(),
        acquired_on: item.acquired_on.clone(),
        purchase_price: item.purchase_price,
        acquisition_source: item.acquisition_source.clone(),
        provenance_type: item.provenance_type.clone(),
        care_instructions: item.care_instructions.clone(),
        last_cleaned_on: item.last_cleaned_on.clone(),
        last_repaired_on: item.last_repaired_on.clone(),
        needs_repair: item.needs_repair,
        condition_level: item.condition_level.clone(),
        condition_issues: item.condition_issues.clone(),
        fit_notes: item.fit_notes.clone(),
        alteration_notes: item.alteration_notes.clone(),
        notes: item.notes.clone(),
    }
}
